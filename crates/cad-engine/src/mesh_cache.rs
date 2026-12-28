//! Meshes kept between openings of a file.
//!
//! Every open of a part or an assembly made all its meshes again, most of
//! what opening a big one takes. The bodies a save holds keep theirs in the
//! folder the rebuilt results are kept in ([`crate::results_cache`]; its
//! budget, the ones read longest ago let go first, none for a script's run
//! or a test).
//!
//! A mesh is named by what it is made from and by nothing of the file: the
//! shape's own bytes, which feature made each face and edge (what decides
//! whether a line between two faces is drawn), the fineness and this very
//! build of the engine. The same name can only be the same mesh, so nothing
//! has to say when one is out of date: a body changed, another fineness or
//! another engine asks for another name.

use crate::shared_mesh::SharedMesh;
use cad_features::{BodyMesh, Fineness, mesh_bodies};
use cad_occt::{Cancel, OcctError};
use cad_tools::{EdgeKind, FaceKind};
use cad_topo::NamedShape;
use rayon::prelude::*;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};
use xxhash_rust::xxh3::{Xxh3, xxh3_64};

/// An entry's extension in the folder.
pub(crate) const EXTENSION: &str = "mesh";

/// What an entry starts with; another number where its layout changes.
const MAGIC: [u8; 8] = *b"meshes 1";

/// How long a request's meshes take to make before they are kept: less is
/// made again as soon as it is read.
const WORTH: Duration = Duration::from_millis(60);

/// A body whose shape is written in fewer bytes shares an entry with the
/// small ones beside it: a big assembly has thousands, and a file each costs
/// more to open than what it holds.
const SMALL: usize = 1 << 15;

/// About how many small bodies share one, and the most that do.
const TOGETHER: u128 = 32;
const MOST: usize = 256;

/// Where meshes are kept, and how much that folder may hold.
#[derive(Clone)]
pub(crate) struct Folder {
    pub dir: PathBuf,
    pub budget: u64,
}

impl Folder {
    /// The engine's, where it keeps anything between openings.
    pub fn of(e: &crate::Engine) -> Option<Self> {
        Some(Self {
            dir: e.options.results_cache.clone()?,
            budget: e.options.results_cache_budget,
        })
    }
}

/// Something worked out of a body's shape and kept: its files, by their
/// extension, what one of a shape is named by (and how many bytes the shape
/// is written in), and an entry's bytes and back.
pub(crate) struct Kind<'a, T> {
    pub extension: &'static str,
    pub name: &'a (dyn Fn(&NamedShape, u128) -> Option<(u128, usize)> + Sync),
    pub written: fn(&[&T]) -> Vec<u8>,
    pub read: fn(&[u8], &[&NamedShape]) -> Option<Vec<T>>,
}

/// The meshes of `shapes`, each with whether it is as a save holds it: those
/// kept are read, the others made together and, of a save, kept.
pub(crate) fn meshes(
    folder: Option<&Folder>,
    shapes: &[(&NamedShape, bool)],
    fineness: Fineness,
    cancel: &Cancel,
) -> Vec<Result<SharedMesh, OcctError>> {
    let meshes = Kind {
        extension: EXTENSION,
        name: &|s, engine| name_of(s, fineness, engine),
        written,
        read,
    };
    kept(folder, shapes, &meshes, |left| {
        mesh_bodies(left, fineness, cancel)
            .into_par_iter()
            .map(|m| m.map(SharedMesh::of))
            .collect()
    })
}

