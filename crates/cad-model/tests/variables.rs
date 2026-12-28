//! Variables: which names there can be and whether they can be used,
//! cycles refused and the decision held to a naive search, renames and the
//! former names they leave, bound fields followed or failed with the words
//! a card shows, deletes that ask, one undo step each, and FreeCAD's
//! expression defects (a literal of 45 characters read as 0, single
//! letters read as units, `1,5` read as 1.5) shown not to be ours.

mod common;

use cad_core::expr::{self, ExprError, RESERVED};
use cad_model::{
    Document, Followed, Model, ObjectId, Variable, Variables, does_not_fit, has_no_value, listed,
};
use common::{Toy, cases};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn vars_of(m: &Model<Toy>) -> Vec<(String, String)> {
    m.doc
        .variables()
        .list
        .iter()
        .map(|v| (v.name.clone(), v.text.clone()))
        .collect()
}

fn set(m: &mut Model<Toy>, name: &str, text: &str) -> Result<Followed, String> {
    m.set_variable(name, Some(text), None)
        .map_err(|e| e.0.english())
}

// ---------------------------------------------------------------- names

/// Names there can be: letters of any script, digits after the first,
/// underscores; case matters; not empty, not starting with a digit, no
/// spaces or operators; and the unit words, functions and the part's own
/// properties are taken.
#[test]
fn a_variable_takes_a_name_of_letters_digits_and_underscores_and_nothing_else() {
    let mut m: Model<Toy> = Model::new();
    for good in [
        "width", "_w", "w2", "länge", "幅", "Σ", "w_2_", "Width", "WIDTH", "ünï",
    ] {
        assert!(set(&mut m, good, "1").is_ok(), "{good}");
        assert!(
            set(&mut m, "probe", &format!("={good} + 1")).is_ok(),
            "{good} can be used"
        );
    }
    assert!(m.doc.variables().get("Width").is_some() && m.doc.variables().get("width").is_some());
    for bad in [
        "", " ", "2w", "w x", "w-x", "w.x", "a+b", "=w", "w(", "w)", "$w", "w!", "w\n", " w", "w ",
        "1", "·",
    ] {
        let err = set(&mut m, bad, "1").unwrap_err();
        assert!(
            err.contains("is not a valid name") || err.contains("needs a name"),
            "{bad:?}: {err}"
        );
    }
    for taken in RESERVED {
        let err = set(&mut m, taken, "1").unwrap_err();
        assert!(err.contains("is already"), "{taken}: {err}");
    }
    // a refused name leaves no variable and no step
    let steps = m.undo_count();
    assert!(set(&mut m, "mm", "1").is_err());
    assert_eq!(m.undo_count(), steps);
    assert!(m.doc.variables().get("mm").is_none());
    // a name without a value cannot be made
    assert!(
        m.set_variable("fresh", None, None)
            .unwrap_err()
            .0
            .contains("needs a value")
    );
}

/// Every name a variable may have is a name an expression can use: the
/// text that names it parses as it and as nothing else. Every one- and
/// two-letter name, and every unit word and function in every case, is
/// tried.
#[test]
fn a_name_a_variable_may_have_is_a_name_an_expression_can_use() {
    let mut names: Vec<String> = vec![];
    let letters: Vec<char> = ('a'..='z').chain('A'..='Z').collect();
    for a in &letters {
        names.push(a.to_string());
        for b in letters.iter().chain(&['_']) {
            names.push(format!("{a}{b}"));
        }
    }
    for word in RESERVED {
        let upper = word.to_uppercase();
        let mut title = word.to_string();
        title[..1].make_ascii_uppercase();
        let mixed: String = word
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if i % 2 == 1 {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            })
            .collect();
        names.extend([upper, title, mixed]);
    }
    let mut unusable = vec![];
    for name in names {
        if expr::name_problem(&name).is_some() {
            continue;
        }
        let mut m: Model<Toy> = Model::new();
        m.set_variable(&name, Some("5"), None).unwrap();
        let text = format!("={name} * 2");
        let usable = m
            .set_variable("probe", Some(&text), None)
            .map(|_| m.doc.variables().value("probe") == Ok(10.0))
            .unwrap_or(false);
        // and as the whole text, and after a number
        if !usable {
            unusable.push(name);
        }
    }
    unusable.sort();
    unusable.dedup();
    assert!(
        unusable.is_empty(),
        "accepted as names, refused in use: {unusable:?}"
    );
}

