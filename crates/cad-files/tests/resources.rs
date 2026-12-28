//! What reading a `.vola` may cost, since a damaged file must not take the engine down: memory in proportion to the file's size and not
//! to what a header claims or an entry inflates to. The allocator is
//! counted per thread.

mod common;

use cad_files::{from_bytes, to_bytes};
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::Write;

struct Counting;

thread_local! {
    static CURRENT: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = CURRENT.with(|c| {
                c.set(c.get() + l.size());
                c.get()
            });
            PEAK.with(|p| p.set(p.get().max(now)));
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        CURRENT.with(|c| c.set(c.get().saturating_sub(l.size())));
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = CURRENT.with(Cell::get);
    PEAK.with(|p| p.set(before));
    let out = f();
    (out, PEAK.with(Cell::get).saturating_sub(before))
}

/// Reading a file allocates a few times its size and no more: the baseline
/// the damaged-file tests below are held to.
#[test]
fn reading_a_file_costs_a_few_times_its_size() {
    for (_, bytes) in both() {
        let (back, peak) = peak_of(|| from_bytes(&bytes).unwrap());
        assert_eq!(back.results.len(), 4);
        assert!(
            peak < 8 * bytes.len() + (1 << 20),
            "{peak} bytes for a file of {}",
            bytes.len()
        );
    }
}

/// Every entry's header says it is a gibibyte: the file is read at its own
/// size, or refused; it does not make the reader reserve four.
#[test]
fn a_header_claiming_a_gigabyte_does_not_allocate_it() {
    for (f, mut bytes) in both() {
        let mut claims = 0;
        for at in 0..bytes.len().saturating_sub(46) {
            if &bytes[at..at + 4] == b"PK\x01\x02" {
                bytes[at + 24..at + 28].copy_from_slice(&(1u32 << 30).to_le_bytes());
                claims += 1;
            }
        }
        assert!(claims >= 8, "{claims} central records patched");
        let (read, peak) = peak_of(|| from_bytes(&bytes));
        // refused as damaged, or read as the file it is
        if let Ok(back) = &read {
            assert!(*back == f);
        }
        assert!(
            peak < 64 << 20,
            "{} MiB reserved reading a file of {} bytes",
            peak >> 20,
            bytes.len()
        );
    }
}

/// An entry that is 256 MiB of zeros in 260 KB of file: refused, or
/// read in proportion to the file; not inflated whole into memory.
#[test]
fn an_entry_that_inflates_to_far_more_than_the_file_is_refused_not_inflated() {
    let f = realistic();
    let mut entries = entries_of(&to_bytes(&f).unwrap());
    // a bomb in an entry the file does not list: refused for that anyway,
    // after being inflated
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let deflate = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (n, b) in entries.drain(..) {
        w.start_file(n.as_str(), deflate).unwrap();
        w.write_all(&b).unwrap();
    }
    w.start_file("app/bomb.json", deflate).unwrap();
    let zeros = vec![0u8; 1 << 20];
    for _ in 0..256 {
        w.write_all(&zeros).unwrap();
    }
    let bomb = w.finish().unwrap().into_inner();
    assert!(bomb.len() < 600_000, "{} bytes of file", bomb.len());
    let (read, peak) = peak_of(|| from_bytes(&bomb));
    assert!(read.is_err(), "an entry the manifest does not list");
    assert!(
        peak < 64 << 20,
        "{} MiB inflated for a file of {} bytes",
        peak >> 20,
        bomb.len()
    );
}

/// The manifest's word for a pack's members is no better than a header's:
/// one it says is a gibibyte, in a pack that holds less or that is zeros to
/// far past it, is refused with nothing reserved or inflated for it. (zstd's
/// own memory is not Rust's and not counted here: 128 MB at most a pack.)
#[test]
fn a_pack_whose_member_claims_a_gigabyte_is_refused_without_it() {
    let f = realistic();
    let good = entries_of(&to_bytes(&f).unwrap());
    let claiming = |size: u64, pack: Option<Vec<u8>>| {
        let mut es = good.clone();
        for (name, b) in &mut es {
            if name == cad_files::MANIFEST {
                let mut v: serde_json::Value = serde_json::from_slice(b).unwrap();
                v["entries"]["features.bin"]["size"] = size.into();
                *b = serde_json::to_vec(&v).unwrap();
            } else if name == "features.zst"
                && let Some(pack) = &pack
            {
                *b = pack.clone();
            }
        }
        zip_of(&es)
    };
    let mut zeros = zstd::stream::write::Encoder::new(vec![], 3).unwrap();
    for _ in 0..256 {
        zeros.write_all(&vec![0u8; 1 << 20]).unwrap();
    }
    let zeros = zeros.finish().unwrap();
    for (what, size, pack) in [
        ("a claim alone", 1 << 30, None),
        ("a claim past any entry", (1 << 30) + 1, None),
        ("a bomb behind a small member", 3000, Some(zeros)),
    ] {
        let bytes = claiming(size, pack);
        let (read, peak) = peak_of(|| from_bytes(&bytes));
        assert!(read.is_err(), "{what}");
        assert!(peak < 64 << 20, "{what}: {} MiB", peak >> 20);
    }
}
