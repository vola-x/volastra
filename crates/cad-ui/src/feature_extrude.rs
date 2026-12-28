//! Extrude's ends past a distance, Direction 2, draft and a thin wall
//! (its end conditions). GPUI-free: what the tool holds besides
//! its distance, what each option does to it, the values it types, the
//! boxes clicks go into, and the spec it builds. The panel is the one
//! tool panel's (`tool_panel`), the handles the shared gizmos'.
//!
//! The tool's `value` stays its main value, signed the way Direction 1
//! goes: Blind's and Mid Plane's distance, Offset From Surface's offset;
//! for the ends that stop at something (Through All, Up To Next, Up To
//! Vertex, Up To Surface, Up To Body) only its sign is read, the way it
//! goes. Typing a distance or dragging the dot makes such an end Blind
//! there; under Offset From Surface the dot drags the offset.

use crate::feature_edit::{End, FeatureTool, ToolKind};
use crate::feature_ops::Field;
use crate::tool_words::ThinSide;
use cad_protocol::methods::feature::ElementRef;
use cad_sketch::tools::FieldKind;
use cad_words::ui::feature_extrude as words;
use glam::DVec3;

/// A draft switched on leans this many degrees.
pub const DRAFT: f64 = 5.0;
/// A thin wall switched on is this thick, mm.
pub const THICKNESS: f64 = 2.0;
/// Offset From Surface chosen first stops this far short, mm.
pub const OFFSET: f64 = 5.0;

/// Which of an extrude's pick boxes clicks in the view go into
/// (`feature.option {"pick": word}`, Tab to the next).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pick {
    /// Its regions, sketch or face.
    #[default]
    Profile,
    /// What Direction 1 ends at.
    End,
    /// What Direction 2 ends at.
    End2,
}

impl Pick {
    pub fn word(self) -> &'static str {
        match self {
            Pick::Profile => "profile",
            Pick::End => "end",
            Pick::End2 => "end2",
        }
    }

    pub fn parse(word: &str) -> Option<Pick> {
        [Pick::Profile, Pick::End, Pick::End2]
            .into_iter()
            .find(|p| p.word() == word)
    }
}

/// What a solid extrude makes: its regions filled, or a wall along its
/// curves (the Result row's Solid | Thin | Surface).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Solid,
    Thin,
    Surface,
}

impl Made {
    pub fn word(self) -> &'static str {
        match self {
            Made::Solid => "solid",
            Made::Thin => "thin",
            Made::Surface => "surface",
        }
    }

    pub fn parse(word: &str) -> Option<Made> {
        [Made::Solid, Made::Thin, Made::Surface]
            .into_iter()
            .find(|m| m.word() == word)
    }
}

/// Direction 2, while it is on: its own end (never Mid Plane), distance
/// or offset, what it ends at and draft.
#[derive(Clone, Debug, PartialEq)]
pub struct Second {
    pub end: End,
    /// Blind's distance, mm, the other way.
    pub distance: f64,
    /// Offset From Surface's, mm.
    pub offset: f64,
    pub past: bool,
    pub end_ref: Option<ElementRef>,
    /// Its draft's angle, degrees, when on.
    pub draft: Option<f64>,
    pub draft_outward: bool,
}

impl Second {
    /// Direction 2 as it starts: Blind, as far as Direction 1 goes
    /// (`set_second`), else this.
    pub fn blind() -> Self {
        Second {
            end: End::Blind,
            distance: 10.0,
            offset: OFFSET,
            past: false,
            end_ref: None,
            draft: None,
            draft_outward: false,
        }
    }
}

/// Where an extrude starts: its profile's plane, a plane
/// offset from it (`Extrude::start_offset`), or the plane in its Start
/// plane box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    #[default]
    Sketch,
    Offset,
    Plane,
}

impl Start {
    pub fn word(self) -> &'static str {
        match self {
            Start::Sketch => "sketch",
            Start::Offset => "offset",
            Start::Plane => "plane",
        }
    }

    pub fn parse(word: &str) -> Option<Start> {
        Some(match word {
            "sketch" => Start::Sketch,
            "offset" => Start::Offset,
            "plane" => Start::Plane,
            _ => return None,
        })
    }
}

/// The offset Start's Offset begins at, mm.
pub const START_OFFSET: f64 = 5.0;

/// An extrude's state besides its distance, way, profile and operation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extrude {
    /// Where it starts, and Offset's distance, signed.
    pub start: Start,
    pub start_offset: f64,
    /// What Direction 1 ends at (`End::takes_pick`): a vertex or a
    /// sketch's point, a face or a plane, a body (its object, no element).
    pub end_ref: Option<ElementRef>,
    /// Offset From Surface: past the face rather than short of it.
    pub past: bool,
    /// Flip side to cut: a cut takes what is outside the profile.
    pub flip: bool,
    /// The distance the value had before Offset From Surface took it for
    /// the offset, and the offset it had before another end took it back.
    pub kept_distance: Option<f64>,
    pub kept_offset: Option<f64>,
    /// Direction 1's draft's angle, degrees, when on.
    pub draft: Option<f64>,
    pub draft_outward: bool,
    pub second: Option<Second>,
    /// The box clicks go into.
    pub pick: Pick,
    /// How far it reaches each way as last built (`FeatureResult::reach`).
    pub reach: Vec<f64>,
    /// The curves (and the direction) its arrow was last placed from, while
    /// its profile is curves: the arrow is placed again when they change,
    /// and is otherwise where the engine last put it (`built`).
    pub placed_from: Option<Vec<String>>,
    /// Its profile's normal where its arrow was last placed: what a Plane
    /// start moves the arrow along to (`built`).
    pub profile_normal: Option<glam::DVec3>,
}

/// What a value of the panel is, besides the main one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Main,
    StartOffset,
    Thickness,
    Draft,
    Second,
    Draft2,
}

