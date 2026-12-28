//! A query for elements clicked: the fewest of a find's words
//! (`elements::WORDS`) that find those elements alone, written as a script
//! writes them. A word is kept only where the find it makes, read and
//! chosen as a script's would be, comes to exactly the elements clicked.
//! Words an argument changes least come first (a face's way out, a form,
//! the largest), places and sizes after them; a size equal to a length
//! argument's value is written as the argument, so it follows the
//! argument.

use std::collections::BTreeSet;

use cad_protocol::methods::shape::Form;
use serde_json::{Map, Value, json};

use crate::elements::{Find, Found, Kind};

/// The most words a query is made of before each element is found on its
/// own by where it is.
const MOST: usize = 3;

/// A word of a query, with its value as the find reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub key: &'static str,
    pub value: Value,
}

/// What a query's words are written with: the feature that made the
/// elements, by the variable the script holds it in, and the length
/// arguments, by name, with their values in mm.
#[derive(Clone, Debug, Default)]
pub struct Names {
    /// The feature's name in the part and its variable.
    pub maker: Option<(String, String)>,
    pub lengths: Vec<(String, f64)>,
}

/// How near two sizes are to be one, mm (`elements::close`).
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4_f64.max(b.abs() * 1e-5)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(d: [f64; 3]) -> [f64; 3] {
    let n = dot(d, d).sqrt().max(1e-12);
    d.map(|x| x / n)
}

/// A way as a script writes it: an axis's name where it is one.
fn way_value(d: [f64; 3]) -> Value {
    let d = unit(d);
    for (i, axis) in ["x", "y", "z"].iter().enumerate() {
        if d[i] > 1.0 - 1e-9 {
            return json!(axis);
        }
        if d[i] < -1.0 + 1e-9 {
            return json!(format!("-{axis}"));
        }
    }
    json!(d.map(|x| (x * 1e6).round() / 1e6))
}

/// A number to four places, -0 as 0.
fn rounded(x: f64) -> f64 {
    let r = (x * 1e4).round() / 1e4;
    if r == 0.0 { 0.0 } else { r }
}

/// Where an element is, as `Find::choose` measures `near` from.
fn place(f: &Found) -> Option<[f64; 3]> {
    let [lo, hi] = f.candidate.bounds?;
    let middle = std::array::from_fn(|i| (f64::from(lo[i]) + f64::from(hi[i])) / 2.0);
    Some(match f.candidate.kind {
        Kind::Edge => middle,
        _ => f.info.position.unwrap_or(middle),
    })
}

/// The words all of `targets` share, in the order a query prefers them.
fn shared(targets: &[&Found], names: &Names) -> Vec<Word> {
    let mut out = vec![];
    let first = targets[0];
    let i0 = &first.info;
    if let Some((maker, _)) = &names.maker
        && targets
            .iter()
            .all(|f| f.info.made_by.as_ref().is_some_and(|m| m.as_str() == maker))
    {
        out.push(Word {
            key: "made_by",
            value: json!(maker),
        });
    }
    // a flat face's way out; a straight edge's way or a round one's axis,
    // either way round
    if let Some(d0) = i0.direction {
        let flat = i0.form == Form::Plane;
        let same = targets.iter().all(|f| {
            (f.info.form == Form::Plane) == flat
                && f.info.direction.is_some_and(|d| {
                    let c = dot(unit(d), unit(d0));
                    if flat {
                        c > 1.0 - 1e-6
                    } else {
                        c.abs() > 1.0 - 1e-6
                    }
                })
        });
        if same {
            out.push(Word {
                key: if flat { "normal" } else { "along" },
                value: way_value(d0),
            });
        }
    }
    if targets.iter().all(|f| f.info.form == i0.form) {
        out.push(Word {
            key: "form",
            value: serde_json::to_value(i0.form).unwrap_or_default(),
        });
    }
    let n = targets.len();
    out.push(Word {
        key: "largest",
        value: json!(n),
    });
    out.push(Word {
        key: "smallest",
        value: json!(n),
    });
    // all of each at one place along an axis
    if let Some([lo0, _]) = first.candidate.bounds {
        for (i, key) in ["x", "y", "z"].into_iter().enumerate() {
            let at = f64::from(lo0[i]);
            let level = targets.iter().all(|f| {
                f.candidate.bounds.is_some_and(|[lo, hi]| {
                    (f64::from(lo[i]) - at).abs() <= 2e-3 && (f64::from(hi[i]) - at).abs() <= 2e-3
                })
            });
            if level {
                out.push(Word {
                    key,
                    value: json!(rounded(at)),
                });
            }
        }
    }
    for (key, of) in [
        (
            "radius",
            (|f: &Found| f.info.radius) as fn(&Found) -> Option<f64>,
        ),
        ("length", |f: &Found| f.info.length),
        ("area", |f: &Found| f.info.area),
    ] {
        if let Some(v0) = of(first)
            && targets.iter().all(|f| of(f).is_some_and(|v| close(v, v0)))
        {
            out.push(Word {
                key,
                value: json!(rounded(v0)),
            });
        }
    }
    out
}

