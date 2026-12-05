use crate::HHDM;
use crate::pmm;
use bitflags::bitflags;
use riscv::register::{satp, satp::Mode};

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
        let pte = self.0;
        // [ RESERVED (10) ] [ PPN (44) ][ FLAGS (10) ]
        // [ 0000000000 ][ 0000000000000000000000000000 ][ 1111111111 ]
        // & ----
        // [ 0000000000 ][ 0000000000000000000000000000 ][ FLAGS ]
        let flags = pte & ((1 << 10) - 1);
        PteFlags::from_bits(flags)
    }
    pub fn is_valid(&self) -> bool {
        let pte = self.0;
        // [ RESERVED (10) ] [ PPN (44) ][ FLAGS (10) ]
        // [ 0000000000 ][ 0000000000000000000000000000 ][ 000000000_1 ]
        // & ----
        // [ 0000000000 ][ 0000000000000000000000000000 ][ 000000000_VALID_FLAG ]
        let valid = pte & 1;
        if valid == 1 { true } else { false }
    }
    pub fn set(&mut self, ppn: u64, flags: PteFlags) {
        let mut ppn_val = ppn << 10;
        let flags_to_set = flags.bits();

        ppn_val = ppn_val | flags_to_set;

        self.0 = ppn_val;
    }
    pub fn ppn(&self) -> u64 {
        let mut pte = self.0;
        pte = pte >> 10;
        pte = pte & ((1 << 44) - 1);
        pte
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
    pub fn map_page(&mut self, phys_addr: u64, virt_addr: u64, flags: PteFlags, sv: Mode) {
        let levels = match sv {
            Mode::Sv39 => 3,
            Mode::Sv48 => 4,
            Mode::Sv57 => 5,
            _ => panic!("unsupported paging type"),
        };

        let vpn = [
            (virt_addr >> 12) & 0x1FF,
            (virt_addr >> 21) & 0x1FF,
            (virt_addr >> 30) & 0x1FF,
            (virt_addr >> 39) & 0x1FF,
            (virt_addr >> 48) & 0x1FF,
        ];

        let mut current_table = self;

        for level in (1..levels).rev() {
            let entry = &mut current_table.entries[vpn[level] as usize];

            if !entry.is_valid() {
                let pt_phys = pmm::alloc_page().expect("OOM (probably)");

                entry.set(pt_phys >> 12, PteFlags::V);
            }

            let pt_phys = entry.ppn() << 12;
            let pt_virt = phys_to_virt(pt_phys) as *mut PageTable;
            current_table = unsafe { &mut *pt_virt };
        }

        let leaf = &mut current_table.entries[vpn[0] as usize];

        leaf.set(
            phys_addr >> 12,
            flags | PteFlags::V | PteFlags::A | PteFlags::D,
        );

        riscv::asm::sfence_vma(0, virt_addr as usize);
    }
}

pub fn init_vmm() -> &'static mut PageTable {
    // Raw satp register layout:
    // ____4____|___16___|________44________
    // MODE | ASID | Physical Page Nr
    // Modes:
    // 0 - no paging, 8 - Sv39 paging, 9 - Sv48 paging, 10 - Sv57 paging
    // ASID - Address Space Identifier - not important for now
    let satp = satp::read();

    // Physical address layout after (satp.ppn() << 12):
    // ____8____|________44________|____12____
    //   Zero   | Physical Page Nr |  Offset (0)
    // Add hhdm offset to access the root page (first) table via virtual memory
    let root_phys = (satp.ppn() << 12) as u64;
    let root_virt = phys_to_virt(root_phys) as usize;
    unsafe { &mut *(root_virt as *mut PageTable) }
}

#[inline]
pub fn phys_to_virt(phys_addr: u64) -> u64 {
    phys_addr + unsafe { *HHDM.get_unchecked() } // we are sure that it exists
}

#[inline]
pub fn virt_to_phys(virt_addr: u64) -> u64 {
    virt_addr - unsafe { *HHDM.get_unchecked() } // we are sure that it exists
}
