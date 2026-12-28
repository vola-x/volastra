//! A sheet format as it is kept: in a format file, in a drawing's copy of
//! one, and as the built-in ISO and ANSI formats are made.
//!
//! A format fits any paper. Its border is margins in from the paper's
//! edges and its zones are worked out along the border, so both follow
//! the size; everything else is in **blocks**, each held to one of nine
//! points of the border (its corners, the middles of its sides, its
//! centre) or of the paper, its marks measured from that point. A title
//! block is a block held to the border's bottom-right corner, so on A4 or
//! A0 it sits in that corner the same; a "DO NOT SCALE" in the margin is
//! one held to the paper's bottom-left. A format can still say which
//! papers it is drawn for, and the library lists those first.
//!
//! Coordinates are sheet millimetres, x to the right and y down, as the
//! sheet's own: a block held to a bottom-right corner has its marks at
//! negative x and y.

use crate::geom::{Bounds, P2};
use crate::picture::Picture;
use crate::standard::{Orientation, Paper, Standard};
use cad_words::drawing::format_def as words;
use serde::{Deserialize, Serialize};

/// A mark or a block of a format, unique in it: what the editor selects
/// and every edit names.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct MarkId(pub u32);

/// The border's frame or the paper's, which a block is held to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frame {
    /// The border (the paper when the format has none).
    #[default]
    Border,
    /// The paper's edges: for what goes in the margin.
    Paper,
}

/// One of the nine points of a frame a block is held to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Centre,
    Right,
    BottomLeft,
    Bottom,
    #[default]
    BottomRight,
}

impl Anchor {
    pub const ALL: [Anchor; 9] = [
        Anchor::TopLeft,
        Anchor::Top,
        Anchor::TopRight,
        Anchor::Left,
        Anchor::Centre,
        Anchor::Right,
        Anchor::BottomLeft,
        Anchor::Bottom,
        Anchor::BottomRight,
    ];

    /// Where along each side: 0 the left or top, 0.5 the middle, 1 the
    /// right or bottom.
    pub fn fractions(self) -> P2 {
        let x = match self {
            Anchor::TopLeft | Anchor::Left | Anchor::BottomLeft => 0.0,
            Anchor::Top | Anchor::Centre | Anchor::Bottom => 0.5,
            _ => 1.0,
        };
        let y = match self {
            Anchor::TopLeft | Anchor::Top | Anchor::TopRight => 0.0,
            Anchor::Left | Anchor::Centre | Anchor::Right => 0.5,
            _ => 1.0,
        };
        [x, y]
    }

    /// The point of a frame.
    pub fn on(self, frame: &Bounds) -> P2 {
        let [fx, fy] = self.fractions();
        [
            frame.min[0] + (frame.max[0] - frame.min[0]) * fx,
            frame.min[1] + (frame.max[1] - frame.min[1]) * fy,
        ]
    }

    /// "Bottom right", as a block's default name says it.
    pub fn label(self) -> &'static str {
        match self {
            Anchor::TopLeft => words::TOP_LEFT.text(),
            Anchor::Top => words::TOP.text(),
            Anchor::TopRight => words::TOP_RIGHT.text(),
            Anchor::Left => words::LEFT.text(),
            Anchor::Centre => words::CENTRE.text(),
            Anchor::Right => words::RIGHT.text(),
            Anchor::BottomLeft => words::BOTTOM_LEFT.text(),
            Anchor::Bottom => words::BOTTOM.text(),
            Anchor::BottomRight => words::BOTTOM_RIGHT.text(),
        }
    }
}

/// How heavy a format's line is: the drawing's Format line style or its
/// Format thin one (the Styles tab sets both).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    #[default]
    Thin,
    Thick,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HAlign {
    #[default]
    Left,
    Centre,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VAlign {
    /// The first line's baseline is at the point.
    #[default]
    Baseline,
    /// The capitals' top.
    Top,
    /// Half way up the capitals (of all the lines).
    Middle,
    /// The last line's lowest descender.
    Bottom,
}

/// Where text sits on its point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Align {
    #[serde(default)]
    pub h: HAlign,
    #[serde(default)]
    pub v: VAlign,
}

