//! The rollback bar and the Features tree's folders: the bar is dragged above a folder, between its
//! features and below it, and the tree draws it where it was dragged.
//! GPUI-free, through the mock kernel: the mock's sample part
//! (Boss-Extrude1) and three sketches after it, four features, with a folder
//! over some of them.
//!
//! What is checked is where the bar is drawn (`feature_tree::bar_after`) for
//! the slot each half of each row gives a drag, never the slots alone: an open
//! folder's row gave the right slot for the place above it, and the bar was
//! drawn under the row, inside the folder, so it could not be dragged to just
//! above one.

use crate::app_state::folders::folder_key;
use crate::app_state::{AppState, BarSlot, KernelReply, block};
use crate::feature_tree::{Row, bar_after, bar_shown};
use cad_core::folders::{FolderId, FolderTree};
use cad_protocol::methods::sketch as psk;
use serde_json::{Value, json};

/// The mock's sample part and a sketch on each standard plane: four features,
/// none absorbed by another. Their lasting names, in the tree's order.
fn part() -> (AppState, Vec<String>) {
    let mut s = AppState::new(&crate::LaunchOptions {
        mock_kernel: true,
        ..Default::default()
    })
    .unwrap();
    s.settle();
    s.worker.submit(|k| {
        let info = block(k.doc_open(std::path::Path::new("/tmp/rollback-folders.vola"))).unwrap();
        for plane in [psk::BasePlane::Xy, psk::BasePlane::Xz, psk::BasePlane::Yz] {
            block(k.sketch_create(psk::CreateParams {
                doc: info.id,
                support: psk::SketchSupport::BasePlane { plane },
                label: None,
            }))
            .unwrap();
        }
        KernelReply::ShowcaseBuilt {
            tree: block(k.doc_tree(info.id)).unwrap(),
            problem: None,
        }
    });
    s.settle();
    s.sticky_status = true;
    let names: Vec<String> = s
        .active()
        .and_then(|d| d.shown_part())
        .map(|p| p.features.iter().map(|f| f.name.to_string()).collect())
        .unwrap_or_default();
    assert_eq!(names.len(), 4, "{names:?}");
    (s, names)
}

fn run(s: &mut AppState, id: &str, args: Value) {
    use cad_commands::CommandHandler;
    let spec = s.commands.get(id).unwrap().id;
    s.execute(spec, args).unwrap();
    s.settle();
}

/// A folder over `held`, open as New Folder leaves it.
fn folder(s: &mut AppState, held: &[String]) -> FolderId {
    run(s, "tree.new_folder", json!({ "rows": held }));
    let d = s.active().unwrap();
    let id = d.folders.list.last().expect("a folder was made").id;
    assert!(d.expanded.contains(&folder_key(id)), "a new folder is open");
    id
}

/// The folder's row closed, or opened again.
fn toggle(s: &mut AppState, id: FolderId) {
    run(
        s,
        "tree.toggle",
        json!({ "object": folder_key(id).to_string() }),
    );
}

/// The bar dragged to `slot` and let go, as the tree's mouse-up does.
fn drop_bar(s: &mut AppState, slot: BarSlot) {
    s.rollback_drag_begin();
    s.rollback_drag_to(slot);
    let slot = s.rollback_drag_end().unwrap();
    run(s, "feature.rollback_to", slot.args());
}

fn tree(s: &AppState) -> Vec<Row> {
    crate::feature_tree::rows(s)
}

/// The tree's row of feature `name`, or of folder `id`.
fn feature_row(rows: &[Row], name: &str) -> usize {
    rows.iter()
        .position(|r| r.object.as_ref().is_some_and(|o| o.as_str() == name) && r.element.is_none())
        .unwrap_or_else(|| panic!("no row for {name}"))
}

fn folder_row(rows: &[Row], id: FolderId) -> usize {
    rows.iter()
        .position(|r| r.feature_folder == Some(id))
        .expect("the folder's row")
}

