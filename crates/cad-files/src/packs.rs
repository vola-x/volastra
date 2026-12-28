//! Packs: a file's geometry compressed together.
//!
//! Geometry is numbers, which hardly compress, written many times over: a
//! feature's result holds whole the body it changed, its other faces as they
//! were; the final bodies are the last features' again; a configuration's
//! are nearly the one showing's. Each entry deflated on its own kept all of
//! it (deflate looks back 32 KB, and never into another entry). So the big
//! entries are kept in packs, each an entry of the zip that is one zstd
//! frame of its members one after another, looking back 128 MB:
//!
//! - `bodies.zst`: every body's shape and ids (`results/`), by itself, so an
//!   assembly or a drawing reads a part's bodies and nothing else, and an
//!   Import's copy of a part is this pack copied as it is
//!   ([`crate::bodies_only`]);
//! - `features.zst`: the features' results;
//! - `configurations/<id>.zst`: one configuration's, so showing or using one
//!   never reads another's, however many there are;
//! - `files.zst`: the copies of files that are not zips themselves (a STEP
//!   file, a Base's shapes).
//!
//! The last three are compressed *after* the bodies: the bodies' bytes are
//! their prefix (zstd's `refPrefix`, `zstd --patch-from`), which they repeat
//! most of, and are needed to read them back. No pack follows one that
//! follows another, so reading any takes two frames at most.
//!
//! Members keep the names and the checksums they would have as entries of
//! their own: the manifest lists both, and which pack holds which, in order.

use crate::words;
use cad_words::Text;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};

pub(crate) const BODIES: &str = "bodies.zst";
pub(crate) const FEATURES: &str = "features.zst";
pub(crate) const FILES: &str = "files.zst";

/// How far back a pack looks, as a power of two: 128 MB, the most zstd's
/// readers take without being told to. A pack and its prefix shorter than
/// that need only their own length.
const WINDOW_LOG: u32 = 27;

/// zstd's level: 3 is as fast as 1 here (what is found far back is most of
/// it) and smaller; higher ones take many times as long for a few percent.
const LEVEL: i32 = 3;

/// How many times its own length a pack may hold in one member before its
/// memory is grown as it comes instead of taken at once: the most a real
/// part's held was 19 (the boat's Interior and Structure, Maestrale, the
/// Tourbillon). Growing copied a big part's shapes several times over as they
/// were read.
const EXPANDS: u64 = 32;

/// What the manifest says of a pack.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pack {
    /// Its members by name, in the order they are in it.
    pub entries: Vec<String>,
    /// The pack whose bytes are its prefix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

/// The packs of a file, by their entries' names.
pub(crate) type Packs = BTreeMap<String, Pack>;

/// The pack configuration `id`'s entries are in.
pub(crate) fn of_configuration(id: u64) -> String {
    format!("configurations/{id}.zst")
}

/// `parts` one after another, compressed with `after` as their prefix.
pub(crate) fn compress(parts: &[&[u8]], after: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut z = if after.is_empty() {
        zstd::stream::write::Encoder::new(vec![], LEVEL)?
    } else {
        zstd::stream::write::Encoder::with_ref_prefix(vec![], LEVEL, after)?
    };
    // known before it starts, so a small pack takes a small window
    z.set_pledged_src_size(Some(parts.iter().map(|p| p.len() as u64).sum()))?;
    z.window_log(WINDOW_LOG)?;
    z.long_distance_matching(true)?;
    for p in parts {
        z.write_all(p)?;
    }
    z.finish()
}

/// A pack being read, member after member.
pub(crate) struct Members<'a> {
    name: &'a str,
    /// The most memory taken before the bytes come ([`EXPANDS`]).
    most: u64,
    z: zstd::stream::read::Decoder<'a, &'a [u8]>,
}

