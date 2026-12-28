//! The conformance suite:
//! every check of `cad_tools::conformance` over every contract in
//! `ALL`, without the app. A new tool is covered once its contract is in
//! `ALL`; a failure names the tool and what breaks.
//!
//! The engine's half (each named set read by its helper on generated
//! parts; `Refused`, `Lost` and `Ambiguous` coming back as they should)
//! runs in the engine's tests (step 2), from `conformance::READS`.

use cad_tools::conformance::{self, READS};
use cad_tools::{ALL, OptKind, Picks, Tool, messages, voice};
use std::collections::BTreeSet;

/// Runs `check` over every contract; fails listing every problem.
fn over_all(check: fn(&Tool) -> Vec<String>) {
    let failures: Vec<String> = ALL
        .iter()
        .flat_map(|t| check(t).into_iter().map(move |f| format!("{}: {f}", t.id)))
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn every_input_names_a_set_and_has_a_prompt() {
    over_all(conformance::inputs_name_sets);
}

#[test]
fn ids_conditions_and_partners_hold_together() {
    over_all(conformance::ids);
}

#[test]
fn every_text_is_in_cads_voice() {
    over_all(conformance::voice);
    let mut failures = vec![];
    let made = messages::made();
    for text in messages::ALL
        .iter()
        .map(|m| m.english())
        .chain(made.iter().map(String::as_str))
    {
        if let Err(fault) = voice::check(text) {
            failures.push(format!("{text:?}: {fault}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn counts_give_needs_more_and_too_many_with_their_sentences() {
    over_all(conformance::counts);
}

#[test]
fn rules_give_their_verdicts_and_sentences() {
    over_all(conformance::rules);
}

#[test]
fn a_selection_made_first_fills_the_inputs_in_order() {
    over_all(conformance::fill_order);
}

#[test]
fn tab_follows_the_inputs() {
    over_all(conformance::tab_order);
}

#[test]
fn the_prompt_shown_is_the_first_input_wanting_picks() {
    over_all(conformance::prompts);
}

#[test]
fn each_qualifier_refuses_with_its_sentence() {
    over_all(conformance::qualifiers);
}

#[test]
fn each_option_is_a_choice_of_several_or_a_switch() {
    over_all(conformance::options);
}

#[test]
fn params_start_in_their_range_with_a_handle_of_their_kind() {
    over_all(conformance::params);
}

/// Each contract starts its command, and its title is the command's
/// (the panel's title names the tool); each key an option names is a
/// command; ids are unique.
#[test]
fn every_gizmo_sits_where_its_place_says() {
    over_all(conformance::gizmos);
}

#[test]
fn a_panel_laid_out_holds_everything_once() {
    over_all(conformance::sections);
}

/// A tool on the one panel lays its panel out: its
/// sections say where each box, field and control goes, and each
/// action runs a command.
#[test]
fn every_tool_on_the_panel_is_laid_out() {
    let commands = cad_commands::builtin::all();
    let title = |id: &str| commands.iter().find(|c| c.id.0 == id).map(|c| c.title());
    let mut failures = vec![];
    for t in cad_tools::ON_PANEL {
        if t.sections.is_empty() {
            failures.push(format!("{}: on the panel with no sections", t.id));
        }
        if !ALL.iter().any(|a| a.id == t.id) {
            failures.push(format!("{}: on the panel, not in ALL", t.id));
        }
        for s in t.sections {
            for item in s.items {
                if let cad_tools::Item::Action(a) = item
                    && title(a.command).is_none()
                {
                    failures.push(format!(
                        "{}: {} runs {}, no command",
                        t.id, a.label, a.command
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn every_contract_is_its_command() {
    let commands = cad_commands::builtin::all();
    let title = |id: &str| commands.iter().find(|c| c.id.0 == id).map(|c| c.title());
    let mut ids = BTreeSet::new();
    let mut failures = vec![];
    for t in ALL {
        if !ids.insert(t.id) {
            failures.push(format!("{}: two contracts", t.id));
        }
        // the panel's title names the tool; a command that asks for more
        // before it acts (a file, Import…) ends in "…"
        match title(t.id) {
            Some(title)
                if title == t.title.english()
                    || title.strip_suffix('\u{2026}') == Some(t.title.english()) => {}
            got => failures.push(format!(
                "{}: titled {:?}, its command {got:?}",
                t.id, t.title
            )),
        }
        if t.version == 0 {
            failures.push(format!("{}: version 0", t.id));
        }
        for o in t.options {
            let keys: Vec<&str> = match &o.kind {
                OptKind::OneOf { choices, .. } => choices.iter().filter_map(|c| c.key).collect(),
                OptKind::Switch { key, .. } => key.iter().copied().collect(),
                OptKind::Text => vec![],
            };
            for key in keys {
                if title(key).is_none() {
                    failures.push(format!("{}: {} runs {key}, no command", t.id, o.id));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The named sets: each name once, each set's examples taken by it, and
/// no two named sets the same.
#[test]
fn the_named_sets_are_each_their_own() {
    let mut names = BTreeSet::new();
    for (name, set) in Picks::NAMED {
        assert!(names.insert(*name), "{name} twice");
        for e in conformance::examples(*set) {
            assert!(
                set.check(&e).is_ok(),
                "{name} refuses its own example {e:?}"
            );
        }
        let same: Vec<&str> = Picks::NAMED
            .iter()
            .filter(|(n, s)| s == set && n != name)
            .map(|(n, _)| *n)
            .collect();
        assert!(same.is_empty(), "{name} is the same set as {same:?}");
        // (that a qualifier narrows only a kind its set takes is the
        // crate's own test, its fields being its own: `picks::tests`)
    }
}

/// The place for the engine's half: each pair names a named set, once,
/// and a helper. Step 2 fills it; `conformance::unread` then lists, per
/// contract, the sets no helper reads yet, which must be none for every
/// contract the engine says it supports.
#[test]
fn the_engines_half_pairs_each_set_with_its_reader() {
    let mut seen = BTreeSet::new();
    for (set, helper) in READS {
        assert!(
            Picks::NAMED.iter().any(|(n, _)| n == set),
            "{set} is no named set"
        );
        assert!(seen.insert(*set), "{set} read by two helpers");
        assert!(!helper.is_empty(), "{set} read by no helper");
    }
    // every set a contract names has its reader (the engine's tests hold
    // each to reading every example of its set)
    for tool in ALL {
        assert!(
            conformance::unread(tool).is_empty(),
            "{}: no helper reads {:?}",
            tool.id,
            conformance::unread(tool)
        );
    }
}
