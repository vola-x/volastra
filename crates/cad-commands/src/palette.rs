//! Fuzzy search for the command palette. Deterministic, dependency-free,
//! Sublime/VS Code style scoring: subsequence match with bonuses for word
//! starts and consecutive runs, searching title, id and keywords: the
//! title and keywords in the language showing and in English, so a command is
//! found by its English words in every language.

use crate::command::{CommandContext, CommandSpec};
use crate::registry::CommandRegistry;

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteMatch<'a> {
    pub spec: &'a CommandSpec,
    pub score: i32,
    /// How well its words match, best first ([`match_class`]): what the
    /// palette ranks by before anything else.
    pub class: u8,
    /// Byte indices into `spec.title` to highlight (empty when the match came
    /// from the id or a keyword).
    pub title_highlights: Vec<usize>,
}

/// Scores `needle` against `haystack`; `None` when it is not a subsequence.
pub fn fuzzy_score(needle: &str, haystack: &str) -> Option<(i32, Vec<usize>)> {
    if needle.is_empty() {
        return Some((0, vec![]));
    }
    let hay: Vec<char> = haystack.chars().collect();
    let hay_lower: Vec<char> = haystack.to_lowercase().chars().collect();
    let needle: Vec<char> = needle.to_lowercase().chars().collect();
    let mut score = 0;
    let mut positions = Vec::with_capacity(needle.len());
    let mut h = 0usize;
    let mut prev: Option<usize> = None;
    for &n in &needle {
        let mut found = None;
        while h < hay_lower.len() {
            if hay_lower[h] == n {
                found = Some(h);
                h += 1;
                break;
            }
            h += 1;
        }
        let pos = found?;
        let mut gain = 1;
        if pos == 0 || !hay[pos - 1].is_alphanumeric() {
            gain += 8; // word start
        } else if hay[pos].is_uppercase() && hay[pos - 1].is_lowercase() {
            gain += 6; // camelCase boundary
        }
        if let Some(p) = prev
            && p + 1 == pos
        {
            gain += 5; // consecutive
        }
        if let Some(p) = prev {
            gain -= ((pos - p - 1) as i32).min(5); // gap penalty
        }
        score += gain;
        prev = Some(pos);
        positions.push(pos);
    }
    // shorter haystacks win ties
    score -= (hay.len() as i32) / 8;
    let byte_positions = positions
        .into_iter()
        .map(|ci| haystack.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(0))
        .collect();
    Some((score, byte_positions))
}

/// How a command's words answer `query`: 0 its whole title, 1 every word of
/// the query starts a word of the title, 2 the same of a keyword, 3 its
/// letters found scattered. So "slo" is Straight Slot before Show Log.
pub fn match_class(query: &str, spec: &CommandSpec) -> u8 {
    let query = query.trim().to_lowercase();
    let titles = [spec.title(), spec.english_title()];
    if titles
        .iter()
        .any(|t| t.trim_end_matches('…').to_lowercase() == query)
    {
        return 0;
    }
    let starts = |text: &str| {
        let text = text.to_lowercase();
        query.split_whitespace().all(|q| {
            text.split(|c: char| !c.is_alphanumeric())
                .any(|w| w.starts_with(q))
        })
    };
    if titles.iter().any(|t| starts(t)) {
        1
    } else if spec
        .keywords()
        .iter()
        .chain(spec.english_keywords())
        .any(|k| starts(k))
    {
        2
    } else {
        3
    }
}