impl<'a> Members<'a> {
    /// The pack `name` of bytes `packed`, written after `after`.
    pub fn of(name: &'a str, packed: &'a [u8], after: &'a [u8]) -> Result<Members<'a>, Text> {
        let open = || -> std::io::Result<_> {
            let mut z = if after.is_empty() {
                zstd::stream::read::Decoder::with_buffer(packed)?
            } else {
                zstd::stream::read::Decoder::with_ref_prefix(packed, after)?
            };
            z.window_log_max(WINDOW_LOG)?;
            Ok(z.single_frame())
        };
        match open() {
            Ok(z) => Ok(Members {
                name,
                most: (packed.len() as u64).saturating_mul(EXPANDS),
                z,
            }),
            Err(e) => Err(words::its_name_is_damaged_e(&e, name)),
        }
    }

    /// Its next `size` bytes: the memory for them taken at once where the
    /// pack is long enough to hold as much, and past that grown as they come,
    /// never reserved for what the manifest claims.
    pub fn next(&mut self, size: u64) -> Result<Vec<u8>, Text> {
        let mut out = Vec::with_capacity(size.min(self.most.max(1 << 20)) as usize);
        (&mut self.z)
            .take(size)
            .read_to_end(&mut out)
            .map_err(|e| words::its_name_is_damaged_e(&e, self.name))?;
        if out.len() as u64 != size {
            return Err(words::its_name_is_damaged_not_what(self.name));
        }
        Ok(out)
    }

    /// Past its next `size` bytes, none of them kept.
    pub fn skip(&mut self, size: u64) -> Result<(), Text> {
        let n = std::io::copy(&mut (&mut self.z).take(size), &mut std::io::sink())
            .map_err(|e| words::its_name_is_damaged_e(&e, self.name))?;
        if n != size {
            return Err(words::its_name_is_damaged_not_what(self.name));
        }
        Ok(())
    }

    /// Its last member read: the frame ends there, and the pack with it.
    pub fn end(mut self) -> Result<(), Text> {
        let more = self
            .z
            .read(&mut [0])
            .map_err(|e| words::its_name_is_damaged_e(&e, self.name))?;
        if more != 0 || !self.z.finish().is_empty() {
            return Err(words::its_name_is_damaged_not_what(self.name));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: u64, n: usize) -> Vec<u8> {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    }

    /// What repeats far back costs next to nothing, in the pack and in what
    /// it follows; members come back one by one and whole.
    #[test]
    fn a_pack_keeps_once_what_repeats_far_back() {
        let a = noise(1, 3 << 20);
        let b = noise(2, 1 << 20);
        let alone = compress(&[&a, &b, &a], &[]).unwrap();
        assert!(alone.len() < (4 << 20) + (64 << 10), "{}", alone.len());
        let after = compress(&[&b, &a], &a).unwrap();
        assert!(after.len() < (1 << 20) + (64 << 10), "{}", after.len());

        let mut m = Members::of("x.zst", &alone, &[]).unwrap();
        assert!(m.next(3 << 20).unwrap() == a);
        m.skip(1 << 20).unwrap();
        assert!(m.next(3 << 20).unwrap() == a);
        m.end().unwrap();
        let mut m = Members::of("y.zst", &after, &a).unwrap();
        assert!(m.next(1 << 20).unwrap() == b);
        assert!(m.next(3 << 20).unwrap() == a);
        m.end().unwrap();
    }

    /// Cut short, longer than it says, or with bytes after its frame: each
    /// refused, naming the pack.
    #[test]
    fn a_pack_that_does_not_end_where_it_says_is_refused() {
        let a = noise(3, 5000);
        let z = compress(&[&a], &[]).unwrap();
        let named = |e: Text| assert!(e.contains("x.zst") && e.contains("damaged"), "{e}");
        // more asked for than it holds
        named(
            Members::of("x.zst", &z, &[])
                .unwrap()
                .next(5001)
                .unwrap_err(),
        );
        // more held than asked for
        let mut m = Members::of("x.zst", &z, &[]).unwrap();
        m.next(4999).unwrap();
        named(m.end().unwrap_err());
        // cut
        let mut m = Members::of("x.zst", &z[..z.len() - 3], &[]).unwrap();
        named(m.next(5000).and_then(|_| m.end()).unwrap_err());
        // bytes after its frame, another frame's among them
        for more in [&b"!"[..], &z[..]] {
            let long = [&z[..], more].concat();
            let mut m = Members::of("x.zst", &long, &[]).unwrap();
            m.next(5000).unwrap();
            named(m.end().unwrap_err());
        }
    }
}
