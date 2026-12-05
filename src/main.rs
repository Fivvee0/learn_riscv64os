#![no_std]
#![no_main]

use limine::request::{
    BootloaderInfoRequest, DtbRequest, ExecutableAddressRequest, FramebufferRequest, HhdmRequest,
    MemmapRequest, ModulesRequest,
};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};

#[used]
#[unsafe(link_section = ".requests_start_marker")]
pub static _START_MARKER: RequestsStartMarker = RequestsStartMarker::new();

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
pub static BOOTLOADER_INFO_REQUEST: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[unsafe(link_section = ".requests_end_marker")]
pub static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

extern crate alloc;

#[macro_use]
mod uart;
mod allocator;
mod dev;
mod mem;
mod panic;
mod plic;
mod pmm;
mod rtc;
mod trap;
mod vmm;

use alloc::boxed::Box;
use rtc::Rtc;
use spin::Once;
use uart::Uart;

pub static HHDM: Once<u64> = Once::new();

#[unsafe(no_mangle)]
extern "C" fn kmain() {
    // check for supported limine revision
    assert!(BASE_REVISION.is_supported());

    // trap init
    unsafe {
        trapframe::init();
    }

    // load hhdm offset
    HHDM.call_once(|| HHDM_REQUEST.response().expect("hhdm request failed").offset);

    // read limine memmap and init heap allocator
    let memmap = MEMMAP_REQUEST.response().expect("memmap request failed");
    mem::init_memblock(memmap);

    // init dtb
    let dtb_ptr = DTB_REQUEST.response().expect("dtb request failed").dtb_ptr as *const u8;
    let devices = dev::parse_dtb(dtb_ptr);

    let claimed = allocator::init_heap();
    kprintln!("heap size {}MiB", claimed / (1024 * 1024));

    // test opensbi print
    kprintln!("test opensbi print");

    // init vmm
    let root_pt = vmm::init_vmm();

    // test vmm
    let page = pmm::alloc_page().expect("OOM (probably)");
    let virt_addr = 0xd44a_000;
    root_pt.map_page(
        page,
        virt_addr,
        vmm::PteFlags::V | vmm::PteFlags::R | vmm::PteFlags::W,
    );
    let ptr = virt_addr as *mut u64;
    unsafe {
        ptr.write_volatile(0xC0DE);
        ptr.add(1).write_volatile(0x1234);
        let val1 = ptr.read_volatile();
        let val2 = ptr.add(1).read_volatile();
        kprintln!("0x00: {val1:#X}, 0x08: {val2:#X}"); // uart not yet inited
    }
    root_pt.unmap_page(virt_addr);
    pmm::free_page(page);

    Uart::init(root_pt, devices.uart);

    plic::init(root_pt, devices.plic, devices.plic_ndev);
    if let Some(uart_irq) = devices.uart.irq {
        plic::enable_irq(uart_irq);
    }

    let rtc_dev = Rtc::init(root_pt, devices.rtc);

    rtc_dev.get_time();

    // test heap
    let x = Box::new(0b10101010);
    println!("value of x: {x}");

    // test uart
    println!("hello!");

    // loop
    loop {
        riscv::asm::wfi();
    }
}
