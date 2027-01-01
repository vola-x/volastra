//! What the user picks, what it costs, and the scopes the token needs
//! for it.
//!
//! DigitalOcean's facts here were taken from its documentation, by way of
//! searches over it, on [`CHECKED`], each with where. Not read there, and
//! to be checked as the client is first tried: `lon1`'s Spaces, and the
//! size slug's exact spelling (DigitalOcean's naming, its examples showing
//! others). Prices change: the figures shown come from [`PRICES`] alone.

use crate::cloud::Made;
use crate::delete::{Thing, things};
use cad_words::Msg;
use cad_words::pdm_cloud::choices as words;

/// The day DigitalOcean's pages were read for what is here.
pub const CHECKED: &str = "2026-11-20";

/// A region the server can be made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// DigitalOcean's slug (`fra1`), what the API takes.
    pub slug: &'static str,
    /// What the user reads.
    pub name: Msg,
}

/// The regions offered, shown nearest first once measured
/// ([`crate::digitalocean::latency`]). The slugs are those the `.env`'s
/// Spaces note and DigitalOcean's examples use; `lon1`'s Spaces is not
/// checked. Nothing is measured until the app asks.
pub const REGIONS: &[Region] = &[
    Region {
        slug: "fra1",
        name: words::FRANKFURT,
    },
    Region {
        slug: "ams3",
        name: words::AMSTERDAM,
    },
    Region {
        slug: "lon1",
        name: words::LONDON,
    },
    Region {
        slug: "nyc3",
        name: words::NEW_YORK,
    },
    Region {
        slug: "sfo3",
        name: words::SAN_FRANCISCO,
    },
    Region {
        slug: "sgp1",
        name: words::SINGAPORE,
    },
];

/// Where people reach the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    /// A name the user's DNS points at the server (one A record at the end).
    Domain(String),
    /// The reserved IP alone, with a certificate for the address itself.
    /// Whether Caddy gets one is not known yet: planned, never tried; never plain http or an unchecked certificate in its place.
    IpOnly,
}

/// Where the files are kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Files {
    /// On the server's own disk, in Garage (`--local-store`).
    #[default]
    Server,
    /// In a Spaces bucket: room to grow, kept apart from the server.
    Spaces,
}

/// Where the database is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Database {
    /// Postgres in the compose, on the server.
    #[default]
    Server,
    /// DigitalOcean's Managed PostgreSQL (`--managed-database`).
    Managed,
}

/// Everything chosen before Build It. The password is not here: the app
/// holds it until it sends it to the new server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    pub region: Region,
    pub address: Address,
    /// The user adds the domain's DNS record: the account's domains are never
    /// looked at.
    pub own_dns: bool,
    pub files: Files,
    pub database: Database,
    /// The token may also delete all this makes, and is kept in the keychain
    /// after setup for it; else it is forgotten.
    pub delete_later: bool,
    pub org: String,
    pub name: String,
    pub email: String,
    /// Made once signed in; empty, none.
    pub first_project: String,
}

/// Why `d` cannot be the server's domain, if it cannot: a hostname alone
/// (`imbrex.example.com`), no scheme, path, port or space, since it goes
/// into the address and Caddy's site as it is.
pub fn domain_refused(d: &str) -> Option<Msg> {
    let d = d.trim().trim_end_matches('.');
    if d.contains("://") || d.contains('/') || d.contains(':') {
        return Some(words::TYPE_ONLY_THE_DOMAIN);
    }
    let labels: Vec<&str> = d.split('.').collect();
    let good = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if labels.len() < 2 || !labels.iter().all(good) || d.len() > 253 {
        return Some(words::THE_DOMAIN_IS_NOT_VALID);
    }
    None
}

impl Choices {
    /// The domain, when there is one.
    pub fn domain(&self) -> Option<&str> {
        match &self.address {
            Address::Domain(d) => Some(d.trim().trim_end_matches('.')),
            Address::IpOnly => None,
        }
    }
}

/// A price as DigitalOcean's page said it on [`CHECKED`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Price {
    /// US dollars a month.
    pub usd: u32,
    pub source: &'static str,
}

