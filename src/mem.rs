use crate::MEMMAP_REQUEST;
use limine::memmap::{MEMMAP_BOOTLOADER_RECLAIMABLE, MEMMAP_USABLE};
use limine::request::MemmapResponse;
use spin::Mutex;
use the_memblock::Memblock;

pub static MEMBLOCK: Mutex<Memblock<u64, 64>> = Mutex::new(Memblock::new());

pub fn init_memblock(memmap: &MemmapResponse) {
    let mut mb = MEMBLOCK.lock();
    for entry in memmap.entries() {
        if entry.type_ == MEMMAP_USABLE {
            mb.add(entry.base, entry.length).expect("mem error");
        }
    }
}

pub fn reclaim_bootloader() -> u64 {
    let memmap = MEMMAP_REQUEST.response().expect("memmap request failed");
    let mut mb = MEMBLOCK.lock();
    let mut total = 0;

    for entry in memmap.entries() {
        if entry.type_ == MEMMAP_BOOTLOADER_RECLAIMABLE {
            mb.add(entry.base, entry.length).expect("reclaim add error");
            total += entry.length;
        }
    }

    total
}

pub fn reclaim_module(virt_addr: u64, size: u64) -> u64 {
    let phys_start = crate::vmm::virt_to_phys(virt_addr);
    let aligned_size = size.next_multiple_of(4096);

    let mut mb = MEMBLOCK.lock();
    mb.add(phys_start, aligned_size)
        .expect("module reclaim error");
    aligned_size
}
