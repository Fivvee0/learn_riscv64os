#![no_std]
#![no_main]

use limine::paging::PagingMode;
use limine::request::{
    BootloaderInfoRequest, DtbRequest, EntryPointRequest, ExecutableAddressRequest,
    ExecutableCmdlineRequest, FramebufferRequest, HhdmRequest, MemmapRequest, ModulesRequest,
    MpRequest, PagingModeRequest, StackSizeRequest,
};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};

#[used]
#[unsafe(link_section = ".requests_start_marker")]
pub static _START_MARKER: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static STACKSIZE_REQUEST: StackSizeRequest =
    StackSizeRequest::new(KERNEL_STACK_PAGES * PAGE_SIZE);

#[unsafe(link_section = ".requests")]
pub static ENTRY_POINT_REQUEST: EntryPointRequest = EntryPointRequest::new(kmain);

#[used]
#[unsafe(link_section = ".requests")]
pub static SMP_REQUEST: MpRequest = MpRequest::new(0);

#[used]
#[unsafe(link_section = ".requests")]
pub static PAGING_REQUEST: PagingModeRequest = PagingModeRequest::new(
    PagingMode::RISCV_SV48,
    PagingMode::RISCV_SV57,
    PagingMode::RISCV_SV39,
);

#[used]
#[unsafe(link_section = ".requests")]
pub static BASE_REVISION: BaseRevision = BaseRevision::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static HHDM_REQUEST: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static MEMMAP_REQUEST: MemmapRequest = MemmapRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static DTB_REQUEST: DtbRequest = DtbRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static FB_REQUEST: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static EXEC_ADDR_REQUEST: ExecutableAddressRequest = ExecutableAddressRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static MODULES_REQUEST: ModulesRequest = ModulesRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static CMDLINE_REQUEST: ExecutableCmdlineRequest = ExecutableCmdlineRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub static BOOTLOADER_INFO_REQUEST: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[unsafe(link_section = ".requests_end_marker")]
pub static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

extern crate alloc;

#[macro_use]
mod uart;
mod allocator;
mod dev;
mod elf;
mod fb;
mod fs;
mod ipi;
mod irq;
mod logger;
mod mem;
mod panic;
mod plic;
mod pmm;
mod rtc;
mod sched;
mod smp;
mod syscall;
mod timer;
mod trap;
mod vmm;

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU64, Ordering};
use log::LevelFilter;
use riscv::register::satp::{self, Mode};
use rtc::Rtc;
use uart::Uart;

use crate::vmm::{KERNEL_STACK_PAGES, PAGE_SIZE};

pub static HHDM: AtomicU64 = AtomicU64::new(0);

#[unsafe(no_mangle)]
extern "C" fn kmain() -> ! {
    // check for supported limine revision
    assert!(BASE_REVISION.is_supported());

    // init logger
    logger::init(LevelFilter::Trace);

    // trap init
    trap::init();

    // load hhdm offset
    HHDM.store(
        HHDM_REQUEST.response().expect("hhdm request failed").offset,
        Ordering::Relaxed,
    );

    // read limine memmap and init memblock
    let memmap = MEMMAP_REQUEST.response().expect("memmap request failed");
    mem::init_memblock(memmap);

    // check for cmdline
    let cmdline = CMDLINE_REQUEST
        .response()
        .expect("cmdline request failed")
        .cmdline();
    log::info!("cmdline: {cmdline}");

    // check for modules
    let modules = MODULES_REQUEST
        .response()
        .expect("modules request failed")
        .modules();

    // check for bootloader info
    let boot_info = BOOTLOADER_INFO_REQUEST
        .response()
        .expect("bootloader info request failed");
    let boot_name = boot_info.name();
    let boot_version = boot_info.version();
    log::info!("bootloader: {boot_name}, {boot_version}");

    // kernel address
    let krnl = EXEC_ADDR_REQUEST
        .response()
        .expect("kernel address not found");
    let krnl_addr_virt = krnl.virtual_base;
    let krnl_addr_phys = krnl.physical_base;
    log::trace!("kernel physical addr: {krnl_addr_phys:#X}, virtual addr: {krnl_addr_virt:#X}");

    // set paging type
    let mode = satp::read().mode();
    let levels = match mode {
        Mode::Sv39 => vmm::PagingMode::Sv39,
        Mode::Sv48 => vmm::PagingMode::Sv48,
        Mode::Sv57 => vmm::PagingMode::Sv57,
        _ => panic!("unsupported paging mode"),
    };
    vmm::PAGING_MODE.call_once(|| levels);

    // init pmm & heap
    let total_ram = pmm::init_pmm();
    log::trace!("pmm managed ram {} MiB", total_ram / (1024 * 1024));
    allocator::init_heap();

    // init frambuffer
    if let Some(framebuffer) = FB_REQUEST
        .response()
        .and_then(|resp| resp.framebuffers().iter().next())
    {
        fb::init(framebuffer);
    }

    // check for initrd
    for module_file in modules {
        let name = module_file.path();
        let data = module_file.data();
        log::trace!("module {name} loaded");

        if name == "/boot/initrd.cpio.zst" {
            fs::init_from_module(data);
            log::trace!("loaded initrd");
        }

        // right now we arent using everything else
        let freed = mem::reclaim_module(data.as_ptr() as u64, data.len() as u64);
        log::trace!("reclaimed {} KiB from module {name}", freed / 1024);
    }

    // init vmm
    let root_pt = vmm::alloc_page_table();

    // own paging setup
    vmm::map_kernel(root_pt, krnl_addr_phys, krnl_addr_virt);
    vmm::map_hhdm_huge(root_pt, memmap);
    let old_satp = satp::read().bits();
    vmm::activate(root_pt, vmm::KERNEL_ASID);
    let new_satp = satp::read().bits();
    log::trace!("satp: {old_satp:#x} -> {new_satp:#x}");

    // test vmm
    //let page = pmm::alloc_page().expect("OOM (probably)");
    //let virt_addr = 0xd44a_000;
    //root_pt.map_page(
    //    page,
    //    virt_addr,
    //    vmm::PteFlags::R | vmm::PteFlags::W,
    //);
    //let ptr = virt_addr as *mut u64;
    //unsafe {
    //    ptr.write_volatile(0xC0DE);
    //    ptr.add(1).write_volatile(0x1234);
    //    let val1 = ptr.read_volatile();
    //    let val2 = ptr.add(1).read_volatile();
    //    log::debug!("0x00: {val1:#X}, 0x08: {val2:#X}");
    //}
    //root_pt.unmap_page(virt_addr);
    //pmm::free_page(page);

    // swotch into new stack and jump into stage2
    let new_stack_top = vmm::alloc_kernel_stack(root_pt);
    *vmm::KERNEL_PT.lock() = Some(root_pt);

    unsafe {
        vmm::switch_stack_and_jump(new_stack_top, kmain_stage2);
    }
}

