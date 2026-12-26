use core::sync::atomic::{AtomicU64, Ordering};
use riscv::register::{sie, time};

use crate::sched::yield_now;

static TIMEBASE_FREQ: AtomicU64 = AtomicU64::new(10_000_000); //default

#[inline]
pub fn set_next_trigger() {
    let freq = TIMEBASE_FREQ.load(Ordering::Relaxed);
    let interval = freq / 100; // 1s/100 = 10ms
    let now = time::read64();
    sbi_rt::set_timer(now + interval);
}

pub fn init(timebase_freq: u64) {
    TIMEBASE_FREQ.store(timebase_freq, Ordering::Relaxed);
    init_hart();
}

pub fn init_hart() {
    set_next_trigger();
    unsafe {
        sie::set_stimer();
    }
}

pub fn timer_handler() {
    set_next_trigger();
    yield_now();
}
