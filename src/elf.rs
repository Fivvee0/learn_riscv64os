use crate::pmm;
use crate::vmm::{self, PAGE_SIZE, PageTable, PteFlags};
use goblin::elf64::header::{ELFMAG, EM_RISCV, ET_EXEC, Header};
use goblin::elf64::program_header::{PF_R, PF_W, PF_X, PT_LOAD, ProgramHeader};

pub const USER_STACK_TOP: u64 = 0x0000_0000_8000_0000;
pub const USER_STACK_PAGES: u64 = 4; // 16 KiB + 1 Guard Page

pub struct LoadedElf {
    pub entry: u64,
    pub user_stack_top: u64,
    pub root_pt: &'static mut PageTable,
}

pub fn load_elf(bytes: &[u8]) -> Result<LoadedElf, &'static str> {
    let header = Header::parse(bytes).map_err(|_| "invalid ELF header")?;

    if &header.e_ident[0..4] != ELFMAG {
        return Err("bad ELF magic");
    }
    if header.e_machine != EM_RISCV {
        return Err("ELF is not riscv");
    }
    if header.e_type != ET_EXEC {
        return Err("ELF is not static executable");
    }

    let ph_offset = header.e_phoff as usize;
    let ph_num = header.e_phnum as usize;
    let ph_end = ph_offset + ph_num * core::mem::size_of::<ProgramHeader>();
    if ph_end > bytes.len() {
        return Err("program headers out of bounds");
    }

    let phdrs = ProgramHeader::from_bytes(&bytes[ph_offset..ph_end], ph_num);
    let user_pt = vmm::create_user_pt();

    for ph in phdrs {
        if ph.p_type != PT_LOAD || ph.p_memsz == 0 {
            continue;
        }

        if ph.p_vaddr >= 0x0000_8000_0000_0000 {
            return Err("ELF segment overlaps kernel address space");
        }

        let mut flags = PteFlags::V | PteFlags::U;
        if ph.p_flags & PF_R != 0 {
            flags |= PteFlags::R;
        }
        if ph.p_flags & PF_W != 0 {
            flags |= PteFlags::W;
        }
        if ph.p_flags & PF_X != 0 {
            flags |= PteFlags::X;
        }

        let seg_start = ph.p_vaddr;
        let seg_end = ph.p_vaddr + ph.p_memsz;
        let page_start = seg_start & !(PAGE_SIZE - 1);
        let page_end = seg_end.next_multiple_of(PAGE_SIZE);

        let file_offset = ph.p_offset as usize;
        let file_size = ph.p_filesz as usize;
        if file_offset + file_size > bytes.len() {
            return Err("ELF segment file data out of bounds");
        }

        for virt in (page_start..page_end).step_by(PAGE_SIZE as usize) {
            let phys = pmm::alloc_page().ok_or("OOM allocating ELF page")?;
            let dst_virt = vmm::phys_to_virt(phys) as *mut u8;

            let page_file_start = virt.max(seg_start);
            let page_file_end = (virt + PAGE_SIZE).min(seg_start + file_size as u64);

            if page_file_start < page_file_end {
                let copy_len = (page_file_end - page_file_start) as usize;
                let dst_offset = (page_file_start - virt) as usize;
                let src_offset = file_offset + (page_file_start - seg_start) as usize;

                unsafe {
                    core::ptr::copy_nonoverlapping(
                        bytes.as_ptr().add(src_offset),
                        dst_virt.add(dst_offset),
                        copy_len,
                    );
                }
            }

            user_pt.map_page(phys, virt, flags);
        }
    }

    for i in 0..USER_STACK_PAGES {
        let phys = pmm::alloc_page().ok_or("OOM allocating user stack")?;
        let virt = USER_STACK_TOP - (i + 1) * PAGE_SIZE;
        user_pt.map_page(
            phys,
            virt,
            PteFlags::V | PteFlags::U | PteFlags::R | PteFlags::W | PteFlags::A | PteFlags::D,
        );
    }

    Ok(LoadedElf {
        entry: header.e_entry,
        user_stack_top: USER_STACK_TOP,
        root_pt: user_pt,
    })
}
