use crate::vmm::{self, PAGE_SIZE};
use core::ptr::NonNull;
use spin::Mutex;
use the_buddy_system::{Buddy, Page};
use the_memblock::MemblockFlags;
use the_slab::DirectMap;

pub const NR_PAGE_ORDERS: usize = 11; // max block = 2^10 page (4 MB)

pub struct Pmm {
    pub buddy: Buddy<'static, u64, NR_PAGE_ORDERS>,
    pub map: DirectMap<u64>,
}

unsafe impl Send for Pmm {}

pub static PMM: Mutex<Option<Pmm>> = Mutex::new(None);

pub fn init_pmm() -> u64 {
    let mut mb = crate::mem::MEMBLOCK.lock();

    let mut min_phys = u64::MAX;
    let mut max_phys = 0u64;
    for (start, end) in mb.free_mem_ranges(MemblockFlags::empty()) {
        min_phys = min_phys.min(start);
        max_phys = max_phys.max(end);
    }

    let total_pages = ((max_phys - min_phys) / PAGE_SIZE) as usize;
    let descriptors_bytes = (total_pages * core::mem::size_of::<Page>()) as u64;

    let desc_phys = mb
        .phys_alloc(descriptors_bytes, PAGE_SIZE)
        .expect("OOM for page");
    let desc_virt = vmm::phys_to_virt(desc_phys) as *mut Page;

    let descriptors: &'static mut [Page] = unsafe {
        core::ptr::write_bytes(desc_virt, 0, total_pages);
        core::slice::from_raw_parts_mut(desc_virt, total_pages)
    };

    let mut buddy = Buddy::<u64, NR_PAGE_ORDERS>::new(min_phys, PAGE_SIZE, descriptors)
        .expect("buddy initialization failed");

    let mut total_claimed = 0u64;
    let mut claimed = [(0u64, 0u64); 64];
    let mut count = 0;

    for (start, end) in mb.free_mem_ranges(MemblockFlags::empty()) {
        let len = end - start;
        buddy
            .free_range(start, end)
            .expect("buddy free_range error");
        total_claimed += len;
        if count < claimed.len() {
            claimed[count] = (start, len);
            count += 1;
        }
    }

    for &(start, len) in &claimed[..count] {
        mb.reserve(start, len)
            .expect("failed to reserve in memblock");
    }

    let virt_base = NonNull::new(vmm::phys_to_virt(min_phys) as *mut u8)
        .expect("invalid min_phys virtual address");
    let map = unsafe { DirectMap::new(min_phys, virt_base) };

    *PMM.lock() = Some(Pmm { buddy, map });

    total_claimed
}

pub fn claim_all_free() -> u64 {
    let mut mb = crate::mem::MEMBLOCK.lock();
    let mut pmm_guard = PMM.lock();
    let pmm = pmm_guard.as_mut().expect("PMM not initialized");

    let mut total_claimed = 0u64;
    let mut claimed = [(0u64, 0u64); 64];
    let mut count = 0;

    for (start, end) in mb.free_mem_ranges(MemblockFlags::empty()) {
        let len = end - start;
        pmm.buddy
            .free_range(start, end)
            .expect("buddy free_range error");
        total_claimed += len;
        if count < claimed.len() {
            claimed[count] = (start, len);
            count += 1;
        }
    }

    for &(start, len) in &claimed[..count] {
        mb.reserve(start, len)
            .expect("failed to reserve in memblock");
    }

    total_claimed
}

pub fn alloc_page() -> Option<u64> {
    riscv::interrupt::supervisor::free(|| {
        let mut guard = PMM.lock();
        let pmm = guard.as_mut()?;

        let phys_addr = pmm.buddy.alloc_pages(0).ok()?;
        let virt_ptr = vmm::phys_to_virt(phys_addr) as *mut u8;
        unsafe { core::ptr::write_bytes(virt_ptr, 0, PAGE_SIZE as usize) };

        Some(phys_addr)
    })
}

pub fn free_page(phys_addr: u64) {
    assert!(
        phys_addr.is_multiple_of(PAGE_SIZE),
        "unaligned physical address: {phys_addr:#x}"
    );
    riscv::interrupt::supervisor::free(|| {
        let mut guard = PMM.lock();
        let pmm = guard.as_mut().expect("PMM not initialized");

        pmm.buddy
            .free_pages(phys_addr, 0)
            .expect("free_pages error")
    });
}
