use core::sync::atomic::{AtomicU64, Ordering};
use riscv::register::{sie, time};
use sbi_rt::{NoReason, Shutdown, system_reset};

static TIMEBASE_FREQ: AtomicU64 = AtomicU64::new(10_000_000);
pub static TIMER: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn set_next_trigger() {
    let freq = TIMEBASE_FREQ.load(Ordering::Relaxed);
    let interval = freq; // 1s (only for testing)
    let now = time::read64();
    sbi_rt::set_timer(now + interval);
}

pub fn init(timebase_freq: u64) {
    TIMEBASE_FREQ.store(timebase_freq, Ordering::Relaxed);
    set_next_trigger();
    unsafe {
        sie::set_stimer();
    }
}

pub fn timer_handler() {
    set_next_trigger();
    TIMER.fetch_add(1, Ordering::Relaxed);
    // auto shutdown after 5s
    if TIMER.load(Ordering::Relaxed) == 5 {
        system_reset(Shutdown, NoReason);
    }
    print!(".");
}