/// The row the tree draws the bar under now.
fn drawn(s: &AppState) -> usize {
    bar_after(&tree(s), bar_shown(s.active().unwrap()))
}

/// Every place the bar can be dragged to in the tree as it shows now (each
/// half of each row), and where the tree draws the bar at it: every
/// feature's row built there is above the bar and every other below it, and
/// a folder's row is above it exactly when a feature in the folder is built.
/// So a place cannot give a slot the bar is then drawn away from.
fn every_place_draws_the_bar_where_it_is(s: &AppState, case: &str) {
    let d = s.active().unwrap();
    let rows = tree(s);
    let order = d.folder_order(FolderTree::Features);
    let spans = d.folders.spans(FolderTree::Features, &order);
    for (i, over) in rows.iter().enumerate() {
        for (half, slot) in [("upper", over.bar_above), ("lower", over.bar_below)] {
            // between a feature and its sketches the feature's own row is
            // above the bar and not built: not this rule's
            if slot.sketches {
                continue;
            }
            let bar = bar_after(&rows, slot);
            for (j, row) in rows.iter().enumerate() {
                let built = match row.feature_folder {
                    Some(id) => {
                        let span = spans.iter().find(|s| s.id == id).expect("its span");
                        span.start < slot.count
                    }
                    None => {
                        let at = row
                            .object
                            .as_ref()
                            .filter(|_| row.element.is_none() && !row.body)
                            .and_then(|o| order.iter().position(|n| n == o));
                        match at {
                            Some(at) => at < slot.count,
                            // a plane, the origin, a row under a feature
                            None => continue,
                        }
                    }
                };
                assert_eq!(
                    j <= bar,
                    built,
                    "{case}: the bar dragged over the {half} half of row {i} ({}) is below {} \
                     features and drawn under row {bar} ({}), which puts row {j} ({}) on the \
                     wrong side of it",
                    over.label,
                    slot.count,
                    rows[bar].label,
                    row.label,
                );
            }
        }
    }
}

#[test]
fn the_bar_is_dragged_to_just_above_an_open_folder() {
    let (mut s, names) = part();
    let id = folder(&mut s, &names[1..=2]);
    let rows = tree(&s);
    let at = folder_row(&rows, id);
    let before = feature_row(&rows, &names[0]);
    assert_eq!(
        before + 1,
        at,
        "the folder's row follows the first feature's"
    );
    assert_eq!(rows[at].expanded, Some(true));
    // over the folder's row, either half, and over the lower half of the
    // row before it: the bar between the two, the folder below it
    for slot in [
        rows[at].bar_above,
        rows[at].bar_below,
        rows[before].bar_below,
    ] {
        assert_eq!(slot, 1.into());
        assert_eq!(bar_after(&rows, slot), before, "drawn above the folder");
    }
    // mid-drag the tree draws it there
    s.rollback_drag_begin();
    assert!(s.rollback_drag_to(rows[at].bar_above));
    assert_eq!(drawn(&s), before);
    assert_eq!(s.rollback_drag_end(), Some(1.into()));
    // let go there: the folder stays open, all of it rolled back, the bar
    // still above its row
    drop_bar(&mut s, rows[at].bar_above);
    let d = s.active().unwrap();
    assert_eq!(d.state.part.as_ref().unwrap().rollback_index(), 1);
    let rows = tree(&s);
    let at = folder_row(&rows, id);
    assert_eq!(rows[at].expanded, Some(true));
    assert_eq!(drawn(&s), at - 1, "still above the folder");
    assert!(!rows[at - 1].rolled_back);
    assert!(rows[at].rolled_back);
    for name in &names[1..=2] {
        let row = &rows[feature_row(&rows, name)];
        assert_eq!(row.in_folder, Some(id));
        assert!(row.rolled_back, "{name}");
    }
}

