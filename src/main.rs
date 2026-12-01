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
mod trap;
mod vmm;

use alloc::boxed::Box;
use core::fmt::Write;
use sbi_rt::console_write_byte;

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
    assert!(BASE_REVISION.is_supported());

    unsafe {
        trapframe::init();
    }

    let hhdm = HHDM_REQUEST
        .response()
        .expect("hddm request from limine failed")
        .offset;

    let memmap = MEMMAP_REQUEST.response().unwrap();

    let (start_addr, end_addr) = allocator::init_heap(memmap, hhdm);
    let _ = writeln!(
        Kout,
        "start of heap {start_addr:#X}, end of heap {end_addr:#X}, size {}MiB",
        (end_addr - start_addr) / (1024 * 1024)
    );

    let x = Box::new(0b10101010);
    let _ = writeln!(Kout, "value of x: {x}");

    let _ = writeln!(Kout, "hello!");
    loop {}
}
