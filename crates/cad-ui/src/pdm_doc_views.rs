//! What an open document shows of the PDM: its state and
//! lock beside its name in the tree (the lock a button: locks, starts a
//! branch, unlocks), its version and lock on its tab, a banner over a
//! read-only view, the lock's popovers, Commit in the command bar and the
//! Commit dialog. Views only.

use crate::app_state::AppState;
use crate::kit::{Tooltip, c, command, ic};
use crate::pdm_dialogs::{CommitDialog, Dialog, Popover};
use crate::pdm_docs::Access;
use crate::pdm_marks::{Btn, avatar, btn, btn_opens, input, state_mark, thumb};
use crate::pdm_view::{ItemState, level_state};
use cad_core::ids::DocId;
use cad_theme::{Rgba, Theme};
use cad_words::ui::pdm_doc_views as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::ItemKind;
use serde_json::json;

/// The state a document's version reads as: Draft, or its release's.
pub fn doc_state(state: &AppState, doc: DocId) -> Option<ItemState> {
    let l = state.pdm_link(doc)?;
    let d = state.pdm.details.get(&l.item);
    let v = d.and_then(|d| d.version(l.version));
    if l.editing {
        return Some(ItemState::Draft);
    }
    match v.and_then(|v| v.revisions.iter().max_by_key(|r| r.at)) {
        Some(r) if state.pdm_revision(doc).is_some() => Some(level_state(r)),
        _ if v.is_some_and(|v| v.in_review.is_some()) => Some(ItemState::InReview),
        _ => Some(ItemState::Draft),
    }
}

/// What a document's tab says after its name: its version and a lock
/// in its holder's colour, or a release's dot and label, or the
/// branch it follows.
pub fn tab_extra(state: &AppState, doc: DocId) -> Option<AnyElement> {
    let t = &state.theme;
    // an Add or a Commit under way says so where it was asked, whatever
    // panes show, for as long as it runs; its stage in the tooltip
    if state.pdm.docs.committing.contains(&doc) {
        let s = state.pdm.docs.sending.get(&doc);
        let add = s.map_or(state.pdm_link(doc).is_none(), |s| s.add);
        let tip = cad_words::app::label_value(
            if add {
                words::ADDING_TO_IMBREX
            } else {
                words::COMMITTING
            },
            &s.map_or(crate::pdm_docs::Stage::Saving, |s| s.stage)
                .doing(),
        )
        .to_string();
        let theme = t.clone();
        return Some(
            div()
                .id(gpui::SharedString::from(format!("tab-sending-{}", doc.0)))
                .flex()
                .items_center()
                .gap(px(4.))
                .child(ic("upload", 11., t.ui.accent))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        // its files going up: how far
                        .child(
                            state
                                .pdm_link(doc)
                                .and_then(|l| {
                                    crate::pdm_transfer_views::sending_words(state, l.item)
                                })
                                .unwrap_or_else(|| {
                                    if add {
                                        words::ADDING.text()
                                    } else {
                                        words::COMMITTING_2.text()
                                    }
                                    .to_owned()
                                }),
                        ),
                )
                .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                .into_any_element(),
        );
    }
    state.pdm_link(doc)?;
    let access = state.pdm_access(doc);
    let n = state
        .pdm_number(doc)
        .map(|n| format!("v{n}"))
        .unwrap_or_default();
    let small = |text: String| {
        div()
            .text_size(px(11.5))
            .text_color(c(t.ui.text_muted))
            .child(text)
    };
    // a working copy moved on from its version: "v2→", so it is not taken
    // for the version itself open beside it
    let editing = matches!(access, Access::Editing { .. });
    let number = |n: String| {
        if !(editing && state.pdm_has_changes(doc)) || n.is_empty() {
            return small(n).into_any_element();
        }
        let tip = words::from_n_changes_not_committed(&n).to_string();
        let theme = t.clone();
        div()
            .id(gpui::SharedString::from(format!("tab-moved-on-{}", doc.0)))
            .child(small(format!("{n}→")))
            .tooltip(move |_, cx| crate::kit::Tooltip::view(tip.clone(), None, &theme, cx))
            .into_any_element()
    };
    let mut d = div().flex().items_center().gap(px(5.));
    // two of one item open: each says which it is as its row in the graph
    // does, its release's letter or its branch and who has it locked
    if state.pdm_beside(doc)
        && let Some(x) = tab_beside(state, doc, &access, || number(n.clone()))
    {
        return Some(x);
    }
    if let Some(r) = state.pdm_revision(doc) {
        let col = crate::pdm_marks::level_color(t, r.level);
        return Some(
            d.child(div().size(px(6.)).rounded_full().bg(c(col)))
                .child(small(r.label))
                .into_any_element(),
        );
    }
    match access {
        Access::Editing { .. } => {
            d = d.child(number(n)).child(ic("lock", 11., t.pdm.lock_mine));
        }
        Access::Locked { lock, .. } => {
            let mine = Some(lock.user.id) == state.pdm.me_id();
            d = d.child(small(n)).child(ic(
                "lock",
                11.,
                if mine {
                    t.pdm.lock_mine
                } else {
                    t.pdm.lock_other
                },
            ));
        }
        Access::Unlocked { .. } => {
            // someone's branch carried on: its name with the version
            d = match state.pdm_carried_on(doc) {
                Some(b) => d.child(
                    div()
                        .font_family(crate::assets::MONO)
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_muted))
                        .child(cad_words::app::clauses(&b, &n).to_string()),
                ),
                None => d.child(small(n)),
            };
        }
        _ => d = d.child(small(n)),
    }
    Some(d.into_any_element())
}