/// FreeCAD's expression defects, none of them ours: a literal of 45
/// characters is its value (FreeCAD read 0), the letters FreeCAD takes for
/// units are names (t, h, s, g, A, C, N, e: usable), `1,5` is refused
/// (FreeCAD read 1.5), `%` is no operator, a trailing operator is an error
/// with a message and never a value.
#[test]
fn freecads_expression_defects_are_not_the_models() {
    let mut m: Model<Toy> = Model::new();
    let long = format!("0.1{}1", "0".repeat(41));
    set(&mut m, "long", &long).unwrap();
    assert_eq!(m.doc.variables().value("long"), Ok(0.1));
    let huge = format!("{}.5", "9".repeat(80));
    set(&mut m, "huge", &huge).unwrap();
    assert!((m.doc.variables().value("huge").unwrap() / 1e80 - 1.0).abs() < 1e-9);
    for unit_in_freecad in ["t", "h", "s", "g", "A", "C", "N", "e", "d", "k", "u"] {
        set(&mut m, unit_in_freecad, "3").unwrap();
        set(&mut m, "probe", &format!("={unit_in_freecad} * 4")).unwrap();
        assert_eq!(
            m.doc.variables().value("probe"),
            Ok(12.0),
            "{unit_in_freecad}"
        );
    }
    for refused in [
        "1,5", "2*(5%3)", "1 +", "* 2", "(1", "1)", "w w", "3 4", "1..2", "0x10", "1e3 5",
    ] {
        let err = set(&mut m, "bad", refused);
        assert!(err.is_err(), "{refused:?} read as a value");
    }
    assert!(m.doc.variables().get("bad").is_none());
}

// --------------------------------------------------------------- cycles

/// A variable that uses itself, alone or through any number of others, is
/// refused with the variable named and nothing changed: in a chain of n
/// variables each using the next, every variable made to use one before it
/// closes a ring and is refused, every one made to use one after it is
/// taken; a ring of thirty too.
#[test]
fn a_ring_of_variables_is_refused_where_it_closes_whatever_its_length() {
    for n in [1usize, 2, 3, 7, 30] {
        let name = |k: usize| format!("v{k}");
        let build = || {
            let mut m: Model<Toy> = Model::new();
            for k in (0..n).rev() {
                let text = if k + 1 < n {
                    format!("={} + 1", name(k + 1))
                } else {
                    "1".into()
                };
                set(&mut m, &name(k), &text).unwrap();
            }
            m
        };
        let mut refused = 0;
        for k in 0..n {
            for j in 0..n {
                let mut m = build();
                let before = (vars_of(&m), m.undo_count());
                let result = set(&mut m, &name(k), &format!("={}", name(j)));
                if j <= k {
                    let err = result.unwrap_err();
                    assert_eq!(
                        err,
                        format!(
                            "{} cannot use itself, directly or through other variables",
                            name(k)
                        )
                    );
                    assert_eq!((vars_of(&m), m.undo_count()), before, "nothing changed");
                    refused += 1;
                } else {
                    result.unwrap();
                    assert!(m.doc.variables().value(&name(0)).is_ok());
                }
            }
        }
        assert_eq!(refused, n * (n + 1) / 2, "chain of {n}");
    }
}

/// The decision against a naive search: random variables over five names,
/// each text a literal, a sum of two names or a name times a literal; every
/// set the model accepts leaves variables with values, every set it refuses
/// would have made a cycle, a name that is not a variable, or is no text;
/// and the values are the reference's, to the bit.
#[derive(Clone, Debug)]
enum Text {
    Lit(i64),
    Add(usize, usize),
    Mul(usize, i64),
    Broken,
}

fn text() -> impl Strategy<Value = Text> {
    prop_oneof![
        2 => (-9i64..9).prop_map(Text::Lit),
        3 => (0usize..5, 0usize..5).prop_map(|(a, b)| Text::Add(a, b)),
        2 => (0usize..5, -3i64..4).prop_map(|(a, k)| Text::Mul(a, k)),
        1 => Just(Text::Broken),
    ]
}

const POOL: [&str; 5] = ["a", "b", "c", "d", "e"];

impl Text {
    fn show(&self) -> String {
        match self {
            Text::Lit(v) => v.to_string(),
            Text::Add(a, b) => format!("={} + {}", POOL[*a], POOL[*b]),
            Text::Mul(a, k) => format!("={} * {}", POOL[*a], k),
            Text::Broken => "= 3 +".into(),
        }
    }

