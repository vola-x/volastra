//! The app's voice, checked. [`check`] holds a sentence to the kernel's
//! rules (`kernel/tests/test_messages.py`: VoiceTests, a refusal is a
//! capitalised sentence that never names the engine nor quotes a repr;
//! ElementTests, a pick is named by its kind, never the engine's number)
//! and to the app's for text in the UI (British spelling; "…" one
//! character). [`title_case`] and [`sentence_case`] hold a command's
//! title and a heading to their case as well.
//!
//! The engine's reasons (`Verdict::Refused`, `Lost`) pass the same check:
//! its tests call it on every reason it can give.

use thiserror::Error;

/// Why a text is not in the app's voice.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Fault {
    #[error("it is empty")]
    Empty,
    #[error("it starts in lower case")]
    NotCapitalised,
    #[error("it names the engine ({0})")]
    NamesEngine(&'static str),
    #[error("it quotes a value as code prints it ({0})")]
    Repr(&'static str),
    #[error("it names an element by the engine's number ({0})")]
    EngineNumber(String),
    #[error("it writes three dots for the one character \u{2026}")]
    Dots,
    #[error("it spells {0} the American way")]
    American(String),
    #[error("it has a space at an end, or two together")]
    Spaces,
    #[error("{0} wants a capital in a title")]
    NotTitleCase(String),
    #[error("{0} is a small word: no capital between others in a title")]
    SmallWord(String),
    #[error("{0} wants no capital in a heading")]
    NotSentenceCase(String),
}

/// The engines behind the app, which its words never name.
const ENGINES: [(&str, &str); 4] = [
    ("freecad", "FreeCAD"),
    ("opencascade", "OpenCASCADE"),
    ("open cascade", "Open CASCADE"),
    ("occt", "OCCT"),
];

/// What code prints and a sentence never shows: a value quoted, a
/// placeholder left, a path, an `Option` or `Result`.
const REPRS: [&str; 7] = ["\"", "{", "}", "::", "Some(", "Ok(", "Err("];

/// The beginnings of words spelt the American way (colour, grey).
const AMERICAN: [(&str, &str); 7] = [
    ("center", "centre"),
    ("color", "colour"),
    ("gray", "grey"),
    ("behavior", "behaviour"),
    ("analyz", "analys"),
    ("favor", "favour"),
    ("meter", "metre"),
];

/// A sentence in the app's voice: a capitalised sentence that never
/// names the engine, quotes a value as code prints it or names an element
/// by the engine's number ("That edge", never `Edge12`), spelt the
/// British way, "…" one character.
pub fn check(text: &str) -> Result<(), Fault> {
    if text.trim().is_empty() {
        return Err(Fault::Empty);
    }
    if text != text.trim() || text.contains("  ") {
        return Err(Fault::Spaces);
    }
    if text.chars().next().is_some_and(char::is_lowercase) {
        return Err(Fault::NotCapitalised);
    }
    let lower = text.to_lowercase();
    for (word, name) in ENGINES {
        let found = if word.contains(' ') || word.len() > 4 {
            lower.contains(word)
        } else {
            words(&lower).any(|w| w == word)
        };
        if found {
            return Err(Fault::NamesEngine(name));
        }
    }
    if let Some(r) = REPRS.iter().find(|r| text.contains(**r)) {
        return Err(Fault::Repr(r));
    }
    // an opening quote: at the start, or after a space or a bracket; an
    // apostrophe inside or after a word is English (profile's, bodies')
    let mut before = ' ';
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}') && (before.is_whitespace() || before == '(') {
            return Err(Fault::Repr("'"));
        }
        before = c;
    }
    for w in words(text) {
        let digits = w.trim_start_matches(char::is_alphabetic);
        let name = &w[..w.len() - digits.len()];
        if !digits.is_empty()
            && digits.chars().all(|c| c.is_ascii_digit())
            && matches!(name, "Face" | "Edge" | "Vertex" | "Geo")
        {
            return Err(Fault::EngineNumber(w.to_owned()));
        }
    }
    if text.contains("...") {
        return Err(Fault::Dots);
    }
    if let Some(w) = words(&lower).find(|w| AMERICAN.iter().any(|(us, _)| w.starts_with(us))) {
        return Err(Fault::American(w.to_owned()));
    }
    Ok(())
}

/// Small words a title leaves in lower case between others: articles and
/// conjunctions always; prepositions of four letters or fewer, unless
/// they are a phrasal verb's particle ("Sign In"), which a check cannot
/// tell, so those may be either.
const ARTICLES: [&str; 7] = ["a", "an", "the", "and", "or", "nor", "but"];
const PREPOSITIONS: [&str; 12] = [
    "to", "in", "on", "of", "with", "by", "for", "at", "from", "as", "into", "up",
];

