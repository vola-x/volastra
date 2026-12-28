//! # cad-kernel
//!
//! Everything the application needs to talk to the engine, the app's own
//! (`cad-engine`), running in a child process.
//!
//! - [`launcher`]: find the engine, spawn it, synchronise on the ready
//!   sentinel.
//! - [`transport`]: frame reader/writer over any `Read`/`Write` pair.
//! - [`client`]: [`KernelClient`], the request/response multiplexer. One
//!   background thread reads frames; callers get futures.
//! - [`api`]: typed wrappers (`client.doc_open(..)`, `client.sketch_apply(..)`).
//! - [`meshes`]: the meshes the engine sent, kept by key, so a part's
//!   tessellation brings only the bodies that changed.
//! - [`showcase`]: the showcase part, every supported feature in one part.
//! - [`mock`]: an in-process fake kernel speaking the same protocol, for
//!   tests and for running the UI without the engine.
//! - [`written`]: why a file could not be written, in the app's words, as
//!   the engine's adapter says it.
//!
//! Runtime-agnostic: no tokio. Futures returned here are plain
//! `futures::channel::oneshot` receivers and can be awaited from GPUI's
//! executor or `futures::executor::block_on`.

pub mod api;
mod assembly_api;
pub mod client;
pub mod error;
mod evaluate_api;
pub mod launcher;
pub mod meshes;
pub mod mock;
mod mock_configurations;
mod mock_delete_body;
mod mock_drawing;
mod mock_evaluate;
mod mock_free;
mod mock_meshes;
mod mock_variables;
pub mod showcase;
pub mod transport;
pub mod written;

pub use assembly_api::MateAsk;
pub use client::{KernelClient, KernelMessage, Reply};
pub use error::KernelError;
pub use launcher::{EngineLocator, KernelLauncher, Output, SpawnedKernel, StartFailure};
