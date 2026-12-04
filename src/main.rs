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
mod vmm;

use alloc::boxed::Box;
use core::fmt::Write;
use core::sync::atomic::{AtomicU64, Ordering};
use riscv::register::satp;
use sbi_rt::console_write_byte;

pub static HHDM: AtomicU64 = AtomicU64::new(0);

// TODO: Move this.

pub struct Kout;

impl Write for Kout {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            console_write_byte(b);
        }
        Ok(())
    }
}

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
    let _ = writeln!(
        Kout,
        "start of heap {start_addr:#X}, end of heap {end_addr:#X}, size {}MiB",
        (end_addr - start_addr) / (1024 * 1024)
    );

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
        let _ = writeln!(Kout, "0x00: {val1:#X}, 0x08: {val2:#X}");
    }

    // test heap
    let x = Box::new(0b10101010);
    let _ = writeln!(Kout, "value of x: {x}");

    // test print
    let _ = writeln!(Kout, "hello!");

    // loop
    loop {
        riscv::asm::wfi();
    }
}
