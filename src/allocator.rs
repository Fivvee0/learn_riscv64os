use core::alloc::{GlobalAlloc, Layout};
use spin::Mutex;
use the_slab::{BuddyPages, KernelHeap};

pub struct SlabGlobalAllocator {
    heap: Mutex<KernelHeap>,
}

#[global_allocator]
static ALLOCATOR: SlabGlobalAllocator = SlabGlobalAllocator {
    heap: Mutex::new(KernelHeap::uninit()),
};

pub fn init_heap() {
    let mut pmm_guard = crate::pmm::PMM.lock();
    let pmm = pmm_guard
        .as_mut()
        .expect("pmm must be initialized before heap");
    let pages = BuddyPages::new(&mut pmm.buddy, pmm.map);

    let mut heap = ALLOCATOR.heap.lock();
    heap.init(&pages).expect("heap initialization failed");
}

unsafe impl GlobalAlloc for SlabGlobalAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        riscv::interrupt::supervisor::free(|| {
            let mut pmm_guard = crate::pmm::PMM.lock();
            let pmm = match pmm_guard.as_mut() {
                Some(p) => p,
                None => return core::ptr::null_mut(),
            };
            let mut pages = BuddyPages::new(&mut pmm.buddy, pmm.map);

            let size = layout.size().max(layout.align());

            let mut heap = self.heap.lock();
            match heap.alloc(&mut pages, size) {
                Ok(ptr) => ptr.as_ptr(),
                Err(_) => core::ptr::null_mut(),
            }
        })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        let Some(non_null) = core::ptr::NonNull::new(ptr) else {
            return;
        };

        riscv::interrupt::supervisor::free(|| {
            let mut pmm_guard = crate::pmm::PMM.lock();
            let pmm = pmm_guard.as_mut().expect("pmm not initialized");
            let mut pages = BuddyPages::new(&mut pmm.buddy, pmm.map);

            let mut heap = self.heap.lock();
            unsafe { heap.free(&mut pages, non_null) }.expect("heap free error");
        });
    }
}
