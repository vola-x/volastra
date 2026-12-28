//! The one tool panel: the sections of any tool on its contract, drawn
//! from the contract and what the tool holds (`tool_model::OnContract`),
//! none of a tool's own. In the contract's order: a pick box per input
//! (ringed while clicks go into it, a click on it sending them there, Tab
//! said on the next; each entry named by kind and pick order, lit as its
//! state is, its × taking it out, a click on its row selecting it, lit
//! apart in the view, its row dragged to reorder the box where order is
//! the build's), each param's field, each option's control (segments for
//! one of several, a drop-down where there are too many, a switch for
//! on or off) and each action's button; then the keys card, every key
//! the keymap's. The header, the main value, the error and OK and Cancel
//! are the floating panel's own, the same for every tool
//! (`feature_overlay::panel`).

use crate::app_state::AppState;
use crate::controls::Segment;
use crate::feature_edit::{FeatureTool, ToolOption};
use crate::feature_overlay::{
    Keys, PickEntry, action_button, choice, finish_keys, names_of, option_switch, pick_box,
    row_key, tip_with_key, typed, waiting_row,
};
use crate::kit::{TextFit as _, Tooltip, ic, inert};
use crate::targets::Named as _;
use crate::tool_model::OnContract;
use cad_theme::Theme;
use cad_tools::{Input, Item, Mark, Opt, OptKind, Options, Tool};
use cad_words::ui::tool_panel as words;
use gpui::prelude::FluentBuilder;
use gpui::{
    Entity, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

/// A section's header, as `feature_overlay::panel` draws it: its fold key,
/// title and icon (a pick box's says what it holds), and the contract's say
/// of how it folds.
pub struct Head {
    pub key: &'static str,
    pub title: String,
    /// The icon after its title: what its box holds.
    pub icon: Option<&'static str>,
    /// It starts folded (`Section::folded`): a click on its header is
    /// remembered as opening it.
    pub folded_first: bool,
    /// Said faint after its title while it is folded: its choice.
    pub summary: Option<String>,
    /// The switch in its header and whether it is on (Direction 2's):
    /// folded while off, a click on the header turning it on.
    pub switch: Option<(&'static str, bool)>,
    /// Open whatever was chosen: it holds what the keys type into or the
    /// clicks go to now, or the guide's next click.
    pub open: bool,
}

/// The sections of a tool on its contract, and its keys.
pub fn sections(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    t: &Theme,
    section: &dyn Fn(Head, gpui::Div) -> gpui::Div,
) -> (Vec<gpui::Div>, Keys) {
    let Some(on) = tool.contract.as_ref() else {
        return (vec![], finish_keys(app));
    };
    let o = crate::tool_bind::options_of(tool);
    let c = on.tool;
    let why = tool.viewing.then(|| app.locked_why()).flatten();
    let mut out = vec![];
    // a section of menus is drawn under the title (`chips`)
    for s in c
        .sections
        .iter()
        .filter(|s| !s.chips && c.all_hold(&o, s.only))
    {
        // a section of one input, or with no title of its own (an input
        // and what goes with it, a choice of which input), is headed by
        // the input it shows, its count after
        let single = matches!(s.items, [Item::Input(_)]) || s.title.is_empty();
        let switches_only = s
            .items
            .iter()
            .all(|i| matches!(i, Item::Opt(id) if matches!(c.options.iter().find(|o| o.id == *id).map(|o| &o.kind), Some(OptKind::Switch { .. }))));
        let mut col = div().flex().flex_col();
        if !switches_only {
            col = col.gap(crate::kit::dense(6.));
        }
        let mut shown = 0;
        let mut heading = None;
        let mut said: Option<String> = None;
        // what makes it open whatever was chosen: the box clicks go into
        // wanting picks, the value typed, the guide's next click
        let mut open = false;
        let active = on.active_now(&o);
        let typed_at = tool.entry.as_ref().map(|_| tool.field);
        let states = tool.input_states();
        for item in s.items {
            match item {
                // a box that waits, or holds an entry refused or lost (an
                // edit whose start plane is gone): why the tool waits or
                // fails is never folded away
                Item::Input(id) => {
                    let picks = on.inputs.of(id);
                    open |= c.input(&o, id).is_some_and(|i| {
                        (!i.optional && i.status(picks).wants_more())
                            || picks.iter().any(|p| {
                                on.lost_of(&p.at).is_some()
                                    || !matches!(
                                        states.of(&crate::tool_bind::wire(&p.at)),
                                        crate::picks::Verdict::Ok
                                    )
                            })
                    });
                    open |= active.is_some_and(|a| a.id == *id && a.status(picks).wants_more());
                }
                Item::Param(id) => {
                    let at = crate::tool_bind::field_of(tool, id)
                        .or_else(|| c.params_now(&o).find(|p| p.id == *id && p.main).map(|_| 0));
                    open |= typed_at.is_some() && at == typed_at;
                }
                _ => {}
            }
        }
        for item in s.items {
            let el = match item {
                Item::Input(id) => match c.input(&o, id) {
                    Some(i) => {
                        let (h, el) = pick_box_of(state, app, tool, on, &o, i, t);
                        heading = Some(h);
                        Some(el.into_any_element())
                    }
                    // not built yet: greyed, its prompt in its tooltip
                    None => c.stub(&o, id).map(|i| {
                        heading = Some(i.label.text().to_owned());
                        pick_box(gpui::SharedString::from(format!("{id}-box")))
                            .not_built(i.prompt.text())
                            .render(state, t)
                            .into_any_element()
                    }),
                },
                Item::Param(id) => {
                    // offered as buttons: its value said after the heading,
                    // which none of them may be (a tension dragged)
                    if let Some(p) = c.params_now(&o).find(|p| p.id == *id)
                        && !p.presets.is_empty()
                        && let Some(v) = crate::tool_bind::param_of(tool, p.id)
                    {
                        said = Some(cad_words::Shown::new(format!("{v:.2}")).to_string());
                    }
                    // greyed, saying why, while it changes nothing (a tension
                    // at an end in Contact)
                    let idle = crate::tool_bind::idle(tool, id)
                        .map(|m| gpui::SharedString::from(m.text()));
                    param_row(state, tool, &o, c, id, t)
                        .map(|el| inert(*id, el, why.as_ref().or(idle.as_ref()), t))
                }
                Item::Opt(id) => opt_control(state, app, tool, &o, c, id, s.id, t)
                    .map(|el| inert(*id, el, why.as_ref(), t)),
                Item::Action(_) if tool.viewing => None,
                Item::Action(a) => Some(
                    div()
                        .flex()
                        .justify_end()
                        .child(action_button(
                            state,
                            t,
                            a.command,
                            a.label.text(),
                            app.key_label(a.command),
                            a.tip.text(),
                            move |s| {
                                s.run(a.command, serde_json::Value::Null);
                            },
                        ))
                        .into_any_element(),
                ),
                // how it works, said under its heading
                Item::Note(text) => Some(
                    div()
                        .text_size(px(11.5))
                        .text_color(crate::kit::c(t.ui.text_muted))
                        .child(text.text())
                        .into_any_element(),
                ),
            };
            // the guide's next click
            let target = match item {
                Item::Input(id) => Some(crate::show_me::Target::Input(*id)),
                Item::Param(id) => Some(crate::show_me::Target::Param(*id)),
                Item::Opt(id) => Some(crate::show_me::Target::Option(*id)),
                _ => None,
            };
            let ring = target.and_then(|g| app.guide_ringed(&g));
            open |= ring.is_some();
            let el = match (el, ring) {
                (Some(el), Some(ring)) => Some(
                    crate::show_me_view::ringed(el, app, &ring, 6., &format!("ring-{}", s.id))
                        .w_full()
                        .into_any_element(),
                ),
                (el, _) => el,
            };
            if let Some(el) = el {
                col = col.child(el);
                shown += 1;
            }
        }
        // what the section says under its controls: what its last build
        // says of the result (a knit closing); a tapped hole's thread
        if s.items.iter().any(|i| matches!(i, Item::Opt(_)))
            && let Some((ok, text)) = crate::tool_bind::section_note(tool, s.id)
        {
            let (icon, color) = match ok {
                Some(true) => ("check", t.ui.success),
                Some(false) => ("alert", t.ui.warning),
                None => ("info", t.ui.text_muted),
            };
            col = col.child(
                div()
                    .min_h(crate::kit::dense(26.))
                    .flex()
                    .items_center()
                    .gap(crate::kit::dense(6.))
                    .px(crate::kit::dense(4.))
                    .text_size(px(11.5))
                    .text_color(crate::kit::c(color))
                    .child(div().flex_none().child(ic(icon, 13., color)))
                    .child(div().flex_1().min_w_0().child(text)),
            );
        }
        // a section its header's switch turns on shows that header off too
        if shown == 0 && s.switch.is_none() {
            continue;
        }
        let title = match (single, heading) {
            (true, Some(h)) => h,
            _ => match s.retitled {
                Some((when, title)) if c.holds(&o, when) => title.text().to_owned(),
                _ => s.title.text().to_owned(),
            },
        };
        // after it as an input's count is
        let title = match said {
            Some(value) => format!("{title}  {value}"),
            None => title,
        };
        let icon = match s.reiconed {
            Some((when, icon)) if c.holds(&o, when) => icon,
            _ => s.icon,
        };
        out.push(section(
            Head {
                key: s.id,
                title,
                icon: (!icon.is_empty()).then_some(icon),
                folded_first: s.folded,
                summary: s.summary.and_then(|id| summary_of(c, &o, id)),
                switch: s.switch.map(|id| (id, c.is_on(&o, id))),
                open,
            },
            col,
        ));
    }
    (out, keys(app, tool, on, &o))
}

/// Whether `opt` is one of the menus under the panel's title.
fn in_chips(c: &Tool, opt: &str) -> bool {
    c.sections.iter().any(|s| {
        s.chips
            && s.items
                .iter()
                .any(|i| matches!(i, Item::Opt(id) if *id == opt))
    })
}

/// What a tool makes and does as menus in one row under its panel's title:
/// Solid ⌄ and Add ⌄, each the choice made and a chevron, a click listing
/// the choices with their keys. Operation's says what it does now, chosen or
/// as the build made of the drag, never what decides it. None where the tool
/// has no such section, or nothing in it applies (a surface does not add or
/// cut, but says it is one).
pub fn chips(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    t: &Theme,
) -> Option<gpui::Div> {
    use crate::feature_extrude::Made;
    use cad_protocol::methods::feature::Operation;
    let on = tool.contract.as_ref()?;
    let c = on.tool;
    let o = crate::tool_bind::options_of(tool);
    let mut row = div()
        .flex()
        .flex_wrap()
        .gap(crate::kit::dense(8.))
        .px(crate::kit::dense(12.))
        .pb(crate::kit::dense(8.));
    let why = tool.viewing.then(|| app.locked_why()).flatten();
    let mut any = false;
    for s in c
        .sections
        .iter()
        .filter(|s| s.chips && c.all_hold(&o, s.only))
    {
        for item in s.items {
            let Item::Opt(id) = item else { continue };
            let Some(opt) = c.options_now(&o).find(|x| x.id == *id) else {
                continue;
            };
            if crate::tool_bind::hides(tool, opt.id) {
                continue;
            }
            let chip = match opt.id {
                "result" => {
                    let (label, icon, id) = match crate::feature_extrude::made(tool) {
                        Made::Solid => (words::SOLID.text(), "solid", "solid"),
                        Made::Thin => (words::THIN.text(), "shell", "thin"),
                        Made::Surface => (words::SURFACE.text(), "surface", "surface"),
                    };
                    let tip = choice_tip(opt, id);
                    chip(
                        state,
                        t,
                        opt.id,
                        icon,
                        t.ui.text_muted,
                        label,
                        tip,
                        move |s, at| s.open_choice_menu(opt, at),
                    )
                }
                "operation" => {
                    let (label, icon, colour, id) = match tool.shown_operation() {
                        Operation::Cut => (words::CUT.text(), "minus", t.ui.error, "cut"),
                        _ => (words::ADD.text(), "plus", t.ui.success, "add"),
                    };
                    let tip = choice_tip(opt, id);
                    chip(state, t, opt.id, icon, colour, label, tip, |s, at| {
                        s.open_operation_menu(at)
                    })
                }
                _ => continue,
            };
            let chip = inert(opt.id, chip, why.as_ref(), t);
            let ring = app.guide_ringed(&crate::show_me::Target::Option(opt.id));
            row = row.child(match ring {
                Some(ring) => {
                    crate::show_me_view::ringed(chip, app, &ring, 6., &format!("ring-{}", opt.id))
                        .into_any_element()
                }
                None => chip,
            });
            any = true;
        }
    }
    any.then_some(row)
}

/// A choice's tip, by its id.
fn choice_tip(opt: &Opt, id: &str) -> String {
    match &opt.kind {
        OptKind::OneOf { choices, .. } => choices
            .iter()
            .find(|ch| ch.id == id)
            .map_or(String::new(), |ch| ch.tip.text().to_owned()),
        _ => String::new(),
    }
}

/// One menu under the title: an icon, the choice and a chevron, as wide as
/// its words; a click opens its list under it (`open`, at window pixels).
#[allow(clippy::too_many_arguments)]
fn chip(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    icon: &'static str,
    colour: cad_theme::Rgba,
    label: &'static str,
    tip: String,
    open: impl Fn(&mut AppState, (f32, f32)) + 'static,
) -> gpui::AnyElement {
    let st = state.clone();
    let theme = t.clone();
    // where it is as laid out: the list opens under it
    let bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> =
        Default::default();
    let probe = {
        let bounds = bounds.clone();
        gpui::canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    div()
        .id(gpui::SharedString::from(format!("chip-{id}")))
        .relative()
        .child(probe)
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(crate::kit::c(t.ui.bg_base))
        .border_1()
        .border_color(crate::kit::c(t.ui.border))
        .hover(move |s| s.border_color(crate::kit::c(theme.ui.border_strong)))
        .text_size(px(12.))
        .text_color(crate::kit::c(t.ui.text_strong))
        .cursor_pointer()
        .grows_to_text()
        .child(ic(icon, 12., colour))
        .child(label)
        .child(ic("chevron-down", 12., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = match bounds.get() {
                Some(b) => (
                    f32::from(b.origin.x),
                    f32::from(b.origin.y + b.size.height) + 2.0,
                ),
                None => (f32::from(ev.position.x), f32::from(ev.position.y)),
            };
            st.update(cx, |s, cx| {
                open(s, at);
                cx.notify();
            });
        })
        .tooltip({
            let t = t.clone();
            move |_, cx| Tooltip::view(tip.clone(), None, &t, cx)
        })
        .named(move || format!("option/{id}"))
        .into_any_element()
}

/// The sections that start folded and hold a choice other than the one they
/// start with, open: a feature opened to edit shows what was set in it.
pub fn holding(tool: &FeatureTool) -> std::collections::BTreeMap<&'static str, bool> {
    let Some(on) = tool.contract.as_ref() else {
        return Default::default();
    };
    let (c, set) = (on.tool, crate::tool_bind::options_of(tool));
    let none = Options::new();
    c.sections
        .iter()
        .filter(|s| s.folded)
        .filter(|s| {
            s.summary
                .is_some_and(|id| c.chosen(&set, id) != c.chosen(&none, id))
        })
        .map(|s| (s.id, true))
        .collect()
}

/// What a folded section's header says of an option: the choice made, or
/// what decides it while none is (a fill's "Every edge at once…").
fn summary_of(c: &'static Tool, o: &Options, id: &str) -> Option<String> {
    let opt = c.options_now(o).find(|x| x.id == id)?;
    let OptKind::OneOf {
        choices, undecided, ..
    } = &opt.kind
    else {
        return None;
    };
    match c.chosen(o, id) {
        Some(chosen) => choices
            .iter()
            .find(|ch| ch.id == chosen)
            .map(|ch| ch.label.text().to_owned()),
        None => (!undecided.is_empty()).then(|| undecided.text().to_owned()),
    }
}

/// An input's pick box.
fn pick_box_of(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    on: &OnContract,
    o: &Options,
    i: &'static Input,
    t: &Theme,
) -> (String, gpui::Stateful<gpui::Div>) {
    let c = on.tool;
    let id = i.id;
    let picks = on.inputs.of(id);
    // regions of one sketch (an extrude's profile): a sketch picked whole
    // is all its regions, said in the box, the regions picked counted and
    // each with its area. The sketch whole is listed by its
    // name under the input's own label, as any box lists what it uses: a
    // sweep's profile and path given the wrong way round read as a twist,
    // and only the names in the two boxes show it
    let one_sketch =
        i.rules.contains(&cad_tools::Rule::SameSketch) && i.set.looks_for(cad_tools::Kind::Region);
    let whole = one_sketch && matches!(picks, [p] if p.element == cad_tools::Element::Sketch);
    let regions = picks
        .iter()
        .filter(|p| p.element == cad_tools::Element::Region)
        .count();
    // a box of curves reads down as curves one after another: a line down the
    // numbers draws each of several rows, a click on its first folds it, the
    // gap between two rows holds their link
    let chains = i.chains && picks.iter().any(crate::tool_model::chainable);
    let curves = on.curve_rows(o, id);
    let curve_count = curves.last().map_or(0, |r| r.curve + 1);
    let heading = if one_sketch && regions > 0 {
        words::regions_regions(&regions).to_string()
    } else if chains && curve_count < picks.len() && i.mark == Mark::Guide {
        words::label_count_guide_count_guide_else(&picks.len(), curve_count, i.label).to_string()
    } else if chains && curve_count < picks.len() {
        words::label_count_curve_count_curve_else(&picks.len(), curve_count, i.label).to_string()
    } else {
        format!("{}  {}", i.label, picks.len())
    };
    let area = |p: &cad_tools::Pick| {
        let d = app.active()?;
        let r = d.regions.get(&p.at.object)?;
        let k = crate::app_state::region_index(&p.at.element)?;
        (k < r.len()).then(|| r.area(k))
    };
    let refs: Vec<cad_protocol::methods::feature::ElementRef> = picks
        .iter()
        .map(|p| crate::tool_bind::wire(&p.at))
        .collect();
    let mut names = names_of(app, &refs);
    // a pattern's copy by its place along each direction
    for (k, p) in picks.iter().enumerate() {
        if let Some(label) = crate::tool_bind::instance_label(tool, p)
            && let Some(n) = names.get_mut(k)
        {
            *n = label;
        }
    }
    // a place (a hole's centre) by what it is and its place among them
    let mut places = 0;
    for (k, p) in picks.iter().enumerate() {
        if p.element == cad_tools::Element::Place
            && let Some(n) = names.get_mut(k)
        {
            places += 1;
            *n = format!("{} {places}", crate::tool_bind::place_word(tool));
        }
    }
    // a body as its row in the Outliner names it (by its id, or a name it
    // shows by; one a Delete Body takes out as the kernel named it)
    if let Some(d) = app.active() {
        for (n, p) in names.iter_mut().zip(picks) {
            if p.element == cad_tools::Element::Body {
                *n = crate::tool_bind::body_label(d, tool, &p.at.object);
            }
        }
    }
    // a pick gone from the part before it is not there to be named from: a
    // whole one (a body deleted) by the name it had, a sketch's curve or point
    // by its kind and place (a face, an edge or a vertex is counted among the
    // others, a region is its sketch's: `names_of`)
    for (k, p) in picks.iter().enumerate() {
        if p.at.element.as_str().is_empty()
            && let Some(n) = names.get_mut(k)
            && let Some(label) = tool.gone_label(&p.at.object)
        {
            *n = label;
        } else if crate::pick_box::lost_kind(&p.at.element).is_none()
            && let Some(word) = refs.get(k).and_then(|r| tool.gone_word(r))
            && let Some(n) = names.get_mut(k)
        {
            *n = format!("{word} {}", k + 1);
        }
    }
    // a pick the tool says more of, as it says (a Cut's piece by the
    // body it was cut from)
    if let Some(d) = app.active() {
        for (n, p) in names.iter_mut().zip(picks) {
            if let Some(said) = crate::tool_bind::row_name(d, tool, id, p, n) {
                *n = said;
            }
        }
    }
    if one_sketch {
        for (k, p) in picks
            .iter()
            .enumerate()
            .filter(|(_, p)| p.element == cad_tools::Element::Region)
        {
            if let Some(n) = names.get_mut(k) {
                *n = match area(p) {
                    Some(a) => words::region_k_units(
                        &(k + 1),
                        tool.units.show(a, cad_core::units::Quantity::Area),
                    )
                    .to_string(),
                    None => words::region_k(&(k + 1)).to_string(),
                };
            }
        }
    }
    let states = tool.input_states();
    let active_now = on.active_now(o).map(|a| a.id);
    let active = active_now == Some(id);
    let wants = i.status(picks).wants_more();
    // Tab said on the box it goes to next: one still wanting picks, or
    // an empty one once the ringed one has enough
    let next = active_now.and_then(|a| c.next_input(o, a)) == Some(id);
    let active_wants = active_now
        .and_then(|a| c.input(o, a))
        .is_some_and(|a| a.status(on.inputs.of(a.id)).wants_more());
    let tab = !active && next && (wants || (picks.is_empty() && !active_wants));
    let selected = on
        .selected
        .as_ref()
        .filter(|(input, _)| *input == id)
        .map(|(_, at)| at);
    let drop_at = on.drop.filter(|(input, _)| *input == id).map(|(_, at)| at);
    let mut b = pick_box(gpui::SharedString::from(format!("{id}-box")))
        .active(active)
        .tab(tab)
        .target(move |s| {
            s.run("feature.pick_box", serde_json::json!({ "input": id }));
        })
        .empty(
            crate::tool_bind::prompt_of(tool, id)
                .unwrap_or(i.prompt)
                .text(),
            if !i.none.is_empty() {
                i.none.text()
            } else if i.optional {
                words::NONE_OPTIONAL.text()
            } else {
                words::NONE_YET.text()
            },
        )
        .drop_at(drop_at)
        // its dots in the colour its picks light in the view:
        // every kind, sketches' curves, planes and axes too
        // (`tool_lit::Held`)
        .dot(
            (i.shows == cad_tools::Shows::Lit && !picks.is_empty())
                .then(|| crate::tool_lit::box_color(t, on.input_slot(id))),
        )
        .entries_where(
            picks.len(),
            |k| {
                !chains
                    || curves
                        .get(k)
                        .is_none_or(|r| r.head == k || !on.is_folded(id, &picks[r.head].at))
            },
            |k| {
                let p = &picks[k];
                let row = curves[k];
                let first = row.head == k;
                let folded = chains && first && row.rows > 1 && on.is_folded(id, &p.at);
                let state_of = |k: usize| {
                    let p = &picks[k];
                    on.lost_of(&p.at).cloned().unwrap_or_else(|| {
                        // a place's is its face's
                        if p.element == cad_tools::Element::Place {
                            states.of(&crate::tool_bind::face_of_place(&p.at))
                        } else {
                            states.of(&refs[k])
                        }
                    })
                };
                // folded, it stands for its rows: their count, and any of them
                // refused or lost, never hidden
                let (label, shows) = if folded {
                    let of_it = &picks[row.span()];
                    let word = if of_it
                        .iter()
                        .all(|p| matches!(p.element, cad_tools::Element::Edge(_)))
                    {
                        "edges"
                    } else {
                        "curves"
                    };
                    (
                        format!("{} {word}", row.rows),
                        row.span()
                            .map(state_of)
                            .find(|s| !s.is_ok())
                            .unwrap_or(crate::picks::Verdict::Ok),
                    )
                } else {
                    (names[k].clone(), state_of(k))
                };
                let mut e = PickEntry::new(
                    "tool-pick",
                    row_key(&p.at.object, &format!("{id}/{}", p.at.element.as_str())),
                    label,
                )
                .state(shows)
                .selected(selected == Some(&p.at))
                .select_cmd(
                    "feature.select_pick",
                    serde_json::json!({ "input": id, "index": k }),
                )
                .remove_cmd(
                    "feature.remove_pick",
                    serde_json::json!({
                        "input": id, "index": k, "count": if folded { row.rows } else { 1 },
                    }),
                );
                if chains {
                    e = e.quiet_remove();
                }
                // what is lost is nowhere to light, nor a copy; a region's
                // sketch is, its dimensions in full, which may bring it back
                let region = p.element == cad_tools::Element::Region;
                if (on.lost_of(&p.at).is_none() || region)
                    && tool.gone(&refs[k]).is_none()
                    && p.element != cad_tools::Element::Instance
                {
                    let at = p.at.clone();
                    e = e.on_hover(move |on, s| s.point_at_row(on, id, &at));
                }
                match i.mark {
                    _ if chains => {
                        let color = match i.mark {
                            Mark::First => t.cad.direction_first,
                            Mark::Second => t.cad.direction_second,
                            Mark::Guide => t.cad.guide,
                            _ => t.ui.accent,
                        };
                        // a guide's number square, as its row's is unchained
                        e = if first && i.mark == Mark::Guide {
                            e.square_badge((row.curve + 1).to_string(), color)
                        } else if first {
                            e.badge((row.curve + 1).to_string(), color)
                        } else {
                            e.small_dot(color)
                        };
                        if row.rows > 1 && !folded {
                            let last = k + 1 == row.span().end;
                            e = e.rail(
                                match (first, last) {
                                    (true, _) => crate::pick_box::Rail::Start,
                                    (_, true) => crate::pick_box::Rail::End,
                                    _ => crate::pick_box::Rail::Through,
                                },
                                color,
                            );
                        }
                        if first && row.rows > 1 {
                            e = e.fold(folded);
                        }
                    }
                    Mark::Dot => {}
                    Mark::Numbered => e = e.badge((k + 1).to_string(), t.ui.accent),
                    Mark::Guide => e = e.square_badge((k + 1).to_string(), t.cad.guide),
                    Mark::First => e = e.badge((k + 1).to_string(), t.cad.direction_first),
                    Mark::Second => e = e.badge((k + 1).to_string(), t.cad.direction_second),
                }
                let (met, _, _) = crate::tool_bind::built_row(tool, &refs[k]);
                // the link on the gap above it, a curve being open either side:
                // folded, its rows are one row and it joins nothing
                if chains
                    && k > 0
                    && crate::tool_model::chainable(&picks[k - 1])
                    && crate::tool_model::chainable(p)
                    && !folded
                    && !on.is_folded(id, &picks[curves[k - 1].head].at)
                {
                    // a two-direction Boundary refused: two curves that touch,
                    // left apart, the likely reason. It offers, it does not decide.
                    let offered = first
                        && tool.error.is_some()
                        && tool.kind == crate::feature_edit::ToolKind::Boundary
                        && !on.inputs.of("first").is_empty()
                        && !on.inputs.of("second").is_empty()
                        && on.joined_of(id, &p.at).is_none()
                        && app
                            .active()
                            .is_some_and(|d| d.picks_touch(tool, &picks[k - 1].at, &p.at));
                    e = e.gap(link_on_gap(state, t, id, k, !first, offered));
                }
                // its own choice, where its input gives each pick one and it
                // is one that has it (a model edge: how the surface meets the
                // face beside it). In a box of curves, the curve's: a word and a
                // menu on its first row, and what it came to in the word's tooltip
                // and under its row while selected
                if chains
                    && first
                    && let Some(each) = i.each.filter(|each| each.on.check(&p.element).is_ok())
                {
                    e = e.always(curve_choice(state, on, t, id, k, each, met.clone()));
                }
                let chooser = i
                    .each
                    .filter(|each| !chains && each.on.check(&p.element).is_ok())
                    .map(|each| {
                        let now = on.each_of(id, &p.at).unwrap_or(each.choices[0].id);
                        let st = state.clone();
                        crate::controls::segmented(
                            gpui::SharedString::from(format!("{id}-{}-{k}", each.id)),
                            t,
                            crate::controls::Tone::Subtle,
                            each.choices
                                .iter()
                                .map(|ch| Segment::new(ch.id, ch.label.text()).tip(ch.tip.text()))
                                .collect(),
                            Some(&now),
                            move |v, _, cx| {
                                st.update(cx, |s, cx| {
                                    s.run(
                                        "feature.pick_option",
                                        serde_json::json!({ "input": id, "index": k, "value": v }),
                                    );
                                    cx.notify();
                                })
                            },
                        )
                    });
                let met = met.filter(|_| !chains || selected == Some(&p.at));
                if chooser.is_some() || met.is_some() {
                    e = e.below(
                        div()
                            .flex()
                            .flex_col()
                            .gap(crate::kit::dense(2.))
                            .pl(crate::kit::dense(26.))
                            .pr(crate::kit::dense(4.))
                            .pb(crate::kit::dense(4.))
                            .children(chooser)
                            .children(met.map(|words| {
                                div()
                                    .min_w_0()
                                    .text_size(px(11.))
                                    .text_color(crate::kit::c(t.ui.text_muted))
                                    .child(words)
                            })),
                    );
                }
                if i.ordered && picks.len() > 1 {
                    e = e.carried(id, k, if folded { row.rows } else { 1 });
                }
                e
            },
        );
    // under a sketch picked whole, that it uses the whole sketch; one of
    // several regions waits for them to be picked (`needs_regions`), said in
    // the tool's own words (`tool_bind::waits`)
    let whole_note = match (whole, tool.needs_regions) {
        (false, _) => None,
        (true, false) => Some(crate::pick_box::muted_row(
            t,
            Some("sketch"),
            match tool.viewing {
                true => words::WHOLE_SKETCH.text(),
                false => words::WHOLE_SKETCH_CLICK_REGIONS_TO_PICK.text(),
            },
        )),
        (true, true) => {
            active.then(|| waiting_row(t, crate::tool_bind::waits(tool).unwrap_or(i.prompt).text()))
        }
    };
    // the row selected takes the next pick into its curve: said, for it is a
    // click that means more than it does elsewhere
    if let Some((curve, _)) = on.joining(o, id).filter(|_| active) {
        b = b.note(waiting_row(
            t,
            words::next_pick_joins_curve_curve_click(&(curve + 1)).to_string(),
        ));
    } else if let Some((_, said)) = on.told.as_ref().filter(|(input, _)| *input == id) {
        b = b.note(build_note(t, said.render().into_owned()));
    } else if !picks.is_empty() && active && wants {
        let more = if i.more.is_empty() { i.prompt } else { i.more };
        b = b.note(waiting_row(t, more.text()));
    } else if let Some(note) = crate::tool_bind::note_of(tool, id) {
        // what the build says of it (a fillet carried on past its edges)
        b = b.note(build_note(t, note));
    } else if let Some(note) = whole_note {
        b = b.note(note);
    }
    (heading, b.looked(tool.viewing).render(state, t))
}

/// The link on the gap above row `k` of a box of curves, there while the
/// pointer is in the box: a click splits the curve here, or joins the row to the
/// one above. `offered`, it is there whatever the pointer does, and lit: joining
/// them may be what the build refused for.
fn link_on_gap(
    state: &Entity<AppState>,
    t: &Theme,
    id: &'static str,
    k: usize,
    joined: bool,
    offered: bool,
) -> gpui::Stateful<gpui::Div> {
    let st = state.clone();
    let theme = t.clone();
    let group = crate::pick_box::box_group(&format!("{id}-box"));
    let (accent, hover_bg, warning) = (t.ui.accent, t.ui.bg_hover, t.ui.warning);
    div()
        .id(gpui::SharedString::from(format!("{id}-join-{k}")))
        .absolute()
        .left(crate::kit::dense(5.))
        .top(-crate::kit::dense(8.))
        .size(crate::kit::dense(18.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(crate::kit::c(if offered {
            warning
        } else {
            t.ui.border_strong
        }))
        .bg(crate::kit::c(t.ui.bg_surface))
        .when(!offered, |d| {
            d.invisible().group_hover(group, |s| s.visible())
        })
        .hover(move |s| {
            s.bg(crate::kit::c(hover_bg))
                .border_color(crate::kit::c(accent))
        })
        .child(ic(
            "link",
            11.,
            if offered {
                warning
            } else if joined {
                accent
            } else {
                t.ui.text_muted
            },
        ))
        .tooltip(move |_, cx| {
            Tooltip::view(
                if offered {
                    words::THESE_TWO_TOUCH_AT_A_CORNER.text()
                } else if joined {
                    words::ONE_CURVE_CLICK_TO_SPLIT_IT.text()
                } else {
                    words::TWO_CURVES_CLICK_TO_JOIN_THIS.text()
                },
                None,
                &theme,
                cx,
            )
        })
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.run(
                    "feature.pick_join",
                    serde_json::json!({ "input": id, "index": k, "joined": !joined }),
                );
                cx.notify();
            })
        })
}

