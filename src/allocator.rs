use limine::memmap::MEMMAP_USABLE;
use limine::request::MemmapResponse;
use linked_list_allocator::LockedHeap;

// Probably more than enough for now (16MiB)
const HEAP_SIZE: usize = 16 * 1024 * 1024;

#[global_allocator]
static ALLOCATOR: LockedHeap = LockedHeap::empty();

pub fn init_heap(memmap: &MemmapResponse, hhdm: u64) -> (u64, u64) {
    let region = memmap
        .entries()
        .iter()
        .filter(|entry| entry.type_ == MEMMAP_USABLE && entry.length >= HEAP_SIZE as u64)
        .max_by_key(|entry| entry.length)
        .expect("no ram for kernel heap");

    let heap_start = region.base + hhdm;
    let heap_end = heap_start + HEAP_SIZE as u64;

    unsafe {
        ALLOCATOR.lock().init(heap_start as *mut u8, HEAP_SIZE);
    }
    (heap_start, heap_end)
}
