//! STEP: a file read through OCCT's XCAF
//! straight into what an Import makes bodies of, and a part's bodies
//! written a product each (`cpp/step.cpp`).
//!
//! Reading gives the file's placed products ([`StepLeaf`]: a product at
//! one of its placements, every assembly placement above it applied), in
//! the file's order, each with the names the file gives it (its product's,
//! its placement's, the assemblies it is in) and split into what makes a
//! body each ([`StepPiece`]: a solid, a closed shell made a solid, an open
//! shell, a surface model, its loose faces together), each solid and
//! surface model with the file's own name for it where it has one: from one read of the file. Naming the bodies from these is the feature library's
//! (`cad_features::step`).
//!
//! Both say how far they are (a callback, from the caller's thread, while
//! OCCT works on another) and stop on the task's [`Cancel`], the parse of
//! the file included. Every setting is the call's own, never OCCT's
//! process-wide statics; writes take a lock.

use crate::step_ffi::ffi as sys;
use crate::{Cancel, Matrix, OcctError, Result, Shape, failed};

// SAFETY: a read is shapes and names nothing writes into once
// `read_step` returns; its methods only read them.
unsafe impl Send for sys::StepRead {}
unsafe impl Sync for sys::StepRead {}
// SAFETY: a writer's document is its own (never in OCCT's application
// session), used by one thread at a time through `&mut`.
unsafe impl Send for sys::StepWriter {}
// SAFETY: an atomic fraction.
unsafe impl Send for sys::StepProgress {}
unsafe impl Sync for sys::StepProgress {}

/// How near the edges of loose faces and open shells must be to be sewn
/// (mm): a STEP file's surfaces meet within its own tolerance, often
/// 0.01 mm (the kernel's `SEW_TOLERANCE`).
pub const SEW_TOLERANCE: f64 = 0.01;

/// How a file is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadOptions {
    /// The parts the file hides are read too.
    pub hidden: bool,
    /// Loose faces and open shells sewn where their edges meet
    /// ([`SEW_TOLERANCE`]), what closes made a solid.
    pub sew: bool,
}

impl Default for ReadOptions {
    fn default() -> Self {
        ReadOptions {
            hidden: true,
            sew: false,
        }
    }
}

/// What a body of the file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PieceKind {
    Solid,
    Surface,
}

/// One body of a placed product.
#[derive(Clone, Debug)]
pub struct StepPiece {
    pub kind: PieceKind,
    /// The file's own name for the solid or surface model it came from
    /// (a representation item's), trimmed; empty where it gives none.
    pub name: String,
    /// Placed.
    pub shape: Shape,
}

/// A placed product of the file.
#[derive(Clone, Debug)]
pub struct StepLeaf {
    /// Its product's name, trimmed; empty where the file gives none.
    pub product: String,
    /// Its placement's name, else its product's.
    pub instance: String,
    /// The names of the assemblies it is in, nearest first (each a
    /// placement's name, else its product's).
    pub within: Vec<String>,
    /// All of it, placed.
    pub shape: Shape,
    /// Its bodies, in the file's order.
    pub pieces: Vec<StepPiece>,
    /// How many loose faces it has (one surface body together).
    pub faces: u32,
    /// The file's names of its solids and surface models (STEP's
    /// representation items that make bodies), in the file's order, empty
    /// for one it names nothing.
    pub items: Vec<String>,
}

/// A file as read.
#[derive(Clone, Debug, Default)]
pub struct StepFile {
    pub leaves: Vec<StepLeaf>,
    /// What makes no body: curves (wires and edges) and points.
    pub curves: u32,
    pub points: u32,
}

/// How often a running read or write is asked how far it is.
const POLL: std::time::Duration = std::time::Duration::from_millis(15);

/// Runs `work` on a thread of its own while this one tells `progress`
/// how far OCCT says it is, every [`POLL`], and when it changed.
fn watched<T: Send>(
    work: impl FnOnce(&sys::StepProgress) -> T + Send,
    progress: Option<&mut dyn FnMut(f64)>,
) -> T {
    let shared = sys::new_step_progress();
    let at = shared
        .as_ref()
        .expect("a progress is always made (make_shared)");
    let Some(progress) = progress else {
        return work(at);
    };
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| work(at));
        let mut last = -1.0;
        while !worker.is_finished() {
            let f = at.fraction();
            if f > last {
                last = f;
                progress(f);
            }
            std::thread::sleep(POLL);
        }
        let f = at.fraction();
        if f > last {
            progress(f);
        }
        match worker.join() {
            Ok(v) => v,
            Err(p) => std::panic::resume_unwind(p),
        }
    })
}

