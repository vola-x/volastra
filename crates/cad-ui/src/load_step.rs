//! What a part or assembly opening is doing, for the Loading card's second
//! line (an open that takes seconds without a rebuild said only "Loading").
//! The job that fetches the first meshes runs off the UI thread and sets it
//! as it goes; the card reads it each frame its spinner turns.

use cad_words::ui::load_step as words;
use std::sync::{Arc, Mutex, PoisonError};

/// The step, shared between the job and the card.
#[derive(Clone, Debug, Default)]
pub struct LoadStep(Arc<Mutex<String>>);

impl LoadStep {
    pub fn set(&self, step: impl Into<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = step.into();
    }

    /// The step, or none before the job has said one.
    pub fn get(&self) -> Option<String> {
        let s = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        (!s.is_empty()).then(|| s.clone())
    }
}

/// An assembly's parts being meshed: "Meshing 15 parts". Not counted one
/// by one: the engine meshes them all together on the first part's request, and the others' answers come at once after it.
pub fn meshing_parts(n: usize) -> String {
    words::meshing_n_parts(&n).to_string()
}
