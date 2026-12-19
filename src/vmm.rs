use crate::HHDM;
use crate::pmm;
use bit_field::BitField;
use bitflags::bitflags;
use limine::memmap::{
    MEMMAP_BOOTLOADER_RECLAIMABLE, MEMMAP_EXECUTABLE_AND_MODULES, MEMMAP_FRAMEBUFFER, MEMMAP_USABLE,
};
use limine::request::MemmapResponse;
use riscv::register::satp;
use spin::{Mutex, Once};

// RISCV64 uses 64 bits Page Table Entry which are formatted like this:
// ____10____|____44___|____10____
// Must be zero|Physical Page Number|Permissions
// 0000000000_0001111_0001111_0001111_0000000111
// Physical Page Number:
// 3x Virtual Page Number for Sv39 every with 9 bits (0-511)
// 4x Virtual Page Number for Sv48 every with 9 bits (0-511)
// 5x Virtual Page Number for Sv57 every with 9 bits (0-511)
// 1x Physical 4096B page
// Permission
// V | R | W
// Exists, you can read it, you can write into it

pub static KERNEL_PT: Mutex<Option<&'static mut PageTable>> = Mutex::new(None);

pub const PAGE_SHIFT: u64 = 12;
pub const PAGE_SIZE: u64 = 4096;

// Huge pages
pub const MEGA_PAGE_SIZE: u64 = 2 * 1024 * 1024;
pub const GIGA_PAGE_SIZE: u64 = 1024 * 1024 * 1024;

// Kernel constants
pub const KERNEL_ASID: usize = 0;
pub const KERNEL_STACK_TOP: u64 = 0xFFFF_FFFF_C000_0000;
pub const KERNEL_STACK_PAGES: u64 = 16;
pub const KERNEL_STACK_SIZE: u64 = KERNEL_STACK_PAGES * PAGE_SIZE; // 16*PAGE_SIZE = 64 KiB

#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSize {
    Page4KB = 0,
    Page2MB = 1,
    Page1GB = 2,
}

pub static PAGING_MODE: Once<PagingMode> = Once::new();

#[inline]
pub const fn phys_to_ppn(phys_addr: u64) -> u64 {
    phys_addr >> PAGE_SHIFT
}

#[inline]
pub const fn ppn_to_phys(ppn: u64) -> u64 {
    ppn << PAGE_SHIFT
}

#[inline]
pub fn get_level() -> usize {
    PAGING_MODE
        .get()
        .expect("paging mode not initialized")
        .levels()
}

#[inline]
fn extract_vpn(virt_addr: u64) -> [usize; 5] {
    [
        ((virt_addr >> 12) & 0x1FF) as usize,
        ((virt_addr >> 21) & 0x1FF) as usize,
        ((virt_addr >> 30) & 0x1FF) as usize,
        ((virt_addr >> 39) & 0x1FF) as usize,
        ((virt_addr >> 48) & 0x1FF) as usize,
    ]
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PteFlags: u64 {
        const V = 1 << 0; // Valid - does page even exists
        const R = 1 << 1; // Read - can you read the page
        const W = 1 << 2; // Write - can you write into the page
        const X = 1 << 3; // Execute - can you execute the page
        const U = 1 << 4; // User - is it users (1) or kernel (0)
        const G = 1 << 5; // Global - should be in cache every time
        const A = 1 << 6; // Accessed - was it read by someone after zerozing it
        const D = 1 << 7; // Dirty - was it modified by someone after zerozing it
        const RS1 = 1 << 8; // Reserved for software 1
        const RS2 = 1 << 9; // Reserved for software 2
    }
}

#[repr(usize)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagingMode {
    Sv39 = 3,
    Sv48 = 4,
    Sv57 = 5,
}

impl PagingMode {
    pub const fn levels(self) -> usize {
        self as usize
    }
}

impl PageSize {
    const fn size(self) -> u64 {
        match self {
            Self::Page4KB => PAGE_SIZE,
            Self::Page2MB => MEGA_PAGE_SIZE,
            Self::Page1GB => GIGA_PAGE_SIZE,
        }
    }