/// Reads a STEP file's bytes: its placed products and their bodies, in
/// millimetres whatever the file's unit. `progress` hears how far the
/// read is (0 to 1); `cancel` stops it, the parse too.
pub fn read_step(
    bytes: &[u8],
    options: ReadOptions,
    cancel: &Cancel,
    progress: Option<&mut dyn FnMut(f64)>,
) -> Result<StepFile> {
    let opts = sys::StepOptions {
        hidden: options.hidden,
        sew: options.sew,
        sew_tolerance: SEW_TOLERANCE,
    };
    let flag = cancel.raw();
    let read = watched(
        |at| sys::read_step(bytes, &opts, flag, at).map_err(failed),
        progress,
    );
    let read = match read {
        Err(_) if cancel.is_cancelled() => return Err(OcctError::Cancelled),
        other => other?,
    };
    let r = read
        .as_ref()
        .ok_or_else(|| OcctError::Failed("the file read to nothing".into()))?;
    let mut leaves = Vec::with_capacity(r.leaf_count() as usize);
    for i in 0..r.leaf_count() {
        let info = r.leaf(i).map_err(failed)?;
        let mut pieces = Vec::with_capacity(info.pieces as usize);
        for k in 0..info.pieces {
            let p = r.piece(i, k).map_err(failed)?;
            pieces.push(StepPiece {
                kind: if p.kind == 0 {
                    PieceKind::Solid
                } else {
                    PieceKind::Surface
                },
                name: p.name,
                shape: Shape::wrap(r.piece_shape(i, k).map_err(failed)?),
            });
        }
        leaves.push(StepLeaf {
            product: info.product,
            instance: info.instance,
            within: if info.within.is_empty() {
                vec![]
            } else {
                info.within.split('\n').map(str::to_owned).collect()
            },
            shape: Shape::wrap(r.leaf_shape(i).map_err(failed)?),
            pieces,
            faces: info.faces,
            items: info.items,
        });
    }
    Ok(StepFile {
        leaves,
        curves: r.curves_left(),
        points: r.points_left(),
    })
}

/// A shape's solids, in map order (`Solid1`, `Solid2`...).
pub fn solids_of(shape: &Shape) -> Result<Vec<Shape>> {
    (1..=shape.solids())
        .map(|i| {
            sys::nth_solid(shape.raw(), i)
                .map(Shape::wrap)
                .map_err(failed)
        })
        .collect()
}

/// A STEP file being made: products, each a shape, and assemblies of them
/// placed; written as AP214 in millimetres, every product and placement
/// named.
pub struct StepWriter(cxx::UniquePtr<sys::StepWriter>);

impl StepWriter {
    pub fn new() -> Result<StepWriter> {
        sys::new_step_writer().map(StepWriter).map_err(failed)
    }

    fn pin(&mut self) -> std::pin::Pin<&mut sys::StepWriter> {
        self.0.as_mut().expect("a writer always holds its document")
    }

    /// A product of `shape`, named `name`: its index. Where the shape
    /// stands (its location) goes into each of its placements.
    pub fn add_part(&mut self, name: &str, shape: &Shape) -> Result<usize> {
        self.pin()
            .add_part(name, shape.raw())
            .map(|i| i as usize)
            .map_err(failed)
    }

    /// An assembly named `name`, empty: its index.
    pub fn add_assembly(&mut self, name: &str) -> Result<usize> {
        self.pin()
            .add_assembly(name)
            .map(|i| i as usize)
            .map_err(failed)
    }

    /// Places product or assembly `child` in assembly `assembly` by
    /// `location`, the placement named `instance`.
    pub fn add_component(
        &mut self,
        assembly: usize,
        child: usize,
        instance: &str,
        location: Matrix,
    ) -> Result<()> {
        let a =
            i32::try_from(assembly).map_err(|_| OcctError::Failed("no such assembly".into()))?;
        let c = i32::try_from(child).map_err(|_| OcctError::Failed("no such product".into()))?;
        self.pin()
            .add_component(a, c, instance, location)
            .map_err(failed)
    }

    /// Product `product` (a part's index from [`StepWriter::add_part`])
    /// coloured `rgb` (sRGB): its faces' colour, which the file then
    /// carries as STEP colours. A file whose products have none carries
    /// none.
    pub fn set_colour(&mut self, product: usize, rgb: [u8; 3]) -> Result<()> {
        let p = i32::try_from(product).map_err(|_| OcctError::Failed("no such product".into()))?;
        self.pin().set_colour(p, rgb).map_err(failed)
    }

    /// The file's bytes, its header naming `system` as the program that made
    /// it. `progress` hears how far it is; `cancel` stops it.
    pub fn write(
        &mut self,
        system: &str,
        cancel: &Cancel,
        progress: Option<&mut dyn FnMut(f64)>,
    ) -> Result<Vec<u8>> {
        let flag = cancel.raw();
        let writer = self.pin();
        // the writer moves to the thread that writes and back
        struct Pinned<'a>(std::pin::Pin<&'a mut sys::StepWriter>);
        // SAFETY: the writer's document is its own, and only that thread
        // touches it until the write returns (`watched` joins it).
        unsafe impl Send for Pinned<'_> {}
        let pinned = Pinned(writer);
        let bytes = watched(
            move |at| {
                let p = pinned;
                p.0.write(system, flag, at).map_err(failed)
            },
            progress,
        );
        match bytes {
            Err(_) if cancel.is_cancelled() => Err(OcctError::Cancelled),
            Err(e) => Err(e),
            Ok(v) => Ok(v.as_slice().to_vec()),
        }
    }
}