/// A command's title (`Tool::title`, a choice's label): in the app's
/// voice, every word capitalised but small ones between others ("Roll
/// Back to Here"); a part after `/` or `-` too ("Revolved Boss/Base").
pub fn title_case(text: &str) -> Result<(), Fault> {
    check(text)?;
    let all: Vec<&str> = text.split(' ').collect();
    for (i, word) in all.iter().enumerate() {
        let inside = i > 0 && i + 1 < all.len();
        for part in word.split(['/', '-']) {
            let Some(first) = part.chars().next() else {
                continue;
            };
            let lower = part.to_lowercase();
            if inside && ARTICLES.contains(&lower.as_str()) {
                if first.is_uppercase() {
                    return Err(Fault::SmallWord(part.to_owned()));
                }
            } else if inside && PREPOSITIONS.contains(&lower.as_str()) {
                continue;
            } else if first.is_lowercase() {
                return Err(Fault::NotTitleCase(part.to_owned()));
            }
        }
    }
    Ok(())
}

/// Names a heading may carry with their capitals; an axis's letter is one
/// ("From X": Freestyle's line), too short to pass as an
/// acronym.
const PROPER: [&str; 8] = [
    "Outliner",
    cad_brand::APP,
    cad_brand::PDM,
    "Velarium",
    "Flow",
    "X",
    "Y",
    "Z",
];

/// A heading (an input's label, an option's, a param's): in the app's
/// voice, sentence case as written ("Bodies to cut", "Merge result"),
/// never upper-cased (`kit::heading`); a name or an acronym keeps its
/// capitals.
pub fn sentence_case(text: &str) -> Result<(), Fault> {
    check(text)?;
    for word in text.split(' ').skip(1) {
        let capital = word.chars().next().is_some_and(char::is_uppercase);
        let acronym = word
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(char::is_uppercase)
            && word.chars().filter(|c| c.is_alphabetic()).count() > 1;
        if capital && !acronym && !PROPER.contains(&word) {
            return Err(Fault::NotSentenceCase(word.to_owned()));
        }
    }
    Ok(())
}

/// The words of `text`: its runs of letters and figures.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each rule caught on a sentence that breaks only it, and sentences
    /// that pass: an apostrophe is English, a quote is code.
    #[test]
    fn each_rule_catches_what_it_is_for_and_no_more() {
        let bad = [
            ("", Fault::Empty),
            ("Pick one more ", Fault::Spaces),
            ("Edges  2", Fault::Spaces),
            ("click the edges to round", Fault::NotCapitalised),
            ("FreeCAD could not fillet it", Fault::NamesEngine("FreeCAD")),
            ("The freecad kernel refused", Fault::NamesEngine("FreeCAD")),
            ("OCCT could not make the shell", Fault::NamesEngine("OCCT")),
            ("Open CASCADE failed", Fault::NamesEngine("Open CASCADE")),
            ("Cannot find \"Sketch001\"", Fault::Repr("\"")),
            ("Pick {n} more", Fault::Repr("{")),
            ("Not a Part::Feature", Fault::Repr("::")),
            ("Got Some(Face3)", Fault::Repr("Some(")),
            ("Cannot find 'Sketch'", Fault::Repr("'")),
            ("Edge12 is too short", Fault::EngineNumber("Edge12".into())),
            (
                "That (Face3) is not flat",
                Fault::EngineNumber("Face3".into()),
            ),
            ("Building...", Fault::Dots),
            ("Click the centerline", Fault::American("centerline".into())),
            ("Its color is grey", Fault::American("color".into())),
            ("A gray face", Fault::American("gray".into())),
        ];
        for (text, fault) in bad {
            assert_eq!(check(text), Err(fault), "{text:?}");
        }
        let good = [
            "That face is not flat",
            "The profile's sketch cannot be its path: click another sketch, or edges",
            "Select the bodies to cut. Select a face of each, or their rows in the Outliner.",
            "Every body's own: the bodies' faces",
            "Building\u{2026}",
            "2 edges at most",
            "A plane can have three references at most",
            "Click the centre of the arc",
            "Occurs once",
            "Edges of the face",
            "Direction 2",
        ];
        for text in good {
            assert_eq!(check(text), Ok(()), "{text:?}");
        }
    }

    #[test]
    fn titles_and_headings_keep_their_case() {
        for title in [
            "Revolved Boss/Base",
            "Roll Back to Here",
            "Zoom to Selection",
            "Sign In",
            "Move/Copy Bodies",
            "Cut",
        ] {
            assert_eq!(title_case(title), Ok(()), "{title:?}");
        }
        assert_eq!(
            title_case("Revolved boss/Base"),
            Err(Fault::NotTitleCase("boss".into()))
        );
        assert_eq!(
            title_case("Fillet And Chamfer"),
            Err(Fault::SmallWord("And".into()))
        );
        for heading in [
            "Bodies to cut",
            "Merge result",
            "Direction 2",
            "Faces in the Outliner",
            "STEP files",
        ] {
            assert_eq!(sentence_case(heading), Ok(()), "{heading:?}");
        }
        assert_eq!(
            sentence_case("Bodies To Cut"),
            Err(Fault::NotSentenceCase("To".into()))
        );
    }
}
