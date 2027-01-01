//! The choices made into an ordered list of steps.

use crate::choices::{Choices, Database, Files};
use cad_words::Text;
use cad_words::pdm_cloud::plan as words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// The managed database, first: it takes longest, and its connection
    /// string goes into the server's first-boot data.
    Database,
    /// The Spaces bucket and a key for it alone.
    Bucket,
    /// An IP address reserved in the region before the server, so the
    /// first-boot data can name it (an IP address alone needs it there).
    Address,
    /// The Droplet, the IP assigned to it, and a firewall that lets in the
    /// web's ports alone.
    Server,
    /// Caddy answering on the IP: the compose is up.
    Install,
    /// The domain resolving to the IP: added where its DNS is in the account,
    /// else by the user, while the server is made.
    Dns,
    /// The address answering over https with a certificate this computer
    /// trusts.
    Certificate,
    /// The organisation and its first admin, over TLS with the setup
    /// secret (the app's own call, as Set Up on This Computer makes it).
    Account,
    /// This computer signed in to the new server.
    SignIn,
    /// On this computer (`here`): the server's image and the others the
    /// compose runs, downloaded, and the install written.
    Download,
    /// On this computer: the compose started and the server answering.
    Start,
}

/// A part of the step under way, for the app to show what it is doing now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Create the server: DigitalOcean asked for it, then starting it, the
    /// address put on it, and the firewall made.
    Create,
    Start,
    Attach,
    Firewall,
    /// Install: the new server has not said anything yet.
    StartUp,
    /// Its images downloaded, `done` of `of`; `of` 0 while it is not known.
    Download {
        done: u8,
        of: u8,
    },
    /// Its own Postgres.
    Database,
    /// Imbrex's server.
    Program,
    /// Installed, and waiting for the domain to point at it before Caddy asks
    /// for a certificate: an ask that fails makes the next wait longer.
    Name,
}

impl Part {
    /// The parts of `kind` for `c`, in the order they run.
    pub fn all(kind: StepKind, c: &Choices) -> Vec<Part> {
        match kind {
            StepKind::Server => vec![Part::Create, Part::Start, Part::Attach, Part::Firewall],
            StepKind::Install => {
                let mut v = vec![Part::StartUp, Part::Download { done: 0, of: 0 }];
                if c.database == Database::Server {
                    v.push(Part::Database);
                }
                v.push(Part::Program);
                v
            }
            _ => Vec::new(),
        }
    }

    /// Whether it is the same part, however far it is.
    pub fn same(self, other: Part) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    pub title: Text,
}

/// The steps for `c`, in the order they run.
pub fn plan(c: &Choices) -> Vec<Step> {
    let step = |kind, title: Text| Step { kind, title };
    let mut s = Vec::new();
    if c.database == Database::Managed {
        s.push(step(
            StepKind::Database,
            words::CREATE_THE_MANAGED_DATABASE.into(),
        ));
    }
    if c.files == Files::Spaces {
        s.push(step(
            StepKind::Bucket,
            words::CREATE_THE_SPACES_BUCKET.into(),
        ));
    }
    s.push(step(
        StepKind::Address,
        words::RESERVE_THE_SERVERS_ADDRESS.into(),
    ));
    if c.domain().is_some() {
        s.push(step(StepKind::Dns, words::ADD_THE_DNS_RECORD.into()));
    }
    s.push(step(
        StepKind::Server,
        words::create_the_server_in(c.region.name),
    ));
    s.push(step(StepKind::Install, words::INSTALL_IMBREX.into()));
    s.push(step(StepKind::Certificate, words::GET_A_CERTIFICATE.into()));
    s.push(step(StepKind::Account, words::CREATE_YOUR_ACCOUNT.into()));
    s.push(step(StepKind::SignIn, words::SIGN_IN_THIS_COMPUTER.into()));
    s
}

/// The steps of Set Up on This Computer (`here`).
pub fn plan_here() -> Vec<Step> {
    let step = |kind, title: Text| Step { kind, title };
    vec![
        step(StepKind::Download, words::DOWNLOAD_IMBREX.into()),
        step(StepKind::Start, words::START_THE_SERVER.into()),
        step(StepKind::Account, words::CREATE_YOUR_ACCOUNT.into()),
        step(StepKind::SignIn, words::SIGN_IN_THIS_COMPUTER.into()),
    ]
}
