use crate::vmm;
use spin::Mutex;
use talc::{TalcLock, source::Manual};
use the_memblock::MemblockFlags;

#[global_allocator]
static ALLOCATOR: TalcLock<Mutex<()>, Manual> = TalcLock::new(Manual);

pub fn init_heap() -> u64 {
    let mut mb = crate::mem::MEMBLOCK.lock();
    let mut alloc = ALLOCATOR.lock();
    let mut total_claimed = 0;
    let mut claimed_ranges = [(0, 0); 64];
    let mut count = 0;

    for (start, end) in mb.free_mem_ranges(MemblockFlags::empty()) {
        let len = end - start;

        let virt_start = vmm::phys_to_virt(start) as *mut u8;
        unsafe {
            if alloc.claim(virt_start, len as usize).is_some() {
                total_claimed += len;
                if count < claimed_ranges.len() {
                    claimed_ranges[count] = (start, len);
                    count += 1;
                }
            }
        }
    }

    for &(start, len) in &claimed_ranges[..count] {
        mb.reserve(start, len).expect("failed to reserve heap");
    }

    assert!(total_claimed > 0, "no ram for kernel heap");

    total_claimed
}

pub fn claim_all_free() -> u64 {
    let mut mb = crate::mem::MEMBLOCK.lock();
    let mut alloc = ALLOCATOR.lock();
    let mut total_claimed = 0;

    let mut claimed_ranges = [(0, 0); 64];
    let mut count = 0;

    for (start, end) in mb.free_mem_ranges(MemblockFlags::empty()) {
        let len = end - start;
        let virt_start = vmm::phys_to_virt(start) as *mut u8;
        unsafe {
            if alloc.claim(virt_start, len as usize).is_some() {
                total_claimed += len;
                if count < claimed_ranges.len() {
                    claimed_ranges[count] = (start, len);
                    count += 1;
                }
            }
        }
    }

    for &(start, len) in &claimed_ranges[..count] {
        mb.reserve(start, len).expect("failed to reserve heap");
    }

    total_claimed
}
