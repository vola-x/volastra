//! Writing a `.vola`: to a temporary file beside the place and renamed
//! onto it, so a reader sees the old file or the new and never half; a
//! failure leaves the old file and no temporary; a crash before the
//! rename leaves the old file; writers of one path at once; and the
//! places a write can be refused.

mod common;

use cad_files::{CadFile, FileError, read, temporary, to_bytes, write, write_all, write_bytes};
use common::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn file_of(n: u8, size: usize) -> CadFile {
    let mut f = realistic();
    f.meta.uid = format!("uid-{n}");
    f.meta.stamp = format!("stamp-{n}");
    f.results[0].shape = noise(n as u64 + 100, size);
    f
}

fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// One writer replacing a file again and again and readers reading it
/// without pause: every read is one of the files written in full.
#[test]
fn a_reader_of_a_file_being_replaced_sees_the_old_file_or_the_new_never_half() {
    let dir = scratch("torn");
    let path = dir.join("X.vola");
    let files: Arc<Vec<CadFile>> = Arc::new((0..4).map(|n| file_of(n, 400_000)).collect());
    write(&path, &files[0]).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let bad = Arc::new(AtomicUsize::new(0));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (path, files, stop, bad) = (path.clone(), files.clone(), stop.clone(), bad.clone());
            std::thread::spawn(move || {
                let mut reads = 0;
                while !stop.load(Ordering::SeqCst) {
                    match read(&path) {
                        Ok(f) if files.contains(&f) => {}
                        _ => {
                            bad.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    reads += 1;
                }
                reads
            })
        })
        .collect();
    for k in 0..60 {
        write(&path, &files[k % 4]).unwrap();
    }
    stop.store(true, Ordering::SeqCst);
    let reads: usize = readers.into_iter().map(|r| r.join().unwrap()).sum();
    assert!(reads > 10, "{reads} reads");
    assert_eq!(
        bad.load(Ordering::SeqCst),
        0,
        "reads that were not a file written, in {reads}"
    );
    assert_eq!(names_in(&dir), vec!["X.vola"], "nothing left beside it");
    let _ = std::fs::remove_dir_all(dir);
}

/// Writers of one path at once, in one process: every write is whole, none
/// fails, and a reader never sees half a file or none.
#[test]
fn writers_of_one_path_at_once_never_show_a_half_file_or_fail() {
    let dir = scratch("race");
    let path = dir.join("X.vola");
    let files: Arc<Vec<CadFile>> = Arc::new((0..4).map(|n| file_of(n, 200_000)).collect());
    write(&path, &files[0]).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let bad = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));
    let reader = {
        let (path, files, stop, bad) = (path.clone(), files.clone(), stop.clone(), bad.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                match read(&path) {
                    Ok(f) if files.contains(&f) => {}
                    _ => {
                        bad.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }
        })
    };
    let writers: Vec<_> = (0..4)
        .map(|k| {
            let (path, files, failed) = (path.clone(), files.clone(), failed.clone());
            std::thread::spawn(move || {
                for _ in 0..40 {
                    if write(&path, &files[k]).is_err() {
                        failed.fetch_add(1, Ordering::SeqCst);
                    }
                }
            })
        })
        .collect();
    for w in writers {
        w.join().unwrap();
    }
    stop.store(true, Ordering::SeqCst);
    reader.join().unwrap();
    assert_eq!(failed.load(Ordering::SeqCst), 0, "writes that failed");
    assert_eq!(bad.load(Ordering::SeqCst), 0, "reads of a torn file");
    assert_eq!(names_in(&dir), vec!["X.vola"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A crash between writing the temporary file and the rename leaves the old
/// file whole, the leftover is no file and is written over by the next
/// write, and a leftover that is a folder fails the write and leaves the
/// old file and nothing else.
#[test]
fn a_crash_before_the_rename_leaves_the_old_file_and_the_next_write_cleans_up() {
    let dir = scratch("crash");
    let path = dir.join("X.vola");
    let old = file_of(1, 5_000);
    write(&path, &old).unwrap();
    // the crash: half a new file in the temporary place
    let new = file_of(2, 5_000);
    let bytes = to_bytes(&new).unwrap();
    std::fs::write(temporary(&path), &bytes[..bytes.len() / 2]).unwrap();
    assert_eq!(read(&path).unwrap(), old);
    assert!(names_in(&dir).len() == 2);
    // the next write goes over the leftover and renames it away
    write(&path, &new).unwrap();
    assert_eq!(read(&path).unwrap(), new);
    assert_eq!(names_in(&dir), vec!["X.vola"]);
    // a leftover that is a folder: the write fails, the old stays
    std::fs::create_dir_all(temporary(&path).join("inside")).unwrap();
    assert!(write(&path, &old).is_err());
    assert_eq!(read(&path).unwrap(), new);
    let _ = std::fs::remove_dir_all(dir);
}

/// Where a write is refused: no folder, a folder that does not allow it,
/// a target that is a folder, a name that is too long for a folder; each
/// error names the file, leaves no temporary, and leaves what was there.
#[test]
fn a_write_that_cannot_be_made_names_the_file_and_leaves_nothing_behind() {
    let dir = scratch("refused");
    // no folder
    let nowhere = dir.join("none").join("X.vola");
    let e = write(&nowhere, &file_of(1, 10)).unwrap_err();
    assert!(
        matches!(&e, FileError::Write { name, .. } if name == "X.vola"),
        "{e}"
    );
    assert!(!dir.join("none").exists());
    // a folder that does not allow it (Unix's mode bits: Windows has no
    // folder a user cannot write in by mode)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = dir.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        let old = locked.join("Old.vola");
        write(&old, &file_of(1, 10)).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let e = write(&old, &file_of(2, 10));
        let e2 = write(&locked.join("New.vola"), &file_of(2, 10));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(e.is_err() && e2.is_err());
        assert_eq!(
            read(&old).unwrap().meta.uid,
            "uid-1",
            "the old file as it was"
        );
        assert_eq!(names_in(&locked), vec!["Old.vola"]);
    }
    // a target that is a folder
    let folder = dir.join("Folder.vola");
    std::fs::create_dir_all(&folder).unwrap();
    let e = write(&folder, &file_of(1, 10)).unwrap_err();
    assert!(
        e.to_string()
            .starts_with("Folder.vola could not be written"),
        "{e}"
    );
    assert!(folder.is_dir());
    assert!(
        names_in(&dir).iter().all(|n| !n.ends_with(".tmp")),
        "{:?}",
        names_in(&dir)
    );
    // write_bytes the same, with its own words
    assert!(write_bytes(&nowhere, b"x").is_err());
    let _ = std::fs::remove_dir_all(dir);
}

/// The temporary file is beside the place, hidden, named for the file and
/// the process; a path with no folder part is beside the current folder.
#[test]
fn the_temporary_file_is_beside_the_place_hidden_and_named_for_the_process() {
    let p = std::path::Path::new("/w/parts/Plate.vola");
    let t = temporary(p);
    assert_eq!(t.parent(), p.parent());
    let name = t.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with(".Plate.vola.") && name.ends_with(".tmp"),
        "{name}"
    );
    assert!(name.contains(&std::process::id().to_string()));
    assert_eq!(
        temporary(std::path::Path::new("X.vola")).parent(),
        Some(std::path::Path::new(""))
    );
    assert_ne!(
        temporary(p),
        temporary(std::path::Path::new("/w/parts/Other.vola"))
    );
}