/// The values the panel shows and the keyboard types, in its order: the
/// main one (Distance or Offset, its end's name where it has none), a
/// thin wall's thickness, Direction 1's draft, Direction 2's distance or
/// offset and its draft.
fn slots(tool: &FeatureTool) -> Vec<(Slot, Field)> {
    let e = &tool.extrude;
    let length = |label, value, path| Field {
        label,
        value,
        kind: FieldKind::Length,
        whole: false,
        path: Some(path),
    };
    let angle = |value, path| Field {
        label: words::ANGLE.text(),
        value,
        kind: FieldKind::Angle,
        whole: false,
        path: Some(path),
    };
    let mut out = vec![(
        Slot::Main,
        match tool.end {
            End::OffsetFromSurface => length(words::OFFSET.text(), tool.value, "offset"),
            _ => length(words::DISTANCE.text(), tool.value, "distance"),
        },
    )];
    if e.start == Start::Offset {
        out.push((
            Slot::StartOffset,
            length(words::OFFSET.text(), e.start_offset, "start_offset"),
        ));
    }
    if let Some((t, _)) = tool.thin.filter(|_| !tool.surface) {
        out.push((
            Slot::Thickness,
            length(words::THICKNESS.text(), t, "thickness"),
        ));
    }
    if let Some(a) = e.draft {
        out.push((Slot::Draft, angle(a, "draft")));
    }
    if let Some(s) = &e.second {
        match s.end {
            End::Blind => out.push((
                Slot::Second,
                length(words::DISTANCE.text(), s.distance, "second"),
            )),
            End::OffsetFromSurface => out.push((
                Slot::Second,
                length(words::OFFSET.text(), s.offset, "second_offset"),
            )),
            _ => {}
        }
        if let Some(a) = s.draft {
            out.push((Slot::Draft2, angle(a, "draft2")));
        }
    }
    out
}

/// The extrude's values (`feature_ops::fields`), its main one first.
pub fn fields(tool: &FeatureTool) -> Vec<Field> {
    slots(tool).into_iter().map(|(_, f)| f).collect()
}

/// Where the value of field `index` is, by what it is: `None` for the
/// main one and for none.
pub fn field_index(tool: &FeatureTool, which: &str) -> Option<usize> {
    let want = match which {
        "start_offset" => Slot::StartOffset,
        "thickness" => Slot::Thickness,
        "draft" => Slot::Draft,
        "second" => Slot::Second,
        "draft2" => Slot::Draft2,
        _ => return None,
    };
    slots(tool).iter().position(|(s, _)| *s == want)
}

/// A typed value for field `index` > 0 (`feature_ops::set_field`).
pub fn set_field(tool: &mut FeatureTool, index: usize, value: f64) -> Result<(), cad_words::Text> {
    let Some((slot, _)) = slots(tool).into_iter().nth(index) else {
        return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into());
    };
    let e = &mut tool.extrude;
    match slot {
        Slot::Main => return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
        // either side of the profile's plane
        Slot::StartOffset => e.start_offset = value,
        Slot::Thickness => {
            if value.abs() < 1e-6 {
                return Err(words::TYPE_HOW_THICK_THE_WALL_IS.into());
            }
            if let Some((t, _)) = &mut tool.thin {
                *t = value.abs();
            }
        }
        Slot::Draft | Slot::Draft2 => {
            let a = value.abs();
            if a >= 89.0 {
                return Err(words::A_DRAFT_LEANS_LESS_THAN_89.into());
            }
            if slot == Slot::Draft {
                e.draft = Some(a);
            } else if let Some(s) = &mut e.second {
                s.draft = Some(a);
            }
        }
        Slot::Second => {
            let Some(s) = &mut e.second else {
                return Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into());
            };
            if s.end == End::OffsetFromSurface {
                s.offset = value.abs();
            } else {
                if value.abs() < 1e-6 {
                    return Err(words::TYPE_HOW_FAR_DIRECTION_2_GOES.into());
                }
                s.distance = value.abs();
            }
        }
    }
    Ok(())
}

/// The main value's param in the call: Offset From Surface's offset, else
/// the distance.
pub fn main_path(tool: &FeatureTool) -> &'static str {
    if tool.end == End::OffsetFromSurface {
        "offset"
    } else {
        "distance"
    }
}

// --------------------------------------------------------- the options

/// The end Direction 1 now has (the drop-down, T, M, N): what the value
/// means follows it (Offset From Surface's offset and the distance kept
/// apart); Mid Plane has no Direction 2; an end that stops at something
/// takes the clicks until it has it.
pub fn choose_end(tool: &mut FeatureTool, end: End) {
    if tool.kind != ToolKind::Extrude || tool.end == end {
        return;
    }
    let way = if tool.value < 0.0 { -1.0 } else { 1.0 };
    let was = tool.end;
    let e = &mut tool.extrude;
    if was == End::OffsetFromSurface {
        e.kept_offset = Some(tool.value.abs());
        tool.value = way * e.kept_distance.take().unwrap_or(10.0);
    } else if end == End::OffsetFromSurface {
        e.kept_distance = Some(tool.value.abs());
        tool.value = way * e.kept_offset.unwrap_or(OFFSET);
    }
    // what it stopped at stays where the new end takes the same: a face
    // for Up To Surface and Offset From Surface
    let face = |x: End| matches!(x, End::UpToSurface | End::OffsetFromSurface);
    if !(face(was) && face(end)) {
        e.end_ref = None;
    }
    if end == End::MidPlane {
        e.second = None;
        if e.pick == Pick::End2 {
            e.pick = Pick::Profile;
        }
    }
    e.pick = if end.takes_pick() && e.end_ref.is_none() {
        Pick::End
    } else if e.pick == Pick::End && !end.takes_pick() {
        Pick::Profile
    } else {
        e.pick
    };
    tool.end = end;
    tool.error = None;
    tool.rebuild();
}

