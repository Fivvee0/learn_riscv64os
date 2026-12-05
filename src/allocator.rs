use crate::vmm;
use limine::memmap::MEMMAP_USABLE;
use limine::request::MemmapResponse;
use spin::Mutex;
use talc::{TalcLock, source::Manual};

#[global_allocator]
static ALLOCATOR: TalcLock<Mutex<()>, Manual> = TalcLock::new(Manual);

pub fn init_heap(memmap: &MemmapResponse) -> (u64, u64) {
    let region = memmap
        .entries()
        .iter()
        .filter(|entry| entry.type_ == MEMMAP_USABLE)
        .max_by_key(|entry| entry.length)
        .expect("no ram for kernel heap");

    let heap_start = vmm::phys_to_virt(region.base);
    let heap_size = region.length;
    let heap_end = heap_start + heap_size;

    unsafe {
        ALLOCATOR
            .lock()
            .claim(heap_start as *mut u8, heap_size as usize)
            .expect("failed to init heap");
    }
    (heap_start, heap_end)
}
