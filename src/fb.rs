use alloc::boxed::Box;
use bit_field::BitField;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};
use limine::framebuffer::Framebuffer;
use os_terminal::font::BitmapFont;
use os_terminal::{DrawTarget, Rgb, Terminal};
use spin::Mutex;

static ENABLED: AtomicBool = AtomicBool::new(false);
static FB: Mutex<Option<Terminal<LimineDisplay>>> = Mutex::new(None);

struct LimineDisplay {
    addr: *mut u8,
    width: usize,
    height: usize,
    pitch: usize,
    bpp: usize,
    shifts: (u8, u8, u8), // r, g, b
}

unsafe impl Send for LimineDisplay {}

impl DrawTarget for LimineDisplay {
    fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn draw_pixel(&mut self, x: usize, y: usize, color: Rgb) {
        if x >= self.width || y >= self.height {
            return;
        }

        let mut pixel = 0u32;

        pixel.set_bits(
            self.shifts.0 as usize..(self.shifts.0 + 8) as usize,
            color.0 as u32,
        );
        pixel.set_bits(
            self.shifts.1 as usize..(self.shifts.1 + 8) as usize,
            color.1 as u32,
        );
        pixel.set_bits(
            self.shifts.2 as usize..(self.shifts.2 + 8) as usize,
            color.2 as u32,
        );

        let bytes_per_pixel = self.bpp / 8;
        let offset = y * self.pitch + x * bytes_per_pixel;

        unsafe {
            let ptr = self.addr.add(offset) as *mut u32;
            ptr.write_volatile(pixel);
        }
    }
}

pub fn init(framebuffer: &Framebuffer) {
    let display = LimineDisplay {
        addr: framebuffer.address() as *mut u8,
        width: framebuffer.width as usize,
        height: framebuffer.height as usize,
        pitch: framebuffer.pitch as usize,
        bpp: framebuffer.bpp as usize,
        shifts: (
            framebuffer.red_mask_shift,
            framebuffer.green_mask_shift,
            framebuffer.blue_mask_shift,
        ),
    };

    let mut terminal = Terminal::new(display, Box::new(BitmapFont));
    terminal.set_auto_flush(true);
    terminal.set_crnl_mapping(true);
    terminal.set_font_manager(Box::new(BitmapFont));

    if let Some(mut guard) = FB.try_lock() {
        *guard = Some(terminal);
        ENABLED.store(true, Ordering::Release);
    }
}

pub fn fb_print(text: fmt::Arguments) {
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }

    if let Some(mut guard) = FB.try_lock() {
        if let Some(terminal) = guard.as_mut() {
            let _ = terminal.write_fmt(text);
        }
    }
}