/// The elements of `all` a find of `kind` with `words` comes to, as a
/// script's would; none where the find is refused, or where a largest or
/// smallest cuts between two of one size, so would pick either.
fn found(all: &[Found], kind: Kind, words: &[&Word]) -> Option<BTreeSet<String>> {
    let mut o = Map::new();
    o.insert("kind".into(), json!(kind.word()));
    for w in words {
        o.insert(w.key.into(), w.value.clone());
    }
    let find = Find::read(&Value::Object(o)).ok()?;
    let may: Vec<Found> = all
        .iter()
        .filter(|f| find.may(&f.candidate, &|want, own| want == own.as_str()))
        .cloned()
        .collect();
    let chosen = find.choose(may.clone(), &|want, m| want == m.as_str());
    // a cut between two alike is no answer
    let cut = words
        .iter()
        .find(|w| w.key == "largest" || w.key == "smallest")
        .and_then(|w| w.value.as_u64())
        .map(|n| n as usize);
    if let Some(n) = cut {
        let rest: Vec<&Word> = words
            .iter()
            .copied()
            .filter(|w| w.key != "largest" && w.key != "smallest")
            .collect();
        let mut o = Map::new();
        o.insert("kind".into(), json!(kind.word()));
        for w in &rest {
            o.insert(w.key.into(), w.value.clone());
        }
        let wide = Find::read(&Value::Object(o)).ok()?;
        let mut pool = wide.choose(
            all.iter()
                .filter(|f| wide.may(&f.candidate, &|want, own| want == own.as_str()))
                .cloned()
                .collect(),
            &|want, m| want == m.as_str(),
        );
        let size = |f: &Found| f.info.area.or(f.info.length).unwrap_or(0.0);
        pool.sort_by(|a, b| size(b).total_cmp(&size(a)));
        if words.iter().any(|w| w.key == "smallest") {
            pool.reverse();
        }
        if pool.len() > n && close(size(&pool[n - 1]), size(&pool[n])) {
            return None;
        }
    }
    Some(chosen.into_iter().map(|f| f.candidate.element.0).collect())
}

/// The fewest words that find `targets` alone of `all` (each a face, an
/// edge or a vertex, all of one kind), the preferred first among as few;
/// none where no set of at most three does.
pub fn words_for(all: &[Found], targets: &BTreeSet<String>, names: &Names) -> Option<Vec<Word>> {
    let picked: Vec<&Found> = all
        .iter()
        .filter(|f| targets.contains(f.candidate.element.as_str()))
        .collect();
    if picked.len() != targets.len() || picked.is_empty() {
        return None;
    }
    let kind = picked[0].candidate.kind;
    if picked.iter().any(|f| f.candidate.kind != kind) {
        return None;
    }
    let words = shared(&picked, names);
    // every set of `size` of the words, in the order they are preferred
    fn sets(n: usize, size: usize) -> Vec<Vec<usize>> {
        if size == 0 {
            return vec![vec![]];
        }
        let mut out = vec![];
        for first in 0..n {
            for rest in sets(n, size - 1) {
                if rest.first().is_none_or(|&r| r > first) {
                    let mut s = vec![first];
                    s.extend(rest);
                    out.push(s);
                }
            }
        }
        out
    }
    for size in 0..=MOST.min(words.len()) {
        for set in sets(words.len(), size) {
            let chosen: Vec<&Word> = set.iter().map(|&i| &words[i]).collect();
            // largest and smallest are one or the other
            if chosen.iter().any(|w| w.key == "largest")
                && chosen.iter().any(|w| w.key == "smallest")
            {
                continue;
            }
            if found(all, kind, &chosen).as_ref() == Some(targets) {
                return Some(chosen.into_iter().cloned().collect());
            }
        }
    }
    None
}

