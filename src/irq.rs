use crate::plic;
use crate::uart;

pub fn handle_external_interrupt() {
    while let Some(irq) = plic::claim() {
        if Some(&irq.get()) == uart::IRQ_UART.get() {
            while let Some(byte) = uart::Uart::read_byte() {
                match byte {
                    b'\r' | b'\n' => println!(),
                    0x7f | 0x08 => print!("\x08 \x08"),
                    c => {
                        print!("{}", c as char);
                        // use b as ebreak to turn off timer
                        if c as char == 'b' {
                            unsafe {
                                riscv::asm::ebreak();
                            }
                        }
                    }
                }
            }
        }
        plic::complete(irq);
    }
}
