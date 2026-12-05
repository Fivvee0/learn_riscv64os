use alloc::boxed::Box;
use alloc::vec::Vec;
use spin::Once;
use structured_zstd::decoding::{FrameContentSize, StreamingDecoder, read_frame_content_size};
use structured_zstd::io::Read;
use tar_no_std::TarArchiveRef;

const ZSTD_MAGIC: u32 = 0xFD_2F_B5_28;

static INITRD: Once<Box<[u8]>> = Once::new();

pub fn init_from_module(mut raw: &[u8]) {
    if raw.is_empty() {
        panic!("initrd module is empty");
    }

    if !raw.starts_with(&ZSTD_MAGIC.to_le_bytes()) {
        INITRD.call_once(|| Box::from(raw));
        return;
    }

    let content_size = match read_frame_content_size(&raw) {
        Ok(FrameContentSize::Known(uncompressed_size)) => uncompressed_size as usize,
        _ => {
            println!("TarFS: content size missing in zstd header, estimating buffer (x3)");
            raw.len() * 3
        }
    };

    let mut decoder = StreamingDecoder::new(&mut raw);
    let mut decompressed = Vec::with_capacity(content_size);

    decoder
        .read_to_end(&mut decompressed)
        .expect("TarFS: failed to decompress zstd archive");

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