/// What a tab says while another of its item is open: a
/// release's letter and level; else its version's `number`, its branch in
/// the graph's colour, and the lock with its holder's first name when that
/// is someone else. A branch with nothing committed has no number of its
/// own: its version is the one it started from. `None` until the item's
/// versions are here.
fn tab_beside(
    state: &AppState,
    doc: DocId,
    access: &Access,
    number: impl FnOnce() -> AnyElement,
) -> Option<AnyElement> {
    let t = &state.theme;
    let d = div().flex().items_center().gap(px(6.));
    if let Some(r) = state.pdm_revision(doc) {
        let level = match r.level {
            pdm_protocol::Level::Production => words::TAB_PRODUCTION,
            pdm_protocol::Level::Prototype => words::TAB_PROTOTYPE,
        };
        return Some(
            d.child(crate::pdm_marks::revision_pill(t, &r, 11.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(level.text()),
                )
                .into_any_element(),
        );
    }
    let l = state.pdm_link(doc)?;
    let detail = state.pdm.details.get(&l.item)?;
    let on = detail.version(l.version)?.branch;
    let id = l.branch().unwrap_or(on);
    let branches = &detail.item.as_ref()?.branches;
    let lane = crate::pdm_graph::lane_of(
        branches,
        &detail.versions,
        &state.pdm_working_of(l.item),
        state.pdm.me_id(),
        id,
    );
    let b = branches.iter().find(|b| b.id == id)?;
    let lock = match access {
        Access::Locked { lock, .. } if Some(lock.user.id) != state.pdm.me_id() => {
            let who = &lock.user.name;
            let first = who.split_whitespace().next().unwrap_or(who);
            Some(crate::pdm_marks::lock_mark(t, false, first, 11.))
        }
        Access::Locked { .. } | Access::Editing { .. } => {
            Some(div().flex_none().child(ic("lock", 11., t.pdm.lock_mine)))
        }
        _ => None,
    };
    Some(
        d.children((on == id).then(number))
            .child(crate::pdm_marks::branch_pill_saying(
                t,
                format!("tab-branch-{}", doc.0),
                &b.name,
                t.pdm.branches[lane % t.pdm.branches.len()],
                11.,
                words::tab_on_branch_name(&b.name).to_string(),
            ))
            .children(lock)
            .into_any_element(),
    )
}

/// The lock's colour and icon for a document's state.
fn lock_look(
    t: &Theme,
    access: &Access,
    me: Option<pdm_protocol::UserId>,
) -> Option<(&'static str, Rgba)> {
    match access {
        Access::Editing { .. } => Some(("lock", t.pdm.lock_mine)),
        // the user's own, on another of their computers
        Access::Locked { lock, .. } if Some(lock.user.id) == me => Some(("lock", t.pdm.lock_mine)),
        Access::Locked { .. } => Some(("lock", t.pdm.lock_other)),
        Access::Unlocked { .. } | Access::Committed => Some(("lock-open", t.ui.text_muted)),
        Access::Released { .. } | Access::Local => None,
    }
}

/// Beside the root's name in the tree: its state, and the lock, a button:
/// open, it locks (an unlocked branch) or offers a branch (a committed
/// version); one's own, it unlocks.
pub fn tree_mark(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let doc = state.active()?.id;
    let st = doc_state(state, doc)?;
    let access = state.pdm_access(doc);
    let mut d = div().flex().items_center().gap(px(6.)).flex_none();
    if let Some(r) = state.pdm_revision(doc) {
        d = d.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .bg(c(crate::pdm_marks::level_color(t, r.level))),
                )
                .child(
                    cad_words::app::clauses(&r.label, &crate::pdm_tab::level_word(r.level))
                        .to_string(),
                ),
        );
    } else {
        d = d.child(state_mark(t, st, 11.5));
    }
    if let Some((icon, col)) = lock_look(t, &access, state.pdm.me_id()) {
        let popover_open = matches!(
            state.pdm.view.popover,
            Some(Popover::StartBranch { doc: Some(d0), .. } | Popover::StartEditing { doc: d0, .. } | Popover::Unlock { doc: d0, .. }) if d0 == doc
        );
        let tip = lock_tip(state, doc, &access);
        let theme = t.clone();
        let mut b = div()
            .id("pdm-tree-lock")
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(crate::kit::radius(4.))
            .cursor_pointer()
            .child(ic(icon, 12., if popover_open { t.ui.accent } else { col }))
            .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(command(state_entity, "pdm.lock", json!({ "doc": doc.0 })));
        b = if popover_open {
            b.border_1().border_color(c(t.ui.accent))
        } else {
            b.hover(|s| s.bg(c(t.ui.bg_hover)))
        };
        d = d.child(b);
    }
    Some(d.into_any_element())
}

/// What the lock beside Draft says on hover.
fn lock_tip(state: &AppState, doc: DocId, access: &Access) -> String {
    let Some(l) = state.pdm_link(doc) else {
        return String::new();
    };
    let detail = state.pdm.details.get(&l.item);
    let n = state
        .pdm_number(doc)
        .map(|n| format!("v{n}"))
        .unwrap_or_else(|| words::THIS_VERSION.text().into());
    match access {
        Access::Editing { .. } => words::LOCKED_BY_YOU_CLICK_TO_UNLOCK.text().into(),
        Access::Locked { lock, .. } if Some(lock.user.id) == state.pdm.me_id() => {
            words::you_have_this_branch_locked_on(&lock.device.name).to_string()
        }
        Access::Locked { lock, .. } => {
            words::name_has_this_branch_locked(&lock.user.name).to_string()
        }
        Access::Committed => words::n_is_committed_and_cannot_change(&n).to_string(),
        Access::Unlocked { branch } => {
            let name = detail
                .and_then(|d| d.item.as_ref())
                .and_then(|i| i.branches.iter().find(|b| b.id == *branch))
                .map(|b| b.name.clone())
                .unwrap_or_else(|| words::THIS_BRANCH.text().into());
            words::not_locked_name_click_to_lock(&name).to_string()
        }
        _ => String::new(),
    }
}

/// How far down from the view's top the banner reaches, with the gap under
/// it, 0 where there is none: a tall panel at the view's left stops below it.
pub(crate) fn banner_reach(state: &AppState) -> f32 {
    match state.read_only().on() {
        true => 60.,
        false => 0.,
    }
}

/// A read-only document's banner over its view: who has it locked, or that it
/// is a release; and what can be done. One of the view's banners
/// (`view_banners`).
pub fn banner(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let doc = state.pdm_active_doc()?;
    let l = state.pdm_link(doc)?.clone();
    let access = state.pdm_access(doc);
    // its working copy being made again (`pdm_reclaim`): nothing to say
    if let Access::Locked { branch, .. } = &access
        && state.pdm.docs.reclaiming.get(branch) == Some(&true)
    {
        return None;
    }
    let n = state.pdm_number(doc);
    let item = l.item;
    let first = |name: &str| name.split_whitespace().next().unwrap_or(name).to_owned();
    let (icon, col, title, buttons): (&str, Rgba, String, Vec<AnyElement>) = match access {
        // the user's own lock, last used on another of their computers: a
        // lock is the person's, so it carries on here
        Access::Locked { branch, lock } if Some(lock.user.id) == state.pdm.me_id() => (
            "lock",
            t.pdm.lock_mine,
            words::you_have_this_branch_locked_on_2(&lock.device.name).to_string(),
            vec![
                btn_opens(
                    state_entity,
                    t,
                    "pdm-banner-branch",
                    words::new_branch_from_v_unwrap_or(&n.unwrap_or(0)).to_string(),
                    Some("branch"),
                    Btn::Outline,
                    "pdm.branch",
                    json!({ "doc": doc.0 }),
                )
                .into_any_element(),
                btn(
                    state_entity,
                    t,
                    "pdm-banner-carry",
                    words::CARRY_ON_HERE.text(),
                    Some("lock"),
                    Btn::Primary,
                    "pdm.lock",
                    json!({ "doc": doc.0, "branch": branch }),
                )
                .into_any_element(),
            ],
        ),
        Access::Locked { branch, lock } => {
            let who = first(&lock.user.name);
            (
                "lock",
                t.pdm.lock_other,
                match n {
                    Some(n) if state.pdm_nothing_committed(doc) => {
                        words::locked_by_name_nothing_committed_you_see(&n, &lock.user.name)
                            .to_string()
                    }
                    Some(n) => {
                        words::name_has_locked_this_branch_you_see(&n, &lock.user.name).to_string()
                    }
                    None => words::name_has_locked_this_branch(&lock.user.name).to_string(),
                },
                vec![
                    btn(
                        state_entity,
                        t,
                        "pdm-banner-ask",
                        words::ask_who_to_unlock(&who).to_string(),
                        Some("message"),
                        Btn::Outline,
                        "pdm.ask_unlock",
                        json!({ "branch": branch, "who": who }),
                    )
                    .into_any_element(),
                    btn_opens(
                        state_entity,
                        t,
                        "pdm-banner-branch",
                        words::new_branch_from_v_unwrap_or(&n.unwrap_or(0)).to_string(),
                        Some("branch"),
                        Btn::Primary,
                        "pdm.branch",
                        json!({ "doc": doc.0 }),
                    )
                    .into_any_element(),
                ],
            )
        }
        Access::Released { label } => {
            let r = state.pdm_revision(doc);
            let level = r
                .as_ref()
                .map(|r| crate::pdm_tab::level_word(r.level))
                .unwrap_or("");
            let mut b = Vec::new();
            b.extend(open_locked(state_entity, state, item, "pdm-banner-locked"));
            b.push(
                btn_opens(
                    state_entity,
                    t,
                    "pdm-banner-branch",
                    words::new_branch_from_label(&label).to_string(),
                    Some("branch"),
                    Btn::Primary,
                    "pdm.branch",
                    json!({ "doc": doc.0 }),
                )
                .into_any_element(),
            );
            (
                "seal",
                r.as_ref()
                    .map(|r| crate::pdm_marks::level_color(t, r.level))
                    .unwrap_or(t.ui.text_muted),
                words::released_label_level(&label, &level).to_string(),
                b,
            )
        }
        // a committed version, or a branch nobody has locked: what the lock
        // beside its state offers, the one to take last
        Access::Committed | Access::Unlocked { .. } => {
            let carry = state.pdm_carry_of(doc);
            let mut choices = state.pdm_start_editing(doc, item, l.version, carry).choices;
            choices.sort_by_key(|ch| ch.main);
            let b = choices
                .into_iter()
                .map(|ch| {
                    let theme = t.clone();
                    let tip = ch.sub.clone();
                    let mut b = btn_opens(
                        state_entity,
                        t,
                        format!("pdm-banner-{}", ch.id.trim_start_matches("pdm-edit-")),
                        ch.head,
                        Some(ch.icon),
                        if ch.main { Btn::Primary } else { Btn::Outline },
                        ch.cmd,
                        ch.args,
                    );
                    // it may name a branch, as long as its name is: that gives
                    // way first, before what the banner says
                    if ch.main {
                        b = b.min_w(px(110.));
                        b.style().flex_shrink = Some(1000.);
                    }
                    b.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                        .into_any_element()
                })
                .collect();
            // the branch a release was made from, let go since: the release,
            // and the branch to continue
            match state.pdm_revision(doc) {
                Some(r) => (
                    "seal",
                    crate::pdm_marks::level_color(t, r.level),
                    words::released_label_level(&r.label, &crate::pdm_tab::level_word(r.level))
                        .to_string(),
                    b,
                ),
                None => (
                    "lock-open",
                    t.ui.text_muted,
                    words::v_n_is_committed(&n?).to_string(),
                    b,
                ),
            }
        }
        Access::Local | Access::Editing { .. } => return None,
    };
    let lit = state.pdm.view.banner_lit;
    let card = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(px(14.))
        .pr(px(8.))
        .py(px(6.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_elevated))
        .border_1()
        .border_color(c(t.ui.border))
        .shadow(crate::kit::float_shadow(t, 6., 18.))
        .child(ic(icon, 14., col))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(title),
        )
        .child(div().w(px(6.)))
        .children(buttons);
    // something tried to change it: the way to is lit, fading back
    let card = match lit {
        None => card.into_any_element(),
        Some(n) => {
            let (on, rest) = (t.ui.accent, t.ui.border);
            gpui::AnimationExt::with_animation(
                card,
                ("pdm-banner-lit", n),
                gpui::Animation::new(std::time::Duration::from_millis(900)),
                move |el, k| el.border_color(c(on.mix(rest, k))),
            )
            .into_any_element()
        }
    };
    Some(card)
}