impl Align {
    pub const CENTRE: Align = Align {
        h: HAlign::Centre,
        v: VAlign::Middle,
    };
}

/// A title block field (a cell the sheet fills in): a sheet variable
/// every text on the sheet can use (`{{name}}`), its value the sheet's or
/// else its default, which may read the part (`{{part_number}}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FieldDef {
    /// The variable's name (`part_number`).
    pub name: String,
    /// What the cell says above the value (`PART NO.`).
    #[serde(default)]
    pub label: String,
    /// The value when the sheet sets none; may hold `{{...}}`.
    #[serde(default)]
    pub default: String,
    /// The cell's corners, block millimetres.
    pub min: P2,
    pub max: P2,
    /// The value's capital height; it shrinks to fit the cell.
    #[serde(default = "value_height")]
    pub height: f64,
    /// The label's capital height.
    #[serde(default = "label_height")]
    pub label_height: f64,
    /// Where the value sits across the cell.
    #[serde(default)]
    pub align: HAlign,
    /// The label is drawn in the cell's top-left corner unless a format
    /// prints it as text of its own.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub show_label: bool,
}

fn value_height() -> f64 {
    2.5
}
fn label_height() -> f64 {
    1.8
}
fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}

/// What a mark draws. Points are block millimetres; angles are degrees,
/// counter-clockwise as the sheet is seen (as every angle a user types).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum MarkKind {
    Line {
        from: P2,
        to: P2,
        #[serde(default)]
        weight: Weight,
    },
    Rect {
        min: P2,
        max: P2,
        #[serde(default)]
        weight: Weight,
        /// Filled solid in the format's ink (a band, a box shaded black).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        filled: bool,
    },
    Circle {
        centre: P2,
        radius: f64,
        #[serde(default)]
        weight: Weight,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        filled: bool,
    },
    Arc {
        centre: P2,
        radius: f64,
        /// Degrees from the x axis, counter-clockwise as seen.
        start: f64,
        /// Degrees, counter-clockwise when positive.
        sweep: f64,
        #[serde(default)]
        weight: Weight,
    },
    Polyline {
        points: Vec<P2>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        closed: bool,
        #[serde(default)]
        weight: Weight,
        /// A closed one filled solid (a logo's shapes).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        filled: bool,
    },
    /// Fixed text: a heading, a note, the company's address. It may hold
    /// `{{...}}` (`SHEET {{sheet_number}} OF {{sheet_count}}`), and
    /// several lines.
    Text {
        at: P2,
        text: String,
        /// Capital height, mm.
        #[serde(default = "value_height")]
        height: f64,
        #[serde(default)]
        align: Align,
        /// Degrees, counter-clockwise.
        #[serde(default, skip_serializing_if = "is_zero")]
        angle: f64,
    },
    Field(FieldDef),
    /// The projection symbol (ISO 128-30's cone), first or third angle as
    /// the drawing projects, in a box.
    Symbol {
        min: P2,
        max: P2,
    },
    /// A raster picture (a logo) in a box.
    Picture {
        min: P2,
        max: P2,
        picture: Picture,
        /// Kept to its own proportions, centred in the box.
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        keep_aspect: bool,
    },
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl MarkKind {
    /// "Line", "Field", as the editor names one.
    pub fn noun(&self) -> &'static str {
        match self {
            MarkKind::Line { .. } => words::LINE.text(),
            MarkKind::Rect { .. } => words::RECTANGLE.text(),
            MarkKind::Circle { .. } => words::CIRCLE.text(),
            MarkKind::Arc { .. } => words::ARC.text(),
            MarkKind::Polyline { .. } => words::POLYLINE.text(),
            MarkKind::Text { .. } => words::TEXT.text(),
            MarkKind::Field(_) => words::FIELD.text(),
            MarkKind::Symbol { .. } => words::PROJECTION_SYMBOL.text(),
            MarkKind::Picture { .. } => words::PICTURE.text(),
        }
    }

    /// Every point it is defined by, for moving it and for its bounds.
    pub(crate) fn points_mut(&mut self) -> Vec<&mut P2> {
        match self {
            MarkKind::Line { from, to, .. } => vec![from, to],
            MarkKind::Rect { min, max, .. }
            | MarkKind::Symbol { min, max }
            | MarkKind::Picture { min, max, .. } => vec![min, max],
            MarkKind::Field(f) => vec![&mut f.min, &mut f.max],
            MarkKind::Circle { centre, .. } | MarkKind::Arc { centre, .. } => vec![centre],
            MarkKind::Polyline { points, .. } => points.iter_mut().collect(),
            MarkKind::Text { at, .. } => vec![at],
        }
    }

    /// The points it is defined by.
    pub fn points(&self) -> Vec<P2> {
        self.clone().points_mut().into_iter().map(|p| *p).collect()
    }

    /// The field it is, if it is one.
    pub fn field(&self) -> Option<&FieldDef> {
        match self {
            MarkKind::Field(f) => Some(f),
            _ => None,
        }
    }
}

