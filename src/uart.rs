use crate::dev::DeviceInfo;
use crate::fb;
use crate::vmm;
use core::fmt::{self, Write};
use core::ptr::NonNull;
use spin::Mutex;
use spin::Once;
use uart_16550::{Config, Uart16550, backend::MmioBackend, spec::registers::IER};
use vmm::PageTable;

static KOUT_LOCK: Mutex<()> = Mutex::new(());
static PRINT_LOCK: Mutex<()> = Mutex::new(());

pub static UART: Mutex<Option<Uart16550<MmioBackend>>> = Mutex::new(None);
pub static IRQ_UART: Once<u32> = Once::new();

pub struct Uart;

impl Uart {
    pub fn init(root_pt: &mut PageTable, uart_device: DeviceInfo) {
        let phys_base = uart_device.base;
        let size = uart_device.size;
        root_pt.map_mmio(phys_base, size);

        let ptr = vmm::phys_to_virt(uart_device.base) as *mut u8;
        IRQ_UART.call_once(|| uart_device.irq.expect("irq not found for uart"));
        let mmio_address = NonNull::new(ptr).expect("mmio uart address isn't valid");
        let mut uart =
            unsafe { Uart16550::new_mmio(mmio_address, 1).expect("uart initialization failed") };
        uart.init(Config::default())
            .expect("should init device successfully");

        uart.enable_interrupts(IER::DATA_READY);

        *UART.lock() = Some(uart);
    }
    pub fn read_byte() -> Option<u8> {
        UART.lock()
            .as_mut()
            .and_then(|uart| uart.try_receive_byte().ok())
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
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &b in s.as_bytes() {
            console_write_byte(b);
        }
        Ok(())
    }
}

pub fn _print(args: fmt::Arguments) {
    // turn off interrupts to don't get uart blocked;
    riscv::interrupt::supervisor::free(|| {
        let _guard = PRINT_LOCK.lock();
        let _ = Uart.write_fmt(args);
        fb::fb_print(args);
    });
}

pub fn _kprint(args: fmt::Arguments) {
    // turn off interrupts to don't get random slop from smp on sbi print
    riscv::interrupt::supervisor::free(|| {
        let _guard = KOUT_LOCK.lock();
        let _ = Kout.write_fmt(args);
        fb::fb_print(args);
    });
}

#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => ($crate::uart::_print(format_args!($($arg)*)));
}

#[macro_export]
macro_rules! kprint {
    ($($arg:tt)*) => ($crate::uart::_kprint(format_args!($($arg)*)));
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
