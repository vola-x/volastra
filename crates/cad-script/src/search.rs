//! What there is, by words, the best first. An agent asks
//! for a thing by the word it knows, not by ours: "bevel", "engrave text",
//! "hollow out a box". So a word is matched by its stem, by the words that
//! mean the same ([`SAME`]) and, where nothing has it, by one spelt nearly
//! so; a rare word counts for more than a common one; and what the help's
//! topics say is looked in too, a passage at a time, so nothing in them has
//! to be read whole to be found.
//!
//! What is looked in is put together here ([`catalogue`]) and by the app,
//! which adds what only it knows: materials, finishes, its commands.

use crate::guide;
use crate::tools::{ABOUT, ALIASES, KINDS, Kind, NOT_HERE};
use std::collections::BTreeMap;

/// One thing that may be found.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    /// The heading it is shown under.
    pub kind: &'static str,
    pub id: String,
    /// What it is called, the best of all to be found by.
    pub name: String,
    /// Other words for it.
    pub words: String,
    /// What it is, in a line.
    pub what: String,
    /// What else is said of it.
    pub body: String,
    /// What is shown of it.
    pub text: String,
}

/// The headings, as an answer has them.
pub const TOOLS: &str = "tools";
pub const ACTIONS: &str = "actions";
pub const NONE_OF_ITS_OWN: &str = "no tool of its own, but";
pub const HELP: &str = "from help";
pub const TOPICS: &str = "topics";

/// Words that mean one thing to who asks. Not every pair of the language's:
/// those agents asked by and found nothing, and those a tool here has another
/// name for.
const SAME: &[&[&str]] = &[
    &["remove", "delete", "erase", "drop"],
    &["cancel", "stop", "abort", "interrupt"],
    &[
        "picture",
        "screenshot",
        "image",
        "render",
        "photo",
        "look",
        "snapshot",
    ],
    &["mass", "weight", "weigh", "density", "heavy"],
    &["interference", "clash", "collision", "overlap", "intersect"],
    &["hide", "show", "visible", "visibility", "invisible"],
    &["finish", "color", "colour", "paint", "appearance"],
    &[
        "variable",
        "parameter",
        "equation",
        "expression",
        "formula",
        "parametric",
    ],
    &["relation", "constraint", "constrain"],
    &["dimension", "size", "measurement"],
    &["duplicate", "copy", "clone"],
    &["move", "translate", "shift", "position", "place"],
    &["rotate", "turn", "spin"],
    &["export", "write", "step", "stl", "3mf"],
    &["import", "load"],
    &["insert", "add", "put"],
    &["component", "instance", "assembly"],
    &["mate", "joint", "constrain", "assemble", "attach"],
    &["list", "tree", "outline", "contents"],
    &["hexagon", "polygon", "octagon", "pentagon", "triangle"],
    &["rectangle", "square"],
    &["measure", "distance", "gap", "clearance"],
    &["configuration", "variant", "version"],
    &["groove", "channel", "slot"],
    &["inch", "unit", "imperial", "mm"],
    &["origin", "centre"],
    &["rollback", "roll", "bar"],
    &["suppress", "disable", "skip"],
    &["error", "fail", "failing", "broken", "wrong"],
];

/// Words that say nothing of what is meant.
const IDLE: &[&str] = &[
    "a", "an", "the", "to", "of", "in", "on", "for", "with", "how", "do", "does", "i", "my", "is",
    "it", "and", "or", "can", "what", "which", "by", "from", "into", "at", "all", "me", "want",
    "need", "use", "using", "there", "be", "this", "that", "some", "one", "please",
];

/// Words that nearly everything here does: they count for little.
const FAINT: &[&str] = &[
    "make", "create", "add", "new", "tool", "feature", "set", "get", "change",
];

/// A word as it is matched: lower case, British, without its ending, so
/// "engraving" and "engrave" are one.
fn stem(word: &str) -> String {
    let w = word.to_lowercase();
    let w = match w.as_str() {
        "center" | "centers" | "centered" => "centre".to_owned(),
        "colors" | "color" => "colour".to_owned(),
        _ => w,
    };
    let has_vowel = |s: &str| s.contains(['a', 'e', 'i', 'o', 'u', 'y']);
    let cut = |end: &str, least: usize| -> Option<String> {
        let s = w.strip_suffix(end)?;
        (s.len() >= least && has_vowel(s)).then(|| s.to_owned())
    };
    let mut out = if let Some(s) = cut("ies", 2) {
        format!("{s}y")
    } else if let Some(s) = cut("ing", 3).or_else(|| cut("ed", 3)) {
        // drilled, tapped: tap has one p, drill keeps both its l
        let b = s.as_bytes();
        let twice = b.len() > 3 && b[b.len() - 1] == b[b.len() - 2];
        if twice && !matches!(b[b.len() - 1], b'l' | b's' | b'e') {
            s[..s.len() - 1].to_owned()
        } else {
            s
        }
    } else if w.ends_with("ss") {
        w.clone()
    } else if let Some(s) = cut("s", 3) {
        s
    } else {
        w.clone()
    };
    if out.len() > 3 && out.ends_with('e') {
        out.pop();
    }
    out
}