/// One thing drawn by a format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub id: MarkId,
    #[serde(flatten)]
    pub kind: MarkKind,
}

/// Marks held together to one point of the border or paper.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub id: MarkId,
    /// "Title block": what the editor lists it as.
    pub name: String,
    #[serde(default)]
    pub frame: Frame,
    pub anchor: Anchor,
    /// Moves the whole block from its point, mm.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub offset: P2,
    /// Views are placed clear of it, as of a title block.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_clear: bool,
    /// Squeezed across, about its point, to fit inside a border narrower
    /// than it: a title block on small or custom paper.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fit_width: bool,
    /// Made by the editor for marks placed outside every block, named for
    /// its point; it goes when its last mark does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loose: bool,
    #[serde(default)]
    pub marks: Vec<Mark>,
}

fn is_origin(p: &P2) -> bool {
    *p == [0.0, 0.0]
}

/// The paper's edge to the border, mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Margins {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Margins {
    pub fn all(m: f64) -> Margins {
        Margins {
            left: m,
            top: m,
            right: m,
            bottom: m,
        }
    }
}

/// The thick frame round the drawing area.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Border {
    pub margins: Margins,
    /// ISO 5457's centring marks: a thick line from the paper's edge
    /// into the border at the middle of each side.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub centring_marks: bool,
}

/// Where zone 1 and zone A are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneStart {
    /// ISO 5457: numbers left to right, letters top to bottom.
    #[default]
    TopLeft,
    /// ASME Y14.1: numbers right to left, letters bottom to top.
    BottomRight,
}

/// The grid of references in the margin (zone C4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Zones {
    /// About how long a zone is along the border, mm (ISO 5457: 50): the
    /// count is the nearest whole number, two at least.
    pub size: f64,
    #[serde(default)]
    pub start: ZoneStart,
    /// The letters down the sides, in order; I, O and Q are left out as
    /// they read as 1, 0 and O.
    #[serde(default = "zone_letters")]
    pub letters: String,
    /// The labels' capital height.
    #[serde(default = "zone_height")]
    pub height: f64,
    /// How far each division's tick runs out from the border, mm.
    #[serde(default = "zone_tick")]
    pub tick: f64,
    /// How far out from the border the labels' centres are, mm.
    #[serde(default = "zone_tick")]
    pub label_at: f64,
}

pub(crate) fn zone_letters() -> String {
    "ABCDEFGHJKLMNPRSTUVWXYZ".into()
}
fn zone_height() -> f64 {
    2.5
}
fn zone_tick() -> f64 {
    5.0
}

impl Default for Zones {
    fn default() -> Zones {
        Zones {
            size: 50.0,
            start: ZoneStart::TopLeft,
            letters: zone_letters(),
            height: zone_height(),
            tick: zone_tick(),
            label_at: zone_tick(),
        }
    }
}

