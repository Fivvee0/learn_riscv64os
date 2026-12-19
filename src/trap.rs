use crate::ipi;
use crate::irq;
use crate::sched;
use crate::syscall;
use crate::timer;
use bit_field::BitField;
use core::arch::naked_asm;
use riscv::interrupt::supervisor::{Exception, Interrupt};
use riscv::register::scause::Trap;
use riscv::register::sstatus::SPP;
use riscv::register::stvec::{Stvec, TrapMode};
use riscv::register::{scause, sstatus, stval, stvec};
use riscv::{ExceptionNumber, InterruptNumber};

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
    pub kernel_tp: usize,
    pub _pad: usize,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct KernelContext {
    pub ra: usize,
    pub sp: usize,
    pub s: [usize; 12],
    pub sstatus: usize,
}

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
        // save/restore sstatus: it holds per-thread SPP/SUM/SIE state
        "csrr t0, sstatus",
        "sd t0, 14*8(a0)",
        "ld t0, 14*8(a1)",
        "csrw sstatus, t0",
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
        // Invariants:
        // - sscratch == 0 while running kernel code (S-mode)
        // - sscratch == kernel stack top of the current user thread while
        //   running user code (armed by trap_exit / the user trampoline)
        //
        // Swap sp <-> sscratch:
        // - from U-Mode: sp <- kernel stack, sscratch <- user sp
        // - from S-Mode: sp <- 0, sscratch <- interrupted kernel sp
        "csrrw sp, sscratch, sp",
        "bnez sp, .Lfrom_user",
        // from S-Mode: interrupted kernel sp is in sscratch; push the frame
        // on the current kernel stack (nested traps each get their own frame)
        "csrrw sp, sscratch, zero",
        "addi sp, sp, -288",
        "j .Lsave_regs",
        ".Lfrom_user:",
        "addi sp, sp, -288",
        // save registers x1..x31 (except x2/sp)
        ".Lsave_regs:",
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
        // save sstatus and sepc
        "csrr t0, sstatus",
        "sd t0, 32*8(sp)",
        "csrr t1, sepc",
        "sd t1, 33*8(sp)",
        // fill the x2 slot:
        // - from user: sscratch holds the user sp; then re-zero sscratch so
        //   the "in kernel" invariant holds while the handler runs
        // - from kernel: interrupted sp = frame bottom + 288
        "ld t2, 32*8(sp)",
        "andi t2, t2, 0x100", // SPP: 1 = interrupted in S-mode
        "bnez t2, .Lkernel_x2",
        "csrr t0, sscratch",
        "sd t0, 2*8(sp)",
        "csrw sscratch, zero",
        "j .Ltp",
        ".Lkernel_x2:",
        "addi t0, sp, 288",
        "sd t0, 2*8(sp)",
        ".Ltp:",
        // from user the handler clobbered tp: restore the kernel tp stashed
        // by the previous trap_exit; from kernel tp is intact
        "bnez t2, .Lskip_restore_tp",
        "ld tp, 34*8(sp)",
        ".Lskip_restore_tp:",
        "mv a0, sp",
        "call trap_handler",
        ".globl trap_exit",
        "trap_exit:",
        "ld t0, 32*8(sp)",
        // clear SIE (bit 1): the saved user sstatus may carry SIE=1, and
        // writing it back would re-enable interrupts while still in S-mode,
        // letting a nested trap clobber the frame we are about to restore.
        // sret re-enables interrupts from SPIE, so this is safe. SPP (bit 8)
        // is left untouched: it decides the sret target mode.
        "andi t0, t0, ~2",
        "andi t2, t0, 0x100",
        "bnez t2, .Lrestore",
        // returning to user: stash kernel tp for the next trap from user and
        // arm sscratch with this thread's kernel stack top
        "sd tp, 34*8(sp)",
        "addi t0, sp, 288",
        "csrw sscratch, t0",
        "ld t0, 32*8(sp)",
        "andi t0, t0, ~2",
        ".Lrestore:",
        "csrw sstatus, t0",
        "ld t1, 33*8(sp)",
        "csrw sepc, t1",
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
        Trap::Exception(code) => match (Exception::from_number(code), from_user) {
            (Ok(Exception::UserEnvCall), true) => syscall::syscall_handler(tf),
            (
                Ok(
                    exc @ (Exception::InstructionPageFault
                    | Exception::LoadPageFault
                    | Exception::StorePageFault),
                ),
                true,
            ) => {
                log::warn!(
                    "user page fault: {:?} at stval={:#x}, sepc={:#x}",
                    exc,
                    stval,
                    tf.sepc
                );
                sched::exit_current(11); // SIGSEGV
            }
            (
                Ok(
                    exc @ (Exception::IllegalInstruction
                    | Exception::InstructionFault
                    | Exception::LoadFault
                    | Exception::StoreFault
                    | Exception::InstructionMisaligned
                    | Exception::LoadMisaligned
                    | Exception::StoreMisaligned
                    | Exception::Breakpoint),
                ),
                true,
            ) => {
                log::warn!(
                    "user process crashed: {:?}, stval={:#x}, sepc={:#x}",
                    exc,
                    stval,
                    tf.sepc
                );
                sched::exit_current(9); // SIGKILL
            }
            (err, _) => {
                panic!(
                    "trap exception(not handled): (from_user={}): {:?} (code={}), stval={:#x}, sepc={:#x}",
                    from_user, err, code, stval, tf.sepc
                );
            }
        },
        Trap::Interrupt(code) => match Interrupt::from_number(code) {
            Ok(Interrupt::SupervisorExternal) => irq::handle_external_interrupt(),
            Ok(Interrupt::SupervisorSoft) => ipi::handle_ipi(),
            Ok(Interrupt::SupervisorTimer) => timer::timer_handler(),
            _ => panic!(
                "trap interrupt(not handled): {:?} (code={}), stval={:#x}, sepc={:#x}",
                Interrupt::from_number(code),
                code,
                stval,
                tf.sepc
            ),
        },
    }
}