/// Commit, at the right of the command bar's tabs while a branch is
/// locked here ("Locked by you, changed").
pub fn commit_button(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let doc = state.pdm_active_doc()?;
    if !matches!(state.pdm_access(doc), Access::Editing { .. }) {
        return None;
    }
    let cs = state.pdm_commit_state(doc);
    let changed = matches!(cs, crate::pdm_docs::CommitState::Changed(_));
    let committing = cs == crate::pdm_docs::CommitState::Committing;
    let theme = t.clone();
    // the keymap's key: a remapped one shows
    let key = state.key_label("pdm.commit");
    let mut b = div()
        .id("pdm-commit-bar")
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(10.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border_strong))
        .text_size(px(12.))
        .text_color(c(if changed { t.ui.text } else { t.ui.text_faint }))
        .child(if committing {
            crate::kit::spinner("pdm-commit-bar-spin", 13., t.ui.text_faint)
        } else {
            ic(
                "upload",
                13.,
                if changed { t.ui.text } else { t.ui.text_faint },
            )
            .into_any_element()
        })
        .child(cs.label())
        .tooltip(move |_, cx| {
            Tooltip::view(
                if changed {
                    words::COMMIT_YOUR_CHANGES_AS_A_NEW.text()
                } else if committing {
                    words::SAVING_IT_AND_SENDING_THE_NEW.text()
                } else {
                    words::NOTHING_CHANGED_SINCE_THE_LAST_COMMIT.text()
                },
                key.clone(),
                &theme,
                cx,
            )
        });
    if changed && !committing {
        b = b
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .on_click(command(state_entity, "pdm.commit", json!({ "doc": doc.0 })));
    }
    Some(b.into_any_element())
}

/// The branches of the item the user has locked, to open one (a
/// release's banner, This Part): one is "Open Locked Branch (v3)",
/// several "Open locked branch:" then a button for each, by its latest
/// version, its name in the tooltip.
pub(crate) fn open_locked(
    state_entity: &Entity<AppState>,
    state: &AppState,
    item: pdm_protocol::ItemId,
    id: &str,
) -> Option<AnyElement> {
    let t = &state.theme;
    let locked = state.pdm_locked_branches(item);
    let open =
        |branch: pdm_protocol::BranchId| json!({ "item": item, "line": { "branch": branch } });
    match locked.as_slice() {
        [] => None,
        [(branch, n, _)] => Some(
            btn(
                state_entity,
                t,
                id.to_owned(),
                match n {
                    Some(n) => words::open_locked_branch_v_n(&n).to_string(),
                    None => words::OPEN_LOCKED_BRANCH.text().into(),
                },
                Some("open"),
                Btn::Outline,
                "pdm.open_version",
                open(*branch),
            )
            .into_any_element(),
        ),
        many => Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::OPEN_LOCKED_BRANCH_2.text()),
                )
                .children(many.iter().enumerate().map(|(i, (branch, n, name))| {
                    let tip = name.clone();
                    let theme = t.clone();
                    btn(
                        state_entity,
                        t,
                        format!("{id}-{i}"),
                        n.map(|n| format!("v{n}")).unwrap_or_else(|| name.clone()),
                        None,
                        Btn::Outline,
                        "pdm.open_version",
                        open(*branch),
                    )
                    .when(!tip.is_empty(), |b| {
                        b.tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
                    })
                }))
                .into_any_element(),
        ),
    }
}

// ------------------------------------------------------------ popovers

/// Where a card `w` wide goes for a button clicked at `at`: its top, its left
/// and itself. Under the button, its right edge by it: This Part is at the
/// right unless moved.
fn by_button(at: (f32, f32), w: f32, el: AnyElement) -> (f32, f32, AnyElement) {
    (at.1 + 18., (at.0 + 40. - w).max(8.), el)
}

