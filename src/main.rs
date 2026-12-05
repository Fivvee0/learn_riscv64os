#![no_std]
#![no_main]

use limine::request::{HhdmRequest, MemmapRequest};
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
#[unsafe(link_section = ".requests_end_marker")]
pub static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

extern crate alloc;

mod allocator;
mod panic;
mod pmm;
mod trap;
mod uart;
mod vmm;

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU64, Ordering};
use riscv::register::satp;
use sbi_rt::{NoReason, Shutdown, system_reset};
use uart::Uart;

pub static HHDM: AtomicU64 = AtomicU64::new(0);

#[unsafe(no_mangle)]
extern "C" fn kmain() {
    // check for supported limine revision
    assert!(BASE_REVISION.is_supported());

    // trap init
    unsafe {
        trapframe::init();
    }

    // load hhdm offset
    let hhdm = HHDM_REQUEST
        .response()
        .expect("hddm request from limine failed")
        .offset;
    HHDM.store(hhdm, Ordering::Relaxed);

    // read limine memmap and init heap allocator
    let memmap = MEMMAP_REQUEST.response().unwrap();
    let (start_addr, end_addr) = allocator::init_heap(memmap);
    kprintln!(
        "start of heap {start_addr:#X}, end of heap {end_addr:#X}, size {}MiB",
        (end_addr - start_addr) / (1024 * 1024)
    );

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
        satp::read().mode(),
    );
    let ptr = virt_addr as *mut u64;
    unsafe {
        ptr.write_volatile(0xC0DE);
        ptr.add(1).write_volatile(0x1234);
        let val1 = ptr.read_volatile();
        let val2 = ptr.add(1).read_volatile();
        kprintln!("0x00: {val1:#X}, 0x08: {val2:#X}"); // uart not yet inited
    }

    // init uart
    root_pt.map_page(
        uart::UART_ADDR,
        vmm::phys_to_virt(uart::UART_ADDR),
        vmm::PteFlags::V | vmm::PteFlags::R | vmm::PteFlags::W,
        satp::read().mode(),
    );
    Uart::init();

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
