use crate::elf::LoadedElf;
use crate::plic;
use crate::uart;
use crate::vmm;
use riscv::interrupt::supervisor::{Exception, Interrupt};
use riscv::register::scause::Trap;
use riscv::register::{scause, sstatus, stval};
use riscv::{ExceptionNumber, InterruptNumber};
use trapframe::{TrapFrame, UserContext};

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
            Ok(Interrupt::SupervisorExternal) => handle_external_interrupt(),
            Ok(Interrupt::SupervisorTimer) => {
                    crate::timer::set_next_trigger();
                    print!(".");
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

fn handle_external_interrupt() {
    while let Some(irq) = plic::claim() {
        if Some(&irq.get()) == uart::IRQ_UART.get() {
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

pub fn run_user_process(elf: LoadedElf) -> i32 {
    unsafe {
        sstatus::set_sum();
    }

    vmm::activate(elf.root_pt, vmm::USER_ASID);

    let mut ctx = UserContext::default();
    ctx.sepc = elf.entry as usize;
    ctx.general.sp = elf.user_stack_top as usize;

    let exit_code = loop {
        ctx.run();

        unsafe {
            sstatus::set_sum();
        }

        let scause = scause::read();
        let stval = stval::read();

        match scause.cause() {
            Trap::Exception(code) => match Exception::from_number(code) {
                Ok(Exception::UserEnvCall) => {
                    ctx.sepc += 4;

                    let syscall_id = ctx.general.a7;
                    match syscall_id {
                        // write
                        64 => {
                            let fd = ctx.general.a0;
                            let buf_ptr = ctx.general.a1 as u64;
                            let len = ctx.general.a2;
                            ctx.general.a0 = sys_write(fd, buf_ptr, len) as usize;
                        }
                        // exit
                        93 => {
                            let code = ctx.general.a0 as i32;
                            log::info!("user process exited with code {code}");
                            break code;
                        }
                        _ => {
                            log::warn!("unknown syscall {syscall_id} at sepc={:#x}", ctx.sepc - 4);
                            ctx.general.a0 = (-38_isize) as usize; // -ENOSYS
                        }
                    }
                }
                err => {
                    log::error!(
                        "user process crashed: {:?} (code={}), stval={:#x}, sepc={:#x}",
                        err,
                        code,
                        stval,
                        ctx.sepc
                    );
                    break -1;
                }
            },
            Trap::Interrupt(code) => match Interrupt::from_number(code) {
                Ok(Interrupt::SupervisorExternal) => handle_external_interrupt(),
                _ => log::warn!("Unhandled interrupt in U-mode: code={code}"),
            },
        }
    };

    {
        let kernel_pt = vmm::KERNEL_PT.lock();
        vmm::activate(kernel_pt.as_ref().expect("KERNEL_PT missing"), vmm::KERNEL_ASID);
    }

    let freed = elf.root_pt.free_user();
    log::debug!("Freed {freed} pages ({} KiB) from user process", freed * 4);

    exit_code
}

fn sys_write(fd: usize, buf_ptr: u64, len: usize) -> isize {
    if fd != 1 {
        return -1;
    }

    let Some(end_ptr) = buf_ptr.checked_add(len as u64) else {
        return -1;
    };
    if buf_ptr == 0 || end_ptr >= 0x0000_8000_0000_0000 {
        return -1;
    }

    let slice = unsafe { core::slice::from_raw_parts(buf_ptr as *const u8, len) };
    if let Ok(s) = core::str::from_utf8(slice) {
        print!("{s}");
    } else {
        for &b in slice {
            print!("{}", b as char);
        }
    }

    len as isize
}