/// Where it starts (the Start section's choice): Offset begins
/// `START_OFFSET` from the profile's plane, or where it was; Plane waits
/// for its plane, its box taking the clicks (the contract's).
pub fn set_start(tool: &mut FeatureTool, start: Start) {
    let e = &mut tool.extrude;
    if tool.kind != ToolKind::Extrude || e.start == start {
        return;
    }
    if start == Start::Offset && e.start_offset == 0.0 {
        e.start_offset = START_OFFSET;
    }
    e.start = start;
    tool.error = None;
    tool.rebuild();
}

/// Direction 2's end (its own drop-down; never Mid Plane).
pub fn choose_end2(tool: &mut FeatureTool, end: End) {
    let Some(s) = tool.extrude.second.as_mut() else {
        return;
    };
    if end == End::MidPlane || s.end == end {
        return;
    }
    let face = |x: End| matches!(x, End::UpToSurface | End::OffsetFromSurface);
    if !(face(s.end) && face(end)) {
        s.end_ref = None;
    }
    s.end = end;
    let wants = end.takes_pick() && s.end_ref.is_none();
    if wants {
        tool.extrude.pick = Pick::End2;
    } else if tool.extrude.pick == Pick::End2 && !end.takes_pick() {
        tool.extrude.pick = Pick::Profile;
    }
    tool.error = None;
    tool.rebuild();
}

/// Direction 2 on (D) or off: on, it goes as far as Direction 1 does,
/// Blind; Mid Plane has none.
pub fn set_second(tool: &mut FeatureTool, on: bool) {
    if tool.kind != ToolKind::Extrude || tool.extrude.second.is_some() == on {
        return;
    }
    if on && tool.end == End::MidPlane {
        tool.error = Some(words::MID_PLANE_GOES_BOTH_WAYS_IT.into());
        return;
    }
    // the value is the distance it had but under Offset From Surface
    let distance = match tool.end {
        End::OffsetFromSurface => tool.extrude.kept_distance.unwrap_or(10.0),
        _ => tool.value.abs(),
    }
    .max(1e-3);
    tool.extrude.second = on.then_some(Second {
        end: End::Blind,
        distance,
        offset: OFFSET,
        past: false,
        end_ref: None,
        draft: None,
        draft_outward: false,
    });
    if !on && tool.extrude.pick == Pick::End2 {
        tool.extrude.pick = Pick::Profile;
    }
    tool.error = None;
    tool.rebuild();
}

/// A draft on or off, Direction 1's or 2's: on, it leans `DRAFT`°.
pub fn set_draft(tool: &mut FeatureTool, second: bool, on: bool) {
    let e = &mut tool.extrude;
    let slot = if second {
        match e.second.as_mut() {
            Some(s) => &mut s.draft,
            None => return,
        }
    } else {
        &mut e.draft
    };
    if slot.is_some() == on {
        return;
    }
    *slot = on.then_some(DRAFT);
    tool.rebuild();
}

/// Draft outward, Direction 1's or 2's.
pub fn set_draft_outward(tool: &mut FeatureTool, second: bool, on: bool) {
    let e = &mut tool.extrude;
    let slot = if second {
        match e.second.as_mut() {
            Some(s) => &mut s.draft_outward,
            None => return,
        }
    } else {
        &mut e.draft_outward
    };
    if *slot == on {
        return;
    }
    *slot = on;
    tool.rebuild();
}

/// Offset From Surface's Short of It | Past It, Direction 1's or 2's.
pub fn set_past(tool: &mut FeatureTool, second: bool, on: bool) {
    let e = &mut tool.extrude;
    let slot = if second {
        match e.second.as_mut() {
            Some(s) => &mut s.past,
            None => return,
        }
    } else {
        &mut e.past
    };
    if *slot == on {
        return;
    }
    *slot = on;
    tool.rebuild();
}

/// Flip side to cut: a cut takes what is outside the
/// profile, built again.
pub fn set_flip(tool: &mut FeatureTool, on: bool) {
    if tool.extrude.flip == on {
        return;
    }
    tool.extrude.flip = on;
    tool.rebuild();
}

/// What it makes: Solid, Thin (a wall `THICKNESS` thick, Outside) or
/// Surface (U).
/// Extrude's, and Revolve's, Sweep's and Loft's; Sweep's
/// and Loft's value is then the wall's thickness (`thin_is_value`).
pub fn set_made(tool: &mut FeatureTool, made: Made) {
    if !tool.takes_thin() {
        return;
    }
    match made {
        // already a surface whose last build failed (a Thin refused): built
        // again as the surface it is
        Made::Surface if tool.surface && tool.error.is_some() => {
            tool.thin = None;
            tool.error = None;
            tool.rebuild();
        }
        Made::Surface => {
            tool.set_surface(true);
        }
        // a loft through curves makes a surface only: Solid and Thin
        // are refused saying why, nothing sent, the surface kept as built
        // (a Thin went out, failed, and the tool
        // could not get back)
        Made::Solid | Made::Thin if tool.surface_only() => {
            tool.thin = None;
            tool.surface = true;
            tool.error = Some(SURFACE_ONLY.into());
        }
        Made::Solid | Made::Thin => {
            let thin = made == Made::Thin;
            let changed = tool.thin.is_some() != thin;
            if changed {
                tool.thin = thin.then_some((THICKNESS, ThinSide::Outside));
                if thin && tool.value_is_thickness() {
                    tool.value = THICKNESS;
                }
            }
            if tool.surface {
                tool.set_surface(false);
            } else if changed {
                tool.error = None;
                tool.rebuild();
            }
        }
    }
}

/// Why a loft through curves (a sketch's, a 3D sketch's, model edges) takes
/// no Solid or Thin.
pub const SURFACE_ONLY: cad_words::Msg = words::A_LOFT_THROUGH_CURVES_MAKES_A;

/// What it makes now.
pub fn made(tool: &FeatureTool) -> Made {
    if tool.surface {
        Made::Surface
    } else if tool.thin.is_some() {
        Made::Thin
    } else {
        Made::Solid
    }
}

/// Which side of the profile the wall grows.
pub fn set_thin_side(tool: &mut FeatureTool, side: ThinSide) {
    if let Some((_, s)) = &mut tool.thin
        && *s != side
    {
        *s = side;
        tool.rebuild();
    }
}

