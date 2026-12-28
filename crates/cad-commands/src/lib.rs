//! # cad-commands
//!
//! Every user action is a named command: `sketch.line`,
//! `feature.extrude`, `view.fit`. Toolbars, menus, the command palette, key
//! bindings and the scripting/test harness all invoke the same registry, so
//! there is exactly one code path per action and all of them are testable
//! without a window.
//!
//! This crate holds the vocabulary and the plumbing; it does not execute
//! anything. Execution lives in the app, which owns the kernel and the
//! document state, through the [`CommandHandler`] trait.

pub mod builtin;
pub mod command;
pub mod keymap;
pub mod palette;
pub mod registry;

pub use command::{
    ALGO_MODEL, ALGO_RUNNING, Category, CommandContext, CommandHandler, CommandId, CommandSpec,
    DrawingTool, FEATURE_TOOL, FREE_MODEL, FREE_TOOL, LOOK_SELECTED, TRANSFORM_TOOL, When,
    key_contexts,
};
pub use keymap::{Clash, Keymap, KeymapError};
pub use palette::{PaletteMatch, search};
pub use registry::CommandRegistry;
