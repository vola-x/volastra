//! The PDM tab's right island: the item
//! picked in the list beside it, with what its page shows — its picture,
//! state and lock, Open, its bookmarks, its versions as a graph and the
//! one picked with that version's actions, its properties, where it is
//! used and what it contains (with its bill of materials) — so its page is
//! seldom needed. Wide, the versions sit beside
//! the rest; dragged narrow, its parts go on tabs
//! (`pdm_view::inspector_layout`). Views only: everything runs a
//! command.

use crate::app_state::AppState;
use crate::kit::{c, command, ic};
use crate::pdm_marks::{Btn, btn, heading, kind_icon, mono, revision, sep};
use crate::pdm_tab::{
    Selection, cached, empty, identity_line, level_word, row_state, version_actions,
    version_heading, version_list, version_properties, where_used, work_actions, work_heading,
};
use crate::pdm_view::{Inspector, InspectorTab, Page, Pick, Versions, inspector_layout};
use cad_words::ui::pdm_inspector as words;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use pdm_protocol::{ItemKind, ItemSummary, Level, ReleaseState, Version};
use serde_json::json;

/// The right island, `width` px wide.
pub fn render(state_entity: &Entity<AppState>, state: &AppState, width: f32) -> AnyElement {
    let p = &state.pdm;
    let Some(s) = p.view.selected.and_then(|i| p.summary(i)).cloned() else {
        return nothing_picked(state).into_any_element();
    };
    // the version shown: the one picked in its graph, else the newest;
    // a row of work picked, the version it stands on (`work_of`)
    let version = p
        .details
        .get(&s.id)
        .and_then(|d| match state.pdm_pick(s.id) {
            Some(Pick::Version(v)) => d.version(v),
            Some(Pick::Work(b)) => d
                .item
                .as_ref()
                .and_then(|i| i.branches.iter().find(|x| x.id == b))
                .and_then(|x| d.version(x.head)),
            None => d.version(s.latest),
        });
    match inspector_layout(width) {
        Inspector::Tabs => tabbed(state_entity, state, &s, version, width),
        layout => page(
            state_entity,
            state,
            &s,
            version,
            layout == Inspector::Columns,
            width,
        ),
    }
}

/// Nothing picked: the page's place, how much is in it, and what a click
/// does.
fn nothing_picked(state: &AppState) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let bms = &p.browse.bookmarks;
    let (icon, name, sub) = match &p.view.page {
        Page::Project { project } => {
            let all = p.lists.get(project).map_or(&[][..], Vec::as_slice);
            let tops = crate::pdm_browse::children(bms, *project, None).len();
            let loose = crate::pdm_browse::unbookmarked(all, bms, *project).len();
            (
                "folder",
                p.project_name(*project),
                words::bookmark_item_in_none_of_them(tops, loose).to_string(),
            )
        }
        Page::Bookmark { bookmark } => match bms.iter().find(|b| b.id == *bookmark) {
            Some(b) => (
                "bookmark",
                b.name.clone(),
                words::n_items(b.items.len()).to_string(),
            ),
            None => ("bookmark", words::BOOKMARK.text().to_owned(), String::new()),
        },
        Page::Search => (
            "search",
            state
                .pdm_smart_open()
                .map_or_else(|| words::SEARCH.text().to_owned(), |(b, _)| b.name.clone()),
            p.browse
                .found
                .as_ref()
                .map(|f| words::n_items(f.total as usize).to_string())
                .unwrap_or_default(),
        ),
        Page::LockedByMe => ("lock", words::LOCKED_BY_ME.text().to_owned(), String::new()),
        _ => ("clock", words::RECENT.text().to_owned(), String::new()),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.))
        .px(px(24.))
        .py(px(26.))
        .child(ic(icon, 36., t.ui.text_faint))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(t.ui.text_strong))
                .child(name),
        )
        .when(!sub.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(c(t.ui.text_muted))
                    .child(sub),
            )
        })
        .child(
            div()
                .max_w(px(380.))
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(c(t.ui.text))
                .child(words::PICK_AN_ITEM_TO_SEE_IT.text()),
        )
}

