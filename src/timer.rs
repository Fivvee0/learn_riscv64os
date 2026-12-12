use core::sync::atomic::{AtomicU64, Ordering};
use riscv::register::{sie, time};

static TIMEBASE_FREQ: AtomicU64 = AtomicU64::new(10_000_000);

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
