use crate::dev::DeviceInfo;
use crate::vmm::PageTable;
use ax_riscv_plic::{PLICRegs, Plic};
use core::num::NonZeroU32;
use core::ptr::NonNull;
use riscv::{interrupt, register};
use spin::Mutex;
use core::sync::atomic::Ordering;

static PLIC: Mutex<Option<Plic>> = Mutex::new(None);

#[inline]
pub fn s_mode_context() -> usize {
    let hartid = crate::smp::MASTER_HARTID.load(Ordering::Acquire);
    2 * hartid + 1
}

pub fn init(root_pt: &mut PageTable, plic_device: DeviceInfo, ndev: u32) {
    let virt_addr = root_pt.map_mmio(plic_device.base, plic_device.size) as *mut PLICRegs;
    let base_ptr = NonNull::new(virt_addr).expect("invalid PLIC virt addr");
    let mut plic = unsafe { Plic::new(base_ptr) };

    for irq in 1..=ndev {
        if let Some(source) = NonZeroU32::new(irq) {
            plic.set_priority(source, 0);
            plic.disable(source, s_mode_context());
        }
    }

    plic.set_threshold(s_mode_context(), 0);

    *PLIC.lock() = Some(plic);

    unsafe {
        register::sie::set_sext(); // enable external irq
        interrupt::supervisor::enable(); // enable s mode irq
    }
}

pub fn enable_irq(irq: u32) {
    if let (Some(plic), Some(source)) = (PLIC.lock().as_mut(), NonZeroU32::new(irq)) {
        plic.set_priority(source, 1);
        plic.enable(source, s_mode_context());
    }
}

pub fn claim() -> Option<NonZeroU32> {
    PLIC.lock()
        .as_mut()
        .and_then(|plic| plic.claim(s_mode_context()))
}

pub fn complete(source: NonZeroU32) {
    if let Some(plic) = PLIC.lock().as_mut() {
        plic.complete(s_mode_context(), source);
    }
}
