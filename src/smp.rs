use crate::ipi;
use crate::timer;
use crate::trap;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use limine::mp::MpInfo;
use limine::request::{MpRespData, Response};
use log::*;

pub static READY_CORES: AtomicUsize = AtomicUsize::new(0);
pub static MASTER_HARTID: AtomicUsize = AtomicUsize::new(0);

pub static SCHEDULER_READY: AtomicBool = AtomicBool::new(false);

pub fn init_smp(smp: &Response<MpRespData>) {
    let bsp_hartid = smp.bsp_hartid;
    let cpus = smp.cpus();

    crate::sched::init_cpu_local(bsp_hartid as usize);

    for (logical_id, cpu) in cpus.iter().enumerate() {
        if cpu.hartid == bsp_hartid {
            READY_CORES.fetch_add(1, Ordering::Release);
            trace!("MASTER - {} core alive", logical_id);
            MASTER_HARTID.store(bsp_hartid as usize, Ordering::Release);

            continue;
        }

        cpu.bootstrap(ap_main, logical_id as u64);
    }

    while READY_CORES.load(Ordering::Acquire) < cpus.len() {
        core::hint::spin_loop();
    }
}

extern "C" fn ap_main(cpu: &MpInfo) -> ! {
    let logical_id = cpu.extra_argument();

    READY_CORES.fetch_add(1, Ordering::Release);
    trace!("{} core alive", logical_id);

    while !SCHEDULER_READY.load(Ordering::Acquire) {
        core::hint::spin_loop();
    }

    crate::sched::init_cpu_local(cpu.hartid as usize);
    let idle_sp = crate::sched::current_cpu().idle_thread.context.sp as u64;
    unsafe {
        crate::vmm::switch_stack_and_jump(idle_sp, ap_idle_entry);
    }
}

extern "C" fn ap_idle_entry() -> ! {
    {
        let kernel_pt = crate::vmm::KERNEL_PT.lock();
        crate::vmm::activate(
            kernel_pt.as_ref().expect("KERNEL_PT missing"),
            crate::vmm::KERNEL_ASID,
        );
    }
    trap::init();
    timer::init_hart();
    ipi::init_hart();

    unsafe {
        riscv::interrupt::supervisor::enable();
    }

    // actually smp utilization
    loop {
        crate::sched::yield_now();
        riscv::asm::wfi();
    }
}