/// Wide enough: everything on one page, the versions beside the rest when
/// `columns`.
fn page(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    version: Option<&Version>,
    columns: bool,
    width: f32,
) -> AnyElement {
    let t = &state.theme;
    let pic = if columns {
        300.
    } else {
        (width * 0.34).clamp(170., 260.)
    };
    let versions = versions_section(state_entity, state, s, version);
    let rest = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(22.))
        .children(details_sections(state_entity, state, s, version, false));
    let body = div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(head(
            state_entity,
            state,
            s,
            version,
            pic,
            (pic * 0.62).round(),
        ))
        .child(div().h(px(1.)).bg(c(t.ui.border)))
        .child(crate::pdm_browse_views::marks_section(
            state_entity,
            state,
            s,
        ))
        .child(div().h(px(1.)).bg(c(t.ui.border)))
        .child(if columns {
            div()
                .flex()
                .items_start()
                .gap(px(28.))
                .child(div().flex_1().min_w_0().child(versions))
                .child(rest)
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(22.))
                .child(versions)
                .child(rest)
        });
    let (pane, scroll) = crate::controls::scroll_y("pdm-inspector");
    let pane = pane.size_full().px(px(20.)).py(px(18.)).child(body);
    div()
        .size_full()
        .child(crate::controls::with_thumb(pane, scroll, true, t))
        .into_any_element()
}

/// Narrow (dragged small, it goes to tabs): the item's head, then Overview,
/// Versions, Used In or Properties.
fn tabbed(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    version: Option<&Version>,
    width: f32,
) -> AnyElement {
    let t = &state.theme;
    let p = &state.pdm;
    let tab = p.view.inspector_tab;
    let d = p.details.get(&s.id);
    let n_versions = d.map_or(0, |d| d.versions.len());
    let n_used = d.map_or(0, |d| d.uses.len());
    let st = state_entity.clone();
    let tabs = crate::controls::segmented(
        "pdm-inspector-tabs",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(InspectorTab::Overview, words::OVERVIEW.text()),
            crate::controls::Segment::new(
                InspectorTab::Versions,
                words::versions_n_versions(&n_versions).to_string(),
            ),
            crate::controls::Segment::new(
                InspectorTab::UsedIn,
                words::used_in_n_used(&n_used).to_string(),
            ),
            crate::controls::Segment::new(InspectorTab::Properties, words::PROPERTIES.text()),
        ],
        Some(&tab),
        move |v, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "pdm.ui",
                    json!({ "what": "inspector_tab", "value": v.as_str() }),
                );
                cx.notify();
            })
        },
    );
    let content: Vec<AnyElement> = match tab {
        InspectorTab::Overview => {
            let mut out = vec![
                facts(state, s).into_any_element(),
                crate::pdm_browse_views::marks_section(state_entity, state, s).into_any_element(),
            ];
            out.extend(version.map(|v| version_card(state_entity, state, s, v).into_any_element()));
            out.extend(
                version
                    .filter(|_| work_of(state, s).is_none())
                    .and_then(|v| files(state_entity, state, s, v)),
            );
            out
        }
        InspectorTab::Versions => {
            vec![versions_section(state_entity, state, s, version).into_any_element()]
        }
        InspectorTab::UsedIn => used_sections(state_entity, state, s, version),
        InspectorTab::Properties => match version {
            Some(v) => vec![version_properties(state, v, true).into_any_element()],
            None => vec![loading(state)],
        },
    };
    let pic = (width * 0.26).clamp(96., 132.);
    let (pane, scroll) = crate::controls::scroll_y("pdm-inspector");
    let pane = pane.size_full().px(px(16.)).py(px(14.)).child(
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(head(
                state_entity,
                state,
                s,
                version,
                pic,
                (pic * 0.78).round(),
            ))
            .child(div().flex().child(tabs))
            .child(div().flex().flex_col().gap(px(18.)).children(content)),
    );
    div()
        .size_full()
        .child(crate::controls::with_thumb(pane, scroll, true, t))
        .into_any_element()
}