/// The popover showing, by the lock or under the command bar.
pub fn popover(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let t = &state.theme;
    let p = state.pdm.view.popover.clone()?;
    let pane = if state.show_tree {
        state.settings.left_pane
    } else {
        0.
    };
    let card = |w: f32| {
        div()
            .w(px(w))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(crate::kit::radius(10.))
            .bg(c(t.ui.bg_elevated))
            .border_1()
            .border_color(c(t.ui.border))
            .shadow(crate::kit::float_shadow(t, 8., 24.))
            .text_size(px(12.5))
            .line_height(px(18.))
            .text_color(c(t.ui.text))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
    };
    let title = |icon: &str, text: String| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(t.ui.text_strong))
            .child(ic(icon, 14., t.ui.text_muted))
            .child(text)
    };
    let muted = |text: String| div().text_color(c(t.ui.text_muted)).child(text);
    let number_of = |item: pdm_protocol::ItemId, v: pdm_protocol::VersionId| {
        state
            .pdm
            .details
            .get(&item)
            .and_then(|d| d.version(v))
            .map(|v| v.number)
            .unwrap_or(0)
    };
    if let Popover::Bookmarks { item, at } = p {
        return crate::pdm_browse_views::bookmarks_popover(state_entity, state, item, at);
    }
    // closed by a press anywhere else, as a menu
    let reference = matches!(p, Popover::Reference { .. } | Popover::Merge { .. });
    let (anchor_top, anchor_left, body): (f32, f32, AnyElement) = match p {
        Popover::StartBranch {
            doc,
            item,
            from,
            keep_lock,
            at,
        } => {
            let n = number_of(item, from);
            // the branch it comes from, locked here: let go unless kept
            let leaves = state.pdm_branch_leaves(item, from).map(|b| {
                state
                    .pdm
                    .details
                    .get(&item)
                    .and_then(|d| d.item.as_ref())
                    .and_then(|i| i.branches.iter().find(|x| x.id == b))
                    .map(|x| x.name.clone())
                    .unwrap_or_else(|| words::THE_BRANCH_IT_COMES_FROM.text().into())
            });
            let rev = state
                .pdm
                .details
                .get(&item)
                .and_then(|d| d.version(from))
                .and_then(|v| v.revisions.iter().max_by_key(|r| r.at))
                .map(|r| r.label.clone());
            let what = rev.clone().unwrap_or_else(|| format!("v{n}"));
            // the branch it comes from, which stays as it is
            let own = state
                .pdm
                .details
                .get(&item)
                .and_then(|d| d.version(from).map(|v| (d, v.branch)))
                .and_then(|(d, b)| d.item.as_ref()?.branches.iter().find(|x| x.id == b))
                .map(|b| b.name.clone());
            let named = !state.pdm.view.text("branch.name").trim().is_empty();
            let el = card(380.)
                .child(title("branch", words::new_branch_from_what(&what).to_string()))
                .child(muted(match own {
                    Some(own) => words::locked_to_you_own_stays_as(&own).to_string(),
                    None => words::LOCKED_TO_YOU.text().to_owned(),
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().text_size(px(11.5)).text_color(c(t.ui.text_muted)).child(words::BRANCH_NAME.text()))
                        .child(
                            div()
                                .font_family(crate::assets::MONO)
                                .child(input(state_entity, state, "branch.name", words::WHAT_IS_IT_FOR_E_G.text(), None, 1)),
                        ),
                )
                .when_some(leaves, |el, name| {
                    el.child(keep_lock_row(
                        state_entity,
                        t,
                        keep_lock,
                        words::keep_name_locked(&name).to_string(),
                        words::OFF_IT_IS_UNLOCKED_AND_ANYONE.text(),
                    ))
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(btn(state_entity, t, "pdm-branch-cancel", cad_words::app::CANCEL.text(), None, Btn::Outline, "pdm.dismiss", json!({})))
                        .child(if named {
                            btn(
                                state_entity,
                                t,
                                "pdm-branch-start",
                                words::START_BRANCH.text(),
                                Some("branch"),
                                Btn::Primary,
                                "pdm.branch",
                                json!({ "doc": doc.map(|d| d.0), "item": item, "from": from, "keep_lock": keep_lock }),
                            )
                        } else {
                            crate::pdm_marks::btn_off(
                                t,
                                "pdm-branch-start",
                                words::START_BRANCH.text(),
                                Some(ic("branch", 13., t.ui.text_faint).into_any_element()),
                                words::NAME_THE_BRANCH_FIRST.text(),
                            )
                        }),
                )
                .into_any_element();
            match at {
                Some(at) => by_button(at, 380., el),
                None => (84., pane + 10., el),
            }
        }
        // carrying the branch on and a new branch, side by side
        Popover::StartEditing {
            doc,
            item,
            from,
            carry,
        } => {
            let se = state.pdm_start_editing(doc, item, from, carry);
            let el = card(400.)
                .child(title("lock-open", se.title))
                .children(se.note.map(muted))
                .children(se.choices.into_iter().map(|ch| {
                    choice_row(
                        state_entity,
                        t,
                        ch.id,
                        ch.icon,
                        ch.head,
                        ch.sub,
                        ch.cmd,
                        ch.args,
                        ch.main,
                    )
                }))
                .child(div().flex().justify_end().child(btn(
                    state_entity,
                    t,
                    "pdm-edit-cancel",
                    cad_words::app::CANCEL.text(),
                    None,
                    Btn::Outline,
                    "pdm.dismiss",
                    json!({}),
                )))
                .into_any_element();
            (84., pane + 10., el)
        }
        Popover::Unlock { doc, item, branch } => {
            let n = state
                .pdm_link(doc)
                .map(|l| number_of(item, l.version))
                .unwrap_or(0);
            let el = card(380.)
                .child(title(
                    "lock",
                    words::UNLOCK_AND_THROW_AWAY_YOUR_CHANGES.text().into(),
                ))
                .child(muted(words::your_changes_since_v_n_are(&n).to_string()))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(btn(
                            state_entity,
                            t,
                            "pdm-unlock-cancel",
                            cad_words::app::CANCEL.text(),
                            None,
                            Btn::Outline,
                            "pdm.dismiss",
                            json!({}),
                        ))
                        .child(btn(
                            state_entity,
                            t,
                            "pdm-unlock-discard",
                            words::UNLOCK_AND_DISCARD.text(),
                            None,
                            Btn::Danger,
                            "pdm.unlock",
                            json!({ "doc": doc.0, "discard": true }),
                        ))
                        .child(btn(
                            state_entity,
                            t,
                            "pdm-unlock-commit",
                            words::COMMIT.text(),
                            Some("upload"),
                            Btn::Primary,
                            "pdm.commit",
                            json!({ "doc": doc.0 }),
                        )),
                )
                .into_any_element();
            let _ = branch;
            (84., pane + 10., el)
        }
        Popover::OtherLock {
            doc,
            item,
            branch,
            lock,
            version,
        } => {
            let n = number_of(item, version);
            let who = lock
                .user
                .name
                .split_whitespace()
                .next()
                .unwrap_or(&lock.user.name)
                .to_owned();
            let since = crate::pdm_time::when(lock.taken_at, crate::pdm_time::now_ms());
            let choice = |id: &'static str,
                          icon: &'static str,
                          head: String,
                          sub: String,
                          cmd: &'static str,
                          args: serde_json::Value,
                          main: bool| {
                choice_row(state_entity, t, id, icon, head, sub, cmd, args, main)
            };
            let el = card(420.)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(avatar(t, &lock.user.name, 32.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(t.ui.text_strong))
                                        .child(
                                            words::name_has_locked_this_branch(&lock.user.name)
                                                .to_string(),
                                        ),
                                )
                                .child(muted(
                                    if state.pdm_nothing_committed(doc) {
                                        words::locked_since_nothing_committed_you_see(&n, &since)
                                    } else {
                                        words::locked_since_since_you_see_its(&n, &since)
                                    }
                                    .to_string(),
                                )),
                        ),
                )
                .child(choice(
                    "pdm-other-branch",
                    "branch",
                    words::new_branch_from_v_n(&n).to_string(),
                    if state.pdm_nothing_committed(doc) {
                        words::from_where_the_branch_started(&who)
                    } else {
                        words::from_who_s_last_commit_locked(&who)
                    }
                    .to_string(),
                    "pdm.branch",
                    json!({ "item": item, "from": version }),
                    true,
                ))
                .child(choice(
                    "pdm-other-ask",
                    "message",
                    words::ask_who_to_unlock(&who).to_string(),
                    words::who_gets_a_notice_from_you(&who).to_string(),
                    "pdm.ask_unlock",
                    json!({ "branch": branch, "who": who }),
                    false,
                ))
                .child(choice(
                    "pdm-other-wait",
                    "clock",
                    words::WAIT.text().into(),
                    words::VOLASTRA_TELLS_YOU_WHEN_IT_IS.text().into(),
                    "pdm.wait_unlock",
                    json!({ "branch": branch }),
                    false,
                ))
                .into_any_element();
            (100., pane + 280., el)
        }
        // drawn by its own view, above
        Popover::Bookmarks { .. } => return None,
        Popover::Merge { item, into, at } => {
            const WIDTH: f32 = 340.;
            let name = state
                .merge_branch(item, into)
                .map_or("", |b| b.name.as_str());
            let el = card(WIDTH)
                .child(title(
                    "branch",
                    cad_words::ui::pdm_merge::merge_into_name(&name).to_string(),
                ))
                .child(crate::pdm_merge_view::choices(
                    state_entity,
                    state,
                    item,
                    into,
                ))
                .into_any_element();
            match at {
                Some(at) => by_button(at, WIDTH, el),
                None => (100., pane + 280., el),
            }
        }
        Popover::Reference {
            doc,
            item,
            components,
            at,
        } => {
            let el =
                crate::pdm_refs_views::reference_card(state_entity, state, doc, item, &components)?;
            // beside the mark, right of the tree, its top by the row
            ((at.1 - 22.).max(44.), (at.0 + 16.).max(pane + 8.), el)
        }
    };
    let placed = div()
        .absolute()
        .top(px(anchor_top))
        .left(px(anchor_left))
        .child(body);
    if !reference {
        return Some(gpui::deferred(placed).priority(4).into_any_element());
    }
    // A component's versions close on Esc (`pdm_dismiss`) or a press anywhere
    // else, which does nothing else, as a menu's does (the context menu's
    // layer): its mark pressed again so closes it too (it closed on nothing
    // but a pick). Where it is drawn, for a press outside the list it opens
    // (`pdm_menu_closed`).
    let seen = state.pdm.view.popover_box.clone();
    let probe = gpui::canvas(
        move |b, _, _| {
            seen.set(Some([
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ]))
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    let close = |st: Entity<AppState>| {
        move |_: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
            st.update(cx, |s, cx| {
                s.run("pdm.dismiss", json!({}));
                cx.notify();
            })
        }
    };
    let layer = div()
        .id("pdm-reference-layer")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .occlude()
        .on_mouse_down(gpui::MouseButton::Left, close(state_entity.clone()))
        .on_mouse_down(gpui::MouseButton::Right, close(state_entity.clone()))
        .child(placed.child(probe));
    Some(gpui::deferred(layer).priority(4).into_any_element())
}