/// A text's words.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(stem)
}

/// Whether two words are one but for a letter or two.
fn nearly(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let most = match a.len() {
        0..=3 => return false,
        4..=6 => 1,
        _ => 2,
    };
    if a.len().abs_diff(b.len()) > most {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (before + usize::from(x != y)).min(row[j] + 1).min(here + 1);
            before = here;
        }
    }
    row[b.len()] <= most
}

/// What an entry is matched by: each of its words, with how much one found
/// there counts for.
fn index(e: &Entry) -> BTreeMap<String, f64> {
    let mut out: BTreeMap<String, f64> = BTreeMap::new();
    for (weight, text) in [
        (8.0, &e.name),
        (7.5, &e.words),
        (3.5, &e.what),
        (1.5, &e.body),
    ] {
        for w in words(text) {
            let had = out.entry(w).or_default();
            *had = had.max(weight);
        }
    }
    out
}

/// How well `word` is matched in an entry's words.
fn matched(word: &str, same: &[String], index: &BTreeMap<String, f64>) -> f64 {
    let mut best = index.get(word).copied().unwrap_or(0.0);
    for s in same {
        best = best.max(index.get(s).copied().unwrap_or(0.0) * 0.7);
    }
    // the start of a word, either way round
    if best < 4.0 && word.len() >= 3 {
        for (t, weight) in index {
            if t.starts_with(word) || t.len() >= 4 && word.starts_with(t.as_str()) {
                best = best.max(weight * 0.5);
            }
        }
    }
    best
}

/// The entries `asked` means, by their places, the best first; none where no
/// word of it is anywhere.
pub fn rank(asked: &str, all: &[Entry]) -> Vec<usize> {
    let mut want: Vec<String> = asked
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if want.iter().any(|w| !IDLE.contains(&w.as_str())) {
        want.retain(|w| !IDLE.contains(&w.as_str()));
    }
    let indexes: Vec<BTreeMap<String, f64>> = all.iter().map(index).collect();
    let mut score = vec![0.0; all.len()];
    let mut whole = 0.0;
    let mut have = vec![0.0; all.len()];
    want.dedup();
    for w in &want {
        let faint = FAINT.contains(&w.as_str());
        let mut word = stem(w);
        let same: Vec<String> = SAME
            .iter()
            .filter(|g| g.iter().any(|x| stem(x) == word))
            .flat_map(|g| g.iter().map(|x| stem(x)))
            .filter(|x| *x != word)
            .collect();
        let of =
            |word: &str| -> Vec<f64> { indexes.iter().map(|i| matched(word, &same, i)).collect() };
        let mut found = of(&word);
        if found.iter().all(|n| *n == 0.0)
            && let Some(near) = indexes
                .iter()
                .flat_map(|i| i.iter())
                .filter(|(t, _)| nearly(&word, t))
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(t, _)| t.clone())
        {
            word = near;
            found = of(&word);
        }
        let n = found.iter().filter(|n| **n >= 1.0).count().max(1);
        let rare = (1.0 + all.len() as f64 / n as f64).ln() * if faint { 0.2 } else { 1.0 };
        whole += rare;
        for (i, m) in found.iter().enumerate() {
            score[i] += m * rare;
            if *m > 0.0 {
                have[i] += rare;
            }
        }
    }
    // one with every word of it is meant more than one with a word said twice
    let mut out: Vec<(f64, usize)> = score
        .iter()
        .zip(&have)
        .enumerate()
        .filter(|(_, (s, _))| **s > 0.0)
        .map(|(i, (s, h))| {
            // what an agent can call comes before the app's own commands,
            // most of which only open a panel for the user
            let kind = if all[i].kind == "commands" { 0.55 } else { 1.0 };
            (s * kind * (0.35 + 0.65 * h / whole), i)
        })
        .collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let best = out.first().map_or(0.0, |x| x.0);
    out.retain(|(s, _)| *s >= best * 0.4);
    out.into_iter().map(|(_, i)| i).collect()
}

/// The best of `asked` in `all`: at most `most`, and of one kind no more than
/// leaves room for the others; with how many more there are.
pub fn best(asked: &str, all: &[Entry], most: usize) -> (Vec<usize>, usize) {
    let ranked = rank(asked, all);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out = vec![];
    for i in &ranked {
        let n = kinds.entry(all[*i].kind).or_default();
        let room = match all[*i].kind {
            TOOLS | ACTIONS => 4,
            _ => 3,
        };
        if *n < room && out.len() < most {
            *n += 1;
            out.push(*i);
        }
    }
    let more = ranked.len() - out.len();
    (out, more)
}