extern "C" fn kmain_stage2() -> ! {
    // get back root_pt
    let mut pt_guard = vmm::KERNEL_PT.lock();
    let root_pt = pt_guard.as_deref_mut().expect("root_pt doesn't exist");

    // check for smp
    let smp = SMP_REQUEST.response().expect("smp request failed");
    sched::init(smp.cpus().len());
    smp::init_smp(smp);
    log::info!("Smp Cores: {}", smp::READY_CORES.load(Ordering::Acquire));

    // init dtb
    let dtb_ptr = DTB_REQUEST.response().expect("dtb request failed").dtb_ptr as *const u8;
    let devices = dev::parse_dtb(dtb_ptr);

    // init plic
    plic::init(root_pt, devices.plic, devices.plic_ndev);
    // register uart irq
    if let Some(uart_irq) = devices.uart.irq {
        plic::enable_irq(uart_irq);
    }

    // init uart
    Uart::init(root_pt, devices.uart);
    logger::switch_to_uart();
    log::info!("switched logger to uart");

    // init ipi
    ipi::init_hart();
    log::info!("ipi initialized");

    // init timer
    timer::init(devices.timebase_freq);
    log::info!("timer initialized");

    // init and test rtc
    if let Some(rtc_info) = devices.rtc {
        let rtc_dev = Rtc::init(root_pt, rtc_info);
        rtc_dev.get_time();
    }

    // claim memory
    let memmap = MEMMAP_REQUEST.response().expect("memmap request failed");
    let reclaimed = mem::reclaim_bootloader(memmap);
    log::trace!(
        "reclaimed {} MiB from bootloader",
        reclaimed / (1024 * 1024)
    );
    let claimed = pmm::claim_all_free();
    log::trace!("pmm got {} MiB more", claimed / (1024 * 1024));

    drop(pt_guard);

    // test heap
    let x = Box::new(0b10101010);
    println!("value of x: {x}");
    println!("hello!");

    // enable scheduler
    sched::init_asid();
    sched::SCHEDULER_READY.store(true, Ordering::Release);
    unsafe {
        riscv::interrupt::supervisor::enable();
    }
    ipi::send_ipi_all_others(ipi::IpiFlags::TLB_FLUSH);

    if let Some(hello_bin) = fs::read_file("./hello") {
        for _ in 0..8 {
            let loaded = elf::load_elf(hello_bin).expect("failed to load hello ELF");
            sched::spawn_user(loaded);
        }
    }

    sched::spawn(wrapper_ls);

    loop {
        sched::yield_now();
        riscv::asm::wfi();
    }
}

extern "C" fn wrapper_ls() {
    fs::ls();
}
