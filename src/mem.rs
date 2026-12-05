use limine::memmap::MEMMAP_USABLE;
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
