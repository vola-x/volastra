//! A document the model is given that was damaged or made to hurt
//! (cad-files refuses a damaged file with a message): refused where it cannot be true, never read half, and never
//! costing more memory or stack than its size says. The tests that
//! measure memory count what the thread allocates; the ones that could
//! abort the process run it in a child.

mod common;

use cad_model::{Document, Model, Variable, Variables};
use common::Toy;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::process::Command;

// ------------------------------------------------------ counting memory

struct Counting;

thread_local! {
    static CURRENT: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = CURRENT.with(|c| {
                c.set(c.get() + l.size());
                c.get()
            });
            PEAK.with(|p| p.set(p.get().max(now)));
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        CURRENT.with(|c| c.set(c.get().saturating_sub(l.size())));
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The most this thread held at once, beyond what it held before, while
/// `f` ran.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = CURRENT.with(Cell::get);
    PEAK.with(|p| p.set(before));
    let out = f();
    (out, PEAK.with(Cell::get).saturating_sub(before))
}

// ------------------------------------------------ surviving in a child

/// Runs `body` in a child process of this test (the same test, run alone,
/// told by an environment variable), so a stack overflow or an abort fails
/// this test and not the whole run.
fn survives(test: &str, body: impl FnOnce()) -> Result<(), String> {
    if std::env::var("CAD_CHILD_TEST").as_deref() == Ok(test) {
        body();
        std::process::exit(0);
    }
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            test,
            "--exact",
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("CAD_CHILD_TEST", test)
        .output()
        .unwrap();
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().rev().take(3).collect();
        Err(format!(
            "the child ended with {}: {}",
            out.status,
            tail.join(" | ")
        ))
    }
}

// ------------------------------------------------------------ the tests

fn good() -> serde_json::Value {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Toy::Value(1), Some(0));
    let b = m.add("B", "B", Toy::Sum(vec![a]), Some(1));
    m.add("C", "C", Toy::Value(3), Some(2));
    m.set_tip(Some(b));
    m.set_attr("tag", Some(serde_json::json!(1)));
    m.set_variable("w", Some("2"), None).unwrap();
    m.commit().unwrap();
    serde_json::to_value(&m.doc).unwrap()
}

fn read(v: serde_json::Value) -> Result<Document<Toy>, String> {
    serde_json::from_value::<Document<Toy>>(v).map_err(|e| e.to_string())
}

/// A document damaged in any of these ways is refused with a message that
/// says what, or (a thing a reader may mend) read with it put right; never
/// read half.
#[test]
fn a_document_damaged_in_any_way_is_refused_saying_what_or_read_whole() {
    type Damage = Box<dyn Fn(&mut serde_json::Value)>;
    let refused: Vec<(&str, Damage, &str)> = vec![
        (
            "objects gone",
            Box::new(|v| {
                v.as_object_mut().unwrap().remove("objects");
            }),
            "objects",
        ),
        (
            "objects a list",
            Box::new(|v| v["objects"] = serde_json::json!([])),
            "invalid type",
        ),
        (
            "an object key that is no number",
            Box::new(|v| {
                let o = v["objects"].as_object_mut().unwrap();
                let x = o.remove("1").unwrap();
                o.insert("x".into(), x);
            }),
            "invalid",
        ),
        (
            "an object filed under 0",
            Box::new(|v| {
                let o = v["objects"].as_object_mut().unwrap();
                let mut x = o.remove("1").unwrap();
                x["id"] = serde_json::json!(0);
                o.insert("0".into(), x);
            }),
            "filed under",
        ),
        (
            "an object filed under another's id",
            Box::new(|v| v["objects"]["2"]["id"] = serde_json::json!(3)),
            "filed under",
        ),
        (
            "two objects of one name",
            Box::new(|v| v["objects"]["3"]["name"] = serde_json::json!("A")),
            "two objects are named A",
        ),
        (
            "a timeline naming what is not there",
            Box::new(|v| v["order"] = serde_json::json!([1, 2, 3, 9])),
            "which does not exist",
        ),
        (
            "an object twice in the timeline",
            Box::new(|v| v["order"] = serde_json::json!([1, 2, 2, 3])),
            "twice in the timeline",
        ),
        (
            "a bar under what is not in the timeline",
            Box::new(|v| v["tip"] = serde_json::json!(77)),
            "not in the timeline",
        ),
        (
            "a bar under an object outside the timeline",
            Box::new(|v| {
                v["order"] = serde_json::json!([1, 2]);
                v["tip"] = serde_json::json!(3);
            }),
            "not in the timeline",
        ),
        (
            "an object of a kind there is not",
            Box::new(|v| v["objects"]["1"]["data"] = serde_json::json!({"Teapot": 1})),
            "unknown variant",
        ),
        (
            "an object without what shows",
            Box::new(|v| {
                v["objects"]["1"].as_object_mut().unwrap().remove("visible");
            }),
            "visible",
        ),
        (
            "a name that is not text",
            Box::new(|v| v["objects"]["1"]["name"] = serde_json::json!(5)),
            "invalid type",
        ),
        (
            "an id below 0",
            Box::new(|v| v["objects"]["1"]["id"] = serde_json::json!(-1)),
            "invalid",
        ),
        (
            "an id that is text",
            Box::new(|v| v["objects"]["1"]["id"] = serde_json::json!("1")),
            "invalid",
        ),
        (
            "attributes that are a list",
            Box::new(|v| v["attrs"] = serde_json::json!([1])),
            "invalid type",
        ),
        (
            "variables of the wrong shape",
            Box::new(|v| v["variables"] = serde_json::json!({"list": 3})),
            "invalid type",
        ),
        (
            "a bar that is text",
            Box::new(|v| v["tip"] = serde_json::json!("2")),
            "invalid",
        ),
        (
            "not an object",
            Box::new(|v| *v = serde_json::json!([])),
            "invalid",
        ),
        (
            "nothing",
            Box::new(|v| *v = serde_json::Value::Null),
            "invalid type",
        ),
    ];
    for (what, damage, says) in refused {
        let mut v = good();
        damage(&mut v);
        let err = read(v).expect_err(what);
        assert!(err.contains(says), "{what}: {err}");
    }
    // text cut anywhere is not a document
    let text = serde_json::to_string(&good()).unwrap();
    for at in (0..text.len()).step_by(7) {
        assert!(
            serde_json::from_str::<Document<Toy>>(&text[..at]).is_err(),
            "cut at {at}"
        );
    }
    // what a reader may mend, mended: a next id below an id there is, none
    for (what, damage) in [
        (
            "a next id below the ids",
            Box::new(|v: &mut serde_json::Value| v["next"] = serde_json::json!(1)) as Damage,
        ),
        (
            "no next id",
            Box::new(|v| {
                v.as_object_mut().unwrap().remove("next");
            }),
        ),
        (
            "no timeline, no bar",
            Box::new(|v| {
                let o = v.as_object_mut().unwrap();
                o.remove("order");
                o.remove("tip");
            }),
        ),
        (
            "a field it does not know, at the top and in an object",
            Box::new(|v| {
                v["future"] = serde_json::json!({"x": 1});
                v["objects"]["1"]["future"] = serde_json::json!(true);
            }),
        ),
    ] {
        let mut v = good();
        damage(&mut v);
        let doc = read(v).unwrap_or_else(|e| panic!("{what}: {e}"));
        doc.check().unwrap();
        assert!(
            doc.next_id().0 > 3,
            "{what}: ids already given are not given again"
        );
        assert_eq!(doc.len(), 3);
    }
}

