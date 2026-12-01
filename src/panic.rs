use crate::Kout;
use core::fmt::Write;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(panic: &PanicInfo) -> ! {
    loop {
        let _ = writeln!(Kout, "panic: {panic}");
        riscv::asm::wfi();
    }
}
