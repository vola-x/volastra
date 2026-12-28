//! Tries that fail, slowed down: a server on the
//! internet is asked for passwords and setup secrets by anyone. Each address
//! and each account has a few free tries; past them, each next try waits
//! twice as long as the last, up to a quarter of an hour, and a success
//! forgets them. Kept in memory: a restart forgets them too, which costs an
//! attacker a restart they cannot cause.
//!
//! Behind Caddy the address is the one it says (`X-Forwarded-For`), taken
//! only from a proxy on this machine or a private network and only when the
//! server is told it is behind one ([`crate::Options::behind_proxy`]).

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Tries before any wait.
const FREE: u32 = 5;
/// The longest wait.
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// Tries are forgotten after this long without another.
const FORGET: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Default)]
pub struct Throttle {
    tries: Mutex<HashMap<String, Tries>>,
}

#[derive(Debug, Clone, Copy)]
struct Tries {
    failed: u32,
    last: Instant,
}

impl Throttle {
    /// How long `keys` must still wait before another try, the longest of
    /// them; none: try now.
    pub fn wait(&self, keys: &[String]) -> Option<Duration> {
        let tries = self.tries.lock().expect("tries");
        let now = Instant::now();
        keys.iter()
            .filter_map(|k| tries.get(k))
            .filter_map(|t| {
                let wait = wait_after(t.failed)?;
                wait.checked_sub(now.duration_since(t.last))
            })
            .max()
    }

    /// A try with `keys` failed.
    pub fn failed(&self, keys: &[String]) {
        let mut tries = self.tries.lock().expect("tries");
        let now = Instant::now();
        if tries.len() > 50_000 {
            tries.retain(|_, t| now.duration_since(t.last) < FORGET);
        }
        for k in keys {
            let t = tries.entry(k.clone()).or_insert(Tries {
                failed: 0,
                last: now,
            });
            if now.duration_since(t.last) > FORGET {
                t.failed = 0;
            }
            t.failed += 1;
            t.last = now;
        }
    }

    /// A try with `keys` succeeded: their failures are forgotten.
    pub fn succeeded(&self, keys: &[String]) {
        let mut tries = self.tries.lock().expect("tries");
        for k in keys {
            tries.remove(k);
        }
    }
}

fn wait_after(failed: u32) -> Option<Duration> {
    let over = failed.checked_sub(FREE)?;
    let secs = 1u64.checked_shl(over.min(20)).unwrap_or(u64::MAX);
    Some(Duration::from_secs(secs).min(LONGEST))
}

/// "Too many tries: wait 2 minutes", as a person reads it.
pub fn say_wait(wait: Duration) -> String {
    let secs = wait.as_secs().max(1);
    if secs < 90 {
        format!("Too many tries. Wait {secs} seconds and try again.")
    } else {
        format!(
            "Too many tries. Wait {} minutes and try again.",
            secs.div_ceil(60)
        )
    }
}

/// Where a request came from: the peer's address, or behind a proxy the
/// address it says it forwarded for. None where neither is known (a router
/// driven in-process, as the tests do).
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub Option<IpAddr>);

impl Peer {
    /// The throttle's key for this address.
    pub fn key(&self) -> Option<String> {
        self.0.map(|ip| format!("ip:{ip}"))
    }
}

impl FromRequestParts<crate::AppState> for Peer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &crate::AppState,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let behind =
            state.opts.behind_proxy && peer.is_some_and(|ip| ip.is_loopback() || private(ip));
        if behind
            && let Some(forwarded) = parts
                .headers
                .get("x-forwarded-for")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit(',').next())
                .and_then(|v| v.trim().parse::<IpAddr>().ok())
        {
            return Ok(Peer(Some(forwarded)));
        }
        Ok(Peer(peer))
    }
}

fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}
