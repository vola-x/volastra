//! # cad-model
//!
//! The app's document model, redesigned rather than ported from FreeCAD's App: the
//! machinery, generic over what the objects are ([`Data`]: the feature
//! library's typed fields, `cad-features`), knowing nothing of OCCT.
//!
//! - **Objects in an arena** ([`Document`]): lasting ids, values behind
//!   `Arc`, chunks shared between copies, so a [`Snapshot`] taken for a
//!   save or a mesh costs a pointer per 64 objects and stays as it was
//!   while edits go on ([`Published`]).
//! - **Typed fields** generic over the feature library, a small attribute
//!   map ([`Attrs`]) for what the app tags, fields bound to the
//!   document's variables ([`Bindings`], [`Variables`]: `cad_core::
//!   expr`, never a spreadsheet).
//! - **One [`Link`] type** with its [`Scope`] (local, global, hidden) and
//!   references to other documents' published results ([`External`]); the
//!   dependency graph and every in-list ([`Document::users`]) derived from
//!   the links, never kept by hand.
//! - **Transactions and an undo log of typed changes** ([`Model`]): steps
//!   named and counted, values shared and counted once against a memory
//!   budget, no cap of steps; edit sessions with savepoints; what shows
//!   changed outside the history.
//! - **The journal** ([`journal`]): the log written as it goes; a save
//!   plus its journal recovers the same document, history and all.
//! - **The rebuild** ([`rebuild()`], [`run`]): fingerprints make "out of
//!   date" exact; a DAG on the thread pool, each object as soon as its
//!   inputs are; a failure skipped visibly, what used it built on what it
//!   passes on, never its stale result; a suppressed object left out,
//!   what does not build without it suppressed with it ([`Suppressed`]);
//!   a cancel token per task;
//!   progress; results back from the cache on undo.
//! - **The timeline and its rollback bar** ([`Model::move_objects`],
//!   [`Model::set_tip`]); bodies are the feature library's results, folded
//!   along the timeline.
//! - **Properties**: metadata kept with the variables,
//!   a configuration's own values beside its variables' texts, built
//!   into nothing ([`ComesTo`]).
//! - **Options** ([`Options`]) instead of FreeCAD's preference keys.
//!
//! ## Licence
//!
//! LGPL-2.1-or-later. Copyright (C) 2026 The Volastra authors.
//!
//! Parts are ported from FreeCAD (its `src/App`) and changed since. FreeCAD's code in them is
//! copyright (c) Juergen Riegel, Werner Mayer, Victor Titov (DeepSOIC), Nathan Miller,
//! Jan Rheinländer, Zheng Lei (realthunder), Uwe Stöhr, Eivind Kvedalen, the FreeCAD
//! Project Association and FreeCAD's other authors.

mod arena;
mod body_numbers;
mod configurations;
mod document;
mod history;
pub mod journal;
mod link;
mod object;
mod options;
mod properties;
mod rebuild;
mod snapshot;
mod timeline;
mod variables;

pub use body_numbers::{BodyNames, BodyNumbers, BodyText, NamedBody};
pub use cad_core::properties::ComesTo;
pub use configurations::{
    Configuration, ConfigurationError, ConfigurationId, Configurations, DEFAULT_NAME,
};
pub use document::{Changed, Document, MAX_ID, Snapshot};
pub use history::{
    BUDGET, Change, History, HistoryError, Model, Outside, Record, Redo, ReplayError, Savepoint,
    Step,
};
pub use link::{External, Link, Scope, Target, User};
pub use object::{
    Attrs, Bindings, BoundCause, BoundFailure, Data, Object, ObjectId, WrittenAs, ids_written_as,
};
pub use options::Options;
pub use rebuild::{
    BuildError, Builder, Built, Inputs, KEEP_GONE, Progress, RebuildReport, Refused, Results, Run,
    Suppressed, Timings, Was, Watched, out_of_date, passed_on, rebuild, run, wanted,
};
pub use snapshot::Published;
pub use variables::{
    Followed, Memo, Variable, VariableError, Variables, does_not_fit, has_no_value, listed,
    no_value,
};
