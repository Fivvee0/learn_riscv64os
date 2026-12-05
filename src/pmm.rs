use crate::vmm::{self, PAGE_SIZE};
use alloc::alloc::{Layout, alloc_zeroed, dealloc};

const PAGE_LAYOUT: Layout = match Layout::from_size_align(PAGE_SIZE as usize, PAGE_SIZE as usize) {
    Ok(layout) => layout,
    Err(_) => panic!("Invalid PAGE_LAYOUT"),
};

pub fn alloc_page() -> Option<u64> {
    let virt_ptr = unsafe { alloc_zeroed(PAGE_LAYOUT) };
    if virt_ptr.is_null() {
        return None;
    }
    Some(vmm::virt_to_phys(virt_ptr as u64))
}

pub fn free_page(phys_addr: u64) {
    assert!(
        phys_addr.is_multiple_of(PAGE_SIZE),
        "unaligned physical address: {phys_addr:#x}"
    );
    let virt_ptr = vmm::phys_to_virt(phys_addr) as *mut u8;
    unsafe { dealloc(virt_ptr, PAGE_LAYOUT) };
}
