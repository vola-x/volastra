//! Setting the PDM's server up in a cloud account: what the app's Set Up on
//! DigitalOcean… does, without GPUI.
//!
//! - [`choices`]: what the user picks in the steps Token, Where and You,
//!   what it costs (one table, its source and the day it was read), and the
//!   token's scopes for those choices.
//! - [`plan`]: the choices made into an ordered list of steps.
//! - [`first_boot`]: the script the server runs as it first starts, which
//!   asks the image for its own compose and `.env` (`compose`, `init`), so
//!   the app never holds a copy of either.
//! - [`cloud`]: a cloud behind a trait, DigitalOcean's ([`digitalocean`]) or a
//!   recorded one for the harness ([`cloud::Recorded`]).
//! - [`run`]: the plan run against a cloud, each step done only once, what
//!   it made kept, so a retry never makes a second server.
//! - [`delete`]: what a run made deleted again, and nothing else.
//! - [`spaces`]: a Spaces bucket made, emptied and deleted over S3, which
//!   DigitalOcean's API lacks.
//! - [`here`]: the same compose on this computer, in whichever
//!   Docker-compatible engine is installed (Set Up on This Computer).
//! - [`engine`]: how that engine is started, and what lets an account it
//!   refused use it.
//!
//! The admin's password is never in the plan or the first-boot data: it
//! goes to the new server alone, over TLS, as Set Up on This Computer
//! sends it (`/v1/setup` with the setup secret made here).

pub mod choices;
pub mod cloud;
pub mod delete;
pub mod digitalocean;
pub mod engine;
pub mod first_boot;
pub mod here;
pub mod plan;
pub mod run;
pub mod spaces;

pub use choices::{Address, Choices, Database, Files, REGIONS, Region};
pub use cloud::{Cloud, CloudError, Heard, Made, Pointed, Record, Recorded};
pub use delete::{Deletion, Thing};
pub use plan::{Part, Step, StepKind, plan, plan_here};
pub use run::{Build, StepState};
