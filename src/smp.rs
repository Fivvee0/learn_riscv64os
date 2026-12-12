use core::sync::atomic::{AtomicUsize, Ordering};
use limine::mp::MpInfo;
use limine::request::{MpRespData, Response};
use log::*;

pub static READY_CORES: AtomicUsize = AtomicUsize::new(0);
pub static MASTER_HARTID: AtomicUsize = AtomicUsize::new(0);

pub fn init_smp(smp: &Response<MpRespData>) {
    let bsp_hartid = smp.bsp_hartid;
    let cpus = smp.cpus();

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

unsafe extern "C" fn ap_main(cpu: &MpInfo) -> ! {
    let logical_id = cpu.extra_argument();

    READY_CORES.fetch_add(1, Ordering::Release);
    trace!("{} core alive", logical_id);

    // peak smt utilization
    loop {
        riscv::asm::wfi();
    }
}