    fn uses(&self) -> Vec<usize> {
        match self {
            Text::Add(a, b) => vec![*a, *b],
            Text::Mul(a, _) => vec![*a],
            _ => vec![],
        }
    }
}

/// The reference: names by index, values by recursion with a stack.
fn value_of(
    defs: &BTreeMap<usize, Text>,
    who: usize,
    stack: &mut Vec<usize>,
) -> Result<i64, &'static str> {
    if stack.contains(&who) {
        return Err("cycle");
    }
    let Some(t) = defs.get(&who) else {
        return Err("unknown");
    };
    stack.push(who);
    let v = match t {
        Text::Lit(v) => Ok(*v),
        Text::Add(a, b) => value_of(defs, *a, stack)
            .and_then(|x| value_of(defs, *b, stack).map(|y| x.wrapping_add(y))),
        Text::Mul(a, k) => value_of(defs, *a, stack).map(|x| x.wrapping_mul(*k)),
        Text::Broken => Err("broken"),
    };
    stack.pop();
    v
}

proptest! {
    #![proptest_config(cases(300))]

    #[test]
    fn the_variables_a_model_takes_are_the_ones_a_naive_search_takes(
        ops in proptest::collection::vec((0usize..5, text(), 0u8..8), 1..40),
    ) {
        let mut m: Model<Toy> = Model::new();
        let mut defs: BTreeMap<usize, Text> = BTreeMap::new();
        for (who, t, undo) in ops {
            if undo == 0 {
                // an undo: the reference follows the model's list
                m.undo().unwrap();
                defs = m
                    .doc
                    .variables()
                    .list
                    .iter()
                    .map(|v| (POOL.iter().position(|p| *p == v.name).unwrap(), reparse(&v.text)))
                    .collect();
                continue;
            }
            // would it be taken: it reads, it names only variables, no ring
            let mut trial = defs.clone();
            trial.insert(who, t.clone());
            let reads = !matches!(t, Text::Broken);
            let names_exist = t.uses().iter().all(|u| trial.contains_key(u));
            let ring = {
                let mut seen = vec![who];
                let mut todo = vec![who];
                let mut found = false;
                while let Some(x) = todo.pop() {
                    for u in trial.get(&x).map(|t| t.uses()).unwrap_or_default() {
                        if u == who { found = true; }
                        if !seen.contains(&u) { seen.push(u); todo.push(u); }
                    }
                }
                found
            };
            let taken = reads && names_exist && !ring;
            let result = set(&mut m, POOL[who], &t.show());
            prop_assert_eq!(result.is_ok(), taken, "{:?} for {}: {:?}", t, POOL[who], result);
            if taken {
                defs = trial;
            }
            for (k, name) in POOL.iter().enumerate() {
                let want = value_of(&defs, k, &mut vec![]);
                match (m.doc.variables().value(name), want) {
                    (Ok(got), Ok(want)) => prop_assert_eq!(got, want as f64, "{}", name),
                    (Err(_), Err(_)) => {}
                    (got, want) => prop_assert!(false, "{}: {:?} against {:?}", name, got, want),
                }
            }
        }
    }
}

/// The reference's reading of a text the model keeps, for an undo.
fn reparse(t: &str) -> Text {
    let t = t.trim().trim_start_matches('=').trim();
    if let Ok(v) = t.parse::<i64>() {
        return Text::Lit(v);
    }
    let idx = |s: &str| POOL.iter().position(|p| *p == s.trim()).unwrap();
    if let Some((a, b)) = t.split_once('+') {
        return Text::Add(idx(a), idx(b));
    }
    let (a, k) = t.split_once('*').unwrap();
    Text::Mul(idx(a), k.trim().parse().unwrap())
}

