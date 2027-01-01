//! A `.vola` damaged at every offset: cut at every length, changed at every
//! byte, zeroed in every block, with things put before and after it, and
//! with its manifest's promises broken. Every one is refused saying what,
//! or, where nothing the file means was touched, read as the file it is;
//! none is ever read as another file. Each held to a file written now and
//! to one of format 2, as those on disks are.

mod common;

use cad_brand::app;
use cad_files::{INSIDE_FORMAT, MANIFEST, from_bytes, read_configuration, read_results, to_bytes};
use common::*;

/// Cut at every length: refused each time, saying it was cut or damaged,
/// never read.
#[test]
fn a_file_cut_at_every_length_is_refused() {
    for (_, bytes) in both() {
        assert!(bytes.len() > 7_000, "a file of some size: {}", bytes.len());
        for cut in 0..bytes.len() {
            let e = from_bytes(&bytes[..cut]).expect_err(&format!("cut at {cut}"));
            assert!(
                e.contains("part of it is missing")
                    || e.contains("damaged")
                    || e.contains(concat!("not a ", app!(), " file")),
                "{cut}: {e}"
            );
        }
    }
}

/// One byte changed, at every offset, two ways: in the stored data of any
/// entry it is always caught (by the zip's CRC or by the manifest's
/// checksum), but for the few bits of what is packed that say nothing (a
/// code no byte uses, those left over at its end), where it unpacks to the
/// same bytes; anywhere else it is caught or changes nothing the file means;
/// and never is the file read as a file it is not.
/// The bytes that can change unnoticed are the zip's own headers, a small
/// part of the file.
#[test]
fn a_byte_changed_at_any_offset_is_caught_or_changes_nothing() {
    for (f, bytes) in both() {
        let ranges = data_ranges(&bytes);
        let in_data = |at: usize| {
            ranges
                .iter()
                .find(|(_, a, b)| at >= *a && at < *b)
                .map(|r| r.0.clone())
        };
        let mut silent_outside_data = 0;
        let mut silent_in_data = vec![];
        for at in 0..bytes.len() {
            for mask in [0xFFu8, 0x01] {
                let mut b = bytes.clone();
                b[at] ^= mask;
                match from_bytes(&b) {
                    Err(e) => {
                        assert!(!e.is_empty(), "{at}: a refusal says why");
                    }
                    Ok(back) => {
                        assert_eq!(
                            back, f,
                            "offset {at} changed by {mask:#x}: read as another file"
                        );
                        match in_data(at) {
                            Some(name) => silent_in_data.push(format!("{name} at {at}, {mask:#x}")),
                            None => silent_outside_data += 1,
                        }
                    }
                }
            }
        }
        let headers = bytes.len() - ranges.iter().map(|(_, a, b)| b - a).sum::<usize>();
        assert!(
            silent_in_data.len() * 500 < bytes.len(),
            "{} changes of what is stored were not caught: {silent_in_data:?}",
            silent_in_data.len()
        );
        // (two ways each: a header byte can only be silent twice)
        assert!(
            silent_outside_data <= 2 * headers,
            "{silent_outside_data} silent changes in {headers} header bytes"
        );
        assert!(
            headers * 4 < bytes.len(),
            "the headers are {headers} of {} bytes",
            bytes.len()
        );
    }
}