// ------------------------------------------------------------ commit

/// The Commit dialog: one document's (what changed since its version, a
/// message, keep the lock), Commit All's (what changed on each branch
/// locked here, ticked), or Add to the PDM, a part's first (only its
/// title, part number and project: nothing changed yet, no lock to keep).
pub fn commit_dialog(state_entity: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(Dialog::Commit(cd)) = state.pdm.view.dialog.clone() else {
        return None;
    };
    let t = &state.theme;
    let head = |text: &str| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(16.))
            .py(px(12.))
            .border_b_1()
            .border_color(c(t.ui.border))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(t.ui.accent))
                    .child(text.to_uppercase()),
            )
            .child(
                div()
                    .id("pdm-commit-close")
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(t.ui.bg_hover)))
                    .child(ic("x", 12., t.ui.text_faint))
                    .on_click(command(state_entity, "pdm.dismiss", json!({}))),
            )
    };
    let body = if cd.all {
        commit_all_body(state_entity, state, &cd)
    } else {
        commit_one_body(state_entity, state, &cd)
    };
    // what keeps it from going (a sketch open: it saves first), said from
    // the moment it opens; else why its button was refused
    // an Add's numbers as typed, a commit's as the model has them: every one
    // given and its own
    let blocked = cd
        .picked
        .iter()
        .find_map(|d| {
            state
                .pdm_outside_blocker(*d)
                .or_else(|| state.pdm_numbers_blocker(*d, state.pdm_adding_number(*d).as_deref()))
                .or_else(|| state.pdm_interface_blocker(*d, &cd.picked))
        })
        .map(|why| why.render().into_owned());
    let error = blocked.clone().or_else(|| {
        state
            .pdm
            .view
            .dialog_error
            .as_ref()
            .map(|e| e.render().into_owned())
    });
    let n = cd.picked.len();
    // the button says what goes: how many changes, or documents
    let go_label = match (cd.all, cd.add.is_some()) {
        (true, _) => words::commit_n_documents(&n).to_string(),
        (false, true) => words::ADD_TO_IMBREX.text().into(),
        (false, false) => cd
            .docs
            .first()
            .map(|d| state.pdm_commit_state(*d).label())
            .unwrap_or_else(|| words::COMMIT_2.text().into()),
    };
    // Add has no message, so Enter in any of its fields adds
    let go_key = if cd.add.is_some() { "↵" } else { "⌘↵" };
    // a sketch or a tool open in what goes: accepted first, as OK accepts
    // it, said where the button is
    let accepted = cd.picked.iter().find_map(|d| state.pdm_open_work(*d));
    let hint = match cd.add {
        Some(p) => {
            let p = state.pdm.project_name(p);
            match accepted {
                Some(what) => words::what_will_be_accepted_first_everyone(&p, what).to_string(),
                None => words::everyone_in_p_can_find_and(&p).to_string(),
            }
        }
        None => accepted
            .map(|what| words::what_will_be_accepted_first(what).to_string())
            .unwrap_or_default(),
    };
    let foot = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(12.))
        .border_t_1()
        .border_color(c(t.ui.border))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(c(t.ui.text_faint))
                .child(hint),
        )
        .child(crate::file_views::button(
            state_entity,
            t,
            "pdm-commit-cancel".into(),
            cad_words::app::CANCEL.text(),
            Some(words::ESC.text()),
            false,
            ("pdm.dismiss", json!({})),
        ))
        .child(crate::file_views::button_waiting(
            state_entity,
            t,
            "pdm-commit-go".into(),
            &go_label,
            Some(go_key),
            true,
            ("pdm.dialog", json!({ "what": "go" })),
            blocked,
        ));
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(560.))
                    .flex()
                    .flex_col()
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(head(match (cd.all, cd.add.is_some()) {
                        (true, _) => words::COMMIT_ALL.text(),
                        (false, true) => words::ADD_TO_IMBREX.text(),
                        (false, false) => words::COMMIT_2.text(),
                    }))
                    .child(body)
                    .children(
                        error.map(|e| div().px(px(16.)).pb(px(12.)).child(dialog_error_box(t, e))),
                    )
                    .child(foot),
            )
            .into_any_element(),
    )
}

/// Why a dialog's action cannot go or was refused, inside the dialog (its
/// scrim hides the status bar), as the Release dialog says its own.
pub(crate) fn dialog_error_box(t: &Theme, text: String) -> AnyElement {
    dialog_error_box_with(t, text, None)
}

/// [`dialog_error_box`] with a button after its words that goes where it
/// is fixed (the Add's Go to Configurations).
pub(crate) fn dialog_error_box_with(
    t: &Theme,
    text: String,
    action: Option<AnyElement>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(10.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.error_bg))
        .text_size(px(12.))
        .text_color(c(t.ui.text))
        .child(ic("error-circle", 13., t.ui.error))
        .child(div().flex_1().min_w_0().child(text))
        .children(action)
        .into_any_element()
}

