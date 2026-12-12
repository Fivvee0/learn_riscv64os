use crate::elf::LoadedElf;
use crate::plic;
use crate::uart;
use crate::vmm;
use alloc::vec;
use core::arch::naked_asm;
use core::mem::size_of;
use riscv::interrupt::supervisor::{Exception, Interrupt};
use riscv::register::scause::Trap;
use riscv::register::sstatus::SPP;
use riscv::register::stvec::{Stvec, TrapMode};
use riscv::register::{scause, sstatus, stval, stvec};
use riscv::{ExceptionNumber, InterruptNumber, interrupt};

// t - temporary
// s - saved
// a - arguments / return values
// x0  | zero - always zero
// x1  | ra - return address
// x2  | sp - stack pointer
// x3  | gp - global pointer
// x4  | tp - thread pointer
// x5  | t0
// x6  | t1
// x7  | t2
// x8  | s0/fp - frame pointer
// x9  | s1
// x10 | a0
// x11 | a1
// x12 | a2
// x13 | a3
// x14 | a4
// x15 | a5
// x16 | a6
// x17 | a7
// x18 | s2
// x19 | s3
// x20 | s4
// x21 | s5
// x22 | s6
// x23 | s7
// x24 | s8
// x25 | s9
// x26 | s10
// x27 | s11
// x28 | t3
// x29 | t4
// x30 | t5
// x31 | t6

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct TrapFrame {
    pub regs: [usize; 32],
    pub sstatus: usize,
    pub sepc: usize,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct KernelContext {
    pub ra: usize,
    pub sp: usize,
    pub s: [usize; 12],
}

static mut KERNEL_RETURN_CTX: KernelContext = KernelContext {
    ra: 0,
    sp: 0,
    s: [0; 12],
};
static mut LAST_EXIT_CODE: i32 = 0;

pub fn init() {
    unsafe {
        core::arch::asm!("csrw sscratch, zero");
        let mut val = Stvec::from_bits(0);
        val.set_address(trap_entry as *const () as usize);
        val.set_trap_mode(TrapMode::Direct);
        stvec::write(val);
    }
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn switch_context(old: *mut KernelContext, new: *const KernelContext) {
    naked_asm!(
        // load return address, stack pointer and s0..s11 into stack from old context
        "sd ra,  0*8(a0)",
        "sd sp,  1*8(a0)",
        "sd s0,  2*8(a0)",
        "sd s1,  3*8(a0)",
        "sd s2,  4*8(a0)",
        "sd s3,  5*8(a0)",
        "sd s4,  6*8(a0)",
        "sd s5,  7*8(a0)",
        "sd s6,  8*8(a0)",
        "sd s7,  9*8(a0)",
        "sd s8,  10*8(a0)",
        "sd s9,  11*8(a0)",
        "sd s10, 12*8(a0)",
        "sd s11, 13*8(a0)",
        // restore return address, stack pointer and s0..s11 into stack from old context to new context
        "ld ra,  0*8(a1)",
        "ld sp,  1*8(a1)",
        "ld s0,  2*8(a1)",
        "ld s1,  3*8(a1)",
        "ld s2,  4*8(a1)",
        "ld s3,  5*8(a1)",
        "ld s4,  6*8(a1)",
        "ld s5,  7*8(a1)",
        "ld s6,  8*8(a1)",
        "ld s7,  9*8(a1)",
        "ld s8,  10*8(a1)",
        "ld s9,  11*8(a1)",
        "ld s10, 12*8(a1)",
        "ld s11, 13*8(a1)",
        "ret",
    )
}

#[unsafe(naked)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trap_entry() -> ! {
    naked_asm!(
        // Change sp <-> sscratch:
        // - from U-Mode: sp <- kernel_sp, sscratch <- user_sp
        // - from S-Mode: sscratch -> 0, sp -> 0
        "csrrw sp, sscratch, sp",
        "bnez sp, 1f",
        // getting back from S-Mode: restore kernel_sp.
        // don't zeroize sscratch! sscratch has stack pointer
        "csrr sp, sscratch",
        "1:",
        // 272 bytes (34 * 8) on kernel stack for TrapFrame
        "addi sp, sp, -272",
        // save register x1..x31 (except x2/sp)
        "sd x1,  1*8(sp)",
        "sd x3,  3*8(sp)",
        "sd x4,  4*8(sp)",
        "sd x5,  5*8(sp)",
        "sd x6,  6*8(sp)",
        "sd x7,  7*8(sp)",
        "sd x8,  8*8(sp)",
        "sd x9,  9*8(sp)",
        "sd x10, 10*8(sp)",
        "sd x11, 11*8(sp)",
        "sd x12, 12*8(sp)",
        "sd x13, 13*8(sp)",
        "sd x14, 14*8(sp)",
        "sd x15, 15*8(sp)",
        "sd x16, 16*8(sp)",
        "sd x17, 17*8(sp)",
        "sd x18, 18*8(sp)",
        "sd x19, 19*8(sp)",
        "sd x20, 20*8(sp)",
        "sd x21, 21*8(sp)",
        "sd x22, 22*8(sp)",
        "sd x23, 23*8(sp)",
        "sd x24, 24*8(sp)",
        "sd x25, 25*8(sp)",
        "sd x26, 26*8(sp)",
        "sd x27, 27*8(sp)",
        "sd x28, 28*8(sp)",
        "sd x29, 29*8(sp)",
        "sd x30, 30*8(sp)",
        "sd x31, 31*8(sp)",
        // sp <- sscratch
        // sscratch <- 0
        "csrrw t0, sscratch, zero",
        "sd t0, 2*8(sp)",
        // save sstatus and sepc
        "csrr t0, sstatus",
        "sd t0, 32*8(sp)",
        "csrr t1, sepc",
        "sd t1, 33*8(sp)",
        // jump into trap_handler(tf: &mut TrapFrame)
        "mv a0, sp",
        "call trap_handler",
        ".globl trap_exit",
        "trap_exit:",
        // restore saved sstatus and sepc
        "ld t0, 32*8(sp)",
        "csrw sstatus, t0",
        "ld t1, 33*8(sp)",
        "csrw sepc, t1",
        // if SPP (bit 8 = 0x100) == 0 (return to U-Mode),
        // save kernel stack (sp + 272) on sscratch for next interrupt!
        "andi t0, t0, 0x100",
        "bnez t0, 2f",
        "addi t0, sp, 272",
        "csrw sscratch, t0",
        "2:",
        // restore x1..x31
        "ld x1,  1*8(sp)",
        "ld x3,  3*8(sp)",
        "ld x4,  4*8(sp)",
        "ld x5,  5*8(sp)",
        "ld x6,  6*8(sp)",
        "ld x7,  7*8(sp)",
        "ld x8,  8*8(sp)",
        "ld x9,  9*8(sp)",
        "ld x10, 10*8(sp)",
        "ld x11, 11*8(sp)",
        "ld x12, 12*8(sp)",
        "ld x13, 13*8(sp)",
        "ld x14, 14*8(sp)",
        "ld x15, 15*8(sp)",
        "ld x16, 16*8(sp)",
        "ld x17, 17*8(sp)",
        "ld x18, 18*8(sp)",
        "ld x19, 19*8(sp)",
        "ld x20, 20*8(sp)",
        "ld x21, 21*8(sp)",
        "ld x22, 22*8(sp)",
        "ld x23, 23*8(sp)",
        "ld x24, 24*8(sp)",
        "ld x25, 25*8(sp)",
        "ld x26, 26*8(sp)",
        "ld x27, 27*8(sp)",
        "ld x28, 28*8(sp)",
        "ld x29, 29*8(sp)",
        "ld x30, 30*8(sp)",
        "ld x31, 31*8(sp)",
        "ld x2,  2*8(sp)",
        "sret",
    )
}

#[unsafe(no_mangle)]
extern "C" fn trap_handler(tf: &mut TrapFrame) {
    let scause = scause::read();
    let stval = stval::read();
    let from_user = sstatus::read().spp() == SPP::User;

    match scause.cause() {
        Trap::Exception(code) => match Exception::from_number(code) {
            Ok(Exception::UserEnvCall) if from_user => {
                tf.sepc += 4;
                let syscall_id = tf.regs[17]; // a7 = x17
                match syscall_id {
                    // write
                    64 => {
                        let fd = tf.regs[10]; // a0
                        let buf_ptr = tf.regs[11] as u64; // a1
                        let len = tf.regs[12]; // a2
                        tf.regs[10] = sys_write(fd, buf_ptr, len) as usize;
                    }
                    // exit
                    93 => {
                        let code = tf.regs[10] as i32;
                        log::info!("user process exited with code {code}");
                        unsafe {
                            LAST_EXIT_CODE = code;
                            let mut dummy = KernelContext::default();
                            switch_context(&mut dummy, &raw const KERNEL_RETURN_CTX);
                        }
                        unreachable!();
                    }
                    _ => {
                        log::warn!("unknown syscall {syscall_id} at sepc={:#x}", tf.sepc - 4);
                        tf.regs[10] = (-38_isize) as usize; // -ENOSYS
                    }
                }
            }
            err => {
                panic!(
                    "trap exception(unhandled): (from_user={}): {:?} (code={}), stval={:#x}, sepc={:#x}",
                    from_user, err, code, stval, tf.sepc
                );
            }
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

pub fn run_user_process(elf: LoadedElf) -> i32 {
    let mut user_kstack = vec![0u8; vmm::KERNEL_STACK_SIZE as usize];
    let kstack_top = user_kstack.as_mut_ptr() as usize + vmm::KERNEL_STACK_SIZE as usize;

    let tf_addr = kstack_top - size_of::<TrapFrame>();
    let tf = unsafe { &mut *(tf_addr as *mut TrapFrame) };
    *tf = TrapFrame::default();
    tf.sepc = elf.entry as usize;
    tf.regs[2] = elf.user_stack_top as usize; // x2(sp) = user stack pointer

    let mut st = sstatus::read();
    st.set_spp(SPP::User); // SPP = 0 (U-Mode)
    st.set_spie(true); // SPIE = 1 (U-Mode IRQ)
    st.set_sum(true); // SUM = 1 (S-Mode can read U-Mode memory)
    tf.sstatus = st.bits();

    unsafe extern "C" {
        fn trap_exit() -> !;
    }
    let mut user_kctx = KernelContext::default();
    user_kctx.sp = tf_addr;
    user_kctx.ra = trap_exit as *const () as usize;

    vmm::activate(elf.root_pt, vmm::USER_ASID);

    unsafe {
        interrupt::supervisor::disable();
        switch_context(&raw mut KERNEL_RETURN_CTX, &user_kctx);
        core::arch::asm!("csrw sscratch, zero");
        interrupt::supervisor::enable();
    }

    {
        let kernel_pt = vmm::KERNEL_PT.lock();
        vmm::activate(
            kernel_pt.as_ref().expect("KERNEL_PT missing"),
            vmm::KERNEL_ASID,
        );
    }

    drop(user_kstack);
    let freed = elf.root_pt.free_user();
    log::debug!("Freed {freed} pages ({} KiB) from user process", freed * 4);
    unsafe { LAST_EXIT_CODE }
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
