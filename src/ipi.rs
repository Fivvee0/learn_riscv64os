use crate::sched::{self, current_cpu};
use bit_field::BitField;
use bitflags::bitflags;
use core::sync::atomic::Ordering;
use riscv::register::{sie, sip};
use sbi_rt::{HartMask, send_ipi};

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct IpiFlags: u32 {
        const RESCHED = 1 << 0;
        const TLB_FLUSH = 1 << 1;
        const PANIC = 1 << 2;
    }
}

pub fn init_hart() {
    unsafe {
        sie::set_ssoft();
    }
}

pub fn send_ipi_all_others(flags: IpiFlags) {
    let my_hartid = current_cpu().hartid;
    let mut mask: usize = 0;

    for cpu in sched::all_cpus() {
        if cpu.hartid != my_hartid {
            cpu.ipi_flags.fetch_or(flags.bits(), Ordering::Release);
            BitField::set_bit(&mut mask, cpu.hartid, true);
        }
    }

    if mask != 0 {
        let _ = send_ipi(HartMask::from_mask_base(mask, 0));
    }
}

pub fn handle_ipi() {
    unsafe {
        sip::clear_ssoft();
    }

    let raw_flags = current_cpu().ipi_flags.swap(0, Ordering::AcqRel);
    let flags = IpiFlags::from_bits_truncate(raw_flags);

    if flags.contains(IpiFlags::PANIC) {
        loop {
            riscv::interrupt::supervisor::disable();

            let _ = sbi_rt::hart_stop();

            // shouldn't be reached
            riscv::asm::wfi();
        }
    }

    if flags.contains(IpiFlags::TLB_FLUSH) {
        riscv::asm::sfence_vma_all();
    }

    if flags.contains(IpiFlags::RESCHED) {
        sched::yield_now();
    }
}