/// [`dialog_error_box`] of the last refusal of the dialog open, if any.
pub(crate) fn dialog_error(state: &AppState) -> Option<AnyElement> {
    let e = state.pdm.view.dialog_error.clone()?;
    Some(dialog_error_box(&state.theme, e.render().into_owned()))
}

/// What changed, as the undo history named it, with an icon each; past
/// `limit` rows, how many more.
/// The most a Commit dialog's list of changes, or of documents, takes up
/// before it scrolls.
const COMMIT_LIST_HEIGHT: f32 = 240.;

pub(crate) fn change_rows(t: &Theme, changes: &[String], limit: usize) -> AnyElement {
    let mut list = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .rounded(crate::kit::radius(8.))
        .bg(c(t.ui.bg_base));
    if changes.is_empty() {
        list = list.child(
            div()
                .text_size(px(12.))
                .text_color(c(t.ui.text_muted))
                .child(words::SAVED_CHANGES_SINCE_ITS_VERSION.text()),
        );
    }
    for ch in changes.iter().take(limit) {
        let lower = ch.to_lowercase();
        let icon = if lower.starts_with("hide") || lower.starts_with("show") {
            "eye"
        } else if lower.starts_with("delete") {
            "trash"
        } else if lower.starts_with("edit") || lower.starts_with("rename") {
            "pencil"
        } else {
            "plus"
        };
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.5))
                .text_color(c(t.ui.text))
                .child(ic(icon, 13., t.ui.text_muted))
                .child(ch.clone()),
        );
    }
    if changes.len() > limit {
        list = list.child(
            div()
                .pl(px(21.))
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(words::and_limit_more(&(changes.len() - limit)).to_string()),
        );
    }
    list.into_any_element()
}

/// What the Commit dialog lists as changed since the version: for a
/// working copy opened with work saved since it, what was worked out, the
/// version against the part as it stands (`Compared::working_changes`: the
/// undo history here held nothing of it); else, or where that finds no
/// feature changed or cannot be read, the undo history's steps since the
/// version.
pub(crate) fn commit_changes(state: &AppState, doc: DocId) -> AnyElement {
    use crate::pdm_compare::Described;
    let t = &state.theme;
    let cmp = &state.pdm.compared;
    let boxed = |inner: AnyElement| {
        div()
            .flex()
            .flex_col()
            .px(px(10.))
            .py(px(6.))
            .rounded(crate::kit::radius(8.))
            .bg(c(t.ui.bg_base))
            .child(inner)
            .into_any_element()
    };
    if let Some(working) = cmp.working.get(&doc) {
        if let Some(d) = cmp.working_changes.get(&doc) {
            if let Some(rows) =
                crate::pdm_compare_views::feature_change_rows(t, d, usize::MAX, true)
            {
                return boxed(rows);
            }
        } else {
            let version = state.pdm_link(doc).map(|l| l.version);
            // an algorithmic part's script is not compared here: what was done lists it
            let failed = |d: Option<&Described>| {
                matches!(
                    d,
                    Some(Described::Failed(_) | Described::NotAPart | Described::Script(_))
                )
            };
            let gave_up =
                failed(Some(working)) || failed(version.and_then(|v| cmp.versions.get(&v)));
            if !gave_up {
                return boxed(
                    div()
                        .py(px(4.))
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(words::READING_WHAT_CHANGED_SINCE_ITS_VERSION.text())
                        .into_any_element(),
                );
            }
        }
    }
    change_rows(t, &state.pdm_changes(doc), usize::MAX)
}

/// What an Add says before of the files it moves out of their folders, in the warning's look.
pub(crate) fn moving_note(state: &AppState, files: &[std::path::PathBuf]) -> Option<gpui::Div> {
    let t = &state.theme;
    let said = state.pdm_moving_said(files)?;
    Some(
        div()
            .flex()
            .gap(px(8.))
            .px(px(10.))
            .py(px(8.))
            .rounded(crate::kit::radius(6.))
            .bg(c(t.ui.warning_bg))
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(c(t.ui.text))
            .child(
                div()
                    .flex_none()
                    .pt(px(2.))
                    .child(ic("warn", 13., t.ui.warning)),
            )
            .child(div().flex_1().min_w_0().child(said.to_string())),
    )
}

