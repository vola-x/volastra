//! # cad-script
//!
//! Scripting: a program on this
//! computer, a person's own or an AI agent, drives the app by asking it to
//! do what a person does in it, in parts, assemblies and drawings.
//!
//! - [`message`]: a request and its answer, a line of JSON each.
//! - [`socket`]: where the app listens (a socket of its own, this user's
//!   alone, never a network port), and how a program
//!   finds it.
//! - [`actions`]: everything that can be asked, as a table: the command
//!   line's help, the reference and the skill an agent loads come from it,
//!   so none can say what the app does not do.
//! - [`drawing`]: what of it is asked of a drawing.
//! - [`sketch`]: a sketch drawn by shapes, relations and dimensions with
//!   names, as the engine's operations.
//! - [`elements`]: which of a model's faces, edges and vertices are meant,
//!   by what they are and where.
//! - [`algo`]: an algorithmic part: how its script is written, and every
//!   function it has.
//! - [`guide`]: what the table cannot say (how a sketch is drawn, how things
//!   are picked), and the skill an agent loads.
//! - [`lay`]: what there is, laid out in a few words to be read.
//! - [`reference`]: the reference, as text.
//! - [`show_me`]: a plan of steps shown to the user in the view (Show Me
//!   How), read and checked.
//! - [`tools`]: what each feature tool is for, with an example, and what
//!   there is no tool for.
//! - [`search`]: what there is by words, the best first.
//! - [`cli`]: the command line, which the app's own executable is too.
//!
//! What an action does is the app's (`cad-ui`'s `app_script`): every
//! change is a command there, as a click's is. The names asked
//! by are a third party's to build on, so no product's name is in them, and
//! [`API`] says which they are; the engine's protocol behind them moves on
//! its own.
//!
//! Rules for this crate: no GPUI, no engine's names.

pub mod actions;
pub mod agent;
pub mod algo;
pub mod cli;
pub mod drawing;
pub mod elements;
pub mod guide;
pub mod lay;
pub mod message;
pub mod query;
pub mod reference;
pub mod search;
pub mod show_me;
pub mod sketch;
pub mod socket;
pub mod tools;

pub use message::{Answer, Request};

/// Which actions and messages these are: raised when one goes, is renamed or
/// means something else, so a script can tell.
pub const API: u32 = 1;

/// Where a program finds the app, when it is told (a terminal's shell is):
/// the socket's path. Code names, as every variable's.
pub const SOCKET_VAR: &str = "CAD_SOCKET";
/// The command line's whole path, for a shell whose PATH has none of it.
pub const CLI_VAR: &str = "CAD_CLI";
/// The terminal a program was started in: what it asks without naming a
/// document is of the document that terminal was opened for.
pub const TERMINAL_VAR: &str = "CAD_TERMINAL";
