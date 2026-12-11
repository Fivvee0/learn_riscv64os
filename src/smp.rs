use core::sync::atomic::{AtomicUsize, Ordering};
use limine::mp::MpInfo;
use limine::request::{MpRespData, Response};

pub static READY_CORES: AtomicUsize = AtomicUsize::new(0);

pub fn init_smp(smp: &Response<MpRespData>) {
    let bsp_hartid = smp.bsp_hartid;
    let cpus = smp.cpus();

    for cpu in cpus {
        if cpu.hartid == bsp_hartid {
            READY_CORES.fetch_add(1, Ordering::Release);
            continue;
        }

        cpu.bootstrap(ap_main, 0);
    }

    while READY_CORES.load(Ordering::Acquire) < cpus.len() {
        core::hint::spin_loop();
    }
}

unsafe extern "C" fn ap_main(_cpu: &MpInfo) -> ! {
    READY_CORES.fetch_add(1, Ordering::Release);

    // peak smt utilization
    loop {
        unsafe {
            core::arch::asm!("wfi");
        }
    }
}
