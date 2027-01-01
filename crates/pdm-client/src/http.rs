//! The plain HTTP requests: before there is a token (`GET /v1/hello`,
//! `POST /v1/setup`, `POST /v1/sessions`), and a method called once
//! without the WebSocket (`POST /v1/call/<method>`), as finding out who one
//! is before the cache can be opened.
//!
//! They are few, small and to the PDM's own server, so each is one
//! HTTP/1.1 request on its own connection (`Connection: close`), read to
//! its end with `httparse`, rather than a general HTTP client; over TLS to
//! a server on the internet ([`crate::tls`]).

use crate::conn::Server;
use crate::{Error, Result};
use cad_words::pdm_client::http as words;
use httparse::Status;
use pdm_protocol::{
    ApiError, Hello, InvitedAs, Join, JoinCode, Method, ServerUpdate, Session, Setup, SignIn,
    UPDATING,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TIMEOUT: Duration = Duration::from_secs(30);
/// Settings' Check: an address nothing answers at (a computer that is
/// off, a typo on the network) says so in seconds, not half a minute.
const HELLO_TIMEOUT: Duration = Duration::from_secs(4);
/// No answer of the PDM's is near this.
const LARGEST: u64 = 16 << 20;

/// What the server is, before signing in.
pub async fn hello(server: &Server) -> Result<Hello> {
    request_within(HELLO_TIMEOUT, server, "GET", "/v1/hello", None, None::<&()>).await
}

/// How an update of the server goes, or the last one went: its proxy answers
/// this while the server is away. An error where it was never updated.
pub async fn updating(server: &Server) -> Result<ServerUpdate> {
    request_within(HELLO_TIMEOUT, server, "GET", UPDATING, None, None::<&()>).await
}

/// The org and its first user, on a server that has none.
pub async fn setup(server: &Server, setup: &Setup) -> Result<Session> {
    request(server, "POST", "/v1/setup", None, Some(setup)).await
}

/// Signs this computer in. It waits `TIMEOUT` for a server that is
/// there (hashing a password takes a moment on a small NAS), so the app
/// asks [`hello`] first: an address nothing answers at is refused within
/// `HELLO_TIMEOUT`, not half a minute.
pub async fn sign_in(server: &Server, sign_in: &SignIn) -> Result<Session> {
    request(server, "POST", "/v1/sessions", None, Some(sign_in)).await
}

/// An invited person's first sign-in: their password chosen with the
/// invitation's code.
pub async fn join(server: &Server, join: &Join) -> Result<Session> {
    request(server, "POST", "/v1/join", None, Some(join)).await
}

/// Who an invitation is for, before its password is chosen.
pub async fn join_peek(server: &Server, code: &JoinCode) -> Result<InvitedAs> {
    request_within(
        HELLO_TIMEOUT,
        server,
        "POST",
        "/v1/join/peek",
        None,
        Some(code),
    )
    .await
}

/// Calls `M` over HTTP as `token`.
pub async fn call<M: Method>(
    server: &Server,
    token: &str,
    params: &M::Params,
) -> Result<M::Result> {
    let path = format!("/v1/call/{}", M::NAME);
    request(server, "POST", &path, Some(token), Some(params)).await
}

/// Calls the method named `method` over HTTP as `token`, its parameters
/// and result as JSON (Imbrex Link's program, which the app names it to).
pub async fn call_named(
    server: &Server,
    token: &str,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value> {
    let path = format!("/v1/call/{method}");
    request(server, "POST", &path, Some(token), Some(&params)).await
}

async fn request<B: Serialize + ?Sized, R: DeserializeOwned>(
    server: &Server,
    verb: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&B>,
) -> Result<R> {
    request_within(TIMEOUT, server, verb, path, token, body).await
}

async fn request_within<B: Serialize + ?Sized, R: DeserializeOwned>(
    timeout: Duration,
    server: &Server,
    verb: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&B>,
) -> Result<R> {
    let body = match body {
        Some(b) => serde_json::to_vec(b).map_err(|e| Error::Protocol(e.to_string()))?,
        None => Vec::new(),
    };
    let (status, bytes) =
        match tokio::time::timeout(timeout, exchange(server, verb, path, token, &body)).await {
            Ok(r) => r?,
            Err(_) => {
                return Err(Error::Offline(
                    words::authority_did_not_answer_in_as(timeout.as_secs(), server.authority())
                        .to_string(),
                ));
            }
        };
    if (200..300).contains(&status) {
        return serde_json::from_slice(&bytes).map_err(|e| Error::Protocol(format!("{path}: {e}")));
    }
    match serde_json::from_slice::<ApiError>(&bytes) {
        Ok(e) => Err(Error::Api(Box::new(e))),
        Err(_) => Err(Error::Protocol(
            words::path_answered_status(path, status).to_string(),
        )),
    }
}

/// One request, its status and body.
async fn exchange(
    server: &Server,
    verb: &str,
    path: &str,
    token: Option<&str>,
    body: &[u8],
) -> Result<(u16, Vec<u8>)> {
    let offline = |e: std::io::Error| Error::Offline(format!("{}: {e}", server.authority()));
    crate::tls::check_plain(server).await?;
    let tcp = tokio::net::TcpStream::connect((server.host(), server.port()))
        .await
        .map_err(offline)?;
    if server.tls() {
        let name = rustls::pki_types::ServerName::try_from(server.host().to_owned())
            .map_err(|_| Error::BadAddress(server.authority()))?;
        let stream = tokio_rustls::TlsConnector::from(crate::tls::config())
            .connect(name, tcp)
            .await
            .map_err(offline)?;
        exchange_on(stream, server, verb, path, token, body).await
    } else {
        exchange_on(tcp, server, verb, path, token, body).await
    }
}

/// One request on `stream`, plain or TLS.
async fn exchange_on<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    mut stream: S,
    server: &Server,
    verb: &str,
    path: &str,
    token: Option<&str>,
    body: &[u8],
) -> Result<(u16, Vec<u8>)> {
    let offline = |e: std::io::Error| Error::Offline(format!("{}: {e}", server.authority()));
    let mut head = format!(
        "{verb} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\
         Accept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        server.authority(),
        body.len()
    );
    if let Some(t) = token {
        head.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await.map_err(offline)?;
    stream.write_all(body).await.map_err(offline)?;
    let mut answer = Vec::new();
    (&mut stream)
        .take(LARGEST)
        .read_to_end(&mut answer)
        .await
        .map_err(offline)?;
    // closed without a word (a proxy whose far side is gone): not there
    if answer.is_empty() {
        return Err(Error::Offline(
            words::authority_closed_without_an_answer(server.authority()).to_string(),
        ));
    }
    read(&answer)
}

/// A whole HTTP/1.1 answer: its status and body.
fn read(answer: &[u8]) -> Result<(u16, Vec<u8>)> {
    let bad = || Error::Protocol(words::AN_HTTP_ANSWER_THAT_DID_NOT.text().into());
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut resp = httparse::Response::new(&mut headers);
    let Ok(Status::Complete(start)) = resp.parse(answer) else {
        return Err(bad());
    };
    let status = resp.code.ok_or_else(bad)?;
    let header = |name: &str| {
        resp.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| String::from_utf8_lossy(h.value).to_ascii_lowercase())
    };
    let rest = &answer[start..];
    if header("transfer-encoding").is_some_and(|t| t.contains("chunked")) {
        return Ok((status, dechunk(rest).ok_or_else(bad)?));
    }
    let body = match header("content-length").and_then(|l| l.trim().parse::<usize>().ok()) {
        Some(n) => rest.get(..n).ok_or_else(bad)?,
        None => rest,
    };
    Ok((status, body.to_vec()))
}

fn dechunk(mut b: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let Ok(Status::Complete((at, size))) = httparse::parse_chunk_size(b) else {
            return None;
        };
        b = &b[at..];
        if size == 0 {
            return Some(out);
        }
        let size = usize::try_from(size).ok()?;
        out.extend_from_slice(b.get(..size)?);
        b = b.get(size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_reads_by_its_length_or_its_chunks() {
        let plain = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}";
        assert_eq!(read(plain).unwrap(), (200, b"{}".to_vec()));
        let chunked =
            b"HTTP/1.1 409 Conflict\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n{\"a\r\n4\r\n\":1}\r\n0\r\n\r\n";
        assert_eq!(read(chunked).unwrap(), (409, b"{\"a\":1}".to_vec()));
        assert!(read(b"HTTP/1.1 200 OK\r\ncontent-length: 9\r\n\r\n{}").is_err());
        assert!(read(b"not http").is_err());
    }
}