/// The picture of the version shown beside the item's name, state, lock
/// and Open.
fn head(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    version: Option<&Version>,
    pic_w: f32,
    pic_h: f32,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let me = p.me_id();
    let now = crate::pdm_time::now_ms();
    let star = crate::pdm_browse_views::mark_button(state_entity, state, s);
    // waiting in review: what it is to become, since when
    let review = p
        .reviews
        .waiting
        .iter()
        .chain(p.reviews.submitted.iter())
        .filter(|r| r.state == ReleaseState::InReview)
        .find_map(|r| r.lines.iter().find(|l| l.item == s.id).map(|l| (r, l)))
        .map(|(r, l)| {
            words::v_number_waits_in_review_to(
                &level_word(r.level),
                &(crate::pdm_time::when(r.submitted_at, now)),
                &l.number,
                &l.revision,
            )
            .to_string()
        });
    let lock = match s.locks.first() {
        Some(l) if Some(l.user.id) == me => (
            t.pdm.lock_mine,
            words::locked_by_you_since_now(&(crate::pdm_time::when(l.taken_at, now))).to_string(),
        ),
        Some(l) => (
            t.pdm.lock_other,
            words::locked_by_name_since_now(
                &l.user.name,
                &(crate::pdm_time::when(l.taken_at, now)),
            )
            .to_string(),
        ),
        None => (t.ui.text_muted, words::NOT_LOCKED.text().to_owned()),
    };
    let opening = p.docs.opening.contains(&s.id);
    // open in a tab here: Opened, a click shows it
    let opened = {
        let (versions, work) = state.pdm_open_of(s.id, None);
        !versions.is_empty() || !work.is_empty()
    };
    let open_label = match (opening, opened) {
        (true, _) => words::OPENING.text(),
        (false, true) => words::OPENED.text(),
        (false, false) => words::OPEN.text(),
    };
    div()
        .flex()
        .items_start()
        .gap(px(16.))
        .child(
            div()
                .w(px(pic_w))
                .h(px(pic_h))
                .flex_none()
                .rounded(crate::kit::radius(8.))
                .overflow_hidden()
                .border_1()
                .border_color(c(t.ui.border))
                .bg(c(t.ui.bg_base))
                .flex()
                .items_center()
                .justify_center()
                // the picture of the version picked in the graph (a click on
                // another shows its), else the work on this computer as the
                // lists show it (`pdm_work`), else the newest, or while its
                // versions load the item's own
                .child(match (work_of(state, s), version) {
                    // a row of work: the work here's picture, else the
                    // version it stands on's
                    (Some(b), Some(v)) => {
                        crate::pdm_tab::work_picture(state, s.id, b, v, pic_w.min(pic_h) - 4.)
                    }
                    _ => match version.filter(|v| {
                        p.view.version == Some(v.id) || state.pdm_work_here(s).is_none()
                    }) {
                        Some(v) => crate::pdm_marks::version_picture(
                            state,
                            s.id,
                            v.id,
                            s.kind,
                            pic_w.min(pic_h) - 4.,
                        ),
                        None => crate::pdm_marks::item_picture(state, s, pic_w.min(pic_h) - 4.),
                    },
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(t.ui.text_strong))
                                .child(s.title.clone()),
                        )
                        .child(star),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(c(t.ui.text_muted))
                        .child(identity_line(state, s.id, 12.))
                        .child(sep(t))
                        .child(kind_word(s.kind)),
                )
                .children(review.map(|r| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .px(px(9.))
                        .py(px(5.))
                        .rounded(crate::kit::radius(6.))
                        .bg(c(t.ui.warning_bg))
                        .text_size(px(12.))
                        .text_color(c(t.ui.warning))
                        .child(ic("clock", 13., t.ui.warning))
                        .child(r)
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(c(lock.0))
                        .child(ic("lock", 12., lock.0))
                        .child(lock.1),
                )
                .child(
                    div()
                        .pt(px(2.))
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(btn(
                            state_entity,
                            t,
                            "pdm-inspector-open",
                            open_label,
                            Some("open"),
                            Btn::Primary,
                            "pdm.open_version",
                            json!({ "item": s.id }),
                        ))
                        .child(btn(
                            state_entity,
                            t,
                            "pdm-inspector-page",
                            words::ITEM_PAGE.text(),
                            Some("layers"),
                            Btn::Outline,
                            "pdm.open_item",
                            json!({ "item": s.id }),
                        )),
                ),
        )
}

fn kind_word(k: ItemKind) -> &'static str {
    match k {
        ItemKind::Part => words::PART.text(),
        ItemKind::Assembly => words::ASSEMBLY.text(),
        ItemKind::Drawing => words::DRAWING.text(),
    }
}