/// A file with a ring of variables in it (nothing refused it on the way
/// in) is read; its variables have errors instead of values, a field bound
/// to one fails saying it has no value, and nothing recurses for ever.
#[test]
fn a_ring_read_from_a_damaged_file_gives_errors_not_a_loop() {
    let vars = Variables {
        list: ["a", "b", "c"]
            .iter()
            .zip(["=b", "=c", "=a + 1"])
            .map(|(n, t)| Variable {
                name: (*n).into(),
                text: t.into(),
                comment: String::new(),
            })
            .collect(),
        renamed: BTreeMap::new(),
        configurations: Default::default(),
        properties: Default::default(),
        bodies: Default::default(),
    };
    assert!(matches!(vars.value("a"), Err(ExprError::Cycle(_))));
    assert!(vars.evaluate("=a * 2").is_err());
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let o = m.add("O", "O", Toy::Value(4), None);
    m.commit().unwrap();
    // the document with the ring and an object bound to it, as written
    let mut v = serde_json::to_value(&m.doc).unwrap();
    v["variables"] = serde_json::to_value(&vars).unwrap();
    v["objects"][o.0.to_string()]["bindings"] = serde_json::json!({"exprs": {"value": "=a"}});
    let doc: Document<Toy> = serde_json::from_value(v).unwrap();
    let mut m = Model::of(doc);
    let followed = m.follow_variables();
    assert_eq!(followed.failed, vec![o]);
    let f = m.doc.get(o).unwrap().bindings.failure.clone().unwrap();
    assert_eq!(f.summary, "a variable it uses does not have a value");
    assert!(
        f.message.contains("a uses itself") || f.message.contains("uses itself"),
        "{}",
        f.message
    );
    let listing = m.variable_listing();
    assert!(listing.iter().all(|l| l.error.is_some() && l.value == 0.0));
    // a chain of a thousand, no ring, has a value
    let chain = Variables {
        list: (0..1000)
            .map(|k| Variable {
                name: format!("v{k}"),
                text: if k == 0 {
                    "1".into()
                } else {
                    format!("=v{} + 1", k - 1)
                },
                comment: String::new(),
            })
            .collect(),
        renamed: BTreeMap::new(),
        configurations: Default::default(),
        properties: Default::default(),
        bodies: Default::default(),
    };
    assert_eq!(chain.value("v999"), Ok(1000.0));
}

// -------------------------------------------------------------- renames

fn former(m: &Model<Toy>, of: &str) -> Vec<String> {
    m.doc.variables().former(of)
}

/// The names a variable had before, through chains of renames, a rename
/// back, a name made again, a rename onto the name another had, and a
/// delete.
#[test]
fn a_rename_leaves_the_former_name_until_something_else_takes_it() {
    let mut m: Model<Toy> = Model::new();
    set(&mut m, "a", "1").unwrap();
    m.rename_variable("a", "b").unwrap();
    assert_eq!(former(&m, "b"), vec!["a"]);
    m.rename_variable("b", "c").unwrap();
    assert_eq!(former(&m, "c"), vec!["a", "b"], "all the names it had");
    assert!(former(&m, "b").is_empty());
    // back to a former name: that is its name now, not a former one
    m.rename_variable("c", "a").unwrap();
    assert_eq!(former(&m, "a"), vec!["b", "c"]);
    assert_eq!(m.doc.variables().renamed.get("a"), None);
    // a name made again is the new variable's, no longer a former name
    m.rename_variable("a", "z").unwrap();
    assert_eq!(former(&m, "z"), vec!["a", "b", "c"]);
    set(&mut m, "b", "2").unwrap();
    assert_eq!(former(&m, "z"), vec!["a", "c"]);
    // a rename onto a name another had: that name is live again
    m.rename_variable("b", "y").unwrap();
    assert_eq!(former(&m, "y"), vec!["b"]);
    m.rename_variable("y", "a").unwrap();
    assert_eq!(former(&m, "z"), vec!["c"], "a is a live name again");
    assert_eq!(former(&m, "a"), vec!["b", "y"]);
    // a delete takes the names it had
    m.delete_variable("a").unwrap();
    assert!(m.doc.variables().renamed.values().all(|now| now != "a"));
    assert_eq!(m.doc.variables().list.len(), 1);
    // the same name is no rename and no step
    let steps = m.undo_count();
    m.rename_variable("z", "z").unwrap();
    assert_eq!(m.undo_count(), steps);
    // refused: not a variable, a bad name, a taken name; nothing changes
    set(&mut m, "k", "4").unwrap();
    let before = (m.doc.variables().clone(), m.undo_count());
    for (from, to, why) in [
        ("none", "q", "No variable is called none"),
        ("k", "2k", "not a valid name"),
        ("k", "mm", "is already a unit"),
        ("k", "z", "already exists"),
        ("k", "", "needs a name"),
    ] {
        let err = m.rename_variable(from, to).unwrap_err().0;
        assert!(err.contains(why), "{from} -> {to:?}: {err}");
    }
    assert_eq!((m.doc.variables().clone(), m.undo_count()), before);
}