/// A sheet format: what a sheet links and draws under its views.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormatDef {
    /// "ISO", "Acme A-size": what lists show.
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The standard it is drawn to, which the library lists it under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<Standard>,
    /// The papers it is drawn for; none means any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub papers: Vec<Paper>,
    /// The orientation it is drawn for; none means either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zones: Option<Zones>,
    #[serde(default)]
    pub blocks: Vec<Block>,
    /// What REV says while the drawing is a draft in Imbrex; none: `DRAFT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    /// The next mark or block id.
    #[serde(default)]
    pub(crate) next_id: u32,
}

impl FormatDef {
    /// A format with nothing in it but a plain border: what Edit Sheet
    /// Format starts from on a sheet that links none.
    pub fn blank(title: &str) -> FormatDef {
        FormatDef {
            title: title.into(),
            description: String::new(),
            standard: None,
            papers: Vec::new(),
            orientation: None,
            border: Some(Border {
                margins: Margins::all(10.0),
                centring_marks: false,
            }),
            zones: None,
            blocks: Vec::new(),
            draft: None,
            next_id: 1,
        }
    }

    /// A fresh id for a mark or a block.
    pub(crate) fn next(&mut self) -> MarkId {
        // a file written by hand may leave it unset, or behind its ids
        let used = self
            .blocks
            .iter()
            .flat_map(|b| std::iter::once(b.id.0).chain(b.marks.iter().map(|m| m.id.0)))
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(used + 1);
        let id = MarkId(self.next_id);
        self.next_id += 1;
        id
    }

    /// Whether it is drawn for this paper and orientation.
    pub fn fits(&self, paper: Paper, orientation: Orientation) -> bool {
        (self.papers.is_empty() || self.papers.contains(&paper))
            && self.orientation.is_none_or(|o| o == orientation)
    }

    pub fn block(&self, id: MarkId) -> Option<&Block> {
        self.blocks.iter().find(|b| b.id == id)
    }

    pub fn block_mut(&mut self, id: MarkId) -> Option<&mut Block> {
        self.blocks.iter_mut().find(|b| b.id == id)
    }

    /// A mark and the block holding it.
    pub fn mark(&self, id: MarkId) -> Option<(&Block, &Mark)> {
        self.blocks
            .iter()
            .find_map(|b| b.marks.iter().find(|m| m.id == id).map(|m| (b, m)))
    }

    pub fn mark_mut(&mut self, id: MarkId) -> Option<&mut Mark> {
        self.blocks
            .iter_mut()
            .find_map(|b| b.marks.iter_mut().find(|m| m.id == id))
    }

    /// Its fields, in the order they are drawn.
    pub fn fields(&self) -> impl Iterator<Item = &FieldDef> {
        self.blocks
            .iter()
            .flat_map(|b| b.marks.iter())
            .filter_map(|m| m.kind.field())
    }

    pub fn field(&self, name: &str) -> Option<&FieldDef> {
        self.fields().find(|f| f.name == name)
    }

    pub fn field_mut(&mut self, name: &str) -> Option<&mut FieldDef> {
        self.blocks
            .iter_mut()
            .flat_map(|b| b.marks.iter_mut())
            .find_map(|m| match &mut m.kind {
                MarkKind::Field(f) if f.name == name => Some(f),
                _ => None,
            })
    }

