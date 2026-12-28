//! # cad-protocol
//!
//! The contract between the application and its engine process (the app's
//! engine, `cad-engine`; the mock kernel stands in for it). **Change this
//! crate, the engine and the mock together.**
//!
//! Layers:
//! - [`framing`]: length-prefixed frames carrying a JSON header plus binary
//!   attachments (meshes, sketch geometry arrays).
//! - [`envelope`]: the JSON header: request / response / error / event.
//! - [`methods`]: typed params and results per method, named `area.verb`.
//! - [`evaluate`]: Measure's distances and Mass Properties.
//! - [`geometry`]: a part's geometry as numbers, for the geometry tests, and
//!   how two of them compare.
//! - [`assembly`]: assemblies, components and mates.
//! - [`sketch`]: sketch geometry and constraint types (mirrors Sketcher).
//! - [`attachments`]: decoding of typed binary attachments into vectors.

pub mod assembly;
pub mod attachments;
pub mod envelope;
pub mod evaluate;
pub mod framing;
pub mod geometry;
pub mod interface;
pub mod merge;
pub mod methods;
pub mod sketch;

/// Bumped on every incompatible change. The
/// kernel reports its version in the ready sentinel and in `kernel.hello`;
/// the client refuses a mismatch. 2 now: the part,
/// feature kinds renamed, unused methods and events removed.
/// 3 now: a feature is asked for and answered as its
/// tool's call alone, the per-feature specs gone;
/// FreeCAD's kernel, frozen at 2, is refused. 4 since then too: a mate is
/// asked for as its tool's call (`assembly.mate_create`, `mate_update`), its
/// `MateSpec` gone, and answered with a verdict per entity. 5 since
/// `doc.dump`, `doc.adopt` and `doc.save`'s
/// `view`, which only FreeCAD's engine used, gone with it.
pub const PROTOCOL_VERSION: u32 = 5;

/// Line the kernel prints on its original stdout once, right before switching
/// that pipe to binary framing. Everything before it is FreeCAD's banner and
/// is discarded. Format: `CAD_KERNEL_READY <protocol_version>`.
pub const READY_SENTINEL: &str = "CAD_KERNEL_READY";

pub use envelope::{AttachmentMeta, DType, Envelope, ErrorCode, RpcError};
pub use framing::{Frame, read_frame, write_frame};
