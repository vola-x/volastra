//! What the user picks, what it costs, and the scopes the token needs
//! for it.
//!
//! DigitalOcean's facts here were taken from its documentation, by way of
//! searches over it, on [`CHECKED`], each with where. Not read there, and
//! to be checked as the client is first tried: `lon1`'s Spaces, and the
//! size slug's exact spelling (DigitalOcean's naming, its examples showing
//! others). Prices change: the figures shown come from [`PRICES`] alone.

/// The day DigitalOcean's pages were read for what is here.
pub const CHECKED: &str = "2026-11-20";

/// A region the server can be made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// DigitalOcean's slug (`fra1`), what the API takes.
    pub slug: &'static str,
    /// What the user reads.
    pub name: &'static str,
}

/// The regions offered, shown nearest first once measured
/// ([`crate::digitalocean::latency`]). The slugs are those the `.env`'s
/// Spaces note and DigitalOcean's examples use; `lon1`'s Spaces is not
/// checked. Nothing is measured until the app asks.
pub const REGIONS: &[Region] = &[
    Region {
        slug: "fra1",
        name: "Frankfurt",
    },
    Region {
        slug: "ams3",
        name: "Amsterdam",
    },
    Region {
        slug: "lon1",
        name: "London",
    },
    Region {
        slug: "nyc3",
        name: "New York",
    },
    Region {
        slug: "sfo3",
        name: "San Francisco",
    },
    Region {
        slug: "sgp1",
        name: "Singapore",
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
    pub files: Files,
    pub database: Database,
    /// Keep the token in the keychain after setup, to resize the server or
    /// add a managed database later; else it is forgotten.
    pub keep_token: bool,
    pub org: String,
    pub name: String,
    pub email: String,
    /// Made once signed in; empty, none.
    pub first_project: String,
}

/// Why `d` cannot be the server's domain, if it cannot: a hostname alone
/// (`imbrex.example.com`), no scheme, path, port or space, since it goes
/// into the address and Caddy's site as it is.
pub fn domain_refused(d: &str) -> Option<&'static str> {
    let d = d.trim().trim_end_matches('.');
    if d.contains("://") || d.contains('/') || d.contains(':') {
        return Some("Type only the domain, without https:// or a path");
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
        return Some("That is not a valid domain. Use letters, digits and hyphens, with a dot.");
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
    pub what: &'static str,
    /// US dollars a month.
    pub usd: u32,
    pub source: &'static str,
}

/// The server: a Basic Droplet, 1 vCPU, 1 GiB, 25 GiB SSD, 1,000 GiB of
/// transfer.
pub const SERVER_PRICE: Price = Price {
    what: "a Basic Droplet, 1 vCPU, 1 GiB, 25 GiB of disk",
    usd: 6,
    source: "https://www.digitalocean.com/pricing/droplets",
};
/// Spaces, its starting price.
pub const SPACES_PRICE: Price = Price {
    what: "Spaces Object Storage, from",
    usd: 5,
    source: "https://www.digitalocean.com/pricing",
};
/// Managed databases, their starting price (PostgreSQL's own not stated).
pub const DATABASE_PRICE: Price = Price {
    what: "Managed databases, from",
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

/// The scopes the token needs for these choices, each with why.
/// DigitalOcean's token page adds the read scopes each needs (regions,
/// sizes, images, actions…) itself.
pub fn scopes(c: &Choices) -> Vec<(&'static str, &'static str)> {
    let mut s = vec![
        ("droplet: create, read", "the server"),
        ("reserved_ip: create, update", "its IP address"),
        ("firewall: create", "only the web's ports open"),
    ];
    if c.files == Files::Spaces {
        s.push((
            "spaces_key: create_credentials, read, delete",
            "the bucket and its key",
        ));
    }
    if c.database == Database::Managed {
        s.push(("database: create, read", "the managed database"));
    }
    s
}