/// What there is of `kind` for `shapes`, each with whether it is as a save
/// holds it: what is kept is read, the rest is of `make` (asked once, one
/// answer for each of the shapes it is given) and, of a save, kept.
pub(crate) fn kept<T: Send + Sync, E: Send + Sync>(
    folder: Option<&Folder>,
    shapes: &[(&NamedShape, bool)],
    kind: &Kind<'_, T>,
    make: impl FnOnce(&[&NamedShape]) -> Vec<Result<T, E>>,
) -> Vec<Result<T, E>> {
    let mut out: Vec<Option<Result<T, E>>> =
        std::iter::repeat_with(|| None).take(shapes.len()).collect();
    let mut entries = folder.map_or(vec![], |f| entries(f, shapes, kind));
    // those kept (one damaged is made again, and written over)
    let read: Vec<Option<Vec<T>>> = entries
        .par_iter()
        .map(|entry| {
            let bytes = std::fs::read(&entry.path).ok()?;
            let of: Vec<&NamedShape> = entry.of.iter().map(|&i| shapes[i].0).collect();
            (kind.read)(&bytes, &of)
        })
        .collect();
    let mut had = vec![];
    for (entry, those) in entries.iter_mut().zip(read) {
        let Some(those) = those else { continue };
        for (i, m) in entry.of.drain(..).zip(those) {
            out[i] = Some(Ok(m));
        }
        had.push(std::mem::take(&mut entry.path));
    }
    entries.retain(|entry| !entry.of.is_empty());
    // the rest
    let left: Vec<usize> = (0..shapes.len()).filter(|&i| out[i].is_none()).collect();
    let started = Instant::now();
    let made = make(&left.iter().map(|&i| shapes[i].0).collect::<Vec<_>>());
    let worth = started.elapsed() >= WORTH;
    for (i, m) in left.into_iter().zip(made) {
        out[i] = Some(m);
    }
    let out: Vec<_> = out.into_iter().map(|m| m.expect("read or made")).collect();
    let keep: Vec<(PathBuf, Vec<u8>)> = entries
        .into_par_iter()
        .filter(|_| worth)
        .filter_map(|entry| {
            // (with one that could not be made, none of them)
            let of: Option<Vec<&T>> = entry.of.iter().map(|&i| out[i].as_ref().ok()).collect();
            Some((entry.path, (kind.written)(&of?)))
        })
        .collect();
    if let Some(folder) = folder.filter(|_| !keep.is_empty() || !had.is_empty()) {
        settle(folder.clone(), keep, had);
    }
    out
}

/// One file of the folder: the shapes (their places in the request) it holds
/// what was made of, in order.
struct Entry {
    path: PathBuf,
    of: Vec<usize>,
}

/// The entries `shapes` that are as a save holds them go in. Small ones
/// beside each other share one, which ends after a shape by its own name: a
/// body added, removed or changed moves no other entry's ends.
fn entries<T>(folder: &Folder, shapes: &[(&NamedShape, bool)], kind: &Kind<'_, T>) -> Vec<Entry> {
    let Some(engine) = this_engine() else {
        return vec![];
    };
    let (name, extension) = (kind.name, kind.extension);
    let names: Vec<Option<(u128, usize)>> = shapes
        .par_iter()
        .map(|(s, saved)| saved.then(|| name(s, engine)).flatten())
        .collect();
    let entry = |of: Vec<usize>, name: u128| Entry {
        path: folder.dir.join(format!("{name:032x}.{extension}")),
        of,
    };
    let mut out = vec![];
    let mut small: Vec<usize> = vec![];
    let mut all = Xxh3::new();
    for (i, name) in names.iter().enumerate() {
        let Some((name, size)) = *name else { continue };
        if size >= SMALL {
            out.push(entry(vec![i], name));
            continue;
        }
        small.push(i);
        all.update(&name.to_le_bytes());
        if name % TOGETHER == 0 || small.len() == MOST {
            out.push(entry(std::mem::take(&mut small), all.digest128()));
            all.reset();
        }
    }
    if !small.is_empty() {
        out.push(entry(small, all.digest128()));
    }
    out
}

/// Writes `keep`, marks `read` as the last to go, and holds the folder to its
/// budget, on a thread of its own: no mesh waits for it.
fn settle(folder: Folder, keep: Vec<(PathBuf, Vec<u8>)>, read: Vec<PathBuf>) {
    let spawned = std::thread::Builder::new()
        .name("cad-engine-mesh-cache".into())
        .spawn(move || {
            for path in &read {
                crate::results_cache::touch(path);
            }
            if keep.is_empty() {
                return;
            }
            let written = std::fs::create_dir_all(&folder.dir).and_then(|_| {
                keep.iter().try_for_each(|(path, bytes)| {
                    let tmp = folder.dir.join(format!(
                        ".{}.{}.tmp",
                        path.file_name().unwrap_or_default().to_string_lossy(),
                        std::process::id()
                    ));
                    std::fs::write(&tmp, bytes)?;
                    std::fs::rename(&tmp, path)
                })
            });
            if let Err(why) = written {
                log::warn!("what an open made could not be kept: {why}");
            }
            crate::results_cache::hold_to(&folder.dir, folder.budget);
        });
    if let Err(why) = spawned {
        log::warn!("what an open made could not be kept: {why}");
    }
}

