use crate::vmm::hhdm_offset;
use limine::memmap::MEMMAP_USABLE;
use limine::request::MemmapResponse;
use linked_list_allocator::LockedHeap;

#[global_allocator]
static ALLOCATOR: LockedHeap = LockedHeap::empty();

pub fn init_heap(memmap: &MemmapResponse) -> (u64, u64) {
    let region = memmap
        .entries()
        .iter()
        .filter(|entry| entry.type_ == MEMMAP_USABLE)
        .max_by_key(|entry| entry.length)
        .expect("no ram for kernel heap");

    let hhdm_offset = hhdm_offset();
    let heap_start = region.base + hhdm_offset;
    let heap_size = region.length;
    let heap_end = heap_start + heap_size;

    unsafe {
        ALLOCATOR
            .lock()
            .init(heap_start as *mut u8, heap_size as usize);
    }
    (heap_start, heap_end)
}
