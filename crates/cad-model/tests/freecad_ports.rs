//! FreeCAD's own tests of the document model, written again as tests of the
//! behaviour on the app's (`src/Mod/Test/Recompute.py` and `Document.py`,
//! the cases that are about what the model does, not about FreeCAD's
//! property types or its GUI). Each test names the FreeCAD test it carries
//! over and says where the app's answer differs and why. What FreeCAD
//! tests that has no counterpart (expressions that name other objects'
//! properties, input properties of groups, the observer slots) is left
//! out: the app's expressions name variables only, a group is the
//! timeline, and the model has no observers.

mod common;

use cad_model::{Link, Model, Object, ObjectId, Results, Run, rebuild, run};
use common::net::{Net, NetBuilder, oracle, seen};
use std::sync::atomic::Ordering;

fn never() -> bool {
    false
}

fn id(n: u64) -> ObjectId {
    ObjectId(n)
}

fn touch(m: &mut Model<Net>, who: ObjectId) {
    m.begin("Touch").unwrap();
    m.set(who, |o| o.data.v += 1).unwrap();
    m.commit().unwrap();
}

/// How many times each object was built: its entries in the builder's log.
fn counts(b: &NetBuilder, n: u64) -> Vec<usize> {
    let log = b.built();
    (1..=n)
        .map(|k| log.iter().filter(|x| **x == id(k)).count())
        .collect()
}

// --------------------------------------------------- Document.py: recompute

/// `DocumentRecomputeCases.testRecompute`: eight objects, L1 using L2, L3
/// and L6, L2 using L4 and L5, L3 using L5 and L6, and L7 using L8 for a
/// second root. FreeCAD's `enforceRecompute` of one object recomputes it
/// and everything that depends on it, and the counts it asserts (4, 3, 4,
/// 3, 2, 1) are the sizes of those sets here, a change of the object
/// being what makes it out of date. FreeCAD's first recompute did 4 (the
/// objects it had touched by linking); the first rebuild here builds all
/// 8, so L4, L5 and L6 have one build more at every count.
#[test]
fn document_pys_recompute_counts_on_the_same_eight_objects() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let links: [(&str, Vec<u64>); 8] = [
        ("Label_1", vec![2, 3, 6]),
        ("Label_2", vec![4, 5]),
        ("Label_3", vec![5, 6]),
        ("Label_4", vec![]),
        ("Label_5", vec![]),
        ("Label_6", vec![]),
        ("Label_7", vec![8]),
        ("Label_8", vec![]),
    ];
    let ids: Vec<ObjectId> = links
        .iter()
        .enumerate()
        .map(|(k, (name, to))| {
            let to: Vec<ObjectId> = to.iter().map(|t| id(*t)).collect();
            m.add(name, name, Net::sum(0, &to), Some(k))
        })
        .collect();
    m.set_tip(ids.last().copied());
    m.commit().unwrap();
    // the roots (nothing depends on them) are L1 and L7
    let roots: Vec<ObjectId> = ids
        .iter()
        .copied()
        .filter(|o| !m.doc.users(*o).iter().any(|u| u.depends))
        .collect();
    assert_eq!(roots, vec![ids[0], ids[6]]);
    // the first rebuild builds all eight, each after what it uses
    let builder = NetBuilder::default();
    let mut r = Results::default();
    let first = rebuild(&m.doc, &builder, &mut r, &never);
    assert_eq!(first.built.len(), 8);
    let seq = builder.seq.lock().unwrap().clone();
    for (user, used) in [
        (1, 2),
        (1, 3),
        (1, 6),
        (2, 4),
        (2, 5),
        (3, 5),
        (3, 6),
        (7, 8),
    ] {
        assert!(seq[&id(used)] < seq[&id(user)], "L{used} before L{user}");
    }
    assert_eq!(counts(&builder, 8), vec![1; 8]);
    // FreeCAD's sequence: the object touched, and what is built after it
    let steps: [(u64, usize, &[u64]); 6] = [
        (5, 4, &[1, 2, 3, 5]),
        (4, 3, &[1, 2, 4]),
        (5, 4, &[1, 2, 3, 5]),
        (6, 3, &[1, 3, 6]),
        (2, 2, &[1, 2]),
        (1, 1, &[1]),
    ];
    for (touched, count, built) in steps {
        touch(&mut m, id(touched));
        let report = rebuild(&m.doc, &builder, &mut r, &never);
        assert_eq!(report.built.len(), count, "L{touched} touched");
        let want: Vec<ObjectId> = built.iter().map(|k| id(*k)).collect();
        assert_eq!(report.built, want, "L{touched}");
    }
    // FreeCAD ends with exec counts (7, 5, 4, 1, 2, 1) for L1..L6; here L4,
    // L5 and L6 have the build FreeCAD's first recompute did not make
    assert_eq!(counts(&builder, 8), vec![7, 5, 4, 2, 3, 2, 1, 1]);
    assert_eq!(seen(&r), oracle(&m.doc));
}