/// A rename follows into every text that names the variable: other
/// variables, objects bound to it; not into a longer name that contains it,
/// a unit, a function or a name that only looks alike; the text keeps what
/// it had; all one undo step.
#[test]
fn a_rename_follows_every_use_and_no_name_that_only_looks_alike() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let o = m.add("O", "Part", Toy::Value(0), None);
    let o2 = m.add("O2", "Other", Toy::Value(0), None);
    set(&mut m, "w", "10").unwrap();
    set(&mut m, "w2", "=w*2").unwrap();
    set(&mut m, "ww", "= w + w2 + 3in + 2 * max(w, 1)").unwrap();
    set(&mut m, "m2", "5").unwrap();
    set(&mut m, "area", "=2m + m2").unwrap();
    m.bind(o, "value", Some("=w + 1")).unwrap();
    m.bind(o2, "value", Some("= w2 / w")).unwrap();
    m.commit().unwrap();
    m.begin("Rename Variable").unwrap();
    m.rename_variable("w", "width").unwrap();
    m.rename_variable("m2", "sq").unwrap();
    m.commit().unwrap();
    let texts: BTreeMap<String, String> = vars_of(&m).into_iter().collect();
    assert_eq!(texts["w2"], "=width*2");
    assert_eq!(texts["ww"], "= width + w2 + 3in + 2 * max(width, 1)");
    assert_eq!(
        texts["area"], "=2m + sq",
        "the unit m is not the variable m2"
    );
    assert_eq!(m.doc.get(o).unwrap().bindings.exprs["value"], "=width + 1");
    assert_eq!(
        m.doc.get(o2).unwrap().bindings.exprs["value"],
        "= w2 / width"
    );
    // the values are what they were
    let ww = m.doc.variables().value("ww").unwrap();
    assert!((ww - (10.0 + 20.0 + 76.2 + 20.0)).abs() < 1e-9, "{ww}");
    // one undo step takes it all back
    m.undo().unwrap();
    let texts: BTreeMap<String, String> = vars_of(&m).into_iter().collect();
    assert_eq!(texts["w2"], "=w*2");
    assert_eq!(m.doc.get(o).unwrap().bindings.exprs["value"], "=w + 1");
    assert!(m.doc.variables().renamed.is_empty());
}

/// A bound object that failed carries a card that names the variable it
/// follows: renamed, the card names the new one.
#[test]
fn a_rename_is_in_the_failure_a_bound_object_shows() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let step = m.add(
        "S",
        "S",
        Toy::Step {
            base: ObjectId(0),
            add: 1,
        },
        None,
    );
    set(&mut m, "n", "2").unwrap();
    m.bind(step, "add", Some("=n")).unwrap();
    m.commit().unwrap();
    set(&mut m, "n", "2.5").unwrap();
    let was = m.doc.get(step).unwrap().bindings.failure.clone().unwrap();
    assert_eq!(was.summary, "n is not valid here");
    m.rename_variable("n", "count").unwrap();
    let now = m.doc.get(step).unwrap().bindings.failure.clone().unwrap();
    assert_eq!(now.summary, "count is not valid here");
    assert!(
        now.message.ends_with("This value uses count."),
        "{}",
        now.message
    );
}

/// A number may be written with an exponent, as FreeCAD's expressions
/// read it (and CSVs and scripts write it), and as the app reads it
/// (`cad_core::expr`): a text the app takes is
/// one the engine takes.
#[test]
fn a_number_may_be_written_with_an_exponent() {
    let mut m: Model<Toy> = Model::new();
    for (text, want) in [
        ("1e-3", 0.001),
        ("2.5E6", 2.5e6),
        ("1e+2", 100.0),
        ("1.5e0", 1.5),
        ("5e-1mm", 0.5),
        ("-2e2", -200.0),
    ] {
        assert!(set(&mut m, "x", text).is_ok(), "{text}");
        assert_eq!(m.doc.variables().value("x"), Ok(want), "{text}");
        assert!(
            cad_core::expr::parse(text).is_ok(),
            "{text}: the app reads it too"
        );
    }
    // an e after a number that is no exponent is still a name or a unit
    for text in ["2e", "2e-", "2e-x"] {
        assert!(set(&mut m, "y", text).is_err(), "{text}");
    }
    set(&mut m, "e", "3").unwrap();
    set(&mut m, "z", "=2 * e").unwrap();
    assert_eq!(m.doc.variables().value("z"), Ok(6.0));
}

// ------------------------------------------------------------- bound fields