/// The box clicks go into (a click on a box, Tab).
pub fn set_pick(tool: &mut FeatureTool, pick: Pick) {
    let takes = match pick {
        Pick::Profile => true,
        Pick::End => tool.end.takes_pick(),
        Pick::End2 => tool
            .extrude
            .second
            .as_ref()
            .is_some_and(|s| s.end.takes_pick()),
    };
    if takes {
        tool.extrude.pick = pick;
    }
}

/// Tab: the next box that takes clicks, round; `false` with one box.
pub fn tab(tool: &mut FeatureTool) -> bool {
    let mut boxes = vec![Pick::Profile];
    if tool.end.takes_pick() {
        boxes.push(Pick::End);
    }
    if tool
        .extrude
        .second
        .as_ref()
        .is_some_and(|s| s.end.takes_pick())
    {
        boxes.push(Pick::End2);
    }
    if boxes.len() < 2 {
        return false;
    }
    let at = boxes
        .iter()
        .position(|p| *p == tool.extrude.pick)
        .unwrap_or(0);
    tool.extrude.pick = boxes[(at + 1) % boxes.len()];
    true
}

/// What its end box (Direction 1's, or 2's) takes, in a word for a
/// refusal: a vertex, a face or a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    Vertex,
    Face,
    Body,
}

/// What the box clicks go into takes now, if it is an end's.
pub fn takes(tool: &FeatureTool) -> Option<Takes> {
    let end = match tool.extrude.pick {
        Pick::Profile => return None,
        Pick::End => tool.end,
        Pick::End2 => tool.extrude.second.as_ref()?.end,
    };
    match end {
        End::UpToVertex => Some(Takes::Vertex),
        End::UpToSurface | End::OffsetFromSurface => Some(Takes::Face),
        End::UpToBody => Some(Takes::Body),
        _ => None,
    }
}

/// What a click picked for the end box clicks go into, its reference
/// as the spec names it; a second replaces the first (it takes one).
pub fn set_end_ref(tool: &mut FeatureTool, r: ElementRef) {
    let slot = match tool.extrude.pick {
        Pick::Profile => return,
        Pick::End => &mut tool.extrude.end_ref,
        Pick::End2 => match tool.extrude.second.as_mut() {
            Some(s) => &mut s.end_ref,
            None => return,
        },
    };
    if slot.as_ref() == Some(&r) {
        return;
    }
    *slot = Some(r);
    tool.error = None;
    tool.rebuild();
}

/// The × on an end's box: what it ended at goes, and the box takes the
/// clicks.
pub fn clear_end_ref(tool: &mut FeatureTool, second: bool) {
    if second {
        let Some(s) = tool.extrude.second.as_mut() else {
            return;
        };
        s.end_ref = None;
        tool.extrude.pick = Pick::End2;
    } else {
        tool.extrude.end_ref = None;
        tool.extrude.pick = Pick::End;
    }
    tool.rebuild();
}

/// Waiting for what an end stops at: the end's box says what to
/// click.
pub fn waiting_for(tool: &FeatureTool) -> Option<cad_words::Msg> {
    if tool.end.takes_pick() && tool.extrude.end_ref.is_none() {
        return Some(match tool.end {
            End::UpToVertex => words::CLICK_A_VERTEX_OR_A_SKETCH,
            End::UpToBody => words::CLICK_THE_BODY_IT_ENDS_AT,
            End::OffsetFromSurface if tool.extrude.past => words::CLICK_THE_FACE_TO_GO_PAST,
            End::OffsetFromSurface => words::CLICK_THE_FACE_TO_STOP_SHORT,
            _ => words::CLICK_A_FACE_A_PLANE_OR,
        });
    }
    let s = tool.extrude.second.as_ref()?;
    if tool.end == End::MidPlane || !s.end.takes_pick() || s.end_ref.is_some() {
        return None;
    }
    Some(match s.end {
        End::UpToVertex => words::CLICK_A_VERTEX_OR_A_SKETCH_2,
        End::UpToBody => words::CLICK_THE_BODY_DIRECTION_2_ENDS,
        End::OffsetFromSurface => words::CLICK_THE_FACE_DIRECTION_2_IS,
        _ => words::CLICK_A_FACE_A_PLANE_OR_2,
    })
}

/// The status bar's line while an end's box takes the clicks: what to
/// click, and Tab to the regions.
pub fn hint(tool: &FeatureTool) -> Option<String> {
    let what = match takes(tool)? {
        Takes::Vertex => words::CLICK_THE_VERTEX_OR_POINT_IT.text(),
        Takes::Face if tool.extrude.pick == Pick::End2 => {
            words::CLICK_THE_FACE_DIRECTION_2_ENDS.text()
        }
        Takes::Face => words::CLICK_THE_FACE_IT_ENDS_AT.text(),
        Takes::Body if tool.extrude.pick == Pick::End2 => {
            words::CLICK_THE_BODY_DIRECTION_2_ENDS_2.text()
        }
        Takes::Body => words::CLICK_THE_BODY_IT_ENDS_AT_2.text(),
    };
    Some(
        words::result_name_what_or_tab_to(
            // the message's choice
            if tool.sketch().is_some() {
                "regions"
            } else {
                "profile"
            },
            &tool.result_name(),
            &what,
        )
        .to_string(),
    )
}

/// What a running extrude no longer has (`FeatureTool::forget`): what an
/// end stopped at, gone from the part before it. `true` if it was one.
pub fn forget(tool: &mut FeatureTool, r: &ElementRef) -> bool {
    let mut hit = false;
    if tool.extrude.end_ref.as_ref() == Some(r) {
        tool.extrude.end_ref = None;
        hit = true;
    }
    if let Some(s) = tool.extrude.second.as_mut()
        && s.end_ref.as_ref() == Some(r)
    {
        s.end_ref = None;
        hit = true;
    }
    hit
}

// ------------------------------------------------------------- the dots