/// `testNoRecompute`: a rebuild with nothing out of date builds nothing;
/// `enforceRecompute` is a rebuild that is forced, which builds it all.
#[test]
fn a_rebuild_with_nothing_out_of_date_builds_nothing_and_a_forced_one_builds_all() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Net::leaf(1), Some(0));
    let b = m.add("B", "B", Net::sum(1, &[a]), Some(1));
    m.set_tip(Some(b));
    m.commit().unwrap();
    let builder = NetBuilder::default();
    let mut r = Results::default();
    rebuild(&m.doc, &builder, &mut r, &never);
    let objectcount = rebuild(&m.doc, &builder, &mut r, &never);
    assert!(objectcount.built.is_empty() && objectcount.changed.is_empty());
    assert_eq!(builder.calls.load(Ordering::SeqCst), 2);
    let forced = run(
        &m.doc,
        &builder,
        &mut r,
        &Run {
            force: true,
            ..Run::default()
        },
    );
    assert_eq!(forced.built.len(), 2);
    assert_eq!(builder.calls.load(Ordering::SeqCst), 4);
}

// ---------------------------------------------------- Recompute.py

/// A document of two features and the variables they follow: a length and
/// a width, and an object bound to each.
fn bound() -> (Model<Net>, ObjectId, ObjectId) {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let cube1 = m.add("Cube1", "Cube1", Net::leaf(0), Some(0));
    let cube2 = m.add("Cube2", "Cube2", Net::leaf(0), Some(1));
    m.set_tip(Some(cube2));
    m.set_variable("Length1", Some("10"), None).unwrap();
    m.set_variable("Length2", Some("10"), None).unwrap();
    m.bind(cube1, "v", Some("=Length1")).unwrap();
    m.bind(cube2, "v", Some("=Length2")).unwrap();
    m.commit().unwrap();
    (m, cube1, cube2)
}

/// `testSimple` and `testIndependent`: a variable changed makes the object
/// that follows it out of date, and not the one that follows another
/// (FreeCAD needs its fine-grained mode to tell; here out of date is exact).
#[test]
fn a_changed_variable_rebuilds_the_object_that_follows_it_and_only_that() {
    let (mut m, cube1, cube2) = bound();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Edit Variable").unwrap();
    let followed = m.set_variable("Length1", Some("20"), None).unwrap();
    m.commit().unwrap();
    assert_eq!(followed.changed, vec![cube1]);
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(report.built, vec![cube1]);
    assert_eq!(*r.ok(cube1).unwrap().as_ref(), 20);
    assert_eq!(*r.ok(cube2).unwrap().as_ref(), 10);
}

/// `testChaining`: a variable that follows another reaches the object
/// that follows it, through both.
#[test]
fn a_variable_that_follows_another_carries_the_change_to_the_object() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let cube = m.add("Cube", "Cube", Net::leaf(0), Some(0));
    m.set_tip(Some(cube));
    m.set_variable("VarSet1", Some("10"), None).unwrap();
    m.set_variable("VarSet2", Some("=VarSet1"), None).unwrap();
    m.bind(cube, "v", Some("=VarSet2")).unwrap();
    m.commit().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Edit").unwrap();
    m.set_variable("VarSet1", Some("20"), None).unwrap();
    m.commit().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(*r.ok(cube).unwrap().as_ref(), 20);
}