/// "Versions · 7", All | Revisions | Releases, the graph (a click picks,
/// a double-click opens), then the version picked and what it can do.
fn versions_section(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    version: Option<&Version>,
) -> Div {
    let t = &state.theme;
    let p = &state.pdm;
    let mode = p.view.versions;
    let n = p.details.get(&s.id).map_or(0, |d| d.versions.len());
    let st = state_entity.clone();
    let modes = crate::controls::segmented(
        "pdm-inspector-versions",
        t,
        crate::controls::Tone::Subtle,
        vec![
            crate::controls::Segment::new(Versions::All, words::ALL.text()),
            crate::controls::Segment::new(Versions::Revisions, words::REVISIONS.text()),
            crate::controls::Segment::new(Versions::Releases, words::RELEASES.text()),
        ],
        Some(&mode),
        move |m, _, cx| {
            st.update(cx, |s, cx| {
                s.run("pdm.ui", json!({ "what": "versions", "value": m.as_str() }));
                cx.notify();
            })
        },
    );
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .pb(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(heading(t, &words::versions_n(&n).to_string()))
                .child(modes),
        )
        .child(version_list(
            state_entity,
            state,
            s.id,
            mode,
            p.view.others,
            Selection::On(state.pdm_pick(s.id)),
            "version",
            true,
            None,
            None,
            p.view.release,
        ))
        .children(version.map(|v| version_card(state_entity, state, s, v).mt(px(10.))))
}

/// The branch of the row of work picked in the graph,
/// whose version shown is the one it stands on.
fn work_of(state: &AppState, s: &ItemSummary) -> Option<pdm_protocol::BranchId> {
    match state.pdm_pick(s.id) {
        Some(Pick::Work(b)) => Some(b),
        _ => None,
    }
}

/// The version picked: its message, release and branch, and Open vN,
/// Compare, New Branch From…, Copy, Release; a row of work picked, whose
/// it is and Open.
fn version_card(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    v: &Version,
) -> Div {
    let t = &state.theme;
    let (heading, actions) = match work_of(state, s) {
        Some(b) => (
            work_heading(state, s.id, b, 13.5),
            work_actions(state_entity, state, s.id, b, false),
        ),
        None => (
            version_heading(state, s.id, v, 13.5),
            version_actions(state_entity, state, s.id, v, false),
        ),
    };
    div()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .rounded(crate::kit::radius(8.))
        .border_1()
        .border_color(c(t.ui.border))
        .bg(c(t.ui.bg_base))
        .child(heading)
        .child(div().flex().flex_wrap().gap(px(6.)).children(actions))
}

/// Properties, then where it is used and what it contains, then its
/// release's files: everything but the versions.
fn details_sections(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    version: Option<&Version>,
    note: bool,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let Some(v) = version else {
        return vec![loading(state)];
    };
    // a row of work's are the version it stands on's until it is
    // committed, and it has no release's files
    let work = work_of(state, s).is_some();
    let title = if work {
        words::properties_v_number(&v.number).to_string()
    } else {
        words::PROPERTIES.text().to_owned()
    };
    let mut out = vec![
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(t, &title))
            .child(version_properties(state, v, note))
            .into_any_element(),
    ];
    out.extend(used_sections(state_entity, state, s, version));
    if !work {
        out.extend(files(state_entity, state, s, v));
    }
    out
}

