use crate::vmm;
use alloc::alloc::{Layout, alloc_zeroed, dealloc};

pub const PAGE_SIZE: usize = 4096;
const PAGE_LAYOUT: Layout = match Layout::from_size_align(PAGE_SIZE, PAGE_SIZE) {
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

pub unsafe fn free_page(phys_addr: u64) {
    let virt_ptr = vmm::phys_to_virt(phys_addr) as *mut u8;
    unsafe { dealloc(virt_ptr, PAGE_LAYOUT) };
}
