//! Signs Imbrex Link's builds with the release key. The release runs it
//! (`scripts/release/macos.sh`, with `CAD_LINK_SIGNING_KEY` naming the key's secret half); it is
//! never shipped in the app. What it signs is what the app checks before it runs a kept build:
//! `pdm_client::link::signed_message`, the version and the program's bytes as they run (after
//! `codesign`, which changes them).
//!
//! ```text
//! pdm-link-sign keygen SECRET      a new release key: its secret half to
//!                                       SECRET (PKCS#8, readable by you alone),
//!                                       its public half printed (CAD_LINK_KEY)
//! pdm-link-sign public SECRET      the public half of SECRET, printed
//! pdm-link-sign version            the Imbrex Link version this was built with
//! pdm-link-sign sign SECRET VERSION PROGRAM
//!                                       PROGRAM's signature as VERSION, to PROGRAM.sig
//! pdm-link-sign check PUBLIC VERSION PROGRAM
//!                                       whether PROGRAM.sig checks
//! ```

use pdm_client::link::{signature_of, signed, signed_message};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&words) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("pdm-link-sign: {why}");
            ExitCode::FAILURE
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Result<[u8; 32], String> {
    let s = s.trim();
    let mut out = [0u8; 32];
    if s.len() != 64 {
        return Err("a public key is 64 hex digits".into());
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
            .map_err(|_| "a public key is 64 hex digits".to_owned())?;
    }
    Ok(out)
}

fn key(secret: &str) -> Result<Ed25519KeyPair, String> {
    let bytes = std::fs::read(secret).map_err(|e| format!("{secret}: {e}"))?;
    Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| format!("{secret} is not an Ed25519 key"))
}

fn run(words: &[&str]) -> Result<(), String> {
    match words {
        ["keygen", secret] => {
            if Path::new(secret).exists() {
                return Err(format!("{secret} already exists, and an existing key is not replaced"));
            }
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .map_err(|_| "a key could not be created".to_owned())?;
            write_secret(secret, pkcs8.as_ref())?;
            println!("{}", hex(key(secret)?.public_key().as_ref()));
            Ok(())
        }
        ["public", secret] => {
            println!("{}", hex(key(secret)?.public_key().as_ref()));
            Ok(())
        }
        ["version"] => {
            println!("{}", pdm_client::LINK_VERSION);
            Ok(())
        }
        ["sign", secret, version, program] => {
            let pair = key(secret)?;
            let build = std::fs::read(program).map_err(|e| format!("{program}: {e}"))?;
            let sig = pair.sign(&signed_message(version, &build));
            let to = signature_of(Path::new(program));
            std::fs::write(&to, sig.as_ref()).map_err(|e| format!("{}: {e}", to.display()))?;
            println!("{}", to.display());
            Ok(())
        }
        ["check", public, version, program] => {
            let key = unhex(public)?;
            let build = std::fs::read(program).map_err(|e| format!("{program}: {e}"))?;
            let to = signature_of(Path::new(program));
            let sig = std::fs::read(&to).map_err(|e| format!("{}: {e}", to.display()))?;
            if signed(&signed_message(version, &build), &sig, &key) {
                println!("checks");
                Ok(())
            } else {
                Err(format!("the signature of {program} v{version} is not valid"))
            }
        }
        _ => Err("usage: keygen SECRET | public SECRET | version | sign SECRET VERSION PROGRAM | check PUBLIC VERSION PROGRAM".into()),
    }
}

/// The secret half, readable by its owner alone from the moment it exists.
fn write_secret(path: &str, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path).map_err(|e| format!("{path}: {e}"))?;
    f.write_all(bytes).map_err(|e| format!("{path}: {e}"))
}