/// Where Used, and Contains when it holds any.
fn used_sections(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    version: Option<&Version>,
) -> Vec<AnyElement> {
    let t = &state.theme;
    let p = &state.pdm;
    if !p.details.contains_key(&s.id) {
        return vec![loading(state)];
    }
    let (used, n) = where_used(state_entity, state, s.id, true);
    let mut out = vec![
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(t, &words::where_used_n(&n).to_string()))
            .child(used)
            .into_any_element(),
    ];
    let refs = version.map_or(&[][..], |v| v.manifest.references.as_slice());
    if !refs.is_empty() {
        let mut list = div().flex().flex_col().gap(px(2.));
        for (k, r) in refs.iter().enumerate() {
            let sm = p.summary(r.item);
            let item = r.item;
            list = list.child(
                div()
                    .id(gpui::SharedString::from(format!("pdm-contains-{k}")))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .hover(|x| x.bg(c(t.ui.bg_hover)))
                    .child(ic(
                        sm.map_or("box", |x| kind_icon(x.kind)),
                        12.,
                        t.ui.text_faint,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(c(t.ui.text))
                            .child(sm.map_or_else(
                                || words::AN_ITEM.text().to_owned(),
                                |x| x.title.clone(),
                            )),
                    )
                    .children(
                        sm.and_then(|x| x.number_shown())
                            .map(|pn| mono(t, pn.to_owned(), 11., t.ui.text_faint)),
                    )
                    // as a bill of materials lists it
                    .when(r.listed() != 1, |x| {
                        let n = match r.listed() {
                            0 => words::SUPPRESSED.text().to_owned(),
                            n => format!("×{n}"),
                        };
                        x.child(
                            div()
                                .text_size(px(11.))
                                .text_color(c(t.ui.text_muted))
                                .child(n),
                        )
                    })
                    .on_click(command(
                        state_entity,
                        "pdm.ui",
                        json!({ "what": "reveal", "item": item }),
                    )),
            );
        }
        // its bill of materials in the middle island; open, its button
        // closes it (the way back)
        let bom = (s.kind == ItemKind::Assembly).then(|| {
            let open = matches!(
                (&p.view.page, version),
                (Page::Bom { item, version: bv }, Some(v)) if *item == s.id && *bv == v.id
            );
            if open {
                btn(
                    state_entity,
                    t,
                    "pdm-bom-open",
                    words::CLOSE_BILL_OF_MATERIALS.text(),
                    Some("d-bom"),
                    Btn::Primary,
                    "pdm.bom_back",
                    json!({}),
                )
            } else {
                btn(
                    state_entity,
                    t,
                    "pdm-bom-open",
                    words::BILL_OF_MATERIALS.text(),
                    Some("d-bom"),
                    Btn::Outline,
                    "pdm.bom",
                    json!({ "item": s.id, "version": version.map(|v| v.id) }),
                )
            }
        });
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(heading(t, &words::contains_count(&refs.len()).to_string()))
                        .children(bom),
                )
                .child(list)
                .into_any_element(),
        );
    }
    out
}

/// Its release's files, when the version picked was released.
fn files(
    state_entity: &Entity<AppState>,
    state: &AppState,
    s: &ItemSummary,
    v: &Version,
) -> Option<AnyElement> {
    let t = &state.theme;
    crate::pdm_queue_views::files_card(state_entity, state, s.id, v).map(|(title, body)| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(t, &title))
            .child(body)
            .into_any_element()
    })
}

/// Overview's facts: what it is, its newest release, where it is, and
/// whether it is on this computer.
fn facts(state: &AppState, s: &ItemSummary) -> Div {
    let t = &state.theme;
    let fact = |k: &str, v: AnyElement| {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .min_h(px(22.))
            .text_size(px(12.))
            .child(
                div()
                    .w(px(96.))
                    .flex_none()
                    .text_color(c(t.ui.text_faint))
                    .child(k.to_owned()),
            )
            .child(div().flex_1().min_w_0().text_color(c(t.ui.text)).child(v))
    };
    let text = |s: String| div().child(s).into_any_element();
    let released = s.main.as_ref().or(s.revision.as_ref()).map(|r| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(revision(t, r, 12., false))
            .child(match r.level {
                Level::Production => words::PRODUCTION.text(),
                Level::Prototype => words::PROTOTYPE.text(),
            })
            .child(sep(t))
            .child(crate::pdm_time::day(r.at, crate::pdm_time::now_ms()))
            .into_any_element()
    });
    let place = state.pdm.project_name(s.project);
    div()
        .flex()
        .flex_col()
        .child(fact(words::STATE.text(), {
            crate::pdm_marks::state_mark(t, row_state(state, s), 12.).into_any_element()
        }))
        .children(released.map(|r| fact(words::RELEASED.text(), r)))
        .child(fact(words::PROJECT.text(), text(place)))
        .when(!cached(state, s), |d| {
            d.child(fact(
                words::ON_THIS_COMPUTER.text(),
                text(words::NOT_YET_OPENING_FETCHES_IT.text().into()),
            ))
        })
}

fn loading(state: &AppState) -> AnyElement {
    empty(
        &state.theme,
        if state.pdm.online() {
            words::LOADING.text()
        } else {
            state.pdm.not_loaded().text()
        },
    )
}