/// How a curve meets what lies beside it: a word on its first row and a small
/// menu, what it came to in the word's tooltip.
fn curve_choice(
    state: &Entity<AppState>,
    on: &OnContract,
    t: &Theme,
    id: &'static str,
    k: usize,
    each: cad_tools::Each,
    met: Option<String>,
) -> gpui::Stateful<gpui::Div> {
    let at = &on.inputs.of(id)[k].at;
    let now = on.each_of(id, at).unwrap_or(each.choices[0].id);
    let choice = each.choices.iter().find(|c| c.id == now);
    let color = if now == each.choices[0].id {
        t.ui.text_muted
    } else {
        t.ui.accent
    };
    let (theme, tip) = (
        t.clone(),
        met.unwrap_or_else(|| choice.map_or_else(String::new, |c| c.tip.text().to_owned())),
    );
    let (st, hover_bg) = (state.clone(), t.ui.bg_hover);
    div()
        .id(gpui::SharedString::from(format!("{id}-{}-{k}", each.id)))
        .h(crate::kit::dense(22.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(2.))
        .px(crate::kit::dense(4.))
        .rounded(crate::kit::radius(5.))
        .text_size(px(11.5))
        .text_color(crate::kit::c(color))
        .hover(move |s| s.bg(crate::kit::c(hover_bg)))
        .child(choice.map_or("", |c| c.label.text()))
        .child(ic("chevron-down", 10., color))
        .tooltip(move |_, cx| Tooltip::view(tip.clone(), None, &theme, cx))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |ev, _, cx| {
            let at = (f32::from(ev.position().x), f32::from(ev.position().y));
            st.update(cx, |s, cx| {
                s.open_pick_choice_menu(id, k, each, at);
                cx.notify();
            })
        })
}