/// How far the main dot is along the arrow: Blind's distance, half Mid
/// Plane's, where an end at something is as last built (its value's way),
/// Through All's value as before.
pub fn reach(tool: &FeatureTool) -> f64 {
    let way = if tool.value < 0.0 { -1.0 } else { 1.0 };
    match tool.end {
        End::Blind | End::ThroughAll => tool.value,
        End::MidPlane => tool.value / 2.0,
        _ => match tool.extrude.reach.first() {
            Some(r) if !tool.waiting() => way * r,
            _ => tool.value,
        },
    }
}

/// Where Direction 2's dot is along the arrow's line (the other way):
/// its distance, or where its end is as last built.
pub fn reach2(tool: &FeatureTool) -> Option<f64> {
    let s = tool.extrude.second.as_ref()?;
    if tool.end == End::MidPlane {
        return None;
    }
    Some(match s.end {
        End::Blind => s.distance,
        _ => tool.extrude.reach.get(1).copied().unwrap_or(s.distance),
    })
}

/// The main dot dragged to `v` along the arrow (signed, as `reach`):
/// Offset From Surface's offset follows it (the dot is the end, the face
/// stays: nearer the profile, the offset grows); an end at something
/// becomes Blind there.
pub fn dragged(tool: &mut FeatureTool, v: f64) -> f64 {
    match tool.end {
        End::OffsetFromSurface => {
            let built = tool.extrude.reach.first().copied().unwrap_or(v.abs());
            let offset = tool.value.abs();
            let moved = v.abs() - built;
            let next = if tool.extrude.past {
                offset + moved
            } else {
                offset - moved
            };
            let way = if tool.value < 0.0 { -1.0 } else { 1.0 };
            way * next.max(0.0)
        }
        End::Blind | End::MidPlane => v,
        _ => {
            typed_distance(tool);
            v
        }
    }
}

/// Direction 2's dot dragged to `v` (mm along its way): its distance, an
/// end at something made Blind there; its offset follows it.
pub fn drag_second(tool: &mut FeatureTool, v: f64) {
    let built = tool.extrude.reach.get(1).copied();
    let Some(s) = tool.extrude.second.as_mut() else {
        return;
    };
    let v = v.max(1e-3);
    match s.end {
        End::OffsetFromSurface => {
            let moved = v - built.unwrap_or(v);
            let next = if s.past {
                s.offset + moved
            } else {
                s.offset - moved
            };
            if (next.max(0.0) - s.offset).abs() < 1e-9 {
                return;
            }
            s.offset = next.max(0.0);
        }
        End::Blind => {
            if (s.distance - v).abs() < 1e-9 {
                return;
            }
            s.distance = v;
        }
        _ => {
            s.end = End::Blind;
            s.end_ref = None;
            s.distance = v;
            if tool.extrude.pick == Pick::End2 {
                tool.extrude.pick = Pick::Profile;
            }
        }
    }
    tool.rebuild();
}

/// A distance typed into the main value: an end with no distance of its
/// own becomes Blind (what it stopped at kept, should Esc put it back).
pub fn typed_distance(tool: &mut FeatureTool) {
    tool.end = End::Blind;
    if tool.extrude.pick == Pick::End {
        tool.extrude.pick = Pick::Profile;
    }
}

/// What the main dot's chip and the panel's top value say for an end
/// with no distance of its own: its name.
pub fn named_value(tool: &FeatureTool) -> Option<&'static str> {
    (!tool.end.has_value()).then(|| tool.end.title())
}

/// Direction 2's dot's chip: its distance or offset, else its end's name.
pub fn second_label(tool: &FeatureTool) -> Option<String> {
    let s = tool.extrude.second.as_ref()?;
    Some(match s.end {
        End::Blind => tool
            .units
            .show(s.distance, cad_core::units::Quantity::Length)
            .to_string(),
        End::OffsetFromSurface => tool
            .units
            .show(s.offset, cad_core::units::Quantity::Length)
            .to_string(),
        end => end.title().to_owned(),
    })
}

// ------------------------------------------------- an end picked behind

/// Where what an end stops at lies, as the engine reaches it
/// (`cad-features`' `extrude.rs`, `length_to`): a point it ends level
/// with, a plane taken whole (a reference plane, a flat face), or the box
/// round a curved face or a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndAt {
    Point(DVec3),
    /// A point on it and its normal.
    Plane(DVec3, DVec3),
    /// Its lowest and highest corners.
    Box(DVec3, DVec3),
}

impl EndAt {
    /// How far past the profile at `from` it is the way `way` (unit) goes,
    /// as the engine measures it, less `toward`: an end ahead moved that
    /// much nearer the profile (a plane along its normal, so further along
    /// the way where it leans); `None` for a plane the extrude runs along.
    fn reach(&self, from: DVec3, way: DVec3, toward: f64) -> Option<f64> {
        match *self {
            EndAt::Point(p) => Some((p - from).dot(way)),
            EndAt::Plane(p, n) => {
                let along = way.dot(n);
                (along.abs() >= 1e-9).then(|| (p - from).dot(n) / along - toward / along.abs())
            }
            EndAt::Box(lo, hi) => {
                let far = (way * lo).max(way * hi);
                Some(far.x + far.y + far.z - from.dot(way) - toward)
            }
        }
    }
}

/// Whether an end at `at`, moved `toward` the profile as Offset From
/// Surface moves it (0 for any other end), is behind the profile at `from`
/// the way `way` goes and in front of it the other way: the engine refuses
/// it as it goes and reaches it turned round.
pub fn behind(from: DVec3, way: DVec3, at: &EndAt, toward: f64) -> bool {
    const EPS: f64 = 1e-6;
    // short of an end behind is nearer the profile, so further ahead
    let ahead = at.reach(from, way, -toward);
    matches!(
        (ahead, at.reach(from, -way, toward)),
        (Some(ahead), Some(back)) if ahead <= EPS && back > EPS
    )
}