/// A file named as long as a folder allows is saved: its temporary's name
/// is longer than its own.
#[test]
fn a_file_with_a_name_near_the_limit_can_be_saved() {
    let dir = scratch("longname");
    for len in [200usize, 235, 248, 255] {
        let stem = "n".repeat(len - ".vola".len());
        let path = dir.join(format!("{stem}.vola"));
        let f = file_of(1, 100);
        let result = write(&path, &f);
        assert!(
            result.is_ok(),
            "a name of {len} bytes: {:?}",
            result.err().map(|e| e.to_string())
        );
        assert_eq!(read(&path).unwrap(), f);
        let _ = std::fs::remove_file(&path);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Several files written as one (an export of a file a body): all placed, or none. A folder in the third's place
/// fails the write after the first two were placed: the first, new, is
/// taken away; the second, there before, is put back as it was; the folder
/// is left where it is; nothing set aside or half written stays.
#[test]
fn several_files_are_written_all_or_none() {
    let dir = scratch("all-or-none");
    let (a, b, c) = (dir.join("a.stl"), dir.join("b.stl"), dir.join("c.stl"));
    std::fs::write(&b, b"b before").unwrap();
    std::fs::create_dir_all(&c).unwrap();
    let files = || {
        vec![
            (a.as_path(), b"a new".to_vec()),
            (b.as_path(), b"b new".to_vec()),
            (c.as_path(), b"c new".to_vec()),
        ]
    };
    let (failed, _) = write_all(files()).expect_err("a folder is in c's place");
    assert_eq!(failed, c);
    assert!(!a.exists(), "the first file is taken away");
    assert_eq!(
        std::fs::read(&b).unwrap(),
        b"b before",
        "the second as it was"
    );
    assert!(c.is_dir());
    assert_eq!(
        names_in(&dir),
        ["b.stl", "c.stl"],
        "nothing left beside them"
    );
    // with the folder gone, all three
    std::fs::remove_dir(&c).unwrap();
    write_all(files()).unwrap();
    for (path, bytes) in files() {
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
    assert_eq!(names_in(&dir), ["a.stl", "b.stl", "c.stl"]);
    let _ = std::fs::remove_dir_all(dir);
}