    const fn level(self) -> usize {
        self as usize
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy)]
pub struct PageTableEntry(pub u64);
// [ RESERVED (54-63) ] [ PPN (44(10-53)) ][ FLAGS (10(0-9)) ]

impl PageTableEntry {
    pub fn flags(&self) -> Option<PteFlags> {
        PteFlags::from_bits(self.0.get_bits(0..=9))
    }

    pub fn is_valid(&self) -> bool {
        self.0.get_bit(0)
    }

    pub fn set(&mut self, ppn: u64, flags: PteFlags) {
        self.0 = 0;
        self.0.set_bits(0..=9, flags.bits());
        self.0.set_bits(10..=53, ppn);
    }

    pub fn ppn(&self) -> u64 {
        self.0.get_bits(10..=53)
    }

    pub fn is_leaf(&self) -> bool {
        self.0.get_bit(1) || self.0.get_bit(2) || self.0.get_bit(3)
    }
}

#[repr(C, align(4096))]
pub struct PageTable {
    pub entries: [PageTableEntry; 512],
}

impl PageTable {
    pub fn zero(&mut self) {
        self.entries.fill(PageTableEntry(0));
    }

    pub fn map_page(&mut self, phys_addr: u64, virt_addr: u64, flags: PteFlags) {
        assert!(
            phys_addr.is_multiple_of(PAGE_SIZE),
            "unaligned physical address: {phys_addr:#x}"
        );
        assert!(
            virt_addr.is_multiple_of(PAGE_SIZE),
            "unaligned virtual address: {virt_addr:#x}"
        );
        assert!(
            !flags.contains(PteFlags::X | PteFlags::W),
            "W^X violation virtual address: {virt_addr:#x}"
        );
        assert!(
            !(flags.contains(PteFlags::W) && !flags.contains(PteFlags::R)),
            "W&!R violation virtual address: {virt_addr:#x}"
        );
        assert!(phys_addr.is_multiple_of(PAGE_SIZE));
        assert!(virt_addr.is_multiple_of(PAGE_SIZE));

        let levels = get_level();
        let vpn = extract_vpn(virt_addr);

        let mut current_table = self;

        for level in (1..levels).rev() {
            let entry = &mut current_table.entries[vpn[level] as usize];

            if !entry.is_valid() {
                let pt_phys = pmm::alloc_page().expect("OOM (probably)");
                let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;

                unsafe {
                    (*pt_virt).zero();
                }

                entry.set(phys_to_ppn(pt_phys), PteFlags::V);
            }

            let pt_phys = ppn_to_phys(entry.ppn());
            let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;
            current_table = unsafe { &mut *pt_virt };
        }

        let leaf = &mut current_table.entries[vpn[0] as usize];

        leaf.set(
            phys_to_ppn(phys_addr),
            flags | PteFlags::V | PteFlags::A | PteFlags::D,
        );

        riscv::asm::sfence_vma(KERNEL_ASID, virt_addr as usize);
    }

    pub fn unmap_page(&mut self, virt_addr: u64) {
        assert!(
            virt_addr.is_multiple_of(PAGE_SIZE),
            "unaligned virtual address: {virt_addr:#x}"
        );
        assert!(virt_addr.is_multiple_of(PAGE_SIZE));

        let levels = get_level();
        let vpn = extract_vpn(virt_addr);

        let mut current_table = self;

        for level in (1..levels).rev() {
            let entry = &mut current_table.entries[vpn[level] as usize];

            if !entry.is_valid() {
                return;
            }

            let pt_phys = ppn_to_phys(entry.ppn());
            let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;
            current_table = unsafe { &mut *pt_virt };
        }

        let leaf = &mut current_table.entries[vpn[0] as usize];

        if !leaf.is_valid() {
            return;
        }

        *leaf = PageTableEntry(0);

        riscv::asm::sfence_vma(KERNEL_ASID, virt_addr as usize);
    }

