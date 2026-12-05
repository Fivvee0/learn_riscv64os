use crate::plic;
use crate::uart;
use riscv::interrupt::supervisor::{Exception, Interrupt};
use riscv::register::scause::Trap;
use riscv::register::{scause, stval};
use riscv::{ExceptionNumber, InterruptNumber};
use trapframe::TrapFrame;

#[unsafe(no_mangle)]
extern "C" fn trap_handler(tf: &mut TrapFrame) {
    let scause = scause::read();
    let stval = stval::read();
    match scause.cause() {
        Trap::Exception(code) => match Exception::from_number(code) {
            _ => panic!(
                "trap exception: {:?} (code={}), stval={:#x}",
                Exception::from_number(code),
                code,
                stval
            ),
        },
        Trap::Interrupt(code) => match Interrupt::from_number(code) {
            Ok(Interrupt::SupervisorExternal) => {
                while let Some(irq) = plic::claim() {
                    if &irq.get() == uart::IRQ_UART.get().expect("uart not inited yet") {
                        while let Some(byte) = uart::Uart::read_byte() {
                            match byte {
                                b'\r' | b'\n' => println!(),
                                0x7f | 0x08 => print!("\x08 \x08"),
                                c => print!("{}", c as char),
                            }
                        }
                    }
                    plic::complete(irq);
                }
            }
            _ => panic!(
                "trap interrupt: {:?} (code={}), stval={:#x}, sepc={:#x}",
                Interrupt::from_number(code),
                code,
                stval,
                tf.sepc
            ),
        },
    }
}
