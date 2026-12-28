use alloc::boxed::Box;
use alloc::vec::Vec;
use spin::Once;
use tar_no_std::TarArchiveRef;
use zstd_rs::{Decompressor, FrameHeader};

static INITRD: Once<Box<[u8]>> = Once::new();

pub fn init_from_module(raw: &[u8]) {
    if raw.is_empty() {
        panic!("initrd module is empty");
    }

    if FrameHeader::parse(raw).is_err() {
        INITRD.call_once(|| Box::from(raw));
        return;
    }

    let mut decompressed = Vec::new();

    Decompressor::new()
        .decompress(raw, None, usize::MAX, &mut decompressed)
        .expect("failed to decompress zstd archive");

    INITRD.call_once(|| decompressed.into_boxed_slice());
}

pub fn read_file(name: &str) -> Option<&'static [u8]> {
    let raw_cpio = INITRD.get()?;
    let target = name.trim_start_matches('/').trim_start_matches("./");

    cpio_reader::iter_files(raw_cpio).find_map(|entry| {
        let normalized = entry.name().trim_start_matches("./");

        if normalized.is_empty() || normalized.contains('/') {
            return None;
        }

        if normalized == target {
            Some(entry.file())
        } else {
            None
        }
    })
}

pub fn ls() {
    let Some(raw_cpio) = INITRD.get() else { return };

    for entry in cpio_reader::iter_files(raw_cpio) {
        println!("{} ({} B)", entry.name(), entry.file().len());
    }
}
