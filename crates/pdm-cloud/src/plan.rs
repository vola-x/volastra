//! The choices made into an ordered list of steps.

use crate::choices::{Address, Choices, Database, Files};
use cad_brand::PDM;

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
    /// The domain resolving to the IP: the user adds the record.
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    /// The board's words.
    pub title: String,
}

/// The steps for `c`, in the order they run.
pub fn plan(c: &Choices) -> Vec<Step> {
    let step = |kind, title: String| Step { kind, title };
    let mut s = Vec::new();
    if c.database == Database::Managed {
        s.push(step(
            StepKind::Database,
            "Create the managed database".into(),
        ));
    }
    if c.files == Files::Spaces {
        s.push(step(StepKind::Bucket, "Create the Spaces bucket".into()));
    }
    s.push(step(
        StepKind::Address,
        "Reserve the server's address".into(),
    ));
    s.push(step(
        StepKind::Server,
        format!("Create the server in {}", c.region.name),
    ));
    s.push(step(StepKind::Install, format!("Install {PDM}")));
    match &c.address {
        Address::Domain(_) => {
            s.push(step(StepKind::Dns, "Add the DNS record".into()));
            s.push(step(StepKind::Certificate, "Get a certificate".into()));
        }
        Address::IpOnly => s.push(step(StepKind::Certificate, "Get a certificate".into())),
    }
    s.push(step(StepKind::Account, "Create your account".into()));
    s.push(step(StepKind::SignIn, "Sign in this computer".into()));
    s
}

/// The steps of Set Up on This Computer (`here`).
pub fn plan_here() -> Vec<Step> {
    let step = |kind, title: String| Step { kind, title };
    vec![
        step(StepKind::Download, format!("Download {PDM}")),
        step(StepKind::Start, "Start the server".into()),
        step(StepKind::Account, "Create your account".into()),
        step(StepKind::SignIn, "Sign in this computer".into()),
    ]
}