/// This build of the engine: another may mesh otherwise. Its executable's
/// size and time, so a build by hand is another too; none where it cannot
/// be read, and nothing is kept then.
pub(crate) fn this_engine() -> Option<u128> {
    static THIS: OnceLock<Option<u128>> = OnceLock::new();
    *THIS.get_or_init(|| {
        let file = std::fs::metadata(std::env::current_exe().ok()?).ok()?;
        let when = file.modified().ok()?;
        let when = when.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        let mut h = Xxh3::new();
        h.update(cad_brand::VERSION.as_bytes());
        h.update(&u64::from(cad_features::GEOMETRY_ENGINE).to_le_bytes());
        h.update(&file.len().to_le_bytes());
        h.update(&when.as_nanos().to_le_bytes());
        Some(h.digest128())
    })
}

/// What `shape`'s mesh at `fineness` is named by, and how many bytes the
/// shape is written in; none where it cannot be written.
fn name_of(shape: &NamedShape, fineness: Fineness, engine: u128) -> Option<(u128, usize)> {
    let mut h = Xxh3::new();
    h.update(&engine.to_le_bytes());
    let fineness = fineness.key();
    h.update(&(fineness.len() as u64).to_le_bytes());
    h.update(fineness.as_bytes());
    for made in [&shape.faces, &shape.edges] {
        h.update(&(made.len() as u64).to_le_bytes());
        for e in made.iter() {
            h.update(&e.made_by.to_le_bytes());
        }
    }
    let bytes = shape.shape.to_binary().ok()?;
    h.update(&bytes);
    Some((h.digest128(), bytes.len()))
}

/// An entry: [`MAGIC`], the sum of what follows, then each mesh (`put`).
fn written(meshes: &[&SharedMesh]) -> Vec<u8> {
    sealed(MAGIC, |out| {
        for m in meshes {
            put(out, m);
        }
    })
}

/// `magic`, the sum of what `put` writes, and that.
pub(crate) fn sealed(magic: [u8; 8], put: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = magic.to_vec();
    out.extend_from_slice(&[0; 8]);
    put(&mut out);
    let sum = xxh3_64(&out[16..]);
    out[8..16].copy_from_slice(&sum.to_le_bytes());
    out
}

/// What [`sealed`] wrote after `magic`; none where the entry is damaged.
pub(crate) fn opened(magic: [u8; 8], bytes: &[u8]) -> Option<&[u8]> {
    let mut rest = bytes.strip_prefix(&magic)?;
    (u64::from_le_bytes(word(&mut rest)?) == xxh3_64(rest)).then_some(rest)
}

/// `written`'s meshes again, of `shapes`; none where the entry is damaged or
/// not of so many shapes with so many faces and edges.
fn read(bytes: &[u8], shapes: &[&NamedShape]) -> Option<Vec<SharedMesh>> {
    let mut rest = opened(MAGIC, bytes)?;
    let meshes = shapes
        .iter()
        .map(|shape| take(&mut rest, shape))
        .collect::<Option<Vec<_>>>()?;
    rest.is_empty().then_some(meshes)
}

/// The next eight bytes of `rest`, which moves on past them.
pub(crate) fn word(rest: &mut &[u8]) -> Option<[u8; 8]> {
    let (w, after) = rest.split_first_chunk::<8>()?;
    *rest = after;
    Some(*w)
}

/// A mesh as an entry holds it: its box, how long each of its lists is, the
/// lists. Not the features that made its faces and edges: its shape says
/// those.
fn put(out: &mut Vec<u8>, m: &SharedMesh) {
    let b = &m.mesh;
    let kinds: Vec<u8> = (b.face_kinds.iter().map(face_number))
        .chain(b.edge_kinds.iter().map(edge_number))
        .collect();
    let lists: [&[u8]; 8] = [
        bytemuck::cast_slice(&b.positions),
        bytemuck::cast_slice(&b.normals),
        bytemuck::cast_slice(&m.indices),
        bytemuck::cast_slice(&b.face_corners),
        bytemuck::cast_slice(&b.edge_positions),
        bytemuck::cast_slice(&b.edge_points),
        bytemuck::cast_slice(&b.vertex_positions),
        &kinds,
    ];
    out.reserve(8 * 15 + lists.iter().map(|l| l.len()).sum::<usize>());
    out.extend_from_slice(&u64::from(b.bbox.is_some()).to_le_bytes());
    for x in b.bbox.unwrap_or_default().as_flattened() {
        out.extend_from_slice(&x.to_le_bytes());
    }
    for l in lists {
        out.extend_from_slice(&(l.len() as u64).to_le_bytes());
    }
    for l in lists {
        out.extend_from_slice(l);
    }
}

