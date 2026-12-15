use core::sync::atomic::{AtomicBool, Ordering};
use log::{Level, LevelFilter, Metadata, Record};
use spin::Mutex;

static USE_UART: AtomicBool = AtomicBool::new(false);
static LOGGER: KernelLogger = KernelLogger;

static LOG_LOCK: Mutex<()> = Mutex::new(());

struct KernelLogger;

impl log::Log for KernelLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Trace
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        let (color, tag) = match record.level() {
            Level::Error => ("\x1b[31m", "ERROR"),
            Level::Warn => ("\x1b[33m", "WARN "),
            Level::Info => ("\x1b[32m", "INFO "),
            Level::Debug => ("\x1b[36m", "DEBUG"),
            Level::Trace => ("\x1b[90m", "TRACE"),
        };
        let reset = "\x1b[0m";
        let target = record.target();

        riscv::interrupt::supervisor::free(|| {
            let _guard = LOG_LOCK.lock();
            if USE_UART.load(Ordering::Relaxed) {
                println!("[{color}{tag}{reset}] {target}: {}", record.args());
            } else {
                kprintln!("[{color}{tag}{reset}] {target}: {}", record.args());
            }
        });
    }

    fn flush(&self) {}
}

pub fn init(max_level: LevelFilter) {
    log::set_logger(&LOGGER).expect("logger already initialized");
    log::set_max_level(max_level);
}

pub fn switch_to_uart() {
    USE_UART.store(true, Ordering::Release);
}