    pub fn protect_page(&mut self, virt_addr: u64, new_flags: PteFlags) {
        assert!(
            virt_addr.is_multiple_of(PAGE_SIZE),
            "unaligned virtual address: {virt_addr:#x}"
        );
        assert!(
            !new_flags.contains(PteFlags::X | PteFlags::W),
            "W^X violation virtual address: {virt_addr:#x}"
        );
        assert!(virt_addr.is_multiple_of(PAGE_SIZE));

        let levels = get_level();
        let vpn = extract_vpn(virt_addr);

        let mut current_table = self;

        for level in (1..levels).rev() {
            let entry = &mut current_table.entries[vpn[level] as usize];

            assert!(entry.is_valid(), "can't change flags of unmapped page");

            let pt_phys = ppn_to_phys(entry.ppn());
            let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;
            current_table = unsafe { &mut *pt_virt };
        }

        let leaf = &mut current_table.entries[vpn[0] as usize];
        let ppn = leaf.ppn();

        leaf.set(ppn, new_flags | PteFlags::V | PteFlags::A | PteFlags::D);

        riscv::asm::sfence_vma(KERNEL_ASID, virt_addr as usize);
    }

    pub fn map_mmio(&mut self, phys_base: u64, size: u64) -> u64 {
        let start = *phys_base.clone().set_bits(0..12, 0);
        let end = (phys_base + size).next_multiple_of(PAGE_SIZE);

        for phys in (start..end).step_by(PAGE_SIZE as usize) {
            self.map_page(
                phys,
                phys_to_virt(phys),
                PteFlags::R | PteFlags::W | PteFlags::G,
            );
        }

        phys_to_virt(phys_base)
    }

    pub fn map_range(
        &mut self,
        start: *const u8,
        end: *const u8,
        phys_base: u64,
        virt_base: u64,
        flags: PteFlags,
    ) {
        let start_v = start as u64;
        let end_v = end as u64;

        for virt in (start_v..end_v).step_by(PAGE_SIZE as usize) {
            let phys = phys_base + (virt - virt_base);
            self.map_page(phys, virt, flags);
        }
    }

    pub fn free_user(&mut self) -> usize {
        let levels = get_level();

        let mut freed_pages = 0;

        for i in 0..256 {
            let entry = &self.entries[i];
            if entry.is_valid() {
                let child_phys = ppn_to_phys(entry.ppn());
                if entry.is_leaf() {
                    pmm::free_page(child_phys);
                    freed_pages += 1;
                } else {
                    freed_pages += Self::free_table_recursive(child_phys, levels - 2);
                }
            }
        }

        let root_phys = virt_to_phys(self as *mut PageTable as u64);
        pmm::free_page(root_phys);
        freed_pages + 1
    }

    fn free_table_recursive(table_phys: u64, level: usize) -> usize {
        let mut freed = 0;
        let table_virt = phys_to_virt(table_phys) as *const PageTable;
        let table = unsafe { &*table_virt };

        for i in 0..512 {
            let entry = &table.entries[i];
            if !entry.is_valid() {
                continue;
            }

            let target_phys = ppn_to_phys(entry.ppn());
            if entry.is_leaf() || level == 0 {
                pmm::free_page(target_phys);
                freed += 1;
            } else {
                freed += Self::free_table_recursive(target_phys, level - 1);
            }
        }

        pmm::free_page(table_phys);
        freed + 1
    }

