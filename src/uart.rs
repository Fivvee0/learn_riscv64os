use crate::vmm;
use core::fmt::{self, Write};
use core::ptr::NonNull;
use spin::Mutex;
use uart_16550::{Config, Uart16550, backend::MmioBackend};

pub const UART_ADDR: u64 = 0x1000_0000;

static UART: Mutex<Option<Uart16550<MmioBackend>>> = Mutex::new(None);

pub struct Uart;

impl Uart {
    pub fn init() {
        let ptr = vmm::phys_to_virt(UART_ADDR) as *mut u8;
        let mmio_address = NonNull::new(ptr).unwrap();
        let mut uart = unsafe { Uart16550::new_mmio(mmio_address, 1).unwrap() };
        uart.init(Config::default())
            .expect("should init device successfully");
        *UART.lock() = Some(uart);
    }
}

impl Write for Uart {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        if let Some(uart) = UART.lock().as_mut() {
            uart.send_bytes_exact(s.as_bytes());
        }
        Ok(())
    }
}

// opensbi print (for early boot stage)

use sbi_rt::console_write_byte;

pub struct Kout;

impl Write for Kout {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            console_write_byte(b);
        }
        Ok(())
    }
}

pub fn _print(args: fmt::Arguments) {
    // turn off interrupts to don't get uart blocked
    riscv::interrupt::supervisor::free(|| {
        Uart.write_fmt(args).unwrap();
    });
}

pub fn _kprint(args: core::fmt::Arguments) {
    let _ = Kout.write_fmt(args);
}

#[macro_export]
macro_rules! kprintln {
    () => ($crate::uart::_kprint(format_args!("\n")));
    ($($arg:tt)*) => ($crate::uart::_kprint(format_args!("{}\n", format_args!($($arg)*))));
}
#[macro_export]
macro_rules! println {
    () => ($crate::uart::_print(format_args!("\n")));
    ($($arg:tt)*) => ($crate::uart::_print(format_args!("{}\n", format_args!($($arg)*))));
}