/// `testRelabel`, `testChangeVisibility`, `testChildVisibilityTouchesPart`:
/// a label, a name or what shows is no input of the build, so nothing is
/// out of date after it; FreeCAD touches the part of a child that is
/// hidden, nothing here is touched.
#[test]
fn relabelling_renaming_and_hiding_make_nothing_out_of_date() {
    let (mut m, cube1, cube2) = bound();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Relabel").unwrap();
    m.set(cube1, |o| o.label = "Params".into()).unwrap();
    m.set(cube2, |o| o.name = "Renamed".into()).unwrap();
    m.commit().unwrap();
    m.set_visible(cube1, false).unwrap();
    m.set_visible(cube2, false).unwrap();
    m.set_attr("note", Some(serde_json::json!("x")));
    let builder = NetBuilder::default();
    let report = rebuild(&m.doc, &builder, &mut r, &never);
    assert_eq!(builder.calls.load(Ordering::SeqCst), 0);
    assert!(
        report.built.is_empty() && report.changed.is_empty(),
        "{report:?}"
    );
}

/// `testExpression`, `testRemoveExpression`: the variable a field follows
/// is a use of it while it follows; set free of it (the binding removed),
/// the variable has no user and a change of it leaves the object alone.
#[test]
fn a_binding_removed_ends_the_use_and_the_dependence() {
    let (mut m, cube1, _) = bound();
    assert_eq!(m.variable_users()["Length1"], vec!["Cube1".to_string()]);
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Unbind").unwrap();
    m.bind(cube1, "v", None).unwrap();
    m.commit().unwrap();
    assert!(m.variable_users().get("Length1").is_none_or(Vec::is_empty));
    m.begin("Edit Variable").unwrap();
    let followed = m.set_variable("Length1", Some("99"), None).unwrap();
    m.commit().unwrap();
    assert!(followed.changed.is_empty());
    let builder = NetBuilder::default();
    rebuild(&m.doc, &builder, &mut r, &never);
    assert_eq!(builder.calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        *r.ok(cube1).unwrap().as_ref(),
        10,
        "it kept the value it had"
    );
    // the variable can go now
    m.delete_variable("Length1").unwrap();
}

/// `testOutputThroughExpression`, `testOutputInternal`: what one feature
/// makes is what the next is built from; the first changed, the second
/// follows, and only because it uses it.
#[test]
fn what_one_feature_makes_is_what_the_next_is_built_from() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let cube1 = m.add("Cube1", "Cube1", Net::leaf(10), Some(0));
    let cube2 = m.add("Cube2", "Cube2", Net::sum(0, &[cube1]), Some(1));
    let cube3 = m.add("Cube3", "Cube3", Net::leaf(7), Some(2));
    m.set_tip(Some(cube3));
    m.commit().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    m.begin("Length").unwrap();
    m.set(cube1, |o| o.data.v = 20).unwrap();
    m.commit().unwrap();
    let report = rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(report.built, vec![cube1, cube2]);
    assert_eq!(*r.ok(cube2).unwrap().as_ref(), 20);
}

/// `testHiddenRefChanges`, `testSketchWithHiddenRef`: a link that is kept
/// and no dependency (FreeCAD's `hiddenref`) orders nothing and rebuilds
/// nothing, though the target still knows who names it; made a dependency
/// and made hidden again, the dependence comes and goes with it.
#[test]
fn a_link_made_hidden_ends_the_dependence_and_made_a_dependency_again_brings_it_back() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let var_set = m.add("VarSet", "VarSet", Net::leaf(10), Some(0));
    let cube = m.add(
        "Cube",
        "Cube",
        Net::leaf(1).with_other(Link::global(var_set)),
        Some(1),
    );
    m.set_tip(Some(cube));
    m.commit().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    // as a dependency: the target's users and dependents have it
    assert_eq!(m.doc.users(var_set).len(), 1);
    assert_eq!(m.doc.dependents(var_set), vec![cube]);
    assert_eq!(*r.ok(cube).unwrap().as_ref(), 11);
    // hidden: a change of the target rebuilds nothing of the cube
    m.begin("Hide the reference").unwrap();
    m.set(cube, |o| o.data.other = vec![Link::hidden(var_set)])
        .unwrap();
    m.commit().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(*r.ok(cube).unwrap().as_ref(), 1);
    assert!(m.doc.dependents(var_set).is_empty());
    assert!(
        !m.doc.users(var_set)[0].depends,
        "still named, no longer depended on"
    );
    touch(&mut m, var_set);
    let builder = NetBuilder::default();
    let report = rebuild(&m.doc, &builder, &mut r, &never);
    assert_eq!(report.built, vec![var_set], "the cube is left alone");
    // a dependency again
    m.begin("Depend again").unwrap();
    m.set(cube, |o| o.data.other = vec![Link::global(var_set)])
        .unwrap();
    m.commit().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(*r.ok(cube).unwrap().as_ref(), 12);
    assert_eq!(m.doc.dependents(var_set), vec![cube]);
}