/// The words a card says, for the names of one, two, three and none; the
/// same name twice; the said sentence with and without a full stop; and
/// the sentence for a variable with no value.
#[test]
fn the_words_of_a_bound_failure_are_exact_for_every_number_of_names() {
    let exprs = |texts: &[&str]| -> BTreeMap<String, String> {
        texts
            .iter()
            .enumerate()
            .map(|(k, t)| (format!("p{k}"), (*t).to_string()))
            .collect()
    };
    let cases: Vec<(Vec<&str>, &str, &str, &str)> = vec![
        (
            vec!["=width"],
            "The 50 mm radius is not valid here",
            "width is not valid here",
            "The 50 mm radius is not valid here. This value uses width.",
        ),
        (
            vec!["=width", "=depth"],
            "radius too big.",
            "width and depth are not valid here",
            "Radius too big. This value uses width and depth.",
        ),
        (
            vec!["=a + b", "=c * 2", "=a"],
            "no",
            "a, b and c are not valid here",
            "No. This value uses a, b and c.",
        ),
        (
            vec!["=3"],
            "Does not fit!",
            "its variables are not valid here",
            "Does not fit! This value uses its variables.",
        ),
        (
            vec![],
            "",
            "its variables are not valid here",
            ". This value uses its variables.",
        ),
        (
            vec!["=länge"],
            "  wide?  ",
            "länge is not valid here",
            "Wide? This value uses länge.",
        ),
    ];
    for (texts, said, summary, message) in cases {
        let f = does_not_fit(&exprs(&texts), &cad_words::Text::verbatim(said));
        // `its variables` is one, however it reads: the verb follows names
        let want_summary = if texts.len() == 1 && !texts[0].contains(char::is_alphabetic) {
            "its variables are not valid here".to_string()
        } else {
            summary.to_string()
        };
        assert_eq!(f.summary, want_summary, "{texts:?}");
        assert_eq!(f.message, message, "{texts:?}");
    }
    assert_eq!(listed(&[]), "");
    assert_eq!(listed(&["a".into()]), "a");
    assert_eq!(listed(&["a".into(), "b".into()]), "a and b");
    assert_eq!(
        listed(&["a".into(), "b".into(), "c".into(), "d".into()]),
        "a, b, c and d"
    );
    for (text, why, want) in [
        (
            "=ratio",
            "Division by zero",
            "This uses ratio, which does not have a value: Division by zero.",
        ),
        (
            "= ratio ",
            "Division by zero.",
            "This uses ratio, which does not have a value: Division by zero.",
        ),
        (
            "=10/n",
            "Division by zero",
            "This uses =10/n, which does not have a value: Division by zero.",
        ),
        (
            "  =10/n  ",
            "Nope!",
            "This uses =10/n, which does not have a value: Nope!",
        ),
        ("n", "x", "This uses n, which does not have a value: x."),
    ] {
        assert_eq!(
            has_no_value("This", text, cad_words::Text::verbatim(why)),
            want,
            "{text:?}"
        );
    }
}

