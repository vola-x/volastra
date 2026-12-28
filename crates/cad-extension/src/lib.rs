//! # cad-extension
//!
//! The extension host. An extension is its
//! own process speaking a message protocol over stdio, framed as the
//! kernel's; it describes what it shows as data (protocol 2: a tree of its
//! things, the selection's settings, a right pane, command-bar tabs,
//! viewport layers), and the app draws them with its own controls. Every
//! action is a command. It reads the part and never changes it.
//!
//! This crate knows extensions, not what any one of them does: nothing
//! here knows what a flow study is.
//!
//! - [`manifest`]: `extension.json`: id, program, what it adds.
//! - [`discovery`]: the manifests under the `extensions/` folders.
//! - [`protocol`]: method names and message types, the view (its tree,
//!   panels, bar) and its controls, layers.
//! - [`connection`]: a two-way framed connection (requests both ways).
//! - [`process`]: starting a process, its ready line, hello, stderr.
//! - [`host`]: every known extension's status; start, poll, restart.
//! - [`geometry`]: the part's mesh handed out, layers decoded.
//! - [`motion`]: motion layers (the part posed along time or speed),
//!   decoded and sampled; the host plays them.
//!
//! GPUI-free; the app's glue is `cad-ui::extension_state`.

pub mod connection;
pub mod discovery;
pub mod geometry;
pub mod host;
pub mod manifest;
pub mod motion;
pub mod process;
pub mod protocol;

pub use connection::{CallError, Connection, Incoming, Outgoing, Reply};
pub use host::{Host, HostEvent, Status};
pub use manifest::Manifest;
pub use process::{ExtensionProcess, StartError, StartOptions};
