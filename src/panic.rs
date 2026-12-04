use crate::Kout;
use core::fmt::Write;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(panic: &PanicInfo) -> ! {
    let _ = writeln!(Kout, "panic: {panic}");
    loop {
        riscv::asm::wfi();
    }
}
