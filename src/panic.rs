use core::panic::PanicInfo;
use sbi_rt::{Shutdown, SystemFailure, system_reset};

#[panic_handler]
fn panic(panic: &PanicInfo) -> ! {
    kprintln!("panic: {panic}");
    system_reset(Shutdown, SystemFailure);
    loop {
        riscv::asm::wfi();
    }
}