/// Where an end picked in the view lies, as the view shows it: `pick` as
/// the box takes it (a face standing for its body is the body), `shown`
/// the element clicked by the view's own name for it.
pub fn end_at(
    d: &crate::app_state::OpenDocument,
    pick: &cad_tools::Pick,
    shown: &ElementRef,
) -> Option<EndAt> {
    use cad_tools::Element;
    match pick.element {
        Element::Vertex | Element::SketchPoint { .. } => d.point_of(shown).map(EndAt::Point),
        Element::Plane => {
            let p = d.plane_of(&pick.at.object)?;
            let at = |i: usize| DVec3::from_array(p.frame[i]);
            Some(EndAt::Plane(at(0), at(3)))
        }
        Element::Face(_) => {
            let face = (&shown.object, &shown.element);
            let flat = d.flat_frames(&[face]).into_values().next().flatten();
            match flat {
                Some((c, n)) => Some(EndAt::Plane(c, n)),
                None => d.faces_box(&[face]).map(|(lo, hi)| EndAt::Box(lo, hi)),
            }
        }
        Element::Body => {
            let body = &pick.at.object;
            let names: Vec<&cad_core::ids::ObjectName> = d
                .bodies()
                .iter()
                .filter(|b| &b.id == body || &b.name == body)
                .flat_map(|b| [&b.id, &b.name])
                .collect();
            let faces: Vec<_> = d
                .face_bodies
                .iter()
                .filter(|(_, b)| *b == body || names.contains(b))
                .map(|((o, e), _)| (o, e))
                .collect();
            d.faces_box(&faces).map(|(lo, hi)| EndAt::Box(lo, hi))
        }
        _ => None,
    }
}

/// Whether what was just picked into Direction 1's end box is behind the
/// profile, so the extrude turns round once to reach it: the one way it can go. Only at the pick: R turns it back,
/// and a later change that leaves the end behind fails as before.
/// Direction 2 goes the other way from Direction 1 and has no way of its
/// own to turn.
pub fn turns_to_end(
    d: &crate::app_state::OpenDocument,
    tool: &FeatureTool,
    input: &str,
    pick: &cad_tools::Pick,
    shown: &ElementRef,
) -> bool {
    if tool.kind != ToolKind::Extrude
        || !matches!(input, "end_point" | "end_face" | "end_body")
        || tool.axis == DVec3::ZERO
    {
        return false;
    }
    let way = tool.axis * if tool.value < 0.0 { -1.0 } else { 1.0 };
    // Offset From Surface ends short of its face, toward the profile, or
    // past it: a face just behind can end in front (`offset_surface`)
    let toward = match tool.end {
        End::OffsetFromSurface if tool.extrude.past => -tool.value.abs(),
        End::OffsetFromSurface => tool.value.abs(),
        _ => 0.0,
    };
    end_at(d, pick, shown).is_some_and(|at| behind(tool.anchor, way, &at, toward))
}

