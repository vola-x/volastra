//! Drawing views' lines from the part's mesh, worked out off the UI
//! thread: `cad_drawing::quick` on a thread of its
//! own for each part's batch of views, each view on a thread of its own
//! within it. Nothing wakes the window for them: while any is out, the
//! ticker polls at frame rate (`AppState::documents_animating`).

use crate::drawing_edit::{DrawingId, ProjKey};
use cad_drawing::quick::MeshModel;
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::drawing::{ProjectResult, ViewFrame};
use std::sync::Arc;

/// One view's lines to work out: its key, the model generation they are
/// of, and the raster's size.
pub(crate) struct Job {
    pub key: ProjKey,
    pub generation: u64,
    pub frame: ViewFrame,
    pub pixels: u32,
}

/// A batch's lines, back.
pub(crate) struct Done {
    pub drawing: DrawingId,
    pub lines: Vec<(ProjKey, u64, u32, ProjectResult)>,
    /// What could not be worked out (the mesh broke the code): left to
    /// the engine's.
    pub failed: Vec<(ProjKey, u64)>,
    /// How long the batch took, its thread's clock.
    pub took: std::time::Duration,
}

pub(crate) struct QuickWorker {
    tx: crossbeam_channel::Sender<Done>,
    rx: crossbeam_channel::Receiver<Done>,
    in_flight: usize,
}

impl Default for QuickWorker {
    fn default() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            tx,
            rx,
            in_flight: 0,
        }
    }
}

impl QuickWorker {
    /// Works out `jobs`' lines from `shape` on threads of their own.
    pub fn submit(&mut self, drawing: DrawingId, shape: Arc<TessellatedShape>, jobs: Vec<Job>) {
        if jobs.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let keys: Vec<(ProjKey, u64)> =
            jobs.iter().map(|j| (j.key.clone(), j.generation)).collect();
        let unsent = keys.clone();
        let spawned = std::thread::Builder::new()
            .name("cad-quick-views".into())
            .spawn(move || {
                let start = std::time::Instant::now();
                let work = std::panic::AssertUnwindSafe(|| {
                    let model = MeshModel::new(&shape);
                    std::thread::scope(|s| {
                        let model = &model;
                        let views: Vec<_> = jobs
                            .into_iter()
                            .map(|j| {
                                s.spawn(move || {
                                    let r = model.project(&j.frame, j.pixels);
                                    (j.key, j.generation, j.pixels, r)
                                })
                            })
                            .collect();
                        views
                            .into_iter()
                            .map(|v| v.join())
                            .collect::<Result<Vec<_>, _>>()
                    })
                });
                let done = match std::panic::catch_unwind(work) {
                    Ok(Ok(lines)) => Done {
                        drawing,
                        lines,
                        failed: Vec::new(),
                        took: start.elapsed(),
                    },
                    _ => {
                        log::warn!("quick views: the part's mesh could not be drawn from");
                        Done {
                            drawing,
                            lines: Vec::new(),
                            failed: keys,
                            took: start.elapsed(),
                        }
                    }
                };
                let _ = tx.send(done);
            });
        self.in_flight += 1;
        if spawned.is_err() {
            // no thread: the views wait for the engine's lines
            let _ = self.tx.send(Done {
                drawing,
                lines: Vec::new(),
                failed: unsent,
                took: std::time::Duration::ZERO,
            });
        }
    }

    /// The batches back since last asked.
    pub fn drain(&mut self) -> Vec<Done> {
        let mut out = Vec::new();
        while let Ok(done) = self.rx.try_recv() {
            self.in_flight = self.in_flight.saturating_sub(1);
            out.push(done);
        }
        out
    }

    /// Some batch is still being worked out.
    pub fn busy(&self) -> bool {
        self.in_flight > 0
    }
}