/// The server: a Basic Droplet, 1 vCPU, 1 GiB, 25 GiB SSD, 1,000 GiB of
/// transfer.
pub const SERVER_PRICE: Price = Price {
    usd: 6,
    source: "https://www.digitalocean.com/pricing/droplets",
};
/// Spaces, its starting price.
pub const SPACES_PRICE: Price = Price {
    usd: 5,
    source: "https://www.digitalocean.com/pricing",
};
/// Managed databases, their starting price (PostgreSQL's own not stated).
pub const DATABASE_PRICE: Price = Price {
    usd: 15,
    source: "https://www.digitalocean.com/pricing",
};
/// Every price used, for the record.
pub const PRICES: &[Price] = &[SERVER_PRICE, SPACES_PRICE, DATABASE_PRICE];

/// The Droplet's size slug for [`SERVER_PRICE`].
pub const SERVER_SIZE: &str = "s-1vcpu-1gb";
/// The managed database's: one node, 1 vCPU, 1 GB (DigitalOcean's
/// PostgreSQL guide's example).
pub const DATABASE_SIZE: &str = "db-s-1vcpu-1gb";
/// Postgres 17, as the compose's own.
pub const DATABASE_VERSION: &str = "17";
/// The Marketplace's Docker image: Ubuntu with Docker Engine and Compose.
/// Its Compose version is not stated, so the first-boot script checks it.
pub const IMAGE: &str = "docker-20-04";

/// What it comes to a month, in dollars.
pub fn monthly(c: &Choices) -> u32 {
    let mut usd = SERVER_PRICE.usd;
    if c.files == Files::Spaces {
        usd += SPACES_PRICE.usd;
    }
    if c.database == Database::Managed {
        usd += DATABASE_PRICE.usd;
    }
    usd
}

/// What the token must be allowed on one kind of thing in the account, as
/// DigitalOcean's token page lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    /// The thing, by the name DigitalOcean gives it (`droplet`).
    pub on: &'static str,
    /// What may be done with it (`create`, `read`).
    pub may: &'static [&'static str],
}

/// The scopes the token needs for these choices. DigitalOcean's token page adds
/// those each needs in turn (regions, sizes, images, actions…) itself.
pub fn scopes(c: &Choices) -> Vec<Scope> {
    let scope = |on, make, and_delete| Scope {
        on,
        may: if c.delete_later { and_delete } else { make },
    };
    let mut s: Vec<Scope> = vec![
        scope(
            "droplet",
            &["create", "read"],
            &["create", "read", "delete"],
        ),
        scope(
            "reserved_ip",
            &["create", "update"],
            &["create", "read", "update", "delete"],
        ),
        scope("firewall", &["create"], &["create", "read", "delete"]),
    ];
    if c.database == Database::Managed {
        s.push(scope(
            "database",
            &["create", "read"],
            &["create", "read", "delete"],
        ));
    }
    if c.files == Files::Spaces {
        let may = &["create_credentials", "read", "delete"];
        s.push(scope("spaces_key", may, may));
    }
    // the domain's DNS record: without these the user adds it
    if !c.own_dns {
        s.push(scope(
            "domain",
            &["create", "read", "update"],
            &["create", "read", "update", "delete"],
        ));
    }
    s
}

/// The scopes a token needs to delete what a set-up made, and no others.
pub fn delete_scopes(made: &Made) -> Vec<Scope> {
    things(made)
        .into_iter()
        .map(|t| {
            let (on, may): (_, &'static [&'static str]) = match t {
                Thing::Server => ("droplet", &["read", "delete"]),
                Thing::Address => ("reserved_ip", &["read", "update", "delete"]),
                Thing::Firewall => ("firewall", &["read", "delete"]),
                Thing::Database => ("database", &["read", "delete"]),
                Thing::Files => ("spaces_key", &["create_credentials", "read", "delete"]),
                Thing::Record => ("domain", &["read", "delete"]),
            };
            Scope { on, may }
        })
        .collect()
}

/// Whether a token that has the scopes `has` (`droplet:create`, as DigitalOcean
/// lists them) may do `may` with `on`. One made for everything says only
/// `read`, or `read` and `write`.
pub fn allows(has: &[String], on: &str, may: &str) -> bool {
    has.iter().any(|h| match h.split_once(':') {
        Some((o, m)) => o == on && m == may,
        None => h == "write" || (h == "read" && may == "read"),
    })
}

/// Whether a token that has the scopes `has` may do all of `needs`.
pub fn allows_all(has: &[String], needs: &[Scope]) -> bool {
    needs
        .iter()
        .all(|s| s.may.iter().all(|m| allows(has, s.on, m)))
}

/// Whether `token` may be a whole DigitalOcean token, worth asking about:
/// those are 64 hexadecimal digits, after `dop_v1_` in all but the oldest.
pub fn whole_token(token: &str) -> bool {
    token.len() >= 64
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
