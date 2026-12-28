//! A named shape's topology (`Shape::describe`), worked out at once where
//! the shape is made, or the first time it is read where the shape comes
//! back from a file.
//!
//! Opening a part reads every feature's result from its file
//! (`cad-engine`'s `files.rs`), and describing them all was most of
//! an opened part's time: each edge's length integrated, each face's
//! parameter bounds and box, for every result of every feature, though only
//! the bodies at the bar are drawn and an edit reads only what it builds
//! from (seconds on a big part, every core busy). A shape read back is described when first read instead, to
//! the same topology: the bridge never writes into a shape it was given
//! (`cad_occt::Shape`), so describing it later describes the same
//! shape. Its element counts are checked as it is read, so a file whose
//! ids do not fit its shapes is still refused as it opens.

use cad_occt::{Shape, Topology};
use std::sync::{Arc, OnceLock};

/// A shape's topology, now or when first read. Derefs to the shared
/// `Arc<Topology>`, so `.clone()` of it is the topology's `Arc` as it was
/// before topology could wait, and its fields read through it; it is not
/// `Clone` itself, so that stays so ([`Described::share`] shares it, still
/// waiting). `cad-engine`'s `drawings.rs` takes the `Arc` by
/// `.clone()`, and its kept projections are keyed by that file's bytes
/// (`projector`): a change there makes every drawing project again.
pub struct Described(Arc<Inner>);

enum Inner {
    Now(Arc<Topology>),
    Later {
        shape: Shape,
        topology: OnceLock<Arc<Topology>>,
    },
}

impl Described {
    /// Topology already worked out.
    pub fn now(topology: Arc<Topology>) -> Described {
        Described(Arc::new(Inner::Now(topology)))
    }

    /// `shape`'s, worked out when first read. Only for a shape that was
    /// described before (a file's, whose counts the caller has checked):
    /// describing it cannot fail then but for OCCT failing on a shape it
    /// read, which panics the request that reads it.
    pub fn later(shape: Shape) -> Described {
        Described(Arc::new(Inner::Later {
            shape,
            topology: OnceLock::new(),
        }))
    }

    /// The same topology, still waiting if it waits: described once
    /// whichever reads it.
    pub fn share(&self) -> Described {
        Described(self.0.clone())
    }

    /// Whether it has been worked out (a test's question).
    pub fn is_ready(&self) -> bool {
        match &*self.0 {
            Inner::Now(_) => true,
            Inner::Later { topology, .. } => topology.get().is_some(),
        }
    }
}

impl std::ops::Deref for Described {
    type Target = Arc<Topology>;

    fn deref(&self) -> &Arc<Topology> {
        match &*self.0 {
            Inner::Now(t) => t,
            Inner::Later { shape, topology } => topology.get_or_init(|| {
                Arc::new(
                    shape
                        .describe()
                        .expect("a shape described before describes again"),
                )
            }),
        }
    }
}

impl From<Arc<Topology>> for Described {
    fn from(t: Arc<Topology>) -> Described {
        Described::now(t)
    }
}