/// Every block of 16 bytes zeroed; every block of 64 filled with 0xFF; a
/// range at the start, the middle and the end removed: caught or nothing
/// changed.
#[test]
fn blocks_zeroed_filled_or_removed_are_caught_or_change_nothing() {
    for (f, bytes) in both() {
        let check = |b: &[u8], what: String| {
            if let Ok(back) = from_bytes(b) {
                assert_eq!(back, f, "{what}");
            }
        };
        for start in (0..bytes.len()).step_by(16) {
            let mut b = bytes.clone();
            let end = (start + 16).min(b.len());
            b[start..end].fill(0);
            check(&b, format!("zeroed at {start}"));
        }
        for start in (0..bytes.len()).step_by(64) {
            let mut b = bytes.clone();
            let end = (start + 64).min(b.len());
            b[start..end].fill(0xFF);
            check(&b, format!("filled at {start}"));
        }
        for (from, len) in [
            (0, 10),
            (40, 100),
            (bytes.len() / 2, 1),
            (bytes.len() / 2, 500),
            (bytes.len() - 30, 20),
        ] {
            let mut b = bytes.clone();
            b.drain(from..from + len);
            check(&b, format!("removed {len} at {from}"));
        }
        // a range repeated
        let mut b = bytes.clone();
        let piece = b[200..400].to_vec();
        b.splice(400..400, piece);
        check(&b, "a range doubled".into());
    }
}

/// Things put before and after a file: read as the file or refused.
#[test]
fn bytes_before_and_after_a_file_leave_it_the_file_or_refused() {
    for (f, bytes) in both() {
        let mut after = bytes.clone();
        after.extend_from_slice(b"trailing junk that is not a zip");
        let mut before = b"junk before".to_vec();
        before.extend_from_slice(&bytes);
        let mut twice = bytes.clone();
        twice.extend_from_slice(&bytes);
        for (what, b) in [("after", after), ("before", before), ("twice", twice)] {
            if let Ok(back) = from_bytes(&b) {
                assert_eq!(back, f, "{what}");
            }
        }
        // a second, different, file written after the first: the zip's end is
        // the second's, which is whole: it is that file
        let mut other = f.clone();
        other.meta.uid = "other".into();
        let mut b = bytes.clone();
        b.extend_from_slice(&to_bytes(&other).unwrap());
        if let Ok(back) = from_bytes(&b) {
            assert!(back == other || back == f);
        }
    }
}

/// Directories in the zip are not entries; a file with directory entries
/// added reads as itself.
#[test]
fn directory_entries_in_the_zip_are_not_entries() {
    for (f, bytes) in both() {
        let mut entries = entries_of(&bytes);
        entries.push(("results/".into(), vec![]));
        entries.push(("app/".into(), vec![]));
        entries.push(("extra/deeper/".into(), vec![]));
        assert_eq!(from_bytes(&zip_of(&entries)).unwrap(), f);
    }
}