/// What the build says of an input under its box, muted, after an
/// info mark.
fn build_note(t: &Theme, text: String) -> gpui::Div {
    div()
        .min_h(crate::kit::dense(26.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .px(crate::kit::dense(4.))
        .text_size(px(11.5))
        .text_color(crate::kit::c(t.ui.text_muted))
        .child(div().flex_none().child(ic("info", 13., t.ui.text_muted)))
        .child(div().flex_1().min_w_0().child(text))
}

/// A param's values offered as buttons (`Param::presets`): the one it is lit,
/// none while it is between them.
fn presets_row(
    state: &Entity<AppState>,
    tool: &FeatureTool,
    p: &'static cad_tools::Param,
    t: &Theme,
) -> Option<gpui::AnyElement> {
    let now = crate::tool_bind::param_of(tool, p.id)?;
    let is = |id: &str| id.parse::<f64>().is_ok_and(|v| (v - now).abs() < 1e-6);
    let chosen = p
        .presets
        .iter()
        .map(|c| c.id)
        .find(|id| is(id))
        .unwrap_or_default();
    let segments = p
        .presets
        .iter()
        .map(|c| Segment::new(c.id, c.label.text()).tip(c.tip.text()))
        .collect();
    let word = p.id;
    Some(
        choice(state, t, p.id, segments, &chosen, move |v, s| {
            s.run("feature.option", serde_json::json!({ word: v }));
        })
        .into_any_element(),
    )
}

/// A param's field, as the tool's fields show it (`feature_ops::fields`);
/// a thin wall's thickness goes with the Result row it is under.
fn param_row(
    state: &Entity<AppState>,
    tool: &FeatureTool,
    o: &Options,
    c: &'static Tool,
    id: &str,
    t: &Theme,
) -> Option<gpui::AnyElement> {
    let p = c.params_now(o).find(|p| p.id == id)?;
    if p.id == "thickness" || crate::tool_bind::hides(tool, p.id) {
        return None;
    }
    if !p.presets.is_empty() {
        return presets_row(state, tool, p, t);
    }
    // the main value in the section that lists it (an extrude's Distance
    // in Direction 1): the panel's own row, moved here
    let Some(index) = crate::tool_bind::field_of(tool, p.id) else {
        return p.main.then(|| {
            crate::feature_overlay::main_value_row(state, tool, t, p.label.text())
                .into_any_element()
        });
    };
    Some(
        crate::feature_ops_panel::field_row(state, tool, t, index, p.label.text())
            .into_any_element(),
    )
}

/// An option's control: Result's row with its wall, Operation's with
/// Merge result (every tool that adds or cuts alike); else segments for
/// one of several, a drop-down for many, a switch for on or off.
#[allow(clippy::too_many_arguments)]
fn opt_control(
    state: &Entity<AppState>,
    app: &AppState,
    tool: &FeatureTool,
    o: &Options,
    c: &'static Tool,
    id: &str,
    section: &str,
    t: &Theme,
) -> Option<gpui::AnyElement> {
    let opt: &'static Opt = c
        .options
        .iter()
        .find(|x| x.id == id && c.all_hold(o, x.only))?;
    if crate::tool_bind::hides(tool, opt.id) {
        return None;
    }
    let prefix = section.split('.').next().unwrap_or("tool");
    match opt.id {
        "result" => {
            let id = if prefix == "loft" { "loft" } else { "extrude" };
            return Some(
                crate::feature_extrude_panel::thin_result(state, app, tool, t, id)
                    .into_any_element(),
            );
        }
        // a thin wall's thickness and side: the Thin feature section's where
        // Result is a menu under the title, else drawn with Result's row
        "thin_side" if in_chips(c, "result") => {
            let id = match prefix {
                "revolve" => "revolve",
                "sweep" => "sweep",
                "loft" => "loft",
                _ => "extrude",
            };
            return crate::feature_extrude_panel::thin_wall(state, app, tool, t, id)
                .map(IntoElement::into_any_element);
        }
        "thin_side" => return None,
        // a switch of its own where Operation is a menu, while it adds a
        // solid; else drawn with Operation's row
        "merge" if in_chips(c, "operation") => {
            return tool
                .adds_solid()
                .then(|| crate::feature_overlay::merge_switch(state, t, tool).into_any_element());
        }
        "merge" if c.options.iter().any(|x| x.id == "operation") => return None,
        "operation" => {
            let note = match &opt.kind {
                OptKind::OneOf { undecided, .. } if !undecided.is_empty() => Some(undecided.text()),
                _ => None,
            };
            return Some(
                crate::feature_overlay::operation_section(state, app, tool, t, note)
                    .into_any_element(),
            );
        }
        _ => {}
    }
    Some(match &opt.kind {
        // words of the user's: a tool's own panel shows them (an Import's)
        OptKind::Text => return None,
        // greyed, "Not built yet", until it does something
        OptKind::Switch {
            tip, built: false, ..
        } => crate::controls::not_built_row(opt.id, t, opt.label.text(), tip.text())
            .into_any_element(),
        OptKind::Switch { tip, key, .. } => {
            let tip = match key {
                Some(k) => tip_with_key(tip.text(), app.key_label(k)),
                None => (*tip).text().to_owned(),
            };
            let on = c.is_on(o, opt.id);
            option_switch(state, t, opt.id, opt.label.text(), tip, on, opt.id).into_any_element()
        }
        OptKind::OneOf { listed: true, .. } => listed(state, c, o, opt, t).into_any_element(),
        // many to choose from, all in sight (a hole's sizes): rows of four
        OptKind::OneOf { choices, .. } if choices.len() > ROW => {
            let chosen = c.chosen(o, opt.id).unwrap_or_default();
            let chosen = choices
                .iter()
                .map(|ch| ch.id)
                .find(|id| *id == chosen)
                .unwrap_or_default();
            let word = opt.id;
            let mut rows = div().flex().flex_col().gap(crate::kit::dense(4.));
            for (r, chunk) in choices.chunks(4).enumerate() {
                let id = ROW_IDS[r.min(ROW_IDS.len() - 1)];
                let segments = chunk
                    .iter()
                    .map(|ch| {
                        let seg = Segment::new(ch.id, ch.label.text()).tip(ch.tip.text());
                        if ch.built { seg } else { seg.not_built() }
                    })
                    .collect();
                rows = rows.child(choice(state, t, id, segments, &chosen, move |v, s| {
                    s.run("feature.option", serde_json::json!({ word: v }));
                }));
            }
            rows.into_any_element()
        }
        OptKind::OneOf {
            choices, undecided, ..
        } => {
            // the choice's own id, 'static, not the options' copy of it;
            // undecided, none lit and its note under it (a fill's edges
            // meeting each their own way)
            let decided = c.chosen(o, opt.id);
            let now = decided.unwrap_or_default();
            let chosen = choices
                .iter()
                .map(|ch| ch.id)
                .find(|id| *id == now)
                .unwrap_or_default();
            let word = opt.id;
            let row = choice(
                state,
                t,
                opt.id,
                choices
                    .iter()
                    .map(|ch| {
                        let mut seg = Segment::new(ch.id, ch.label.text()).tip(ch.tip.text());
                        if let Some(k) = ch.key {
                            seg = seg.keyed(app.key_label(k));
                        }
                        if !ch.built {
                            seg = seg.not_built();
                        }
                        seg
                    })
                    .collect(),
                &chosen,
                move |v, s| {
                    s.run("feature.option", serde_json::json!({ word: v }));
                },
            );
            div()
                .flex()
                .flex_col()
                .children(opt.labelled.then(|| {
                    div()
                        .px(crate::kit::dense(4.))
                        .pb(crate::kit::dense(4.))
                        .text_size(px(11.5))
                        .text_color(crate::kit::c(t.ui.text_muted))
                        .child(opt.label.text())
                }))
                .child(row)
                .children((decided.is_none() && !undecided.is_empty()).then(|| {
                    div()
                        .mt(crate::kit::dense(6.))
                        .text_size(px(11.5))
                        .text_color(crate::kit::c(t.ui.text_muted))
                        .child(undecided.text())
                }))
                .into_any_element()
        }
    })
}

/// The most choices a row of segments holds before they wrap, four to a
/// row (a hole's twelve sizes in three rows, as they were drawn).
const ROW: usize = 6;

/// The ids of a choice's rows of segments.
const ROW_IDS: [&str; 4] = [
    "choice-row-0",
    "choice-row-1",
    "choice-row-2",
    "choice-row-3",
];

/// A choice of many as a drop-down (an extrude's ends): the one chosen
/// and a chevron; a click opens the list under it.
fn listed(
    state: &Entity<AppState>,
    contract: &'static Tool,
    o: &Options,
    opt: &'static Opt,
    t: &Theme,
) -> impl IntoElement {
    let chosen = contract.chosen(o, opt.id).unwrap_or_default();
    let ch = match &opt.kind {
        OptKind::OneOf { choices, .. } => choices.iter().find(|x| x.id == chosen),
        OptKind::Switch { .. } | OptKind::Text => None,
    };
    let (label, tip) = ch.map_or(("", ""), |x| (x.label.text(), x.tip.text()));
    let st = state.clone();
    let theme = t.clone();
    // where the button is as laid out: the list opens under it, not where
    // it was clicked
    let bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>> =
        Default::default();
    let probe = {
        let bounds = bounds.clone();
        gpui::canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    };
    div()
        .id(opt.id)
        .relative()
        .child(probe)
        .h(crate::kit::dense(26.))
        .px(crate::kit::dense(8.))
        .flex()
        .items_center()
        .gap(crate::kit::dense(6.))
        .rounded(crate::kit::radius(6.))
        .bg(crate::kit::c(t.ui.bg_base))
        .border_1()
        .border_color(crate::kit::c(t.ui.border))
        .hover(move |s| s.border_color(crate::kit::c(theme.ui.border_strong)))
        .text_size(px(12.))
        .text_color(crate::kit::c(t.ui.text_strong))
        .cursor_pointer()
        .child(div().flex_1().min_w_0().truncate().child(label))
        .child(ic("chevron-down", 12., t.ui.text_muted))
        .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
            cx.stop_propagation();
            let at = match bounds.get() {
                Some(b) => (
                    f32::from(b.origin.x),
                    f32::from(b.origin.y + b.size.height) + 2.0,
                ),
                None => (f32::from(ev.position.x), f32::from(ev.position.y)),
            };
            st.update(cx, |s, cx| {
                s.open_choice_menu(opt, at);
                cx.notify();
            });
        })
        .tooltip({
            let t = t.clone();
            move |_, cx| Tooltip::view(tip, None, &t, cx)
        })
        .named(move || format!("option/{}", opt.id))
}