/// What to use where there is no tool called `said`: what makes it where that
/// is known, else the tools it may have meant.
pub fn instead_of_tool(said: &str) -> String {
    let mut all = catalogue();
    all.retain(|e| matches!(e.kind, TOOLS | NONE_OF_ITS_OWN));
    let said = said.replace('_', " ");
    let ranked = rank(&said, &all);
    match ranked.first().map(|i| &all[*i]) {
        Some(e) if e.kind == NONE_OF_ITS_OWN => e.what.clone(),
        Some(_) => {
            let near: Vec<&str> = ranked
                .iter()
                .map(|i| &all[*i])
                .filter(|e| e.kind == TOOLS)
                .take(3)
                .map(|e| e.id.as_str())
                .collect();
            format!("there is {} (tool.list has them all)", near.join(", "))
        }
        None => "tool.list has them all, by what each is for".into(),
    }
}

/// The actions an unknown one may have meant, best first.
pub fn actions_like(said: &str) -> Vec<String> {
    let mut all = catalogue();
    all.retain(|e| e.kind == ACTIONS);
    rank(&said.replace(['.', '_'], " "), &all)
        .into_iter()
        .take(3)
        .map(|i| all[i].id.clone())
        .collect()
}

/// The sentences of `passage` that `asked` is about, where it is long.
fn about(asked: &str, passage: &str) -> String {
    const ROOM: usize = 280;
    if passage.chars().count() <= ROOM {
        return passage.to_owned();
    }
    let want: Vec<String> = words(asked).collect();
    let said: Vec<&str> = passage.split_inclusive(". ").collect();
    let best = said
        .iter()
        .enumerate()
        .max_by_key(|(i, s)| {
            let n = words(s).filter(|w| want.contains(w)).count();
            (n, std::cmp::Reverse(*i))
        })
        .map_or(0, |(i, _)| i);
    let mut out = String::new();
    for s in &said[best..] {
        if !out.is_empty() && out.chars().count() + s.chars().count() > ROOM {
            break;
        }
        out.push_str(s);
    }
    out.trim().to_owned()
}

/// What an entry shows for `asked`: a passage of the help the part of it
/// that is asked about.
pub fn shown(asked: &str, e: &Entry) -> String {
    match e.kind {
        HELP => format!("{}  ({})", about(asked, &e.text), e.id),
        _ => e.text.clone(),
    }
}

/// What there is whatever the app holds: the tools (whose commands' words the
/// app adds), what there is no tool for, the actions, the topics and what
/// they say.
pub fn catalogue() -> Vec<Entry> {
    let mut out = vec![];
    for a in ABOUT.iter().filter(|a| a.kind != Kind::Not) {
        let id = a.id.strip_prefix("feature.").unwrap_or(a.id);
        let aliases: Vec<&str> = ALIASES
            .iter()
            .filter(|(_, t, ..)| *t == id)
            .map(|(n, ..)| *n)
            .collect();
        let heading = KINDS
            .iter()
            .find(|(k, _)| *k == a.kind)
            .map_or("", |(_, h)| *h);
        out.push(Entry {
            kind: TOOLS,
            id: id.to_owned(),
            name: id.to_owned(),
            words: format!("{} {}", a.words, aliases.join(" ")),
            what: a.what.to_owned(),
            body: format!("{} {heading}", a.mind),
            text: format!("{id}  {}", a.what),
        });
    }
    for n in NOT_HERE {
        out.push(Entry {
            kind: NONE_OF_ITS_OWN,
            id: n.name.to_owned(),
            name: n.words.to_owned(),
            what: n.instead.to_owned(),
            text: format!("{}: {}", n.name, n.instead),
            ..Entry::default()
        });
    }
    for a in crate::actions::ALL {
        let args: Vec<String> = a
            .args
            .iter()
            .map(|x| format!("{} {}", x.name, x.what))
            .collect();
        out.push(Entry {
            kind: ACTIONS,
            id: a.id.to_owned(),
            name: a.id.to_owned(),
            what: a.what.to_owned(),
            body: format!("{} {}", a.more, args.join(" ")),
            text: crate::reference::signature(a),
            ..Entry::default()
        });
    }
    for (name, what) in guide::TOPICS {
        out.push(Entry {
            kind: TOPICS,
            id: (*name).to_owned(),
            name: (*name).to_owned(),
            what: (*what).to_owned(),
            text: format!("help {name}  {what}"),
            ..Entry::default()
        });
    }
    for (topic, passage) in guide::passages() {
        // `- word: what it is`, and a shape, `- {"circle": …`: named so
        let bullet = passage.strip_prefix("- ").unwrap_or(&passage);
        let name = match bullet.strip_prefix("{\"") {
            Some(shape) => shape.split('"').next().unwrap_or_default().to_owned(),
            None => bullet
                .split_once(": ")
                .map(|(n, _)| n)
                .filter(|n| passage.starts_with("- ") && n.split_whitespace().count() <= 2)
                .unwrap_or_default()
                .to_owned(),
        };
        out.push(Entry {
            kind: HELP,
            id: format!("help {topic}"),
            name,
            body: passage.clone(),
            text: bullet.to_owned(),
            ..Entry::default()
        });
    }
    out
}