/// Ranks the commands available in `ctx` for `query`. An empty query returns
/// every available command in registration order.
pub fn search<'a>(
    registry: &'a CommandRegistry,
    ctx: &CommandContext,
    query: &str,
) -> Vec<PaletteMatch<'a>> {
    let query = query.trim();
    let mut out: Vec<PaletteMatch<'a>> = registry
        .available(ctx)
        .filter(|spec| spec.category != crate::command::Category::Internal)
        .filter_map(|spec| {
            if query.is_empty() {
                return Some(PaletteMatch {
                    spec,
                    score: 0,
                    class: 0,
                    title_highlights: vec![],
                });
            }
            let mut best: Option<(i32, Vec<usize>)> = fuzzy_score(query, spec.title());
            let english = Some(spec.english_title()).filter(|e| *e != spec.title());
            let candidates = std::iter::once(spec.id.0)
                .chain(english)
                .chain(spec.keywords().iter().copied())
                .chain(spec.english_keywords().iter().copied());
            for text in candidates {
                if let Some((s, _)) = fuzzy_score(query, text) {
                    let s = s - 2; // prefer title matches when equal
                    if best.as_ref().is_none_or(|(b, _)| s > *b) {
                        best = Some((s, vec![]));
                    }
                }
            }
            best.map(|(score, title_highlights)| PaletteMatch {
                spec,
                score,
                class: match_class(query, spec),
                title_highlights,
            })
        })
        .collect();
    if !query.is_empty() {
        out.sort_by(|a, b| {
            a.class
                .cmp(&b.class)
                .then_with(|| b.score.cmp(&a.score))
                .then_with(|| a.spec.title().cmp(b.spec.title()))
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Category;

    #[test]
    fn subsequence_and_word_start_bonus() {
        let (exact, hl) = fuzzy_score("line", "Line").unwrap();
        let (loose, _) = fuzzy_score("line", "Polyline").unwrap();
        assert!(exact > loose);
        assert_eq!(hl, vec![0, 1, 2, 3]);
        assert!(fuzzy_score("xyz", "Line").is_none());
        assert!(fuzzy_score("ex", "Extrude").unwrap().0 > fuzzy_score("ex", "Index").unwrap().0);
    }

    #[test]
    fn search_ranks_titles_first() {
        let r = CommandRegistry::with_builtins();
        let ctx = CommandContext {
            document_open: true,
            sketch_active: true,
            selection_count: 0,
            ..Default::default()
        };
        let results = search(&r, &ctx, "lin");
        assert_eq!(
            results[0].spec.id.0,
            "sketch.line",
            "{:?}",
            results.iter().map(|m| m.spec.id.0).collect::<Vec<_>>()
        );
        assert!(search(&r, &ctx, "").len() > 10);
    }

    /// A command is found by its title and keywords in the language showing
    /// and in English, whichever language shows.
    #[test]
    fn a_command_is_found_in_english_and_in_the_language_showing() {
        use cad_words::{Language, in_language};
        let r = CommandRegistry::with_builtins();
        let ctx = CommandContext {
            document_open: true,
            ..Default::default()
        };
        let finds = |q: &str| {
            search(&r, &ctx, q)
                .iter()
                .any(|m| m.spec.id.0 == "feature.extrude")
        };
        assert_eq!(
            r.get("feature.extrude").unwrap().keywords(),
            ["pad", "boss"]
        );
        assert!(finds("boss"));
        in_language(Language::Accented, || {
            assert_eq!(
                r.get("feature.extrude").unwrap().keywords(),
                ["páád", "bóóšš"]
            );
            assert!(finds("bóóšš"), "the keyword showing");
            assert!(finds("boss"), "the English keyword");
            assert!(finds("Extruded"), "the English title");
        });
    }

    /// What only a developer or a dialog runs is not in a
    /// user's palette: Autosave Now is a developer's (Debug, dropped
    /// outside debug builds), and Recover Documents is the recovery offer's
    /// buttons (Internal, never listed).
    #[test]
    fn developer_and_dialog_commands_stay_out_of_the_palette() {
        let r = CommandRegistry::with_builtins();
        let category = |id: &str| r.get(id).unwrap().category;
        assert_eq!(category("debug.autosave"), Category::Debug);
        assert!(
            r.get("debug.autosave")
                .unwrap()
                .title()
                .starts_with("Debug: ")
        );
        assert_eq!(category("file.recover"), Category::Internal);
        let ctx = CommandContext {
            document_open: true,
            ..Default::default()
        };
        let ids =
            |q: &str| -> Vec<&str> { search(&r, &ctx, q).iter().map(|m| m.spec.id.0).collect() };
        assert!(!ids("recover").contains(&"file.recover"));
        assert!(!ids("").contains(&"file.recover"));
    }
}