    /// What is wrong with it, each said as the user reads it: a format
    /// that has any is still drawn, as far as it can be.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.title.trim().is_empty() {
            out.push(words::THE_FORMAT_HAS_NO_TITLE.text().to_owned());
        }
        let finite = |p: &P2| p[0].is_finite() && p[1].is_finite();
        if let Some(b) = &self.border {
            let m = b.margins;
            if [m.left, m.top, m.right, m.bottom]
                .iter()
                .any(|v| !v.is_finite() || *v < 0.0)
            {
                out.push(words::THE_BORDERS_MARGINS_MUST_BE_0.text().to_owned());
            }
            for p in &self.papers {
                // either way up, unless it says which
                let [w, h] = p.landscape();
                let (across, down) = match self.orientation {
                    Some(Orientation::Landscape) => (w.max(h), w.min(h)),
                    Some(Orientation::Portrait) => (w.min(h), w.max(h)),
                    None => (w.min(h), w.min(h)),
                };
                if m.left + m.right >= across || m.top + m.bottom >= down {
                    out.push(words::the_border_leaves_no_room_on(p.label()).to_string());
                }
            }
        }
        if let Some(z) = &self.zones {
            if !(z.size.is_finite() && z.size >= 10.0) {
                out.push(words::ZONES_MUST_BE_10_MM_LONG.text().to_owned());
            }
            if z.letters.chars().count() < 2 {
                out.push(words::ZONES_NEED_TWO_LETTERS_AT_LEAST.text().to_owned());
            }
            if !(z.height.is_finite() && z.height > 0.0) {
                out.push(words::THE_ZONES_TEXT_NEEDS_A_HEIGHT.text().to_owned());
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut ids = std::collections::BTreeSet::new();
        for b in &self.blocks {
            if !ids.insert(b.id) {
                out.push(words::two_things_in_the_format_are(b.id.0).to_string());
            }
            if !finite(&b.offset) {
                out.push(words::name_has_no_place(&b.name).to_string());
            }
            for m in &b.marks {
                if !ids.insert(m.id) {
                    out.push(words::two_things_in_the_format_are(m.id.0).to_string());
                }
                let noun = m.kind.noun();
                if !m.kind.points().iter().all(finite) {
                    out.push(words::a_noun_in_name_has_no(&b.name, noun).to_string());
                }
                match &m.kind {
                    MarkKind::Circle { radius, .. } | MarkKind::Arc { radius, .. }
                        if !(radius.is_finite() && *radius > 0.0) =>
                    {
                        out.push(words::a_noun_in_name_has_no_2(&b.name, noun).to_string())
                    }
                    MarkKind::Arc { start, sweep, .. }
                        if !(start.is_finite() && sweep.is_finite() && *sweep != 0.0) =>
                    {
                        out.push(words::an_arc_in_name_has_no(&b.name).to_string())
                    }
                    MarkKind::Polyline { points, .. } if points.len() < 2 => {
                        out.push(words::a_polyline_in_name_needs_two(&b.name).to_string())
                    }
                    MarkKind::Text { height, text, .. } => {
                        if !(height.is_finite() && *height > 0.0) {
                            out.push(words::text_in_name_needs_a_height(&b.name).to_string());
                        }
                        if text.trim().is_empty() {
                            out.push(words::text_in_name_is_empty(&b.name).to_string());
                        }
                    }
                    MarkKind::Field(f) => {
                        if !crate::vars::is_name(&f.name) {
                            out.push(words::name_cannot_be_a_fields_name(&f.name).to_string());
                        } else if !seen.insert(f.name.clone()) {
                            out.push(words::two_fields_are_called_name(&f.name).to_string());
                        }
                        if !(f.height.is_finite() && f.height > 0.0)
                            || !(f.label_height.is_finite() && f.label_height > 0.0)
                        {
                            out.push(words::the_field_name_needs_a_text(&f.name).to_string());
                        }
                        if (f.max[0] - f.min[0]).abs() < 1.0 || (f.max[1] - f.min[1]).abs() < 1.0 {
                            out.push(words::the_field_name_s_cell_has(&f.name).to_string());
                        }
                    }
                    MarkKind::Symbol { min, max } | MarkKind::Picture { min, max, .. }
                        if (max[0] - min[0]).abs() < 1.0 || (max[1] - min[1]).abs() < 1.0 =>
                    {
                        out.push(words::a_noun_in_name_has_no_3(&b.name, noun).to_string())
                    }
                    _ => {}
                }
            }
        }
        out
    }
}
