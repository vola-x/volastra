//! The engine's options from the environment the launcher gives: every
//! variable, spelled well and badly, and what a value that cannot be
//! read leaves; nothing is read from anywhere else.

use cad_model::{BUDGET, Options};
use std::path::PathBuf;

fn from(vars: &[(&str, &str)]) -> Options {
    Options::from_vars(|k| {
        vars.iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| (*v).to_string())
    })
}

#[test]
fn no_variable_gives_the_defaults_and_each_gives_its_option() {
    let d = Options::default();
    assert_eq!(from(&[]), d);
    assert_eq!((d.threads, d.undo_budget, d.results_kept), (0, BUDGET, 8));
    assert!(d.journal_dir.is_none() && d.save_feature_results);
    assert_eq!(from(&[("CAD_ENGINE_THREADS", "4")]).threads, 4);
    assert_eq!(from(&[("CAD_ENGINE_UNDO_MB", "64")]).undo_budget, 64 << 20);
    assert_eq!(from(&[("CAD_ENGINE_RESULTS_KEPT", "3")]).results_kept, 3);
    assert_eq!(
        from(&[("CAD_ENGINE_JOURNAL", "/var/j")]).journal_dir,
        Some(PathBuf::from("/var/j"))
    );
    assert!(!from(&[("CAD_ENGINE_SAVE_FEATURES", "0")]).save_feature_results);
}

/// Values with spaces around them are read; ones that are not a count of
/// the right kind are the default's, never a panic and never a guess.
#[test]
fn a_value_that_cannot_be_read_is_the_default_and_spaces_do_not_matter() {
    let d = Options::default();
    for bad in [
        "",
        " ",
        "x",
        "1.5",
        "-1",
        "1e3",
        "0x10",
        "four",
        "٤",
        "1 2",
        "+",
        "99999999999999999999999999",
    ] {
        let o = from(&[
            ("CAD_ENGINE_THREADS", bad),
            ("CAD_ENGINE_UNDO_MB", bad),
            ("CAD_ENGINE_RESULTS_KEPT", bad),
        ]);
        assert_eq!(
            (o.threads, o.undo_budget, o.results_kept),
            (d.threads, d.undo_budget, d.results_kept),
            "{bad:?}"
        );
    }
    let o = from(&[
        ("CAD_ENGINE_THREADS", "  6\n"),
        ("CAD_ENGINE_UNDO_MB", "\t32 "),
        ("CAD_ENGINE_RESULTS_KEPT", " 2 "),
        ("CAD_ENGINE_SAVE_FEATURES", " 0 "),
    ]);
    assert_eq!(
        (
            o.threads,
            o.undo_budget,
            o.results_kept,
            o.save_feature_results
        ),
        (6, 32 << 20, 2, false)
    );
    // a count of results kept of 0 keeps none: read as the default
    assert_eq!(
        from(&[("CAD_ENGINE_RESULTS_KEPT", "0")]).results_kept,
        d.results_kept
    );
    // a budget of 0 is a budget (the newest step is kept)
    assert_eq!(from(&[("CAD_ENGINE_UNDO_MB", "0")]).undo_budget, 0);
    // a folder named by nothing or by spaces is none
    for blank in ["", "   ", "\n"] {
        assert!(
            from(&[("CAD_ENGINE_JOURNAL", blank)]).journal_dir.is_none(),
            "{blank:?}"
        );
    }
    // anything but 0 keeps the results
    for on in ["1", "yes", "false", "", "00"] {
        assert!(
            from(&[("CAD_ENGINE_SAVE_FEATURES", on)]).save_feature_results,
            "{on:?}"
        );
    }
}

/// A budget in megabytes too large to count in bytes does not wrap to a
/// small one: the engine would keep one step and say nothing.
#[test]
fn a_budget_too_large_for_bytes_is_not_a_small_one() {
    let o = from(&[("CAD_ENGINE_UNDO_MB", &(1u64 << 46).to_string())]);
    assert!(o.undo_budget >= 1 << 40, "{} bytes", o.undo_budget);
    let o = from(&[("CAD_ENGINE_UNDO_MB", &u64::MAX.to_string())]);
    assert!(o.undo_budget >= 1 << 40, "{} bytes", o.undo_budget);
}
