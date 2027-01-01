//! A release's version, in semver's whole order: `0.0.10-preview` comes
//! before `0.0.10`, which comparing the numbers alone would call the same,
//! so nobody on the preview would be offered the final one.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;

/// `x.y.z`, or `x.y.z-label`. It names a folder on this computer
/// (`stage`), so nothing but letters, digits, `-` and single dots is read.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    numbers: [u64; 3],
    label: Vec<Part>,
}

/// One part of a label. Semver has a number before a word, which is the
/// order they are written in here.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Word(String),
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let (numbers, label) = match s.split_once('-') {
            Some((n, l)) => (n, Some(l)),
            None => (s, None),
        };
        let mut n = numbers.split('.').map(number);
        let numbers = [n.next()??, n.next()??, n.next()??];
        if n.next().is_some() {
            return None;
        }
        let label = match label {
            None => Vec::new(),
            Some(l) => l.split('.').map(Part::parse).collect::<Option<_>>()?,
        };
        Some(Version { numbers, label })
    }

    /// The version of this build.
    pub fn this() -> Option<Version> {
        Version::parse(cad_brand::VERSION)
    }
}

/// A number as semver writes one: digits alone, no zero before them, so a
/// version has one spelling.
fn number(s: &str) -> Option<u64> {
    let plain = !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_digit())
        && (s.len() == 1 || !s.starts_with('0'));
    if plain { s.parse().ok() } else { None }
}

impl Part {
    fn parse(s: &str) -> Option<Part> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return None;
        }
        if s.bytes().all(|b| b.is_ascii_digit()) {
            return number(s).map(Part::Number);
        }
        Some(Part::Word(s.to_owned()))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            match (self.label.is_empty(), other.label.is_empty()) {
                (true, true) => Ordering::Equal,
                // the version without a label is the finished one
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.label.cmp(&other.label),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, y, z] = self.numbers;
        write!(f, "{x}.{y}.{z}")?;
        for (i, p) in self.label.iter().enumerate() {
            f.write_str(if i == 0 { "-" } else { "." })?;
            match p {
                Part::Number(n) => write!(f, "{n}")?,
                Part::Word(w) => f.write_str(w)?,
            }
        }
        Ok(())
    }
}

impl TryFrom<String> for Version {
    type Error = String;
    fn try_from(s: String) -> Result<Version, String> {
        Version::parse(&s).ok_or_else(|| format!("{s:?} is not a version"))
    }
}

impl From<Version> for String {
    fn from(v: Version) -> String {
        v.to_string()
    }
}