    pub fn map_huge_page(
        &mut self,
        phys_addr: u64,
        virt_addr: u64,
        page_size: PageSize,
        flags: PteFlags,
    ) {
        let size = page_size.size();
        let target_level = page_size.level();
        assert!(
            phys_addr.is_multiple_of(size),
            "unaligned physical address for {:?}: {phys_addr:#x}",
            page_size
        );
        assert!(
            virt_addr.is_multiple_of(size),
            "unaligned virtual address for {:?}: {virt_addr:#x}",
            page_size
        );
        assert!(
            !flags.contains(PteFlags::X | PteFlags::W),
            "W^X violation virtual address: {virt_addr:#x}"
        );
        assert!(
            !(flags.contains(PteFlags::W) && !flags.contains(PteFlags::R)),
            "W&!R violation virtual address: {virt_addr:#x}"
        );
        assert!(phys_addr.is_multiple_of(PAGE_SIZE));
        assert!(virt_addr.is_multiple_of(PAGE_SIZE));

        let levels = get_level();
        let vpn = extract_vpn(virt_addr);

        let mut current_table = self;

        for level in ((target_level + 1)..levels).rev() {
            let entry = &mut current_table.entries[vpn[level]];

            if !entry.is_valid() {
                let pt_phys = pmm::alloc_page().expect("OOM allocating page table");
                let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;

                unsafe { (*pt_virt).zero() };

                entry.set(phys_to_ppn(pt_phys), PteFlags::V);
            } else {
                assert!(
                    !entry.is_leaf(),
                    "overlapping huge page mapping at level {level} for {virt_addr:#x}"
                );
            }

            let pt_phys = ppn_to_phys(entry.ppn());
            let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;
            current_table = unsafe { &mut *pt_virt };
        }

        let leaf = &mut current_table.entries[vpn[target_level]];

        leaf.set(
            phys_to_ppn(phys_addr),
            flags | PteFlags::V | PteFlags::A | PteFlags::D,
        );

        riscv::asm::sfence_vma(KERNEL_ASID, virt_addr as usize);
    }
}

pub fn init_vmm() -> &'static mut PageTable {
    // Raw satp register layout:
    // ____4____|___16___|________44________
    // MODE | ASID | Physical Page Nr
    // Modes:
    // 0 - no paging, 8 - Sv39 paging, 9 - Sv48 paging, 10 - Sv57 paging
    // ASID - Address Space Identifier - not important for now

    //let satp = satp::read();

    // Physical address layout after (satp.ppn() << 12):
    // ____8____|________44________|____12____
    //   Zero   | Physical Page Nr |  Offset (0)
    // Add hhdm offset to access the root page (first) table via virtual memory

    //let root_phys = (satp.ppn() << PAGE_SHIFT) as u64;
    //let root_virt = phys_to_virt(root_phys) as usize;
    //unsafe { &mut *(root_virt as *mut PageTable) }

    alloc_page_table()
}

#[inline]
pub fn phys_to_virt(phys_addr: u64) -> u64 {
    phys_addr + unsafe { *HHDM.get_unchecked() } // we are sure that it exists
}

#[inline]
pub fn virt_to_phys(virt_addr: u64) -> u64 {
    virt_addr - unsafe { *HHDM.get_unchecked() } // we are sure that it exists
}

unsafe extern "C" {
    static __text_start: u8;
    static __text_end: u8;
    static __rodata_start: u8;
    static __rodata_end: u8;
    static __data_start: u8;
    static __data_end: u8;
}

pub fn map_kernel(root_pt: &mut PageTable, phys_base: u64, virt_base: u64) {
    // .text -> R | X
    root_pt.map_range(
        &raw const __text_start,
        &raw const __text_end,
        phys_base,
        virt_base,
        PteFlags::R | PteFlags::X | PteFlags::G,
    );
    // .rodata -> R
    root_pt.map_range(
        &raw const __rodata_start,
        &raw const __rodata_end,
        phys_base,
        virt_base,
        PteFlags::R | PteFlags::G,
    );
    // .data + .bss -> R | W
    root_pt.map_range(
        &raw const __data_start,
        &raw const __data_end,
        phys_base,
        virt_base,
        PteFlags::R | PteFlags::W | PteFlags::G,
    );
}

