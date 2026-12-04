use crate::vmm;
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

    let heap_start = vmm::phys_to_virt(region.base);
    let heap_size = region.length;
    let heap_end = heap_start + heap_size;

    unsafe {
        ALLOCATOR
            .lock()
            .init(heap_start as *mut u8, heap_size as usize);
    }
    (heap_start, heap_end)
}