/// `put`'s mesh again, `shape`'s, from `rest`, which moves on past it.
fn take(rest: &mut &[u8], shape: &NamedShape) -> Option<SharedMesh> {
    let boxed = u64::from_le_bytes(word(rest)?) != 0;
    let mut bbox = [[0.0; 3]; 2];
    for x in bbox.as_flattened_mut() {
        *x = f64::from_le_bytes(word(rest)?);
    }
    let mut long = [0usize; 8];
    for l in &mut long {
        *l = usize::try_from(u64::from_le_bytes(word(rest)?)).ok()?;
    }
    let mut lists = [&[][..]; 8];
    for (list, l) in lists.iter_mut().zip(long) {
        (*list, *rest) = rest.split_at_checked(l)?;
    }
    let (faces, edges) = (shape.faces.len(), shape.edges.len());
    let (face_kinds, edge_kinds) = lists[7].split_at_checked(faces)?;
    let mesh = BodyMesh {
        positions: bytemuck::pod_collect_to_vec(lists[0]),
        normals: bytemuck::pod_collect_to_vec(lists[1]),
        face_corners: bytemuck::pod_collect_to_vec(lists[3]),
        face_made_by: shape.faces.iter().map(|f| f.made_by).collect(),
        edge_positions: bytemuck::pod_collect_to_vec(lists[4]),
        edge_points: bytemuck::pod_collect_to_vec(lists[5]),
        edge_made_by: shape.edges.iter().map(|e| e.made_by).collect(),
        face_kinds: face_kinds.iter().map(|n| face_of(*n)).collect(),
        edge_kinds: edge_kinds.iter().map(|n| edge_of(*n)).collect(),
        vertex_positions: bytemuck::pod_collect_to_vec(lists[6]),
        bbox: boxed.then_some(bbox),
    };
    let whole = mesh.face_corners.len() == faces
        && mesh.edge_points.len() == edges
        && mesh.edge_kinds.len() == edges;
    whole.then(|| SharedMesh {
        mesh,
        indices: bytemuck::pod_collect_to_vec(lists[2]),
    })
}

fn face_number(kind: &FaceKind) -> u8 {
    match kind {
        FaceKind::Flat => 0,
        FaceKind::Round => 1,
        FaceKind::Other => 2,
    }
}

fn face_of(number: u8) -> FaceKind {
    match number {
        0 => FaceKind::Flat,
        1 => FaceKind::Round,
        _ => FaceKind::Other,
    }
}

fn edge_number(kind: &EdgeKind) -> u8 {
    match kind {
        EdgeKind::Straight => 0,
        EdgeKind::Circular => 1,
        EdgeKind::Other => 2,
    }
}

fn edge_of(number: u8) -> EdgeKind {
    match number {
        0 => EdgeKind::Straight,
        1 => EdgeKind::Circular,
        _ => EdgeKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(x: f64) -> NamedShape {
        let base = cad_occt::Shape::plane_face([0.0; 3], [0.0, 0.0, 1.0], x).unwrap();
        let solid = cad_occt::prism(&base, [0.0, 0.0, 3.0], &Cancel::new()).unwrap();
        NamedShape::roots(7, solid.shape).unwrap()
    }

    /// What is read back is what was made, for one entry of several bodies
    /// and for a second request; a body changed is another entry's.
    #[test]
    fn a_mesh_read_back_is_the_one_made() {
        let (a, b) = (block(1.0), block(5.0));
        let made: Vec<SharedMesh> = mesh_bodies(&[&a, &b], 0.05, &Cancel::default())
            .into_iter()
            .map(|m| SharedMesh::of(m.unwrap()))
            .collect();
        let bytes = written(&made.iter().collect::<Vec<_>>());
        assert_eq!(read(&bytes, &[&a, &b]).unwrap(), made);
        assert!(read(&bytes, &[&a]).is_none(), "of other shapes");
        let mut damaged = bytes.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(read(&damaged, &[&a, &b]).is_none(), "damaged");
        assert!(
            read(&bytes[..bytes.len() - 9], &[&a, &b]).is_none(),
            "part of it is missing"
        );
        let name = |s: &NamedShape, f: f64| name_of(s, f.into(), 1).unwrap().0;
        assert_eq!(name(&a, 0.05), name(&block(1.0), 0.05));
        assert_ne!(name(&a, 0.05), name(&b, 0.05));
        assert_ne!(name(&a, 0.05), name(&a, 0.1), "another fineness");
    }
}