/// An entry in the file the manifest does not list, one it lists that is
/// not there, one whose size is right and bytes are not, and a manifest
/// that lists a body twice or lists one with no shape: each refused naming
/// the entry.
#[test]
fn a_manifests_promises_broken_each_way_refuse_the_file_naming_the_entry() {
    for (_, bytes) in both() {
        let entries = entries_of(&bytes);
        let manifest_at = entries.iter().position(|(n, _)| n == MANIFEST).unwrap();
        let mut m: serde_json::Value = serde_json::from_slice(&entries[manifest_at].1).unwrap();
        let with_manifest = |m: &serde_json::Value| -> Vec<(String, Vec<u8>)> {
            let mut es = entries.clone();
            es[manifest_at].1 = serde_json::to_vec(m).unwrap();
            es
        };
        // one listed that is not there
        m["entries"]["app/ghost.json"] = serde_json::json!({"size": 2, "xxh3": "0000000000000000"});
        let e = from_bytes(&zip_of(&with_manifest(&m))).unwrap_err();
        assert!(e.contains("app/ghost.json") && e.contains("missing"), "{e}");
        m["entries"]
            .as_object_mut()
            .unwrap()
            .remove("app/ghost.json");
        // a size that is right and a checksum that is not
        let k = "results/Body1.bin";
        let size = m["entries"][k]["size"].clone();
        m["entries"][k] = serde_json::json!({"size": size, "xxh3": "deadbeefdeadbeef"});
        let e = from_bytes(&zip_of(&with_manifest(&m))).unwrap_err();
        assert!(e.contains(k) && e.contains("damaged"), "{e}");
        // the listing of a body whose shape the file lacks
        let mut m: serde_json::Value = serde_json::from_slice(&entries[manifest_at].1).unwrap();
        m["bodies"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"id": 9, "name": "Ghost"}));
        let e = from_bytes(&zip_of(&with_manifest(&m))).unwrap_err();
        assert!(e.contains("results/Ghost.bin is missing"), "{e}");
        // a shape the manifest lists no body for
        let mut m: serde_json::Value = serde_json::from_slice(&entries[manifest_at].1).unwrap();
        m["bodies"]
            .as_array_mut()
            .unwrap()
            .retain(|b| b["name"] != "Body2");
        let e = from_bytes(&zip_of(&with_manifest(&m))).unwrap_err();
        assert!(
            e.contains("body Body2 is not in its list of contents"),
            "{e}"
        );
        // no manifest; a manifest that is not JSON or not an object
        let no_manifest: Vec<_> = entries
            .iter()
            .filter(|(n, _)| n != MANIFEST)
            .cloned()
            .collect();
        assert!(
            from_bytes(&zip_of(&no_manifest))
                .unwrap_err()
                .contains(concat!("not a ", app!(), " file"))
        );
        for text in [
            &b"{"[..],
            b"[]",
            b"null",
            b"\"text\"",
            b"{\"format\": \"2\"}",
            b"{\"format\": -1}",
        ] {
            let mut es = entries.clone();
            es[manifest_at].1 = text.to_vec();
            let e = from_bytes(&zip_of(&es)).unwrap_err();
            assert!(
                e.contains("manifest") || e.contains("manifest.json"),
                "{text:?}: {e}"
            );
        }
        // format 0, and the one after the last this reads (a file with
        // documents inside it says that one)
        for (format, says) in [
            (0u32, concat!("not one that ", app!(), " can read")),
            (INSIDE_FORMAT + 1, concat!("newer version of ", app!())),
            (u32::MAX, concat!("newer version of ", app!())),
        ] {
            let mut m: serde_json::Value = serde_json::from_slice(&entries[manifest_at].1).unwrap();
            m["format"] = serde_json::json!(format);
            let e = from_bytes(&zip_of(&with_manifest(&m))).unwrap_err();
            assert!(e.contains(says), "format {format}: {e}");
        }
    }
}

/// Format 2 always lists its entries: a manifest of format 2 without the
/// list, as a tamperer or a writer with a bug leaves it, is read with no
/// check of anything.
#[test]
fn a_format_2_file_without_its_entry_list_is_refused() {
    let (f, bytes) = both().pop().unwrap();
    let mut entries = entries_of(&bytes);
    let manifest_at = entries.iter().position(|(n, _)| n == MANIFEST).unwrap();
    let mut m: serde_json::Value = serde_json::from_slice(&entries[manifest_at].1).unwrap();
    m.as_object_mut().unwrap().remove("entries");
    entries[manifest_at].1 = serde_json::to_vec(&m).unwrap();
    // an entry damaged, with the zip's own checksum made right
    let k = entries
        .iter()
        .position(|(n, _)| n == "results/Body1.bin")
        .unwrap();
    entries[k].1[10] ^= 0xFF;
    let read = from_bytes(&zip_of(&entries));
    match read {
        Err(_) => {}
        Ok(back) => assert_eq!(
            back, f,
            "read with a body's shape changed and nothing to tell"
        ),
    }
}

/// A file with two configurations kept beside the one showing.
fn with_configurations() -> cad_files::CadFile {
    let mut f = realistic();
    f.configurations = (1..=3)
        .map(|id| cad_files::ConfigurationResults {
            id,
            name: format!("C{id}"),
            default: id == 1,
            showing: id == 1,
            fingerprint: format!("{id:032x}"),
            failed: 0,
            bodies: vec![],
            interface: Default::default(),
            holes: Default::default(),
            entries: (id > 1).then(|| {
                [
                    ("Body0.bin".to_owned(), noise(1, 300)),
                    ("Body0.ids".to_owned(), b"{}".to_vec()),
                    ("features.bin".to_owned(), noise(40 + id, 2000)),
                    ("features.json".to_owned(), b"[]".to_vec()),
                ]
                .into()
            }),
            properties: Default::default(),
            numbers: Default::default(),
            display_only: false,
        })
        .collect();
    f
}

