//! Snapshots for readers on other threads: the document actor publishes
//! the state after each request; a save, a mesh or a measure takes the
//! one published and reads it while edits go on (one writer, many
//! readers). What a reader holds never changes under it.

use std::sync::{Arc, RwLock};

/// The latest state published, for readers to take.
#[derive(Debug)]
pub struct Published<T> {
    cell: RwLock<Arc<T>>,
}

impl<T> Published<T> {
    pub fn new(value: Arc<T>) -> Self {
        Published {
            cell: RwLock::new(value),
        }
    }

    /// Makes `value` the state readers take from now on.
    pub fn publish(&self, value: Arc<T>) {
        let mut w = self.cell.write().unwrap_or_else(|e| e.into_inner());
        *w = value;
    }

    /// The state published last: a pointer copied under a lock held for
    /// no more than that.
    pub fn load(&self) -> Arc<T> {
        self.cell.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
