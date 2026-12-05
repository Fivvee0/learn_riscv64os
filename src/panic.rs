use crate::kprintln;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(panic: &PanicInfo) -> ! {
    kprintln!("panic: {panic}");
    loop {
        riscv::asm::wfi();
    }
}