/// The packs the manifest lists, broken each way: a member in two, one not
/// listed, one after a pack that is not there, after itself or after one
/// that is after another, a member that is an entry of the zip too, two
/// members the other way round, a pack gone, one not listed.
#[test]
fn packs_that_are_not_what_the_manifest_says_refuse_the_file() {
    // features' results that repeat the bodies, as real ones do
    let mut f = realistic();
    f.features.as_mut().unwrap().0 = f
        .results
        .iter()
        .rev()
        .flat_map(|r| r.shape.clone())
        .collect();
    let bytes = to_bytes(&f).unwrap();
    let entries = entries_of(&bytes);
    let at = entries.iter().position(|(n, _)| n == MANIFEST).unwrap();
    let good: serde_json::Value = serde_json::from_slice(&entries[at].1).unwrap();
    assert_eq!(good["packs"]["features.zst"]["after"], "bodies.zst");
    let told = |by: &dyn Fn(&mut serde_json::Value), more: &[(String, Vec<u8>)]| {
        let mut m = good.clone();
        by(&mut m);
        let mut es = entries.clone();
        es[at].1 = serde_json::to_vec(&m).unwrap();
        es.extend_from_slice(more);
        from_bytes(&zip_of(&es)).unwrap_err()
    };
    type Break = Box<dyn Fn(&mut serde_json::Value)>;
    let broken: Vec<(&str, Break)> = vec![
        (
            "in two packs",
            Box::new(|m| {
                m["packs"]["files.zst"]["entries"] =
                    serde_json::json!(["files/3a9f", "features.bin"]);
            }),
        ),
        (
            "twice in one",
            Box::new(|m| {
                m["packs"]["files.zst"]["entries"] =
                    serde_json::json!(["files/3a9f", "files/3a9f"]);
            }),
        ),
        (
            "a member not listed",
            Box::new(|m| {
                m["entries"].as_object_mut().unwrap().remove("features.bin");
            }),
        ),
        (
            "a pack of nothing",
            Box::new(|m| {
                m["packs"]["more.zst"] = serde_json::json!({"entries": []});
            }),
        ),
        (
            "after one not there",
            Box::new(|m| {
                m["packs"]["features.zst"]["after"] = serde_json::json!("ghost.zst");
            }),
        ),
        (
            "after itself",
            Box::new(|m| {
                m["packs"]["bodies.zst"]["after"] = serde_json::json!("bodies.zst");
            }),
        ),
        (
            "after one after another",
            Box::new(|m| {
                m["packs"]["files.zst"]["after"] = serde_json::json!("features.zst");
            }),
        ),
    ];
    for (what, by) in broken {
        let e = told(&*by, &[]);
        assert!(e.contains(MANIFEST) && e.contains("damaged"), "{what}: {e}");
    }
    // read against other bytes than it was written after, or in another
    // order: the checksums tell
    let e = told(
        &|m| {
            m["packs"]["features.zst"]
                .as_object_mut()
                .unwrap()
                .remove("after");
        },
        &[],
    );
    assert!(e.contains("damaged"), "{e}");
    let e = told(
        &|m| {
            let of = m["packs"]["features.zst"]["entries"]
                .as_array_mut()
                .unwrap();
            of.reverse();
        },
        &[],
    );
    assert!(e.contains("features.") && e.contains("damaged"), "{e}");
    // a member beside its pack too, a pack the manifest does not name, and
    // one it names gone
    let e = told(&|_| {}, &[("features.json".into(), b"[]".to_vec())]);
    assert!(
        e.contains("features.json") && e.contains("is not in its list of contents"),
        "{e}"
    );
    let e = told(&|_| {}, &[("more.zst".into(), vec![1, 2, 3])]);
    assert!(
        e.contains("more.zst") && e.contains("is not in its list of contents"),
        "{e}"
    );
    for pack in ["bodies.zst", "features.zst", "files.zst"] {
        let mut es = entries.clone();
        es.retain(|(n, _)| n != pack);
        let e = from_bytes(&zip_of(&es)).unwrap_err();
        assert!(e.contains(pack) && e.contains("missing"), "{pack}: {e}");
    }
}

