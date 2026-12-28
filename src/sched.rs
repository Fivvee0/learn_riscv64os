use crate::trap::switch_context;
use crate::vmm::PageTable;
use crate::{elf, ipi, trap, vmm};
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use bit_field::BitField;
use core::arch::asm;
use core::sync::atomic::{
    AtomicBool, AtomicPtr, AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering,
};
use riscv::asm;
use riscv::register::satp::{self, Satp};
use riscv::register::sstatus;
use spin::{Mutex, Once};

pub static SCHEDULER_READY: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    Ready,
    Running,
    Dead,
}

pub struct Thread {
    pub id: u16,
    pub user_pt: Option<&'static mut PageTable>,
    pub state: ThreadState,
    pub context: trap::KernelContext,
    #[expect(dead_code, reason = "keeps the kernel stack allocation")]
    pub stack: Box<[u8]>,
    pub satp: Satp,
    pub entry: extern "C" fn(),
}

pub struct CpuLocalContext {
    pub hartid: usize,
    pub current_thread: AtomicPtr<Thread>,
    pub idle_thread: Box<Thread>,
    pub prev_thread: AtomicPtr<Thread>,
    pub ipi_flags: AtomicU32,
}

unsafe impl Sync for CpuLocalContext {}

#[allow(clippy::vec_box)]
static CPU_LOCAL: Once<Vec<Box<CpuLocalContext>>> = Once::new();
pub static SCHEDULER: Mutex<VecDeque<Box<Thread>>> = Mutex::new(VecDeque::new());

impl Thread {
    fn new(entry: extern "C" fn(), id: u16) -> Box<Thread> {
        let stack =
            vec![0u8; (vmm::PAGE_SIZE * vmm::KERNEL_STACK_PAGES) as usize].into_boxed_slice();
        let mut stack_top = stack.as_ptr() as usize + stack.len();

        stack_top.set_bits(0..4, 0);
        let mut st = sstatus::read();
        st.set_sie(false);
        Box::new(Self {
            id,
            state: ThreadState::Ready,
            context: trap::KernelContext {
                ra: thread_entry_trampoline as *const () as usize,
                sp: stack_top,
                s: [0; 12],
                sstatus: st.bits(),
            },
            stack,
            entry,
            satp: satp::read(),
            user_pt: None,
        })
    }
}

extern "C" fn idle_loop() {
    loop {
        let has_ready = riscv::interrupt::supervisor::free(|| !SCHEDULER.lock().is_empty());
        if has_ready {
            yield_now();
        }
        asm::wfi();
    }
}

pub fn init(cpu_count: usize) {
    CPU_LOCAL.call_once(|| {
        let mut list = Vec::with_capacity(cpu_count);
        for hartid in 0..cpu_count {
            let mut idle = Thread::new(idle_loop, 0);
            idle.state = ThreadState::Running;
            let idle_ptr = &mut *idle as *mut Thread;

            list.push(Box::new(CpuLocalContext {
                hartid,
                current_thread: AtomicPtr::new(idle_ptr),
                idle_thread: idle,
                prev_thread: AtomicPtr::new(core::ptr::null_mut()),
                ipi_flags: AtomicU32::new(0),
            }));
        }
        list
    });
}

static ASID_MASK: AtomicUsize = AtomicUsize::new(0);
static NEXT_TID: AtomicU16 = AtomicU16::new(1); // zero is kernel

pub fn spawn(entry: extern "C" fn()) {
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed);
    let thread = Thread::new(entry, id);
    riscv::interrupt::supervisor::free(|| {
        let mut sched = SCHEDULER.lock();
        sched.push_back(thread);
    });
    ipi::send_ipi_all_others(ipi::IpiFlags::RESCHED);
}

pub fn init_cpu_local(hartid: usize) {
    let locals = CPU_LOCAL.get().expect("CPU_LOCAL not initialized");

    let cpu_local = locals
        .iter()
        .find(|c| c.hartid == hartid)
        .expect("CpuLocalContext for hartid not found");

    let addr = &**cpu_local as *const CpuLocalContext as usize;
    unsafe {
        asm!("mv tp, {}", in(reg) addr);
    }
}

pub fn current_cpu() -> &'static CpuLocalContext {
    let addr: *const CpuLocalContext;
    unsafe {
        asm!("mv {}, tp", out(reg) addr, options(nomem, nostack, preserves_flags));
        &*addr
    }
}

fn schedule() {
    finish_switch();
    let cpu = current_cpu();
    let old_thread = cpu.current_thread.load(Ordering::Relaxed);
    let idle_thread = &*cpu.idle_thread as *const Thread as *mut Thread;

    let mut sched = SCHEDULER.lock();
    let next_thread: *mut Thread = match sched.pop_front() {
        Some(mut next) => {
            if next.state == ThreadState::Running {
                panic!(
                    "schedule: thread id{} is already Running (double-schedule)",
                    next.id
                );
            }
            next.state = ThreadState::Running;
            Box::into_raw(next)
        }
        None => {
            if old_thread == idle_thread {
                return;
            }
            idle_thread
        }
    };
    drop(sched);

    cpu.prev_thread.store(old_thread, Ordering::Release);
    unsafe {
        (*next_thread).state = ThreadState::Running;
    }
    cpu.current_thread.store(next_thread, Ordering::Relaxed);

    let next_satp = unsafe { (*next_thread).satp };
    if next_satp != satp::read() {
        unsafe {
            satp::write(next_satp);
            if ASID_MASK.load(Ordering::Relaxed) == 0 {
                asm::sfence_vma_all();
            }
        }
    }

    unsafe {
        switch_context(&mut (*old_thread).context, &(*next_thread).context);
    }

    finish_switch();
}