/// A bound field takes each value its variable comes to; one it cannot
/// take (a fraction for a whole number, a division by zero in the text) is
/// kept as it was and the object fails saying why; a later value mends it;
/// two fields bound, one failing, keep both as they were; an unrelated
/// variable leaves a failing object exactly as it is.
#[test]
fn a_bound_field_follows_or_fails_whole_and_mends_with_a_later_value() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(0), None);
    let b = m.add("B", "B", Toy::Step { base: a, add: 0 }, None);
    set(&mut m, "w", "4").unwrap();
    set(&mut m, "k", "1").unwrap();
    m.bind(a, "value", Some("=w * k")).unwrap();
    m.bind(b, "add", Some("=k")).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(4));
    // both follow
    let f = set(&mut m, "k", "3").unwrap();
    assert_eq!((f.changed.clone(), f.failed.clone()), (vec![a, b], vec![]));
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(12));
    // k = 1.5: w * k is 6, whole, and a takes it; b follows k alone, 1.5,
    // and keeps what it had, failing
    let f = set(&mut m, "k", "1.5").unwrap();
    assert_eq!((f.changed, f.failed), (vec![a], vec![b]));
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(6));
    assert_eq!(m.doc.get(b).unwrap().data, Toy::Step { base: a, add: 3 });
    // k = 1.1: 4.4 is no whole number either: both keep what they had
    let f = set(&mut m, "k", "1.1").unwrap();
    assert_eq!((f.changed, f.failed.clone()), (vec![], vec![a, b]));
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(6));
    assert_eq!(
        m.doc
            .get(b)
            .unwrap()
            .bindings
            .failure
            .as_ref()
            .unwrap()
            .summary,
        "k is not valid here"
    );
    assert_eq!(
        m.doc
            .get(a)
            .unwrap()
            .bindings
            .failure
            .as_ref()
            .unwrap()
            .summary,
        "w and k are not valid here",
        "it names what it follows, all of them"
    );
    // an unrelated variable: a failing object is left exactly as it is
    let held = m.doc.get(a).unwrap().clone();
    set(&mut m, "unrelated", "9").unwrap();
    assert!(
        std::sync::Arc::ptr_eq(&held, m.doc.get(a).unwrap()),
        "not even a new version"
    );
    // 0 is a whole number: both fit again
    let f = set(&mut m, "k", "0").unwrap();
    assert_eq!(
        (f.changed.clone(), f.failed.clone()),
        (vec![a, b], vec![]),
        "{f:?}"
    );
    // a variable with no value (a division by zero in its text is its
    // value, shown with its error, not refused) fails what follows it
    set(&mut m, "z", "0").unwrap();
    let f = set(&mut m, "k", "= 1 / z").unwrap();
    assert_eq!(f.failed, vec![a, b]);
    let fail = m.doc.get(b).unwrap().bindings.failure.clone().unwrap();
    assert_eq!(fail.summary, "a variable it uses does not have a value");
    assert_eq!(
        fail.message,
        "This uses k, which does not have a value: Division by zero."
    );
    let fail = m.doc.get(a).unwrap().bindings.failure.clone().unwrap();
    assert_eq!(
        fail.message,
        "This uses =w * k, which does not have a value: Division by zero."
    );
    // mended
    let f = set(&mut m, "k", "2").unwrap();
    assert_eq!(f.failed, vec![]);
    assert_eq!(f.changed, vec![a, b]);
    assert!(m.doc.get(a).unwrap().bindings.failure.is_none());
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(8));
    // unbound, a failing object is whole again
    set(&mut m, "k", "2.5").unwrap();
    assert!(m.doc.get(b).unwrap().bindings.failure.is_some());
    m.bind(b, "add", None).unwrap();
    assert!(
        m.doc.get(b).unwrap().bindings.is_empty(),
        "failure gone with the last binding"
    );
}

/// What a bind refuses, and that it refuses before it changes anything.
#[test]
fn a_bind_that_cannot_be_made_changes_nothing_and_says_why() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(7), None);
    let n = m.add("N", "N", Toy::Note { about: a }, None);
    set(&mut m, "w", "4").unwrap();
    set(&mut m, "zero", "0").unwrap();
    m.commit().unwrap();
    let before = (m.doc.clone(), m.undo_count());
    for (who, path, text, why) in [
        (a, "value", "=nope", "No variable is called nope"),
        (a, "value", "=w +", "The value is incomplete"),
        (a, "value", "=1 / zero", "Division by zero"),
        (a, "value", "=w / 8", "is not a whole number"),
        (a, "radius", "=w", "radius cannot follow a variable"),
        (n, "value", "=w", "value cannot follow a variable"),
        (ObjectId(404), "value", "=w", "no longer in the document"),
    ] {
        let err = m.bind(who, path, Some(text)).unwrap_err().0;
        assert!(err.contains(why), "{path} {text}: {err}");
    }
    assert_eq!((m.doc.clone(), m.undo_count()), before);
    // bound to a constant, it holds that text; bound again, it replaces
    m.bind(a, "value", Some("5")).unwrap();
    m.bind(a, "value", Some("=w * 2")).unwrap();
    assert_eq!(m.doc.get(a).unwrap().bindings.exprs.len(), 1);
    assert_eq!(m.doc.get(a).unwrap().data, Toy::Value(8));
    // unbinding where nothing is bound is no change
    let steps = m.undo_count();
    m.bind(n, "value", None).unwrap();
    assert_eq!(m.undo_count(), steps);
}

