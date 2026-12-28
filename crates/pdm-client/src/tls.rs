//! TLS to a server on the internet: rustls on ring,
//! trusting Mozilla's roots compiled in (`webpki-roots`), so a server behind
//! Caddy with a Let's Encrypt certificate needs nothing set up here. Plain
//! `http://` is taken only to this computer and private addresses: a
//! password or a device token never crosses the internet unencrypted.

use crate::conn::Server;
use crate::{Error, Result};
use cad_words::pdm_client::tls as words;
use std::net::IpAddr;
use std::sync::{Arc, OnceLock};

/// The one client configuration, made once.
pub fn config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = rustls::RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            };
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            // the provider's default versions (TLS 1.2 and 1.3) always build
            // with its own suites: an invariant of rustls, not the input
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("ring's defaults are a valid configuration")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

/// Whether `ip` is this computer's or a private network's: loopback,
/// RFC 1918, link-local, IPv6 unique-local, and the shared range a VPN such
/// as Tailscale hands out (100.64/10).
pub fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return private(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
        }
    }
}

/// Refuses a plain `http://` server whose address is on the internet;
/// answers at once for `https://`.
pub async fn check_plain(server: &Server) -> Result<()> {
    if server.tls() {
        return Ok(());
    }
    let found: Vec<IpAddr> = tokio::net::lookup_host((server.host(), server.port()))
        .await
        .map_err(|e| Error::Offline(format!("{}: {e}", server.authority())))?
        .map(|a| a.ip())
        .collect();
    if found.iter().all(|ip| private(*ip)) {
        Ok(())
    } else {
        Err(Error::BadAddress(
            words::authority_is_on_the_internet_its(server.authority()).to_string(),
        ))
    }
}