/// `testCyclicDependency`, `testCyclicDependencyOnPlacement`: FreeCAD
/// refuses the expression that would close a cycle, with an exception.
/// The app lets a link close one (links are made by deletes and moves
/// the model cannot always foresee) and makes it visible: the objects in
/// it fail saying they use themselves, the rest build, and breaking the
/// link mends them. For variables, which only the setter can close, it
/// refuses, as FreeCAD does.
#[test]
fn a_cycle_is_refused_between_variables_and_visible_between_objects() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let part = m.add("Part", "Part", Net::leaf(10), Some(0));
    let cube = m.add("Cube", "Cube", Net::sum(0, &[part]), Some(1));
    m.set_tip(Some(cube));
    m.set_variable("Length", Some("10"), None).unwrap();
    m.set_variable("Other", Some("=Length"), None).unwrap();
    m.commit().unwrap();
    // the variable cycle: refused
    let err = m
        .set_variable("Length", Some("=Other + 1"), None)
        .unwrap_err();
    assert!(err.0.contains("cannot use itself"), "{err}");
    // the object cycle: made, visible, mended
    m.begin("Close").unwrap();
    m.set(part, |o| o.data.local = vec![cube]).unwrap();
    m.commit().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    for who in [part, cube] {
        assert_eq!(
            r.get(who).unwrap().result.as_ref().unwrap_err().summary,
            "depends on itself"
        );
    }
    m.undo().unwrap();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(*r.ok(cube).unwrap().as_ref(), 10);
}

/// `testSketchWithInputProperty`, `testPadWithInputProperty` at the model:
/// an object whose field follows a variable, itself a sum of two, takes the
/// new value when either changes (the sketch dimension and the pad length
/// through the protocol are the engine's tests).
#[test]
fn a_field_that_follows_a_sum_of_variables_takes_the_new_value_when_either_changes() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let pad = m.add("Pad", "Pad", Net::leaf(0), Some(0));
    m.set_tip(Some(pad));
    m.set_variable("Height", Some("20"), None).unwrap();
    m.set_variable("Margin", Some("5"), None).unwrap();
    m.bind(pad, "v", Some("=Height + Margin")).unwrap();
    m.commit().unwrap();
    let mut r = Results::default();
    rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
    assert_eq!(*r.ok(pad).unwrap().as_ref(), 25);
    for (name, value, want) in [("Height", "30", 35), ("Margin", "1", 31)] {
        m.begin("Edit Variable").unwrap();
        m.set_variable(name, Some(value), None).unwrap();
        m.commit().unwrap();
        rebuild(&m.doc, &NetBuilder::default(), &mut r, &never);
        assert_eq!(*r.ok(pad).unwrap().as_ref(), want);
    }
}

// ----------------------------------------------------- Document.py: objects