/// What reads some of a file reads nothing else of it: its bodies with the
/// features' results and every configuration damaged; one configuration with
/// the other damaged, and with the rest; none of it with the bodies damaged
/// where the asker has them all.
#[test]
fn a_read_of_some_of_a_file_does_not_depend_on_the_rest() {
    let f = with_configurations();
    let dir = scratch("some");
    let path = dir.join("Some.vola");
    let bytes = to_bytes(&f).unwrap();
    let with_damaged = |packs: &[&str]| {
        let mut es = entries_of(&bytes);
        for p in packs {
            let (_, b) = es.iter_mut().find(|(n, _)| n == p).unwrap();
            b.fill(7);
        }
        std::fs::write(&path, zip_of(&es)).unwrap();
    };
    with_damaged(&[
        "features.zst",
        "files.zst",
        "configurations/2.zst",
        "configurations/3.zst",
    ]);
    let read = read_results(&path, &|_| false).unwrap();
    assert_eq!(read.results, f.results);
    assert!(read_configuration(&path, 2, None, &|_| true).is_err());
    with_damaged(&["features.zst", "configurations/3.zst"]);
    let two = read_configuration(&path, 2, None, &|_| true).unwrap();
    assert_eq!(Some(&two), f.configurations[1].entries.as_ref());
    let features = read_configuration(&path, 2, None, &|n| n.starts_with("features.")).unwrap();
    assert_eq!(features.len(), 2);
    assert_eq!(features["features.bin"], two["features.bin"]);
    let both = cad_files::read_kept_configurations(&path, &[2, 3], None);
    assert!(both.is_err(), "the third is damaged");
    let one = cad_files::read_kept_configurations(&path, &[2], None).unwrap();
    assert_eq!(one, [(2, two)].into());
    with_damaged(&["bodies.zst"]);
    let read = read_results(&path, &|_| true).unwrap();
    assert!(read.results.iter().all(|r| r.shape.is_empty()));
    assert!(read.view.is_some());
    assert!(read_results(&path, &|b| b.name != "Body0").is_err());
    let _ = std::fs::remove_dir_all(dir);
}

/// Two bodies of one name would read back as one: the file is never made.
#[test]
fn two_bodies_of_one_name_make_no_file() {
    let mut f = realistic();
    f.results[1].name = f.results[0].name.clone();
    let e = to_bytes(&f).unwrap_err().to_string();
    assert!(e.contains(&f.results[0].name), "{e}");
}

/// A configuration baked for a release, beside its part: its entries and no
/// bodies of the file's own, so its pack follows none.
#[test]
fn a_file_of_one_configuration_and_no_bodies_reads_back() {
    let mut f = with_configurations();
    f.results.clear();
    f.features = None;
    f.files.clear();
    let dir = scratch("baked");
    let path = dir.join("Baked.vola");
    std::fs::write(&path, to_bytes(&f).unwrap()).unwrap();
    for c in &f.configurations[1..] {
        let read = read_configuration(&path, c.id, None, &|_| true).unwrap();
        assert_eq!(Some(&read), c.entries.as_ref());
    }
    let back = cad_files::read(&path).unwrap();
    assert!(back.results.is_empty());
    assert_eq!(back.configurations.len(), 3);
    let _ = std::fs::remove_dir_all(dir);
}