/// An algorithmic part's part number in its Add and its Commit: its script's
/// base number, shown and never typed, "Not given" where
/// the script has none.
fn script_number(state: &AppState, doc: DocId) -> AnyElement {
    let t = &state.theme;
    let number = state
        .pdm_props(doc)
        .map(|p| p.part_number)
        .filter(|n| !n.trim().is_empty());
    let (said, ink) = match number {
        Some(n) => (n, t.ui.text_strong),
        None => (words::NOT_GIVEN.text().to_owned(), t.ui.error),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        // as tall as the field a number is typed in, so the two line up
        .child(
            div()
                .h(crate::kit::dense(28.))
                .flex()
                .items_center()
                .text_size(px(13.))
                .text_color(c(ink))
                .child(div().min_w_0().truncate().child(said)),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(words::THE_SCRIPTS_BASE_NUMBER.text()),
        )
        .into_any_element()
}

/// An algorithmic part's description in its Add, its script's base
/// description; where there is none, how one is given. It
/// is not asked for: an item may have none.
fn script_description(state: &AppState, doc: DocId) -> AnyElement {
    let t = &state.theme;
    let given = state
        .pdm_props(doc)
        .map(|p| p.description)
        .filter(|d| !d.trim().is_empty());
    let (said, ink, hint) = match given {
        Some(d) => (d, t.ui.text, words::THE_SCRIPTS_BASE_DESCRIPTION.text()),
        None => (
            words::NOT_GIVEN.text().to_owned(),
            t.ui.text_faint,
            words::ADD_A_BASE_DESCRIPTION_LINE.text(),
        ),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .min_w_0()
                .text_size(px(13.))
                .text_color(c(ink))
                .child(said),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(hint),
        )
        .into_any_element()
}

fn commit_one_body(
    state_entity: &Entity<AppState>,
    state: &AppState,
    cd: &CommitDialog,
) -> AnyElement {
    let t = &state.theme;
    let Some(&doc) = cd.docs.first() else {
        return div().into_any_element();
    };
    let label = state.pdm_doc_label(doc).unwrap_or_default();
    let kind = state.pdm_doc_kind(doc);
    let mut body = div().flex().flex_col().gap(px(12.)).p(px(16.));
    if let Some(project) = cd.add {
        // a part's first commit adds it to a project: nothing changed yet
        // and nothing was locked, so no message and no lock to keep; it stays locked to its maker, who is working on it.
        // Its name is the Title field's alone: the heading says what it is
        // rather than a second copy of the name that typing would not move
        let what = match kind {
            ItemKind::Part => words::A_NEW_PART.text(),
            ItemKind::Assembly => words::A_NEW_ASSEMBLY.text(),
            ItemKind::Drawing => words::A_NEW_DRAWING.text(),
        };
        return body
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(thumb(t, kind, 44.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(t.ui.text_strong))
                                    .child(what),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(c(t.ui.text_muted))
                                    .child(words::ITS_FIRST_VERSION_LOCKED_TO_YOU.text()),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(field(
                        t,
                        words::TITLE.text(),
                        input(
                            state_entity,
                            state,
                            "add.title",
                            words::ITS_NAME.text(),
                            None,
                            1,
                        )
                        .into_any_element(),
                    ))
                    .child(field(
                        t,
                        words::PART_NUMBER.text(),
                        if state.pdm_scripted(doc) {
                            script_number(state, doc)
                        } else {
                            // none given: every item has one, said under it as what blocks it
                            let f =
                                input(state_entity, state, "add.part_number", "PL-1001", None, 1);
                            if state.pdm.view.text("add.part_number").trim().is_empty() {
                                f.border_color(c(t.ui.error))
                            } else {
                                f
                            }
                            .into_any_element()
                        },
                    )),
            )
            .children(
                state
                    .pdm_scripted(doc)
                    .then(|| field(t, words::DESCRIPTION.text(), script_description(state, doc))),
            )
            .children(add_configurations(state_entity, state, doc))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(field(
                        t,
                        words::PROJECT.text(),
                        div()
                            .flex()
                            .child(crate::pdm_marks::dropdown(
                                state_entity,
                                t,
                                "pdm-add-project",
                                state.pdm.project_name(project),
                                "add_project",
                            ))
                            .into_any_element(),
                    ))
                    .child(div().flex_1()),
            )
            .children(moving_note(
                state,
                &state.pdm_moving(doc).into_iter().collect::<Vec<_>>(),
            ))
            .into_any_element();
    } else {
        let l = state.pdm_link(doc);
        let branch = l
            .and_then(|l| state.pdm_branch_of(l).map(|b| (l.item, b)))
            .and_then(|(item, b)| {
                state
                    .pdm
                    .details
                    .get(&item)?
                    .item
                    .as_ref()?
                    .branches
                    .iter()
                    .find(|x| x.id == b)
                    .map(|x| x.name.clone())
            })
            .unwrap_or_else(|| words::YOUR_BRANCH.text().into());
        let n = l
            .and_then(|l| state.pdm.details.get(&l.item)?.version(l.version))
            .map(|v| v.number)
            .unwrap_or(0);
        let next = state
            .pdm_link(doc)
            .and_then(|l| state.pdm.details.get(&l.item))
            .map(|d| d.versions.iter().map(|v| v.number).max().unwrap_or(0) + 1)
            .unwrap_or(n + 1);
        body = body
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(thumb(t, kind, 44.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(t.ui.text_strong))
                                            .child(label.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .text_size(px(12.))
                                            .text_color(c(t.pdm.lock_mine))
                                            .child(ic("lock", 12., t.pdm.lock_mine))
                                            .child(words::LOCKED_BY_YOU.text()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .font_family(crate::assets::MONO)
                                    .text_size(px(11.5))
                                    .text_color(c(t.ui.text_muted))
                                    .child(ic("branch", 12., t.ui.text_faint))
                                    .child(
                                        words::branch_v_n_v_next(&branch, &n, &next).to_string(),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::what_you_changed_since_v_n(&n).to_string()),
            )
            .child({
                // however many there are, the dialog stays on the page: they
                // scroll, the message and its buttons stay where they are
                let (pane, scroll) = crate::controls::scroll_y("pdm-commit-changes");
                let pane = pane
                    .max_h(crate::kit::dense(COMMIT_LIST_HEIGHT))
                    .child(commit_changes(state, doc));
                crate::controls::with_thumb(pane, scroll, false, t)
            })
            // a merge's conflicts left open: once committed, no merge asks of
            // them again
            .children(state.merge_not_resolved(doc).map(|(count, from)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(c(t.ui.warning))
                    .child(ic("alert", 13., t.ui.warning))
                    .child(
                        div().min_w_0().child(
                            cad_words::ui::pdm_merge_leave::count_conflicts_leave_out(
                                &count, &from,
                            )
                            .to_string(),
                        ),
                    )
            }));
    }
    // its part number, to change for this version: checked as an Add's is, ringed while it is none or not
    // its own; an algorithmic part's is its script's, shown, never typed
    let control = if state.pdm_scripted(doc) {
        script_number(state, doc)
    } else {
        let number = crate::pdm_docs::COMMIT_NUMBER;
        let bad = state
            .pdm_numbers_blocker(doc, Some(state.pdm.view.text(number)))
            .is_some();
        let f = input(state_entity, state, number, "PL-1001", None, 1);
        if bad {
            f.border_color(c(t.ui.error))
        } else {
            f
        }
        .into_any_element()
    };
    body = body.child(div().flex().gap(px(10.)).child(field(
        t,
        words::PART_NUMBER.text(),
        control,
    )));
    body = body
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(words::MESSAGE.text()),
                )
                .child(input(
                    state_entity,
                    state,
                    "commit.message",
                    words::WHAT_CHANGED.text(),
                    None,
                    3,
                )),
        )
        .child(keep_lock_row(
            state_entity,
            t,
            cd.keep_lock,
            words::KEEP_THE_LOCK.text(),
            words::OFF_IT_IS_UNLOCKED_AND_ANYONE.text(),
        ));
    body.into_any_element()
}

/// A single part's configurations in its Add dialog, each with its own
/// part number and Display Only, changed
/// here as in the Configuration table, each into the part as its field is
/// left. Past six it scrolls. The default is always a product: no switch.
fn add_configurations(
    state_entity: &Entity<AppState>,
    state: &AppState,
    doc: cad_core::ids::DocId,
) -> Option<AnyElement> {
    const ROW_H: f32 = 36.;
    const SHOWN: usize = 6;
    let rows = state.pdm_add_configurations(doc);
    if rows.is_empty() {
        return None;
    }
    let t = &state.theme;
    let many = rows.len() > SHOWN;
    let list = div()
        .flex()
        .flex_col()
        .px(px(10.))
        .children(rows.into_iter().enumerate().map(|(i, x)| {
            let key = format!("{}{}", crate::pdm_docs::ADD_CONFIGURATION, x.id.0);
            let number = if x.display_only {
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_faint))
                    .child(words::NO_PART_NUMBER.text())
                    .into_any_element()
            } else {
                input(
                    state_entity,
                    state,
                    &key,
                    words::THE_PARTS_NUMBER.text(),
                    None,
                    1,
                )
                .into_any_element()
            };
            let switch = (!x.default).then(|| {
                let st = state_entity.clone();
                let (on, id) = (x.display_only, x.id.0);
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(words::DISPLAY_ONLY.text())
                    .child(crate::controls::switch(
                        format!("pdm-add-display-{id}"),
                        t,
                        on,
                        move |_, _, cx| {
                            st.update(cx, |s, cx| {
                                let r = s.run_result(
                                    "configuration.set_display_only",
                                    json!({ "doc": doc.0, "id": id, "display_only": !on }),
                                );
                                if let Err(e) = r {
                                    s.pdm.view.dialog_error = Some(e);
                                }
                                cx.notify();
                            });
                        },
                    ))
            });
            div()
                .h(px(ROW_H))
                .flex()
                .items_center()
                .gap(px(10.))
                .when(i > 0, |d| d.border_t_1().border_color(c(t.ui.border)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(c(t.ui.text))
                                .child(x.name.clone()),
                        )
                        // the default's ★, as the Configurations panel marks it
                        .children(x.default.then(|| ic("star-fill", 12., t.ui.text_muted))),
                )
                .child(div().w(px(180.)).child(number))
                .child(div().w(px(118.)).flex().justify_end().children(switch))
        }));
    let boxed = div()
        .rounded(crate::kit::radius(6.))
        .border_1()
        .border_color(c(t.ui.border));
    let boxed = if many {
        let (scroll, _) = crate::controls::scroll_y("pdm-add-configurations");
        boxed.child(scroll.max_h(px(ROW_H * SHOWN as f32)).child(list))
    } else {
        boxed.child(list)
    };
    Some(field(t, words::CONFIGURATIONS.text(), boxed.into_any_element()).into_any_element())
}

fn field(t: &Theme, label: &str, control: AnyElement) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(label.to_owned()),
        )
        .child(control)
}