pub fn yield_now() {
    riscv::interrupt::supervisor::free(schedule);
}

extern "C" fn thread_entry_trampoline() -> ! {
    finish_switch();
    let thread = current_cpu().current_thread.load(Ordering::Relaxed);
    unsafe {
        riscv::interrupt::supervisor::enable();
    }
    unsafe {
        ((*thread).entry)();
        (*thread).state = ThreadState::Dead;
    }

    riscv::interrupt::supervisor::free(schedule);
    loop {
        asm::wfi();
    }
}

pub fn spawn_user(elf: crate::elf::LoadedElf) {
    let id = NEXT_TID.fetch_add(1, Ordering::Relaxed);
    let asid = alloc_asid(id);
    let stack = vec![0u8; (vmm::PAGE_SIZE * elf::USER_STACK_PAGES) as usize].into_boxed_slice();
    let mut stack_top = stack.as_ptr() as usize + stack.len();
    stack_top.set_bits(0..4, 0);

    let tf_size = core::mem::size_of::<trap::TrapFrame>();
    let mut tf_addr = stack_top - tf_size;
    tf_addr.set_bits(0..4, 0);
    let tf = unsafe { &mut *(tf_addr as *mut trap::TrapFrame) };
    *tf = trap::TrapFrame::default();
    tf.sepc = elf.entry as usize;
    tf.regs[2] = elf.user_stack_top as usize;

    let mut st = sstatus::read();
    st.set_spp(sstatus::SPP::User);
    st.set_spie(true);
    st.set_sum(true);
    tf.sstatus = st.bits();

    let root_virt = elf.root_pt as *const vmm::PageTable as u64;
    let root_phys = vmm::virt_to_phys(root_virt);
    let ppn = vmm::phys_to_ppn(root_phys) as usize;

    let mut user_satp = Satp::from_bits(0);
    user_satp.set_mode(satp::read().mode());
    user_satp.set_asid(asid);
    user_satp.set_ppn(ppn);

    let thread = Box::new(Thread {
        id,
        state: ThreadState::Ready,
        context: trap::KernelContext {
            ra: user_entry_trampoline as *const () as usize,
            sp: tf_addr,
            s: [0; 12],
            sstatus: {
                let mut st = sstatus::read();
                st.set_sie(false);
                st.bits()
            },
        },
        stack,
        satp: user_satp,
        user_pt: Some(elf.root_pt),
        entry: idle_loop,
    });

    riscv::interrupt::supervisor::free(|| {
        SCHEDULER.lock().push_back(thread);
    });
    ipi::send_ipi_all_others(ipi::IpiFlags::RESCHED);
}

#[unsafe(naked)]
extern "C" fn user_entry_trampoline() -> ! {
    core::arch::naked_asm!(
        "call {finish}",
        "j trap_exit",
        finish = sym finish_switch_for_user,
    )
}

extern "C" fn finish_switch_for_user() {
    finish_switch();
}

pub fn exit_current(code: i32) -> ! {
    let cpu = current_cpu();
    let thread = cpu.current_thread.load(Ordering::Relaxed);
    unsafe {
        log::info!("user process {} exited with code {}", (*thread).id, code);
        (*thread).state = ThreadState::Dead;
    }
    yield_now();
    loop {
        asm::wfi();
    }
}

pub fn all_cpus() -> &'static [Box<CpuLocalContext>] {
    CPU_LOCAL.get().expect("CPU_LOCAL not initialized")
}

pub fn finish_switch() {
    riscv::interrupt::supervisor::free(|| {
        let cpu = current_cpu();
        let prev = cpu
            .prev_thread
            .swap(core::ptr::null_mut(), Ordering::AcqRel);
        if prev.is_null() {
            return;
        }

        let idle_ptr = &*cpu.idle_thread as *const Thread as *mut Thread;
        if prev == idle_ptr {
            return;
        }

        unsafe {
            if (*prev).state == ThreadState::Running {
                (*prev).state = ThreadState::Ready;
                SCHEDULER.lock().push_back(Box::from_raw(prev));
            } else if (*prev).state == ThreadState::Dead {
                let mut dead_box = Box::from_raw(prev);
                let asid = dead_box.satp.asid();
                if let Some(pt) = dead_box.user_pt.take() {
                    let freed = pt.free_user();
                    log::debug!("process {} exited, freed {} pages", dead_box.id, freed);
                }
                if ASID_MASK.load(Ordering::Relaxed) != 0 {
                    asm::sfence_vma(asid, 0);
                } else {
                    asm::sfence_vma_all();
                }
            }
        }
    });
}

pub fn init_asid() {
    riscv::interrupt::supervisor::free(|| {
        let original = satp::read();
        let mut probe = original;
        probe.set_asid(0xFFFF);

        unsafe {
            satp::write(probe);
            let supported_mask = satp::read().asid();
            satp::write(original);
            asm::sfence_vma_all();

            ASID_MASK.store(supported_mask, Ordering::Relaxed);
            log::info!("hardware ASID mask: {:#x}", supported_mask,);
        }
    });
}

fn alloc_asid(tid: u16) -> usize {
    let mask = ASID_MASK.load(Ordering::Relaxed);
    if mask == 0 {
        return 0;
    }
    let asid = (tid as usize) & mask;
    if asid == 0 { 1 } else { asid }
}
