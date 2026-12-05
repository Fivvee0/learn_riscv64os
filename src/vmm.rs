use crate::HHDM;
use crate::pmm;
use bit_field::BitField;
use bitflags::bitflags;
use limine::memmap::{
    MEMMAP_BOOTLOADER_RECLAIMABLE, MEMMAP_EXECUTABLE_AND_MODULES, MEMMAP_FRAMEBUFFER, MEMMAP_USABLE,
};
use limine::request::MemmapResponse;
use riscv::register::{satp, satp::Mode};
use spin::Mutex;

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
        const RE1 = 1 << 8; // Reserved 1
        const RE2 = 1 << 9; // Reserved 2
    }
}

#[repr(transparent)]
#[derive(Debug, Clone, Copy)]
pub struct PageTableEntry(pub u64);

impl PageTableEntry {
    pub fn flags(&self) -> Option<PteFlags> {
        // [ RESERVED (10) ] [ PPN (44) ][ FLAGS (10) ]
        // [ 0000000000 ][ 0000000000000000000000000000 ][ 1111111111 ]
        // & ----
        // [ 0000000000 ][ 0000000000000000000000000000 ][ FLAGS ]
        PteFlags::from_bits(self.0.get_bits(0..=9))
    }
    pub fn is_valid(&self) -> bool {
        // [ RESERVED (10) ] [ PPN (44) ][ FLAGS (10) ]
        // [ 0000000000 ][ 0000000000000000000000000000 ][ 000000000_1 ]
        // & ----
        // [ 0000000000 ][ 0000000000000000000000000000 ][ 000000000_VALID_FLAG ]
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
            "unaligned virtual address"
        );
        let sv = satp::read().mode();
        let levels = match sv {
            Mode::Sv39 => 3,
            Mode::Sv48 => 4,
            Mode::Sv57 => 5,
            _ => panic!("unsupported paging type"),
        };

        let vpn = [
            virt_addr.get_bits(12..=20),
            virt_addr.get_bits(21..=29),
            virt_addr.get_bits(30..=38),
            virt_addr.get_bits(39..=47),
            virt_addr.get_bits(48..=56),
        ];

        let mut current_table = self;

        for level in (1..levels).rev() {
            let entry = &mut current_table.entries[vpn[level] as usize];

            if !entry.is_valid() {
                let pt_phys = pmm::alloc_page().expect("OOM (probably)");

                entry.set(pt_phys >> PAGE_SHIFT, PteFlags::V);
            }

            let pt_phys = entry.ppn() << PAGE_SHIFT;
            let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;
            current_table = unsafe { &mut *pt_virt };
        }

        let leaf = &mut current_table.entries[vpn[0] as usize];

        leaf.set(
            phys_addr >> PAGE_SHIFT,
            flags | PteFlags::V | PteFlags::A | PteFlags::D,
        );

        riscv::asm::sfence_vma(0, virt_addr as usize);
    }

    pub fn unmap_page(&mut self, virt_addr: u64) {
        assert!(
            virt_addr.is_multiple_of(PAGE_SIZE),
            "unaligned virtual address"
        );
        let sv = satp::read().mode();
        let levels = match sv {
            Mode::Sv39 => 3,
            Mode::Sv48 => 4,
            Mode::Sv57 => 5,
            _ => panic!("unsupported paging type"),
        };

        let vpn = [
            virt_addr.get_bits(12..=20),
            virt_addr.get_bits(21..=29),
            virt_addr.get_bits(30..=38),
            virt_addr.get_bits(39..=47),
            virt_addr.get_bits(48..=56),
        ];

        let mut current_table = self;

        for level in (1..levels).rev() {
            let entry = &mut current_table.entries[vpn[level] as usize];

            if !entry.is_valid() {
                return;
            }

            let pt_phys = entry.ppn() << PAGE_SHIFT;
            let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;
            current_table = unsafe { &mut *pt_virt };
        }

        let leaf = &mut current_table.entries[vpn[0] as usize];

        if !leaf.is_valid() {
            return;
        }

        *leaf = PageTableEntry(0);

        riscv::asm::sfence_vma(0, virt_addr as usize);
    }

    pub fn map_mmio(&mut self, phys_base: u64, size: u64) -> u64 {
        let start = phys_base & !(PAGE_SIZE - 1);
        let end = (phys_base + size).next_multiple_of(PAGE_SIZE);

        for phys in (start..end).step_by(PAGE_SIZE as usize) {
            self.map_page(
                phys,
                phys_to_virt(phys),
                PteFlags::V | PteFlags::R | PteFlags::W,
            );
        }

        phys_to_virt(phys_base)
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

    let root_phys = pmm::alloc_page().expect("OOM while allocating root page table");
    let root_virt = phys_to_virt(root_phys) as *mut PageTable;
    let pt = unsafe { &mut *root_virt };
    pt.zero();
    pt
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
    let mut map_range = |start: *const u8, end: *const u8, flags: PteFlags| {
        let start_v = start as u64;
        let end_v = end as u64;

        for virt in (start_v..end_v).step_by(4096) {
            let phys = phys_base + (virt - virt_base);
            root_pt.map_page(phys, virt, flags);
        }
    };

    // .text -> R | X
    map_range(
        &raw const __text_start,
        &raw const __text_end,
        PteFlags::V | PteFlags::R | PteFlags::X,
    );
    // .rodata -> R
    map_range(
        &raw const __rodata_start,
        &raw const __rodata_end,
        PteFlags::V | PteFlags::R,
    );
    // .data + .bss -> R | W
    map_range(
        &raw const __data_start,
        &raw const __data_end,
        PteFlags::V | PteFlags::R | PteFlags::W,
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

                for phys in (start..end).step_by(4096) {
                    let virt = phys_to_virt(phys);
                    root_pt.map_page(phys, virt, PteFlags::V | PteFlags::R | PteFlags::W);
                }
            }
            _ => {}
        }
    }
}

pub fn activate(root_pt: &PageTable) {
    let root_virt = root_pt as *const PageTable as u64;
    let root_phys = virt_to_phys(root_virt);
    let current_mode = satp::read().mode();

    unsafe {
        satp::set(current_mode, 0, (root_phys >> PAGE_SHIFT) as usize);
        riscv::asm::sfence_vma_all();
    }
}

pub const KERNEL_STACK_TOP: u64 = 0xFFFF_FFFF_C000_0000;
pub const KERNEL_STACK_PAGES: u64 = 16; // 16*PAGE_SIZE = 64 KiB

pub fn alloc_kernel_stack(root_pt: &mut PageTable) -> u64 {
    // Page below (KERNEL_STACK_TOP - (KERNEL_STACK_PAGES + 1) * PAGE_SIZE)
    // isn't mapped as it is a guard page
    for i in 0..KERNEL_STACK_PAGES {
        let phys = pmm::alloc_page().expect("OOM allocating kernel stack");
        let virt = KERNEL_STACK_TOP - (i + 1) * PAGE_SIZE;
        root_pt.map_page(phys, virt, PteFlags::V | PteFlags::R | PteFlags::W);
    }

    riscv::asm::sfence_vma_all();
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