/// The keys card's line for typing the main value, by what it is.
fn type_line(p: &cad_tools::Param) -> &'static str {
    use cad_tools::ParamKind;
    // the label in English names the value, whatever language shows
    match (p.kind, p.label.english()) {
        (ParamKind::Angle, _) => words::TYPE_AN_ANGLE.text(),
        (ParamKind::Count, _) => words::TYPE_HOW_MANY.text(),
        (ParamKind::Factor, _) => words::TYPE_A_FACTOR.text(),
        (_, "Radius") => words::TYPE_A_RADIUS.text(),
        (_, "Size") => words::TYPE_A_SIZE.text(),
        (_, "Offset") => words::TYPE_AN_OFFSET.text(),
        (_, "Depth") => words::TYPE_A_DEPTH.text(),
        (_, "Thickness") => words::TYPE_A_THICKNESS.text(),
        (_, "Spacing") => words::TYPE_A_SPACING.text(),
        _ => words::TYPE_A_DISTANCE.text(),
    }
}

/// Its keys card: OK and Cancel, what a click does in the box clicks go
/// into, a value typed, the options' keys from the keymap in the
/// contract's order, its actions', Tab to the next box.
fn keys(app: &AppState, tool: &FeatureTool, on: &OnContract, o: &Options) -> Keys {
    let c = on.tool;
    // a dimension typed in the view: the keys are its own
    if app.active().is_some_and(|d| d.pane_typing().is_some()) {
        return vec![
            (words::APPLY.text(), typed("\u{21b5}")),
            (words::LEAVE_AS_IT_WAS.text(), typed(words::ESC.text())),
        ];
    }
    let mut keys = finish_keys(app);
    if tool.dimensions {
        keys.push((
            words::EDIT_A_DIMENSION.text(),
            typed(words::DOUBLE_CLICK.text()),
        ));
    }
    if let Some(i) = on.active_now(o).filter(|i| !i.click.is_empty()) {
        keys.push((i.click.text(), typed(words::CLICK.text())));
        if i.chains {
            keys.push((
                words::TAKE_THE_WHOLE_RUN.text(),
                typed(if cfg!(target_os = "macos") {
                    words::CLICK_2.text()
                } else {
                    words::ALT_CLICK.text()
                }),
            ));
        }
    }
    if let Some(main) = c.params_now(o).find(|p| p.main)
        && tool.has_main()
    {
        keys.push((type_line(main), typed("0\u{2013}9")));
    }
    // what its value does beyond its contract's (a fillet dragged in)
    for (label, key) in crate::tool_bind::more_keys(tool) {
        keys.push((label, typed(key)));
    }
    for opt in c.options_now(o) {
        match (&opt.kind, opt.id) {
            (_, "operation") => keys.push((
                words::ADD_CUT.text(),
                app.option_keys(ToolOption::Add, ToolOption::Cut),
            )),
            (_, "result") => keys.push((
                words::SOLID_SURFACE.text(),
                app.option_key(ToolOption::Surface),
            )),
            // Add and Cut by their keys, whatever the option (Thicken's)
            (OptKind::OneOf { choices, .. }, _)
                if choices
                    .iter()
                    .filter_map(|ch| ch.key)
                    .eq([ToolOption::Add.command(), ToolOption::Cut.command()]) =>
            {
                keys.push((
                    words::ADD_CUT.text(),
                    app.option_keys(ToolOption::Add, ToolOption::Cut),
                ))
            }
            // one of two, one keyed (a knit's Solid / Surface, a hole's
            // Through All)
            (OptKind::OneOf { choices, .. }, _)
                if choices.len() == 2 && choices[1].key.is_some() =>
            {
                let label: &'static str =
                    match (choices[0].label.english(), choices[1].label.english()) {
                        ("Solid", "Surface") => words::SOLID_SURFACE.text(),
                        _ => choices[1].label.text(),
                    };
                keys.push((label, choices[1].key.and_then(|k| app.key_label(k))));
            }
            // stepped by keys (a hole's size, smaller and larger)
            (
                OptKind::OneOf {
                    steps: Some((back, on)),
                    ..
                },
                _,
            ) => {
                let both = match (app.key_label(back), app.key_label(on)) {
                    (Some(a), Some(b)) => Some(format!("{a} / {b}")),
                    (a, b) => a.or(b),
                };
                keys.push((words::SMALLER_LARGER.text(), both));
            }
            // each choice with a key of its own (an extrude's ends, a
            // revolve's Mid Plane and Two Directions)
            (OptKind::OneOf { choices, .. }, _) => {
                for ch in choices.iter() {
                    if let Some(k) = ch.key {
                        keys.push((ch.label.text(), app.key_label(k)));
                    }
                }
            }
            (OptKind::Switch { key: Some(k), .. }, _) => {
                keys.push((opt.label.text(), app.key_label(k)))
            }
            _ => {}
        }
    }
    // Freeform's way along the part's axis
    if app.command_context().free_direction {
        let k: Vec<String> = [
            "feature.direction_x",
            "feature.direction_y",
            "feature.direction_z",
        ]
        .iter()
        .filter_map(|id| app.key_label(id))
        .collect();
        if !k.is_empty() {
            keys.push((words::ALONG_X_Y_Z.text(), Some(k.join(" "))));
        }
    }
    for s in c.sections.iter().filter(|s| c.all_hold(o, s.only)) {
        for item in s.items {
            if let Item::Action(a) = item {
                let key = if a.command == ToolOption::Reverse.command() {
                    Some(app.reverse_keys())
                } else {
                    app.key_label(a.command)
                };
                keys.push((a.label.text(), key));
            }
        }
    }
    // R turning its value where no button says so (Thicken's side)
    if crate::tool_bind::reversed_by_key(tool) {
        keys.push((words::REVERSE.text(), Some(app.reverse_keys())));
    }
    // Move/Copy's and Scale's Orientation, Pivot and the pointer's drive
    if c.options_now(o).any(|opt| opt.id == "orientation") {
        keys.push((
            words::ORIENTATION.text(),
            app.key_label("transform.orientation"),
        ));
    }
    if c.inputs_now(o).any(|i| i.id == "centre") || c.id == "feature.scale" {
        keys.push((
            words::PLACE_PIVOT.text(),
            app.key_label("transform.place_pivot"),
        ));
    }
    keys.extend(app.drive_keys());
    if c.inputs_now(o).nth(1).is_some() {
        keys.push((words::NEXT_BOX.text(), typed(words::TAB.text())));
    }
    keys
}
