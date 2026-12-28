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
    let raw_tar = INITRD.get()?;
    let archive = TarArchiveRef::new(raw_tar).ok()?;
    let target = name.trim_start_matches('/').trim_start_matches("./");

    archive.entries().find_map(|entry| {
        let filename = entry.filename();
        let entry_name = filename.as_str().ok()?;
        let normalized = entry_name.trim_start_matches("./");

        if normalized.is_empty() || normalized.contains('/') {
            return None;
        }

        if normalized == target {
            Some(entry.data())
        } else {
            None
        }
    })
}

pub fn ls() {
    let Some(raw_tar) = INITRD.get() else { return };
    let Ok(archive) = TarArchiveRef::new(raw_tar) else {
        return;
    };

    for entry in archive.entries() {
        if let Ok(name) = entry.filename().as_str() {
            println!("{name} ({} B)", entry.data().len());
        }
    }
}