/// `element` of `all` found by where it is: the nearest to its place, one.
pub fn near_words(all: &[Found], element: &str) -> Option<Vec<Word>> {
    let f = all
        .iter()
        .find(|f| f.candidate.element.as_str() == element)?;
    let p = place(f)?;
    let words = vec![
        Word {
            key: "near",
            value: json!(p.map(rounded)),
        },
        Word {
            key: "first",
            value: json!(1),
        },
    ];
    let one: BTreeSet<String> = [element.to_owned()].into();
    let refs: Vec<&Word> = words.iter().collect();
    (found(all, f.candidate.kind, &refs).as_ref() == Some(&one)).then_some(words)
}

/// A number as a script writes it: no trailing zeros.
fn number(x: f64) -> String {
    let s = format!("{:.4}", rounded(x));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// A word's value as the script writes it.
fn written(w: &Word, names: &Names) -> String {
    let length = matches!(w.key, "x" | "y" | "z" | "radius" | "length");
    match (&w.value, w.key) {
        (Value::String(s), "made_by") => names
            .maker
            .as_ref()
            .filter(|(maker, _)| maker == s)
            .map(|(_, var)| var.clone())
            .unwrap_or_else(|| format!("{s:?}")),
        (Value::String(s), "form") => format!(":{s}"),
        (Value::String(s), "normal" | "along") if !s.starts_with('-') => format!(":{s}"),
        (Value::String(s), _) => format!("{s:?}"),
        (Value::Number(n), _) if length => {
            let x = n.as_f64().unwrap_or(0.0);
            names
                .lengths
                .iter()
                .find(|(_, v)| close(*v, x) && x.abs() > 1e-9)
                .map(|(name, _)| name.clone())
                .unwrap_or_else(|| format!("{}.mm", number(x)))
        }
        (Value::Number(n), _) => n
            .as_u64()
            .map(|u| u.to_string())
            .unwrap_or_else(|| number(n.as_f64().unwrap_or(0.0))),
        (Value::Array(a), _) => {
            let each: Vec<String> = a
                .iter()
                .map(|v| {
                    let x = v.as_f64().unwrap_or(0.0);
                    if w.key == "near" {
                        format!("{}.mm", number(x))
                    } else {
                        number(x)
                    }
                })
                .collect();
            format!("[{}]", each.join(", "))
        }
        (v, _) => v.to_string(),
    }
}

/// A query as a script writes it: `knob.edges(z: height)` where it is of
/// the feature held in `receiver`, else `find(kind: :edge, ...)`.
pub fn write(kind: Kind, receiver: Option<&str>, words: &[Word], names: &Names) -> String {
    // every word found them, so every word is written
    let each: Vec<String> = words
        .iter()
        .map(|w| format!("{}: {}", w.key, written(w, names)))
        .collect();
    let method = match kind {
        Kind::Face => "faces",
        Kind::Edge => "edges",
        Kind::Vertex => "vertices",
    };
    match receiver {
        Some(r) if each.is_empty() => format!("{r}.{method}"),
        Some(r) => format!("{r}.{method}({})", each.join(", ")),
        None => {
            let mut all = vec![format!("kind: :{}", kind.word())];
            all.extend(each);
            format!("find({})", all.join(", "))
        }
    }
}