/// A switch keeping a lock (Commit's, Start a Branch's): its name and
/// what off means under it.
/// A choice in a popover, a row to click (someone else's lock, Start
/// Editing): its icon, what it is and what it does; the main one, which
/// Enter takes, in the accent.
#[allow(clippy::too_many_arguments)]
fn choice_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: &'static str,
    head: String,
    sub: String,
    cmd: &'static str,
    args: serde_json::Value,
    main: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .gap(px(10.))
        .p(px(10.))
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(if main { t.ui.accent } else { t.ui.border }))
        .bg(c(if main { t.ui.accent_bg } else { t.ui.bg_base }))
        .cursor_pointer()
        .hover(|s| s.bg(c(t.ui.bg_hover)))
        .child(ic(
            icon,
            15.,
            if main { t.ui.accent } else { t.ui.text_muted },
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(t.ui.text_strong))
                        .child(head),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(sub),
                ),
        )
        .on_click(command(state_entity, cmd, args))
}

fn keep_lock_row(
    state_entity: &Entity<AppState>,
    t: &Theme,
    on: bool,
    title: impl Into<String>,
    note: &'static str,
) -> impl IntoElement {
    let st = state_entity.clone();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(c(t.ui.text))
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(c(t.ui.text_faint))
                        .child(note),
                ),
        )
        .child(crate::controls::switch(
            "pdm-keep-lock",
            t,
            on,
            move |_, _, cx| {
                st.update(cx, |s, cx| {
                    s.run("pdm.dialog", json!({ "what": "keep_lock", "value": !on }));
                    cx.notify();
                })
            },
        ))
}

fn commit_all_body(
    state_entity: &Entity<AppState>,
    state: &AppState,
    cd: &CommitDialog,
) -> AnyElement {
    let t = &state.theme;
    let mut list = div()
        .flex()
        .flex_col()
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .overflow_hidden();
    for (i, &doc) in cd.docs.iter().enumerate() {
        let on = cd.picked.contains(&doc);
        let label = state.pdm_doc_label(doc).unwrap_or_default();
        let kind = state.pdm_doc_kind(doc);
        let l = state.pdm_link(doc);
        let n = l
            .and_then(|l| state.pdm.details.get(&l.item)?.version(l.version))
            .map(|v| v.number)
            .unwrap_or(0);
        let next = l
            .and_then(|l| state.pdm.details.get(&l.item))
            .map(|d| d.versions.iter().map(|v| v.number).max().unwrap_or(0) + 1)
            .unwrap_or(n + 1);
        let changes = state.pdm_changes(doc).len();
        let mut row = div()
            .id(gpui::SharedString::from(format!("pdm-commit-pick-{i}")))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(c(t.ui.bg_hover)))
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(crate::kit::radius(4.))
                    .border_1()
                    .border_color(c(if on { t.ui.accent } else { t.ui.border_strong }))
                    .bg(c(if on { t.ui.accent } else { t.ui.bg_base }))
                    .children(on.then(|| ic("checkbox", 11., t.ui.accent_fg))),
            )
            .child(thumb(t, kind, 34.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(c(t.ui.text_strong))
                            .child(label),
                    )
                    .child(
                        div()
                            .font_family(crate::assets::MONO)
                            .text_size(px(11.))
                            .text_color(c(t.ui.text_muted))
                            .child(words::your_branch_v_n_v_next(&n, &next).to_string()),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(c(t.ui.text_muted))
                    .child(match changes {
                        0 => words::SAVED_CHANGES.text().to_owned(),
                        n => words::n_changes(&n).to_string(),
                    }),
            )
            .on_click(command(
                state_entity,
                "pdm.dialog",
                json!({ "what": "pick", "doc": doc.0 }),
            ));
        if i > 0 {
            row = row.border_t_1().border_color(c(t.ui.border));
        }
        list = list.child(row);
    }
    let all = cd.picked.len() == cd.docs.len();
    // what is open and has nothing to commit
    let left_out: Vec<String> = state
        .documents
        .iter()
        .filter(|d| !cd.docs.contains(&d.id))
        .filter(|d| state.pdm_link(d.id).is_some())
        .map(|d| d.state.label.clone())
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.5))
                .text_color(c(t.ui.text_muted))
                .child(words::changed_on_branches_you_have_locked(&cd.docs.len()).to_string())
                .child(
                    div()
                        .id("pdm-commit-pick-all")
                        .cursor_pointer()
                        .text_color(c(t.ui.accent))
                        .child(if all {
                            words::SELECT_NONE.text()
                        } else {
                            words::SELECT_ALL.text()
                        })
                        .on_click(command(
                            state_entity,
                            "pdm.dialog",
                            json!({ "what": "pick_all" }),
                        )),
                ),
        )
        .child({
            let (pane, scroll) = crate::controls::scroll_y("pdm-commit-docs");
            let pane = pane
                .max_h(crate::kit::dense(COMMIT_LIST_HEIGHT))
                .child(list);
            crate::controls::with_thumb(pane, scroll, false, t)
        })
        .children((!left_out.is_empty()).then(|| {
            div()
                .text_size(px(11.))
                .text_color(c(t.ui.text_faint))
                .child(
                    words::join_nothing_to_commit_for_them(
                        &left_out.join(cad_words::app::LIST_SEPARATOR.text()),
                    )
                    .to_string(),
                )
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(c(t.ui.text_muted))
                        .child(words::message_for_all_to_string(cd.picked.len()).to_string()),
                )
                .child(input(
                    state_entity,
                    state,
                    "commit.message",
                    words::WHAT_CHANGED.text(),
                    None,
                    3,
                )),
        )
        .child(keep_lock_row(
            state_entity,
            t,
            cd.keep_lock,
            words::KEEP_THE_LOCKS.text(),
            words::OFF_THEY_ARE_UNLOCKED_AND_ANYONE.text(),
        ))
        .into_any_element()
}

/// Delete Branch's question: what goes with it, and
/// work not committed here when there is some.
pub fn delete_branch_dialog(
    state_entity: &Entity<AppState>,
    state: &AppState,
) -> Option<AnyElement> {
    let Some(Dialog::DeleteBranch {
        item,
        branch,
        versions,
        work,
    }) = state.pdm.view.dialog.clone()
    else {
        return None;
    };
    let t = &state.theme;
    let name = state
        .pdm
        .details
        .get(&item)
        .and_then(|d| d.item.as_ref())
        .and_then(|i| i.branches.iter().find(|b| b.id == branch))
        .map(|b| b.name.clone())
        .unwrap_or_else(|| words::THE_BRANCH.text().into());
    let title = match versions {
        0 => words::delete_name(&name).to_string(),
        n => words::delete_name_and_its_n_versions(&n, &name).to_string(),
    };
    let what = if versions == 0 {
        words::NOTHING_WAS_COMMITTED_ON_IT.text().to_owned()
    } else {
        words::nothing_was_started_from_it_and(&versions).to_string()
    };
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(18.))
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(ic("branch", 15., t.ui.text_muted))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(what),
                    )
                    .when(work, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .text_color(c(t.ui.error))
                                .child(ic("alert", 13., t.ui.error))
                                .child(words::ITS_WORK_NOT_COMMITTED_ON_THIS.text()),
                        )
                    })
                    .children(dialog_error(state))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(btn(
                                state_entity,
                                t,
                                "pdm-delete-branch-cancel",
                                cad_words::app::CANCEL.text(),
                                None,
                                Btn::Outline,
                                "pdm.dismiss",
                                json!({}),
                            ))
                            .child(btn(
                                state_entity,
                                t,
                                "pdm-delete-branch-go",
                                if work {
                                    words::DELETE_AND_LOSE_WORK.text()
                                } else {
                                    words::DELETE_BRANCH.text()
                                },
                                Some("trash"),
                                Btn::Danger,
                                "pdm.dialog",
                                json!({ "what": "go" }),
                            )),
                    ),
            )
            .into_any_element(),
    )
}