#[test]
fn the_bar_is_dragged_between_a_folder_s_features() {
    let (mut s, names) = part();
    let id = folder(&mut s, &names[1..=2]);
    let rows = tree(&s);
    let (first, second) = (feature_row(&rows, &names[1]), feature_row(&rows, &names[2]));
    assert_eq!(first + 1, second);
    assert_eq!(rows[first].in_folder, Some(id));
    assert_eq!(rows[second].in_folder, Some(id));
    // the lower half of its first feature's row, the upper half of its
    // second's: the bar between the two, inside the folder
    for slot in [rows[first].bar_below, rows[second].bar_above] {
        assert_eq!(slot, 2.into());
        assert_eq!(bar_after(&rows, slot), first);
    }
    drop_bar(&mut s, rows[first].bar_below);
    let rows = tree(&s);
    let at = folder_row(&rows, id);
    assert_eq!(drawn(&s), feature_row(&rows, &names[1]));
    assert!(!rows[at].rolled_back, "a feature in it is built");
    assert!(!rows[feature_row(&rows, &names[1])].rolled_back);
    assert!(rows[feature_row(&rows, &names[2])].rolled_back);
    // closed with the bar inside it, the folder stays open to show the bar
    toggle(&mut s, id);
    let rows = tree(&s);
    assert_eq!(rows[folder_row(&rows, id)].expanded, Some(true));
    assert_eq!(drawn(&s), feature_row(&rows, &names[1]));
}

#[test]
fn the_bar_is_dragged_to_just_below_a_folder() {
    let (mut s, names) = part();
    let id = folder(&mut s, &names[1..=2]);
    // open: the lower half of its last feature's row, the upper half of the
    // row after the folder
    let rows = tree(&s);
    let (last, after) = (feature_row(&rows, &names[2]), feature_row(&rows, &names[3]));
    assert_eq!(last + 1, after);
    assert_eq!(rows[after].in_folder, None);
    for slot in [rows[last].bar_below, rows[after].bar_above] {
        assert_eq!(slot, 3.into());
        assert_eq!(bar_after(&rows, slot), last);
    }
    drop_bar(&mut s, rows[last].bar_below);
    let rows = tree(&s);
    assert_eq!(drawn(&s), feature_row(&rows, &names[2]));
    assert!(!rows[folder_row(&rows, id)].rolled_back);
    assert!(!rows[feature_row(&rows, &names[2])].rolled_back);
    assert!(rows[feature_row(&rows, &names[3])].rolled_back);
    // closed: the lower half of the folder's own row is below it, the upper
    // half above it
    toggle(&mut s, id);
    let rows = tree(&s);
    let at = folder_row(&rows, id);
    assert_eq!(rows[at].expanded, Some(false));
    assert_eq!(rows[at].bar_below, 3.into());
    assert_eq!(bar_after(&rows, rows[at].bar_below), at);
    assert_eq!(drawn(&s), at, "below the closed folder");
    assert_eq!(rows[at].bar_above, 1.into());
    assert_eq!(bar_after(&rows, rows[at].bar_above), at - 1);
    drop_bar(&mut s, rows[at].bar_above);
    let rows = tree(&s);
    let at = folder_row(&rows, id);
    assert_eq!(rows[at].expanded, Some(false));
    assert_eq!(drawn(&s), at - 1, "above the closed folder");
    assert!(rows[at].rolled_back);
}