/// `testAddRemoveUndo`, `testAddRemove`, `testRemoval`, `testAddition`: an
/// object added in a step and removed outside any step (its own unnamed
/// step) is undone twice and gone; added and removed in one step it leaves
/// no step; a step that adds and a step that removes undo separately.
#[test]
fn objects_added_and_removed_in_every_order_undo_to_nothing() {
    // added in a step, removed outside any, undone twice
    let mut m: Model<Net> = Model::new();
    m.begin("Add").unwrap();
    let obj = m.add("Label", "Label", Net::leaf(1), None);
    m.commit().unwrap();
    m.remove(obj).unwrap();
    assert_eq!((m.undo_count(), m.undo_names()[0].as_str()), (2, ""));
    m.undo().unwrap();
    assert!(
        m.doc.get(obj).is_some(),
        "the unnamed step undone: it is back"
    );
    m.undo().unwrap();
    assert!(m.doc.is_empty());
    assert_eq!(m.undo().unwrap(), None);
    // added and removed in one transaction
    let mut m: Model<Net> = Model::new();
    m.begin("AddRemove").unwrap();
    let l2 = m.add("Label_2", "Label_2", Net::leaf(1), None);
    m.remove(l2).unwrap();
    m.commit().unwrap();
    assert_eq!(m.undo_count(), 0, "nothing is left of it");
    assert_eq!(m.undo().unwrap(), None);
    assert!(m.doc.get(l2).is_none());
    // added, then removed in a step of its own
    let mut m: Model<Net> = Model::new();
    m.begin("Add").unwrap();
    let a = m.add("Label", "Label", Net::leaf(1), None);
    m.commit().unwrap();
    m.begin("Rem").unwrap();
    m.remove(a).unwrap();
    m.commit().unwrap();
    m.undo().unwrap();
    assert!(m.doc.get(a).is_some() && m.doc.by_name("Label").is_some());
    m.redo().unwrap();
    assert!(m.doc.get(a).is_none() && m.doc.by_name("Label").is_none());
}

/// `testDuplicateLinks`: an object named twice by another is removed from
/// it once, every mention gone.
#[test]
fn an_object_named_twice_is_removed_from_its_user_whole() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let obj = m.add("obj", "obj", Net::leaf(1), Some(0));
    let grp = m.add("group", "group", Net::sum(0, &[obj, obj]), Some(1));
    m.set_tip(Some(grp));
    m.commit().unwrap();
    assert_eq!(m.doc.users(obj).len(), 1, "one entry however often named");
    m.begin("Remove").unwrap();
    m.delete(obj).unwrap();
    m.commit().unwrap();
    assert!(m.doc.get(grp).unwrap().data.local.is_empty());
}

/// `DocumentGroupCases.testGroup`: an object removed from its group
/// (here, the timeline) and the removal undone is back where it was, and
/// two related objects removed in one step, either first, come back
/// together with their link.
#[test]
fn removed_objects_come_back_where_they_were_with_their_links() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let a = m.add("A", "A", Net::leaf(1), Some(0));
    let group = m.add("Group", "Group", Net::sum(0, &[a]), Some(1));
    let c = m.add("C", "C", Net::leaf(3), Some(2));
    m.set_tip(Some(c));
    m.commit().unwrap();
    let before = m.doc.clone();
    // a, the member
    m.begin("Remove").unwrap();
    m.remove(a).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.order(), &[group, c]);
    m.undo().unwrap();
    assert_eq!(m.doc, before);
    // the group first, then the member, in one step
    m.begin("Remove").unwrap();
    m.remove(group).unwrap();
    m.remove(a).unwrap();
    m.commit().unwrap();
    assert_eq!(m.doc.order(), &[c]);
    m.undo().unwrap();
    assert_eq!(m.doc, before);
    assert_eq!(m.doc.get(group).unwrap().data.local, vec![a]);
    // the member first, then the group, in two steps
    m.begin("Remove").unwrap();
    m.remove(a).unwrap();
    m.commit().unwrap();
    m.begin("Remove").unwrap();
    m.remove(group).unwrap();
    m.commit().unwrap();
    m.undo().unwrap();
    m.undo().unwrap();
    assert_eq!(m.doc, before);
    m.doc.check().unwrap();
    // all three in one step
    m.begin("Remove").unwrap();
    for x in [c, a, group] {
        m.remove(x).unwrap();
    }
    m.commit().unwrap();
    assert!(m.doc.is_empty() && m.doc.order().is_empty() && m.doc.tip().is_none());
    m.undo().unwrap();
    assert_eq!(m.doc, before);
}

/// `testAccessByNameOrID`: an object by its name or its id; an unknown
/// name, an id one past, and id 0 are nothing.
#[test]
fn an_object_is_found_by_name_or_id_and_nothing_else_is() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let obj = m.add("MyName", "MyName", Net::leaf(1), None);
    m.commit().unwrap();
    assert_eq!(m.doc.by_name("MyName").unwrap().id, obj);
    assert!(m.doc.by_name("Unknown").is_none());
    assert!(
        m.doc.by_name("myname").is_none(),
        "names are case sensitive"
    );
    assert_eq!(m.doc.get(obj).unwrap().name, "MyName");
    assert!(m.doc.get(id(obj.0 + 1)).is_none());
    assert!(m.doc.get(id(0)).is_none());
}