/// The kernel built it: how far it reaches each way, and what its ends
/// stop at as it names them (on the part before it, `FeatureResult::refs`:
/// one for each end that stops at something picked, Direction 1's then
/// 2's), kept to send again: a pick named on the preview names nothing
/// once the preview is built again. A reply overtaken by another build
/// (`pending`) is not of the ends it now has.
pub fn built(
    tool: &mut FeatureTool,
    result: &cad_protocol::methods::feature::FeatureResult,
    pending: bool,
) {
    if tool.kind != ToolKind::Extrude {
        return;
    }
    tool.extrude.reach = result.reach.clone();
    // curves picked: the arrow where the engine built from and the way it went (a direction picked,
    // else as the curves lie), which the app only guessed at before it built (the arrow stood at
    // the origin pointing up). Any other profile's arrow stays on what was picked of it (a region's
    // centre, not its whole sketch's): the way a direction picked goes as the engine says it, and a
    // Plane start's height along it, the app placing Sketch and Offset starts itself
    let curves = crate::tool_bind::profile_of_curves(tool);
    let plane_start = tool.extrude.start == Start::Plane;
    let direction = tool
        .contract
        .as_ref()
        .is_some_and(|on| !on.inputs.of("direction").is_empty());
    if !pending
        && (curves || plane_start || direction)
        && let (Some(anchor), Some(axis)) = (result.anchor, result.axis)
    {
        let (anchor, axis) = (
            glam::DVec3::from_array(anchor),
            glam::DVec3::from_array(axis).normalize_or_zero(),
        );
        if axis != glam::DVec3::ZERO {
            if curves {
                tool.anchor = anchor;
            } else if plane_start
                && let Some(n) = tool.extrude.profile_normal
                && axis.dot(n).abs() > 1e-9
            {
                tool.anchor += axis * ((anchor - tool.anchor).dot(n) / axis.dot(n));
            }
            tool.axis = axis;
        }
    }
    if pending || result.refs.is_empty() {
        return;
    }
    let mut refs = result.refs.iter().map(|p| p.element.clone());
    if tool.end.takes_pick()
        && let Some(r) = refs.next()
        && tool.extrude.end_ref.is_some()
    {
        tool.extrude.end_ref = Some(r);
    }
    if tool.end != End::MidPlane
        && let Some(s) = tool.extrude.second.as_mut()
        && s.end.takes_pick()
        && s.end_ref.is_some()
        && let Some(r) = refs.next()
    {
        s.end_ref = Some(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::{Request, Target, ToolOption};
    use cad_core::ids::{ElementName, ObjectName};
    use cad_protocol::methods::feature::{Operation, PickRef, ToolCall};
    use glam::DVec3;

    fn r(o: &str, e: &str) -> ElementRef {
        ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        }
    }

    fn tool() -> FeatureTool {
        let mut t = FeatureTool::start(
            ToolKind::Extrude,
            ObjectName::from("Part"),
            Target::Sketch("Sketch".into(), vec![]),
            10.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        on_contract(&mut t);
        t.take_requests();
        t
    }

    /// The call of its last build request.
    fn last(t: &mut FeatureTool) -> Option<ToolCall> {
        t.take_requests().into_iter().rev().find_map(|q| match q {
            Request::Call { call, .. } => Some(call),
            _ => None,
        })
    }

    /// Input `id`'s picks of a call as references.
    fn picks(c: &ToolCall, id: &str) -> Vec<ElementRef> {
        c.input(id)
            .iter()
            .map(|p| ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            })
            .collect()
    }

    fn chosen<'a>(c: &'a ToolCall, id: &str) -> Option<&'a str> {
        c.chosen(&cad_tools::EXTRUDE, id)
    }

    fn on(c: &ToolCall, id: &str) -> bool {
        c.is_on(&cad_tools::EXTRUDE, id)
    }

    fn built(t: &mut FeatureTool) {
        let mut result: cad_protocol::methods::feature::FeatureResult =
            serde_json::from_value(serde_json::json!({
                "feature": "Extrude",
                "recompute": {"ok": true, "failures": [], "changed": [],
                              "tree": cad_core::document::DocumentState::default()},
                "operation": "add",
                "reach": [20.0]
            }))
            .unwrap();
        result.operation = Some(Operation::Add);
        t.built(&result);
    }

    /// The tool on its contract, as the app starts it, and its inputs and
    /// fields following its options, as the app's flush does.
    fn on_contract(t: &mut FeatureTool) {
        let o = crate::tool_bind::options_of(t);
        let mut on = crate::tool_model::OnContract::new(&cad_tools::EXTRUDE, &o);
        on.inputs.put(
            "profile",
            cad_tools::Pick::whole(cad_tools::Element::Sketch, "Sketch"),
        );
        t.contract = Some(on);
        follow(t);
    }

    fn follow(t: &mut FeatureTool) {
        let o = crate::tool_bind::options_of(t);
        if let Some(on) = t.contract.as_mut() {
            on.follow(&o);
        }
        crate::tool_bind::sync(t);
    }

    /// A face clicked into what an end stops at, as the view routes it.
    fn end_at(t: &mut FeatureTool, face: &str) {
        let o = crate::tool_bind::options_of(t);
        let pick = cad_tools::Pick::new(
            cad_tools::Element::Face(cad_tools::FaceFacts::UNKNOWN),
            "Part",
            face,
        );
        if let Some(on) = t.contract.as_mut() {
            on.toggle(&o, "end_face", pick);
        }
        crate::tool_bind::sync(t);
        t.rebuild();
    }

    #[test]
    fn an_end_that_stops_at_something_waits_for_it_in_its_box() {
        let mut t = tool();
        on_contract(&mut t);
        built(&mut t);
        choose_end(&mut t, End::UpToSurface);
        follow(&mut t);
        assert!(t.waiting());
        assert_eq!(t.extrude.pick, Pick::End);
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select a face, a plane or a surface to end at")
        );
        assert!(
            t.view_takes().looks_for(cad_tools::Kind::Face)
                && t.view_takes().looks_for(cad_tools::Kind::Plane)
                && !t.view_takes().looks_for(cad_tools::Kind::Region)
        );
        assert!(last(&mut t).is_none(), "nothing builds while it waits");
        end_at(&mut t, "Face3");
        assert!(!t.waiting());
        let c = last(&mut t).expect("it builds once picked");
        assert_eq!(chosen(&c, "end"), Some("up_to_surface"));
        assert_eq!(picks(&c, "end_face"), [r("Part", "Face3")]);
        assert!(c.param("distance").unwrap() > 0.0, "not reversed");
        // a second click replaces the face: it takes one
        end_at(&mut t, "Face5");
        assert_eq!(t.extrude.end_ref, Some(r("Part", "Face5")));
        // Tab goes as the panel reads: the direction, last
        // in Direction 1, the bodies it reaches at the
        // foot, the regions, and back
        let active = |t: &FeatureTool| t.contract.as_ref().and_then(|on| on.active);
        assert!(t.tab());
        assert_eq!(active(&t), Some("direction"));
        assert!(t.tab());
        assert_eq!(active(&t), Some("only"));
        assert!(t.tab());
        assert_eq!(active(&t), Some("profile"));
        assert_eq!(t.extrude.pick, Pick::Profile);
        assert!(t.tab());
        assert_eq!(t.extrude.pick, Pick::End);
    }

    #[test]
    fn n_goes_up_to_next_and_again_back_to_blind() {
        let mut t = tool();
        built(&mut t);
        assert!(t.option(ToolOption::UpToNext));
        assert_eq!(t.end, End::UpToNext);
        let c = last(&mut t).expect("it builds");
        assert_eq!(chosen(&c, "end"), Some("up_to_next"));
        assert!(c.param("distance").unwrap() > 0.0, "not reversed");
        built(&mut t);
        // the dot sits where it ends as built, its chip the end's name
        assert_eq!(reach(&t), 20.0);
        assert_eq!(named_value(&t), Some("Up To Next"));
        assert!(t.option(ToolOption::UpToNext));
        assert_eq!(t.end, End::Blind);
        assert_eq!(t.value, 10.0, "the distance it had");
    }

    #[test]
    fn dragging_or_typing_an_up_to_end_makes_it_blind_there() {
        let mut t = tool();
        built(&mut t);
        choose_end(&mut t, End::UpToNext);
        built(&mut t);
        t.take_requests();
        let v = dragged(&mut t, 14.0);
        assert_eq!((t.end, v), (End::Blind, 14.0));
        choose_end(&mut t, End::UpToNext);
        built(&mut t);
        t.type_char('8');
        t.tab();
        assert_eq!(t.end, End::Blind);
        let c = last(&mut t).expect("it builds");
        assert_eq!(
            (chosen(&c, "end"), c.param("distance")),
            (Some("blind"), Some(8.0))
        );
    }

    #[test]
    fn offset_from_surface_keeps_its_offset_apart_from_the_distance() {
        let mut t = tool();
        built(&mut t);
        choose_end(&mut t, End::OffsetFromSurface);
        assert_eq!(t.value, OFFSET);
        assert_eq!(fields(&t)[0].label, "Offset");
        assert_eq!(t.value_path(), Some("offset"));
        follow(&mut t);
        end_at(&mut t, "Face2");
        // the face's build comes back before the next goes (one out)
        built(&mut t);
        set_past(&mut t, false, true);
        let c = last(&mut t).expect("it builds");
        assert_eq!(chosen(&c, "end"), Some("offset_from_surface"));
        assert!(on(&c, "offset_past"));
        assert_eq!(c.param("offset"), Some(OFFSET));
        assert_eq!(picks(&c, "end_face"), [r("Part", "Face2")]);
        // Up To Surface takes the same face; Blind the distance back
        choose_end(&mut t, End::UpToSurface);
        assert_eq!(t.extrude.end_ref, Some(r("Part", "Face2")));
        choose_end(&mut t, End::Blind);
        assert_eq!(t.value, 10.0);
        assert_eq!(t.extrude.end_ref, None);
    }

    #[test]
    fn direction_2_its_end_and_drafts_go_into_the_call() {
        let mut t = tool();
        built(&mut t);
        assert!(t.option(ToolOption::TwoDirections));
        let s = t.extrude.second.clone().unwrap();
        assert_eq!(
            (s.end, s.distance),
            (End::Blind, 10.0),
            "as far as Direction 1"
        );
        set_draft(&mut t, false, true);
        set_draft(&mut t, true, true);
        set_draft_outward(&mut t, true, true);
        // its values typed: the draft's angle, Direction 2's distance
        let labels: Vec<_> = fields(&t).iter().map(|f| f.label).collect();
        assert_eq!(labels, ["Distance", "Angle", "Distance", "Angle"]);
        set_field(&mut t, 2, 6.0).unwrap();
        t.rebuild();
        // what changed while Direction 2's first build was out goes once
        // it is back, all of it (one build out at a time)
        built(&mut t);
        let c = last(&mut t).expect("it builds");
        assert!(on(&c, "second"));
        assert_eq!(
            (chosen(&c, "end2"), c.param("second")),
            (Some("blind"), Some(6.0))
        );
        assert!(on(&c, "draft") && !on(&c, "draft_outward"));
        assert_eq!(c.param("draft"), Some(DRAFT));
        assert!(on(&c, "draft2") && on(&c, "draft2_outward"));
        // Mid Plane has none: its switch goes
        choose_end(&mut t, End::MidPlane);
        assert!(t.extrude.second.is_none());
        set_second(&mut t, true);
        assert!(t.extrude.second.is_none() && t.error.is_some());
    }

    #[test]
    fn thin_is_one_of_three_results() {
        let mut t = tool();
        built(&mut t);
        set_made(&mut t, Made::Thin);
        assert_eq!(made(&t), Made::Thin);
        // each build comes back before the next goes (one out)
        built(&mut t);
        set_thin_side(&mut t, ThinSide::MidPlane);
        let c = last(&mut t).expect("it builds");
        assert_eq!(chosen(&c, "result"), Some("thin"));
        assert_eq!(
            (c.param("thickness"), chosen(&c, "thin_side")),
            (Some(THICKNESS), Some("mid_plane"))
        );
        // a surface has no wall
        built(&mut t);
        set_made(&mut t, Made::Surface);
        let c = last(&mut t).expect("it builds");
        assert_eq!(chosen(&c, "result"), Some("surface"));
        assert_eq!(c.param("thickness"), None);
        set_made(&mut t, Made::Solid);
        assert_eq!(made(&t), Made::Solid);
    }

    #[test]
    fn an_edited_extrude_opens_with_its_ends() {
        let call = ToolCall::of(&cad_tools::EXTRUDE)
            .with_picks("profile", [PickRef::whole(ObjectName::from("Sketch"))])
            .with_choice("operation", "add")
            .with_choice("end", "up_to_body")
            .with_param("distance", -10.0)
            .with_picks("end_body", [PickRef::whole(ObjectName::from("Extrude001"))])
            .with_switch("second", true)
            .with_choice("end2", "offset_from_surface")
            .with_param("second_offset", 3.0)
            .with_picks(
                "end2_face",
                [PickRef::of(ObjectName::from("Part"), "Face4")],
            )
            .with_switch("draft", true)
            .with_param("draft", 4.0)
            .with_switch("draft_outward", true)
            .with_choice("result", "thin")
            .with_param("thickness", 1.5)
            .with_choice("thin_side", "inside");
        let mut e = FeatureTool::edit_call(
            ToolKind::Extrude,
            ObjectName::from("Part"),
            DVec3::ZERO,
            DVec3::Z,
            ObjectName::from("Extrude"),
            "Boss-Extrude1".into(),
        );
        let d = crate::app_state::OpenDocument::new(
            cad_core::ids::DocId(1),
            cad_core::document::DocumentState::default(),
        );
        crate::tool_bind::open_call(&d, &mut e, &call);
        assert_eq!(e.end, End::UpToBody);
        assert!(e.value < 0.0, "reversed: the value's way");
        assert_eq!(e.extrude.end_ref, Some(r("Extrude001", "")));
        let s = e.extrude.second.clone().unwrap();
        assert_eq!((s.end, s.offset), (End::OffsetFromSurface, 3.0));
        assert_eq!(s.end_ref, Some(r("Part", "Face4")));
        assert_eq!(
            (e.extrude.draft, e.extrude.draft_outward),
            (Some(4.0), true)
        );
        assert_eq!(e.thin, Some((1.5, ThinSide::Inside)));
        assert_eq!(e.target, Target::Sketch(ObjectName::from("Sketch"), vec![]));
        // nothing changed: what it sends is what it was given
        let again = crate::tool_bind::call_of(&e).unwrap();
        for (id, v) in &call.params {
            assert_eq!(again.param(id), Some(*v), "{id}");
        }
        for (id, v) in &call.options {
            assert_eq!(again.options.get(id), Some(v), "{id}");
        }
    }
}