/// A folder first in the tree, in the middle, last, and of one feature, open
/// and closed, with the bar at every place in turn: wherever the bar is
/// dragged from there, it is drawn where it was dragged.
#[test]
fn the_bar_is_drawn_where_it_is_dragged_wherever_a_folder_is() {
    for (what, held) in [
        ("first", 0..=1),
        ("in the middle", 1..=2),
        ("last", 2..=3),
        ("of one feature", 1..=1),
        ("of every feature", 0..=3),
    ] {
        for closed in [false, true] {
            let (mut s, names) = part();
            let id = folder(&mut s, &names[held.clone()]);
            if closed {
                toggle(&mut s, id);
            }
            for count in (0..=names.len()).rev() {
                run(&mut s, "feature.rollback_to", json!({ "count": count }));
                let case = format!(
                    "a folder {what}, {}, the bar below {count} features",
                    if closed { "closed" } else { "open" }
                );
                every_place_draws_the_bar_where_it_is(&s, &case);
                // and where the bar is now
                let d = s.active().unwrap();
                assert_eq!(bar_shown(d), count.into(), "{case}");
                let rows = tree(&s);
                let bar = drawn(&s);
                let at = folder_row(&rows, id);
                assert_eq!(
                    at <= bar,
                    *held.start() < count,
                    "{case}: the folder's row is above the bar exactly when a feature in it is \
                     built"
                );
                assert_eq!(rows[at].rolled_back, at > bar, "{case}");
                for (k, name) in names.iter().enumerate() {
                    // in a closed folder a feature has no row of its own
                    let Some(row) = rows.iter().position(|r| {
                        r.object.as_ref().is_some_and(|o| o.as_str() == name) && r.element.is_none()
                    }) else {
                        continue;
                    };
                    assert_eq!(row <= bar, k < count, "{case}: {name}");
                }
            }
        }
    }
}

/// A feature in a folder opened to its sketch: the place between the feature
/// and its sketch is under the feature's row, inside the
/// folder, and the place above the feature is above the folder.
#[test]
fn the_bar_goes_between_a_feature_in_a_folder_and_its_sketch() {
    let (mut s, names) = part();
    let id = folder(&mut s, &names[0..=1]);
    run(&mut s, "tree.toggle", json!({ "object": names[0] }));
    let rows = tree(&s);
    let at = folder_row(&rows, id);
    let feature = feature_row(&rows, &names[0]);
    assert_eq!(at + 1, feature);
    let between = BarSlot::sketches_of(0);
    // its sketch's row follows it, in the folder
    assert_eq!(rows[feature].bar_below, between);
    assert_eq!(rows[feature + 1].bar_above, between);
    assert_eq!(rows[feature + 1].in_folder, Some(id));
    assert_eq!(
        bar_after(&rows, between),
        feature,
        "under the feature's row, over its sketch"
    );
    // above the feature is above the folder
    assert_eq!(rows[feature].bar_above, 0.into());
    assert_eq!(bar_after(&rows, rows[feature].bar_above), at - 1);
    // under its sketch, the feature built
    assert_eq!(rows[feature + 1].bar_below, 1.into());
    assert_eq!(bar_after(&rows, 1.into()), feature + 1);
    every_place_draws_the_bar_where_it_is(&s, "a folder first, its first feature open");
}

/// Two folders next to each other: the place between them is below the first
/// and above the second, and the bar is drawn between their rows.
#[test]
fn the_bar_is_dragged_between_two_folders() {
    let (mut s, names) = part();
    let first = folder(&mut s, &names[0..=1]);
    let second = folder(&mut s, &names[2..=3]);
    let rows = tree(&s);
    let (last, at) = (feature_row(&rows, &names[1]), folder_row(&rows, second));
    assert_eq!(last + 1, at);
    assert_eq!(rows[last].in_folder, Some(first));
    for slot in [rows[last].bar_below, rows[at].bar_above, rows[at].bar_below] {
        assert_eq!(slot, 2.into());
        assert_eq!(bar_after(&rows, slot), last);
    }
    every_place_draws_the_bar_where_it_is(&s, "two folders, open");
    toggle(&mut s, first);
    every_place_draws_the_bar_where_it_is(&s, "two folders, the first closed");
    toggle(&mut s, second);
    every_place_draws_the_bar_where_it_is(&s, "two folders, closed");
    let rows = tree(&s);
    let (a, b) = (folder_row(&rows, first), folder_row(&rows, second));
    assert_eq!(a + 1, b);
    assert_eq!(bar_after(&rows, rows[a].bar_below), a);
    assert_eq!(bar_after(&rows, rows[b].bar_above), a);
}
