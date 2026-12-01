#![no_std]
#![no_main]

use limine::request::{HhdmRequest, MemmapRequest};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};

// Limine requests are here for later because I am sure I will use them.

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

mod panic;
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
    let _ = writeln!(Kout, "hello!");
    loop {}
}
