use riscv::interrupt::supervisor::{Exception, Interrupt};
use riscv::register::scause::Trap;
use riscv::register::{scause, stval};
use riscv::{ExceptionNumber, InterruptNumber};
use trapframe::TrapFrame;

use crate::println;

#[unsafe(no_mangle)]
extern "C" fn trap_handler(tf: &mut TrapFrame) {
    let scause = scause::read();
    let stval = stval::read();
    match scause.cause() {
        Trap::Exception(code) => match Exception::from_number(code) {
            Ok(Exception::UserEnvCall) => {
                tf.sepc += 4;

                let syscall_id = tf.general.a7;
                println!("syscall invoked: {syscall_id}");
            }
            _ => panic!(
                "trap exception: {:?} (code={}), stval={:#x}",
                Exception::from_number(code),
                code,
                stval
            ),
        },
        Trap::Interrupt(code) => match Interrupt::from_number(code) {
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