pub fn map_hhdm(root_pt: &mut PageTable, memmap: &MemmapResponse) {
    for entry in memmap.entries() {
        match entry.type_ {
            MEMMAP_USABLE
            | MEMMAP_BOOTLOADER_RECLAIMABLE
            | MEMMAP_EXECUTABLE_AND_MODULES
            | MEMMAP_FRAMEBUFFER => {
                let start = entry.base;
                let end = entry.base + entry.length;

                for phys in (start..end).step_by(PAGE_SIZE as usize) {
                    let virt = phys_to_virt(phys);
                    root_pt.map_page(phys, virt, PteFlags::R | PteFlags::W | PteFlags::G);
                }
            }
            _ => {}
        }
    }
}
pub fn map_hhdm_huge(root_pt: &mut PageTable, memmap: &MemmapResponse) {
    let flags = PteFlags::R | PteFlags::W | PteFlags::G;

    for entry in memmap.entries() {
        match entry.type_ {
            MEMMAP_USABLE
            | MEMMAP_BOOTLOADER_RECLAIMABLE
            | MEMMAP_EXECUTABLE_AND_MODULES
            | MEMMAP_FRAMEBUFFER => {
                let mut phys = entry.base;
                let end = entry.base + entry.length;

                while phys < end {
                    let virt = phys_to_virt(phys);
                    let remaining = end - phys;

                    if remaining >= GIGA_PAGE_SIZE
                        && phys.is_multiple_of(GIGA_PAGE_SIZE)
                        && virt.is_multiple_of(GIGA_PAGE_SIZE)
                    {
                        root_pt.map_huge_page(phys, virt, PageSize::Page1GB, flags);
                        phys += GIGA_PAGE_SIZE;
                    } else if remaining >= MEGA_PAGE_SIZE
                        && phys.is_multiple_of(MEGA_PAGE_SIZE)
                        && virt.is_multiple_of(MEGA_PAGE_SIZE)
                    {
                        root_pt.map_huge_page(phys, virt, PageSize::Page2MB, flags);
                        phys += MEGA_PAGE_SIZE;
                    } else {
                        root_pt.map_huge_page(phys, virt, PageSize::Page4KB, flags);
                        phys += PAGE_SIZE;
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn activate(root_pt: &PageTable, asid: usize) {
    let root_virt = root_pt as *const PageTable as u64;
    let root_phys = virt_to_phys(root_virt);
    let current_mode = satp::read().mode();

    unsafe {
        satp::set(current_mode, asid, (phys_to_ppn(root_phys)) as usize);
        riscv::asm::sfence_vma_all();
    }
}

pub fn alloc_kernel_stack(root_pt: &mut PageTable) -> u64 {
    // Page below (KERNEL_STACK_TOP - (KERNEL_STACK_PAGES + 1) * PAGE_SIZE)
    // isn't mapped as it is a guard page
    let stack_bottom = KERNEL_STACK_TOP - KERNEL_STACK_SIZE;

    for virt in (stack_bottom..KERNEL_STACK_TOP).step_by(PAGE_SIZE as usize) {
        let phys = pmm::alloc_page().expect("OOM allocating kernel stack");
        root_pt.map_page(phys, virt, PteFlags::R | PteFlags::W | PteFlags::G);
    }

    KERNEL_STACK_TOP
}

pub unsafe fn switch_stack_and_jump(new_sp: u64, target: extern "C" fn() -> !) -> ! {
    unsafe {
        core::arch::asm!(
            "mv sp, {new_sp}",
            "mv fp, zero",
            "jr {target}",
            new_sp = in(reg) new_sp,
            target = in(reg) target,
            options(noreturn)
        );
    }
}

pub fn alloc_page_table() -> &'static mut PageTable {
    let root_phys = pmm::alloc_page().expect("OOM while allocating page table");
    let root_virt = phys_to_virt(root_phys) as *mut PageTable;
    let pt = unsafe { &mut *root_virt };
    pt.zero();
    pt
}

pub fn create_user_pt() -> &'static mut PageTable {
    let user_pt = alloc_page_table();
    let kernel_guard = KERNEL_PT.lock();
    let kernel_pt = kernel_guard.as_ref().expect("KERNEL_PT not initialized");

    for i in 256..512 {
        user_pt.entries[i] = kernel_pt.entries[i];
    }

    user_pt
}