/// A variable is deleted only when nothing uses it, and the refusal names
/// who does: variables by name first, then objects by label, once each.
#[test]
fn a_variable_in_use_is_not_deleted_and_the_refusal_names_what_uses_it() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "Boss-Extrude1", Toy::Value(0), None);
    let b = m.add("B", "Fillet1", Toy::Step { base: a, add: 0 }, None);
    set(&mut m, "w", "4").unwrap();
    set(&mut m, "x", "=w + w").unwrap();
    set(&mut m, "y", "= w * x").unwrap();
    m.bind(a, "value", Some("=w")).unwrap();
    m.bind(b, "add", Some("=w + x")).unwrap();
    m.commit().unwrap();
    assert_eq!(
        m.delete_variable("w").unwrap_err().0,
        "w is used by x, y, Boss-Extrude1 and Fillet1. Change those first."
    );
    assert_eq!(
        m.delete_variable("x").unwrap_err().0,
        "x is used by y and Fillet1. Change those first."
    );
    assert_eq!(
        m.delete_variable("nope").unwrap_err().0,
        "No variable is called nope"
    );
    // y is used by nothing: it goes; w then has one user fewer
    m.delete_variable("y").unwrap();
    assert_eq!(
        m.delete_variable("w").unwrap_err().0,
        "w is used by x, Boss-Extrude1 and Fillet1. Change those first."
    );
    m.bind(b, "add", None).unwrap();
    m.delete_variable("x").unwrap();
    assert_eq!(
        m.delete_variable("w").unwrap_err().0,
        "w is used by Boss-Extrude1. Change those first."
    );
    m.bind(a, "value", None).unwrap();
    m.delete_variable("w").unwrap();
    assert!(m.doc.variables().is_empty());
    // one undo step each, and an undo brings it back with its users' ties
    m.undo().unwrap();
    assert!(m.doc.variables().get("w").is_some());
}

// ------------------------------------------------------------- the listing

/// What the protocol lists: each variable's text, value, error, comment,
/// users and former names, in the order they were made.
#[test]
fn the_listing_has_each_variable_with_its_value_error_users_and_former_names() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let o = m.add("O", "Boss-Extrude1", Toy::Value(0), None);
    m.set_variable("width", Some("40"), Some("overall"))
        .unwrap();
    set(&mut m, "half", "=width / 2").unwrap();
    set(&mut m, "zero", "0").unwrap();
    set(&mut m, "ratio", "=width / zero").unwrap();
    m.bind(o, "value", Some("=half")).unwrap();
    m.commit().unwrap();
    m.rename_variable("half", "h2").unwrap();
    let l = m.variable_listing();
    let names: Vec<&str> = l.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, vec!["width", "h2", "zero", "ratio"]);
    assert_eq!(l[0].comment, "overall");
    assert_eq!((l[0].value, l[0].error.clone()), (40.0, None));
    assert_eq!(l[1].expression, "=width / 2");
    assert_eq!(l[1].used_by, vec!["Boss-Extrude1".to_string()]);
    assert_eq!(l[1].former, vec!["half".to_string()]);
    assert_eq!(l[0].used_by, vec!["h2".to_string(), "ratio".to_string()]);
    assert_eq!(l[3].value, 0.0);
    assert_eq!(
        l[3].error.as_ref().map(|m| m.english()).as_deref(),
        Some("Division by zero")
    );
}

/// Variables are part of the document: each change is one undo step, undone
/// and redone with the bound fields, and a model written and read back has
/// them with their former names.
#[test]
fn variables_are_undone_redone_and_saved_with_the_document() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let o = m.add("O", "O", Toy::Value(0), None);
    m.commit().unwrap();
    for (name, f) in [
        (
            "Add Variable",
            Box::new(|m: &mut Model<Toy>| {
                set(m, "w", "5").unwrap();
            }) as Box<dyn Fn(&mut Model<Toy>)>,
        ),
        (
            "Bind",
            Box::new(move |m| m.bind(o, "value", Some("=w")).unwrap()),
        ),
        (
            "Edit Variable",
            Box::new(|m| {
                set(m, "w", "6").unwrap();
            }),
        ),
        (
            "Rename Variable",
            Box::new(|m| m.rename_variable("w", "width").unwrap()),
        ),
    ] {
        m.begin(name).unwrap();
        f(&mut m);
        m.commit().unwrap();
    }
    let end = (m.doc.clone(), vars_of(&m));
    assert_eq!(m.doc.get(o).unwrap().data, Toy::Value(6));
    let text = serde_json::to_string(&m.doc).unwrap();
    let back: Document<Toy> = serde_json::from_str(&text).unwrap();
    assert_eq!(back, m.doc);
    assert_eq!(back.variables().former("width"), vec!["w".to_string()]);
    for expect in [
        (Toy::Value(6), "w"),
        (Toy::Value(5), "w"),
        (Toy::Value(0), "w"),
    ] {
        m.undo().unwrap();
        assert_eq!(m.doc.get(o).unwrap().data, expect.0);
        m.doc.check().unwrap();
    }
    m.undo().unwrap();
    assert!(m.doc.variables().is_empty());
    while m.redo().unwrap().is_some() {}
    assert_eq!((m.doc.clone(), vars_of(&m)), end);
}
