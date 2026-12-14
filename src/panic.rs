use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};
use sbi_rt::{Shutdown, SystemFailure, system_reset};

static PANICKED: AtomicBool = AtomicBool::new(false);

#[panic_handler]
fn panic(panic: &PanicInfo) -> ! {
    riscv::interrupt::supervisor::disable();

    if PANICKED.swap(true, Ordering::AcqRel) {
        let _ = sbi_rt::hart_stop();
        loop {
            riscv::asm::wfi();
        }
    }

    crate::ipi::send_ipi_all_others(crate::ipi::IpiFlags::PANIC);
    unsafe {
        crate::uart::UART.force_unlock();
    }
    kprintln!("panic: {panic}");
    println!("panic: {panic}");
    system_reset(Shutdown, SystemFailure);
    loop {
        riscv::asm::wfi();
    }
}
