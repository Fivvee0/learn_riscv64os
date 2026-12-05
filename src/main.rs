#![no_std]
#![no_main]

use limine::request::{DtbRequest, HhdmRequest, MemmapRequest};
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
#[unsafe(link_section = ".requests_end_marker")]
pub static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

extern crate alloc;

mod allocator;
mod dev;
mod mem;
mod panic;
mod pmm;
mod rtc;
mod trap;
mod uart;
mod vmm;

use alloc::boxed::Box;
use sbi_rt::{NoReason, Shutdown, system_reset};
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

    // init uart
    root_pt.map_page(
        uart::UART_ADDR,
        vmm::phys_to_virt(uart::UART_ADDR),
        vmm::PteFlags::V | vmm::PteFlags::R | vmm::PteFlags::W,
    );
    Uart::init();

    // test and init rtc
    let dtb_ptr = DTB_REQUEST.response().expect("dtb request failed").dtb_ptr as *const u8;
    let devices = dev::parse_dtb(dtb_ptr);

    let rtc_phys = devices.rtc.base;
    let rtc_virt = vmm::phys_to_virt(rtc_phys);
    root_pt.map_page(
        rtc_phys,
        rtc_virt,
        vmm::PteFlags::V | vmm::PteFlags::R | vmm::PteFlags::W,
    );

    rtc::get_time(rtc_virt);

    // test heap
    let x = Box::new(0b10101010);
    println!("value of x: {x}");

    // test uart
    println!("hello!");

    // shutdown
    system_reset(Shutdown, NoReason);

    // loop
    loop {
        riscv::asm::wfi();
    }
}