/// A document of a few objects and ids far apart: read without a slot for
/// each id between them. (The arena is dense by id: two objects, ids 1 and
/// 2,000,000, take 47 MB; 100 million take 2.4 GB; the largest id never
/// returns.)
#[test]
fn a_document_read_with_a_far_id_does_not_allocate_a_slot_for_each_id_before_it() {
    let mut v = good();
    let mut far = v["objects"]["3"].clone();
    far["id"] = serde_json::json!(2_000_000);
    far["name"] = serde_json::json!("Far");
    v["objects"]["2000000"] = far;
    let (doc, bytes) = peak_of(|| read(v));
    // refused as a damaged file, or read in memory that is its size's
    if let Ok(doc) = &doc {
        doc.check().unwrap();
    }
    assert!(
        bytes < 4 << 20,
        "{bytes} bytes allocated reading four objects"
    );
    // a next id at the end of the range cannot give another id
    let mut v = good();
    v["next"] = serde_json::json!(u64::MAX);
    match read(v) {
        Err(_) => {}
        Ok(doc) => assert!(
            doc.next_id().0 < (1 << 40),
            "the next id {} leaves no ids to give",
            doc.next_id().0
        ),
    }
}

/// A chain of variables thousands long, as a damaged file can hold, is
/// evaluated; or refused; but it does not end the process (the stack of a
/// thread of 2 MiB went at 2,000).
#[test]
fn a_variable_chain_thousands_deep_is_evaluated_without_overflowing_the_stack() {
    let outcome = survives(
        "a_variable_chain_thousands_deep_is_evaluated_without_overflowing_the_stack",
        || {
            // on a thread of the size the engine's rebuild threads have
            std::thread::Builder::new()
                .stack_size(2 << 20)
                .spawn(deep_chain)
                .unwrap()
                .join()
                .unwrap();
        },
    );
    assert_eq!(outcome, Ok(()));
}

fn deep_chain() {
    {
        {
            let chain = Variables {
                list: (0..4000)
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
            let _ = chain.value("v3999");
            let m = Model::<Toy>::new();
            let _ = m.variable_listing();
        }
    }
}

/// The child half of the test above is a test of its own name; and a
/// document that is honest about its ids reads in a size that is its own.
#[test]
fn a_document_of_a_thousand_objects_reads_in_memory_of_that_order() {
    let mut m: Model<Toy> = Model::new();
    m.begin("Make").unwrap();
    for k in 0..1000 {
        m.add(&format!("N{k}"), "N", Toy::Value(k), Some(k as usize));
    }
    m.commit().unwrap();
    let text = serde_json::to_string(&m.doc).unwrap();
    let (doc, bytes) = peak_of(|| serde_json::from_str::<Document<Toy>>(&text).unwrap());
    assert_eq!(doc.len(), 1000);
    assert!(bytes < 4 << 20, "{bytes} bytes for 1,000 objects");
}