/// `DocumentDuplicateLabelCases`: a name asked for is given if it is free,
/// else the name with 001, 002, ... after it, the first free; a name that
/// ends in digits gets them after. (The app's names are the engine's and
/// unique; labels are the user's and may repeat, FreeCAD's
/// `DuplicateLabels` on.)
#[test]
fn a_name_asked_for_is_made_unique_the_way_freecad_does() {
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    let mut got = vec![];
    for _ in 0..4 {
        let name = m.doc.free_name("Label");
        m.add(&name, "Label", Net::leaf(1), None);
        got.push(name);
    }
    assert_eq!(got, ["Label", "Label001", "Label002", "Label003"]);
    // a gap is filled before the next
    let gone = m.doc.by_name("Label001").unwrap().id;
    m.remove(gone).unwrap();
    assert_eq!(m.doc.free_name("Label"), "Label001");
    assert_eq!(m.doc.free_name("Other"), "Other");
    // a name that ends in digits
    m.add("Box001", "Box001", Net::leaf(1), None);
    assert_eq!(m.doc.free_name("Box001"), "Box001001");
    m.commit().unwrap();
    // labels repeat as asked, names do not
    assert!(m.doc.objects().filter(|o| o.label == "Label").count() >= 3);
    let mut names: Vec<&str> = m.doc.objects().map(|o| o.name.as_str()).collect();
    let n = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), n);
}

/// `MultiDocumentUndo`: documents are undone each on its own; what one does
/// is in no other's history.
#[test]
fn two_documents_are_undone_each_on_its_own() {
    let mut doc1: Model<Net> = Model::new();
    let mut doc2: Model<Net> = Model::new();
    doc1.begin("transact1").unwrap();
    doc2.begin("transact2").unwrap();
    let obj1 = doc1.add("Obj1Name", "Obj1Name", Net::leaf(1), None);
    let obj2 = doc2.add("Obj2Name", "Obj2Name", Net::leaf(1), None);
    doc1.commit().unwrap();
    doc2.commit().unwrap();
    assert!(doc1.doc.by_name("Obj1Name").is_some() && doc2.doc.by_name("Obj2Name").is_some());
    assert_eq!((obj1, obj2), (id(1), id(1)), "each numbers its own");
    doc1.undo().unwrap();
    assert!(doc1.doc.by_name("Obj1Name").is_none());
    assert!(doc2.doc.by_name("Obj2Name").is_some());
    doc2.undo().unwrap();
    doc1.redo().unwrap();
    assert!(doc1.doc.by_name("Obj1Name").is_some());
    assert!(doc2.doc.by_name("Obj2Name").is_none());
}

/// `testValidateXml`, `testRecoveryMetadataEscapesXml`: a label with a
/// control character, markup or quotes is kept exactly (FreeCAD's saved
/// `abc\x01ef` came back `abc_ef`), as are names in any script and very
/// long ones, through the document's written form.
#[test]
fn labels_are_kept_exactly_whatever_they_hold() {
    let labels = [
        "abc\u{1}ef",
        "Recovery <Label> & \"Name\"",
        "tab\there\r\nnew line",
        "ユニコード 幅 ünï \u{1F600}",
        "e\u{301} vs \u{e9}",
        "\u{0}nul",
        &"long ".repeat(5000),
        "",
        "  spaces  ",
    ];
    let mut m: Model<Net> = Model::new();
    m.begin("Make").unwrap();
    for (k, l) in labels.iter().enumerate() {
        m.add(&format!("O{k}"), l, Net::leaf(k as i64), Some(k));
    }
    m.commit().unwrap();
    let text = serde_json::to_string(&m.doc).unwrap();
    let back: cad_model::Document<Net> = serde_json::from_str(&text).unwrap();
    for (k, l) in labels.iter().enumerate() {
        assert_eq!(&back.by_name(&format!("O{k}")).unwrap().label, l);
    }
    assert_eq!(back, m.doc);
    // and as an object whole
    let o: Object<Net> = Object::new(id(1), "N\u{2028}", "L", Net::leaf(1));
    let again: Object<Net> = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
    assert_eq!(again, o);
}
