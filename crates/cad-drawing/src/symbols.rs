//! Drawing symbols: geometric tolerances, datum features,
//! welds and surface finish. What each one says, what it is attached to, and
//! its picture, drawn here from lines so the sheet, the exports and the panel
//! that builds it show the same one. Where it stands on the sheet is
//! `layout`'s.
//!
//! The pictures are the app's own, in units of the text's cap height; the
//! notation follows ISO 1101, 5459, 2553 (system A), 21920-1 and 1302, or
//! ASME Y14.5, AWS A2.4 and ASME Y14.36. Nothing here says a drawing
//! conforms to them.

use crate::geom::{self, Bounds, P2};
use crate::model::{AnnId, AnnKind, Drawing, Tip};
use crate::standard::Standard;
use crate::text::font;
use cad_words::drawing::symbols as words;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Which standards' forms a symbol is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Iso,
    /// ISO, surface finish as it was before 2021 (ISO 1302).
    Iso1302,
    Asme,
}

impl Form {
    pub fn of(standard: Standard) -> Form {
        match standard {
            Standard::Iso => Form::Iso,
            Standard::Ansi => Form::Asme,
        }
    }

    pub fn asme(self) -> bool {
        self == Form::Asme
    }
}

// ------------------------------------------------------------- tolerances

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Characteristic {
    Straightness,
    Flatness,
    Circularity,
    Cylindricity,
    LineProfile,
    SurfaceProfile,
    Angularity,
    Perpendicularity,
    Parallelism,
    #[default]
    Position,
    Concentricity,
    Symmetry,
    Runout,
    TotalRunout,
}

impl Characteristic {
    pub const ALL: [Characteristic; 14] = [
        Self::Straightness,
        Self::Flatness,
        Self::Circularity,
        Self::Cylindricity,
        Self::LineProfile,
        Self::SurfaceProfile,
        Self::Angularity,
        Self::Perpendicularity,
        Self::Parallelism,
        Self::Position,
        Self::Concentricity,
        Self::Symmetry,
        Self::Runout,
        Self::TotalRunout,
    ];

    /// ASME has had no concentricity or symmetry since 2018.
    pub fn offered(self, form: Form) -> bool {
        !form.asme() || !matches!(self, Self::Concentricity | Self::Symmetry)
    }

    /// A tolerance of form refers to nothing: it takes no datum.
    pub fn takes_datums(self) -> bool {
        !matches!(
            self,
            Self::Straightness | Self::Flatness | Self::Circularity | Self::Cylindricity
        )
    }

    /// Its zone can be round.
    pub fn round(self) -> bool {
        matches!(
            self,
            Self::Position
                | Self::Perpendicularity
                | Self::Parallelism
                | Self::Angularity
                | Self::Concentricity
                | Self::Straightness
        )
    }

    fn profile(self) -> bool {
        matches!(self, Self::LineProfile | Self::SurfaceProfile)
    }

    /// The modifiers its tolerance takes.
    pub fn modifiers(self, form: Form) -> &'static [Modifier] {
        use Modifier::*;
        let sized = matches!(
            self,
            Self::Position
                | Self::Perpendicularity
                | Self::Parallelism
                | Self::Angularity
                | Self::Concentricity
                | Self::Symmetry
                | Self::Straightness
        );
        match (form.asme(), self.profile(), sized) {
            (false, true, _) => &[CombinedZone, FreeState, UnequalZone],
            (true, true, _) => &[FreeState, UnequalProfile],
            (false, _, true) => &[
                Maximum,
                Least,
                Reciprocity,
                Projected,
                FreeState,
                CombinedZone,
            ],
            (true, _, true) => &[Maximum, Least, Projected, FreeState, TangentPlane],
            (false, ..) => &[FreeState, CombinedZone],
            (true, ..) => &[FreeState],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Straightness => words::STRAIGHTNESS,
            Self::Flatness => words::FLATNESS,
            Self::Circularity => words::CIRCULARITY,
            Self::Cylindricity => words::CYLINDRICITY,
            Self::LineProfile => words::PROFILE_OF_A_LINE,
            Self::SurfaceProfile => words::PROFILE_OF_A_SURFACE,
            Self::Angularity => words::ANGULARITY,
            Self::Perpendicularity => words::PERPENDICULARITY,
            Self::Parallelism => words::PARALLELISM,
            Self::Position => words::POSITION,
            Self::Concentricity => words::CONCENTRICITY,
            Self::Symmetry => words::SYMMETRY,
            Self::Runout => words::CIRCULAR_RUNOUT,
            Self::TotalRunout => words::TOTAL_RUNOUT,
        }
        .text()
    }
}

/// The shape of a tolerance's zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    #[default]
    Width,
    Round,
    Sphere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Maximum,
    Least,
    Reciprocity,
    Projected,
    FreeState,
    TangentPlane,
    CombinedZone,
    /// ISO's UZ, with how far the zone's middle moves.
    UnequalZone,
    /// ASME's circled U, with how much lies outside.
    UnequalProfile,
}

impl Modifier {
    /// Its letters; one alone is drawn in a circle.
    pub fn letters(self) -> &'static str {
        match self {
            Self::Maximum => "M",
            Self::Least => "L",
            Self::Reciprocity => "R",
            Self::Projected => "P",
            Self::FreeState => "F",
            Self::TangentPlane => "T",
            Self::CombinedZone => "CZ",
            Self::UnequalZone => "UZ",
            Self::UnequalProfile => "U",
        }
    }

    /// What the number after it says, for one that takes a number.
    pub fn amount(self) -> Option<&'static str> {
        Some(
            match self {
                Self::Projected => words::LENGTH,
                Self::UnequalZone => words::OFFSET,
                Self::UnequalProfile => words::OUTSIDE,
                _ => return None,
            }
            .text(),
        )
    }

    /// `on_datum`: ASME names the two on a datum as its boundary's.
    pub fn name(self, form: Form, on_datum: bool) -> &'static str {
        match self {
            Self::Maximum if on_datum && form.asme() => words::MAXIMUM_MATERIAL_BOUNDARY,
            Self::Least if on_datum && form.asme() => words::LEAST_MATERIAL_BOUNDARY,
            Self::Maximum => words::MAXIMUM_MATERIAL,
            Self::Least => words::LEAST_MATERIAL,
            Self::Reciprocity => words::RECIPROCITY,
            Self::Projected => words::PROJECTED_ZONE,
            Self::FreeState => words::FREE_STATE,
            Self::TangentPlane => words::TANGENT_PLANE,
            Self::CombinedZone => words::COMBINED_ZONE,
            Self::UnequalZone => words::UNEQUAL_ZONE,
            Self::UnequalProfile => words::UNEQUAL_PROFILE,
        }
        .text()
    }
}

/// A modifier in use, with its number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modified {
    pub is: Modifier,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub amount: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatumRef {
    /// `A`, or `A-B` for a common one; empty: none.
    pub letter: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<Modified>,
}

/// First, second and third.
pub type Datums = [DatumRef; 3];

/// A tolerance frame's row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub characteristic: Characteristic,
    #[serde(default)]
    pub zone: Zone,
    pub value: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<Modified>,
    #[serde(default)]
    pub datums: Datums,
}

impl Row {
    /// Another characteristic, keeping what of the row it still takes.
    pub fn set_characteristic(&mut self, c: Characteristic, form: Form) {
        self.characteristic = c;
        self.modifiers.retain(|m| c.modifiers(form).contains(&m.is));
        if !c.round() {
            self.zone = Zone::Width;
        }
    }

    /// The datums it is drawn with: none after an empty one.
    pub fn used(&self) -> &[DatumRef] {
        if !self.characteristic.takes_datums() {
            return &[];
        }
        let n = self
            .datums
            .iter()
            .take_while(|d| !d.letter.is_empty())
            .count();
        &self.datums[..n]
    }

    fn said(&self) -> String {
        let mut out = String::new();
        match self.zone {
            Zone::Width => {}
            Zone::Round => out.push('Ø'),
            Zone::Sphere => out.push_str("SØ"),
        }
        out.push_str(&self.value);
        for d in self.used() {
            out.push(' ');
            out.push_str(&d.letter);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tolerance {
    pub rows: Vec<Row>,
    /// Written over the frame: `4× Ø5.5`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub above: String,
}

impl Default for Tolerance {
    fn default() -> Self {
        Tolerance {
            rows: vec![Row {
                zone: Zone::Round,
                value: "0.1".into(),
                ..Row::default()
            }],
            above: String::new(),
        }
    }
}

// ------------------------------------------------------------------ welds

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeldKind {
    #[default]
    None,
    Fillet,
    Square,
    V,
    Bevel,
    U,
    J,
    Plug,
}

impl WeldKind {
    pub const ALL: [WeldKind; 8] = [
        Self::None,
        Self::Fillet,
        Self::Square,
        Self::V,
        Self::Bevel,
        Self::U,
        Self::J,
        Self::Plug,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => words::NO_WELD,
            Self::Fillet => words::FILLET,
            Self::Square => words::SQUARE,
            Self::V => words::V,
            Self::Bevel => words::BEVEL,
            Self::U => words::U,
            Self::J => words::J,
            Self::Plug => words::PLUG,
        }
        .text()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contour {
    #[default]
    None,
    Flat,
    Convex,
    Concave,
}

/// The weld on one side of a joint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeldSide {
    pub kind: WeldKind,
    #[serde(default)]
    pub size: String,
    /// How many, where it is welded in lengths; blank or 1: along all of it.
    #[serde(default)]
    pub count: String,
    /// Each one's length; blank: the whole joint.
    #[serde(default)]
    pub length: String,
    /// ISO: the gap between two; AWS: from the middle of one to the next.
    #[serde(default)]
    pub gap: String,
    #[serde(default)]
    pub contour: Contour,
}

impl Default for WeldSide {
    fn default() -> Self {
        WeldSide {
            kind: WeldKind::None,
            size: String::new(),
            count: String::new(),
            length: String::new(),
            gap: String::new(),
            contour: Contour::None,
        }
    }
}

impl WeldSide {
    /// The size as written before the symbol.
    fn size_said(&self, form: Form, leg: bool) -> String {
        let s = self.size.trim();
        match (s.is_empty(), form.asme(), self.kind == WeldKind::Fillet) {
            (true, ..) => String::new(),
            (_, false, true) => format!("{}{s}", if leg { "z" } else { "a" }),
            (_, false, false) => format!("s{s}"),
            (_, true, true) => s.to_owned(),
            (_, true, false) => format!("({s})"),
        }
    }

    /// The lengths as written after it.
    fn length_said(&self, form: Form) -> String {
        let (n, l, e) = (self.count.trim(), self.length.trim(), self.gap.trim());
        if l.is_empty() {
            return String::new();
        }
        let many = !n.is_empty() && n != "1";
        match (many, form.asme()) {
            (true, false) if !e.is_empty() => format!("{n} × {l} ({e})"),
            (true, false) => format!("{n} × {l}"),
            (_, true) if !e.is_empty() => format!("{l}-{e}"),
            _ => l.to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weld {
    pub arrow: WeldSide,
    #[serde(default)]
    pub other: WeldSide,
    /// A fillet's size is its leg (z), not its throat (a); ISO's to say.
    #[serde(default)]
    pub leg: bool,
    /// All round the joint.
    #[serde(default)]
    pub round: bool,
    /// Made on site.
    #[serde(default)]
    pub site: bool,
    /// The process: ISO 4063's number, or AWS's letters.
    #[serde(default)]
    pub process: String,
}

impl Default for Weld {
    fn default() -> Self {
        Weld {
            arrow: WeldSide {
                kind: WeldKind::Fillet,
                size: "5".into(),
                ..WeldSide::default()
            },
            other: WeldSide::default(),
            leg: false,
            round: false,
            site: false,
            process: String::new(),
        }
    }
}

// ----------------------------------------------------------------- finish

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Made {
    /// By any process.
    #[default]
    Any,
    /// Material must be removed.
    Removed,
    /// It must not.
    NotRemoved,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lay {
    #[default]
    None,
    Parallel,
    Perpendicular,
    Crossed,
    Many,
    Circular,
    Radial,
    Particulate,
}

impl Lay {
    pub const ALL: [Lay; 8] = [
        Self::None,
        Self::Parallel,
        Self::Perpendicular,
        Self::Crossed,
        Self::Many,
        Self::Circular,
        Self::Radial,
        Self::Particulate,
    ];

    pub fn sign(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Parallel => "=",
            Self::Perpendicular => "⊥",
            Self::Crossed => "X",
            Self::Many => "M",
            Self::Circular => "C",
            Self::Radial => "R",
            Self::Particulate => "P",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => words::NO_LAY,
            Self::Parallel => words::LAY_PARALLEL,
            Self::Perpendicular => words::LAY_PERPENDICULAR,
            Self::Crossed => words::LAY_CROSSED,
            Self::Many => words::LAY_IN_MANY_DIRECTIONS,
            Self::Circular => words::LAY_CIRCULAR,
            Self::Radial => words::LAY_RADIAL,
            Self::Particulate => words::LAY_PARTICULATE,
        }
        .text()
    }
}

/// `Ra 1.6`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    /// `Ra`, `Rz` or `Rt`.
    pub parameter: String,
    /// Micrometres.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    pub made: Made,
    pub limit: Limit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Limit>,
    /// 16 in 100 measured values may be over it; off: none may.
    #[serde(default)]
    pub sixteen: bool,
    #[serde(default)]
    pub lay: Lay,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub process: String,
    /// Every surface round the outline.
    #[serde(default)]
    pub around: bool,
}

impl Default for Finish {
    fn default() -> Self {
        Finish {
            made: Made::Removed,
            limit: Limit {
                parameter: "Ra".into(),
                value: "1.6".into(),
            },
            second: None,
            sixteen: false,
            lay: Lay::None,
            process: String::new(),
            around: false,
        }
    }
}

impl Finish {
    /// A limit as written. A maximum is what ISO 21920-1 takes a limit for;
    /// ISO 1302 and ASME take it for the 16 % rule's, so it says "max".
    fn limit_said(&self, l: &Limit, form: Form) -> String {
        let rule = match (form, self.sixteen) {
            (Form::Iso, true) => " T16%",
            (Form::Iso, false) | (_, true) => "",
            (_, false) => " max",
        };
        let v = l.value.trim();
        match v.is_empty() {
            true => String::new(),
            // ISO 1302 writes "Ramax 1.6"; ASME "Ra 1.6 max"
            false if form == Form::Iso1302 && !self.sixteen => format!("{}max {v}", l.parameter),
            false => format!("{} {v}{rule}", l.parameter),
        }
    }
}

// ----------------------------------------------------------------- symbol

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "is")]
pub enum What {
    Tolerance(Tolerance),
    Datum { letter: String },
    Weld(Weld),
    Finish(Finish),
}

/// What a symbol is on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // one a symbol, held in it and never in a list of its own
pub enum On {
    /// An edge of the model, following it, or a free point. On a straight
    /// edge carried on past its end, the symbol gets an extension line.
    Tip(Tip),
    /// A dimension, or for a datum a tolerance frame.
    Annotation(AnnId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Symbol {
    pub what: What,
    pub on: On,
    /// Further leaders, each to another place it is of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Tip>,
    /// Where it stands, in its owner's frame: a frame's top-left corner, a
    /// datum's box, where a weld's leader meets its line, a finish's point.
    /// On an annotation: how far (sheet mm) from [`home`].
    pub at: P2,
    /// The standards it is drawn to; none: the drawing's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Form>,
}

impl Symbol {
    pub fn tips(&self) -> impl Iterator<Item = &Tip> {
        let first = match &self.on {
            On::Tip(t) => Some(t),
            On::Annotation(_) => None,
        };
        first.into_iter().chain(&self.more)
    }

    pub fn tips_mut(&mut self) -> impl Iterator<Item = &mut Tip> {
        let first = match &mut self.on {
            On::Tip(t) => Some(t),
            On::Annotation(_) => None,
        };
        first.into_iter().chain(&mut self.more)
    }

    /// `at` is an offset on the sheet, not a place.
    pub fn by_offset(&self) -> bool {
        matches!(self.on, On::Annotation(_))
    }

    pub fn name(&self) -> &'static str {
        match &self.what {
            What::Tolerance(t) => t
                .rows
                .first()
                .map_or(words::GEOMETRIC_TOLERANCE.text(), |r| {
                    r.characteristic.name()
                }),
            What::Datum { .. } => words::DATUM.text(),
            What::Weld(_) => words::WELD_SYMBOL.text(),
            What::Finish(_) => words::SURFACE_FINISH.text(),
        }
    }

    /// What it says, in a line: the outliner's.
    pub fn said(&self, form: Form) -> String {
        match &self.what {
            What::Tolerance(t) => t.rows.iter().map(Row::said).collect::<Vec<_>>().join(", "),
            What::Datum { letter } => letter.clone(),
            What::Weld(w) => [&w.arrow, &w.other]
                .iter()
                .filter(|s| s.kind != WeldKind::None)
                .map(|s| s.size_said(form, w.leg))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" / "),
            What::Finish(f) => f.limit_said(&f.limit, form),
        }
    }
}

/// A weld's side, as commands name it.
pub fn side_mut<'a>(w: &'a mut Weld, side: &str) -> Option<&'a mut WeldSide> {
    match side {
        "arrow" => Some(&mut w.arrow),
        "other" => Some(&mut w.other),
        _ => None,
    }
}

impl What {
    /// Every text it writes, for `{{variables}}`.
    pub fn texts_mut(&mut self) -> Vec<&mut String> {
        match self {
            What::Tolerance(t) => {
                let mut out = vec![&mut t.above];
                for r in &mut t.rows {
                    out.push(&mut r.value);
                    out.extend(r.modifiers.iter_mut().map(|m| &mut m.amount));
                    out.extend(r.datums.iter_mut().map(|d| &mut d.letter));
                }
                out
            }
            What::Datum { letter } => vec![letter],
            What::Weld(w) => {
                let mut out = vec![&mut w.process];
                for s in [&mut w.arrow, &mut w.other] {
                    out.extend([&mut s.size, &mut s.count, &mut s.length, &mut s.gap]);
                }
                out
            }
            What::Finish(f) => {
                let mut out = vec![&mut f.process, &mut f.limit.value];
                out.extend(f.second.as_mut().map(|s| &mut s.value));
                out
            }
        }
    }

    /// One of its texts, by the name a field and a command have for it:
    /// `above`, `value.0` (a row's), `amount.0.1` (a row's modifier's),
    /// `datum.0.2`, `letter`, `size.arrow`, `count.other`, `process`,
    /// `limit.1`.
    pub fn text_mut(&mut self, name: &str) -> Option<&mut String> {
        let mut parts = name.split('.');
        let what = parts.next()?;
        let rest: Vec<&str> = parts.collect();
        let n = |i: usize| rest.get(i).and_then(|p| p.parse::<usize>().ok());
        match (self, what) {
            (What::Tolerance(t), "above") => Some(&mut t.above),
            (What::Tolerance(t), "value") => Some(&mut t.rows.get_mut(n(0)?)?.value),
            (What::Tolerance(t), "amount") => {
                Some(&mut t.rows.get_mut(n(0)?)?.modifiers.get_mut(n(1)?)?.amount)
            }
            (What::Tolerance(t), "datum") => {
                Some(&mut t.rows.get_mut(n(0)?)?.datums.get_mut(n(1)?)?.letter)
            }
            (What::Datum { letter }, "letter") => Some(letter),
            (What::Weld(w), "process") => Some(&mut w.process),
            (What::Weld(w), which) => {
                let s = side_mut(w, rest.first()?)?;
                match which {
                    "size" => Some(&mut s.size),
                    "count" => Some(&mut s.count),
                    "length" => Some(&mut s.length),
                    "gap" => Some(&mut s.gap),
                    _ => None,
                }
            }
            (What::Finish(f), "process") => Some(&mut f.process),
            (What::Finish(f), "limit") => match n(0)? {
                0 => Some(&mut f.limit.value),
                _ => f.second.as_mut().map(|l| &mut l.value),
            },
            _ => None,
        }
    }

    /// What `form` does not have, put to what it has.
    pub fn fit(&mut self, form: Form) {
        if let What::Tolerance(t) = self {
            for r in &mut t.rows {
                let c = if r.characteristic.offered(form) {
                    r.characteristic
                } else {
                    Characteristic::Position
                };
                r.set_characteristic(c, form);
            }
        }
    }

    /// Whether it can be on `a`: a size for all but a weld, and a tolerance
    /// frame for a datum.
    pub fn goes_on(&self, a: &AnnKind) -> bool {
        match a {
            AnnKind::Dimension(d) => {
                !matches!(d.kind, crate::model::DimKind::Angle { .. })
                    && !matches!(self, What::Weld(_))
            }
            AnnKind::Symbol(s) => {
                matches!(self, What::Datum { .. }) && matches!(s.what, What::Tolerance(_))
            }
            _ => false,
        }
    }
}

/// Where a symbol on an annotation stands by itself (sheet mm), which its
/// `at` is measured from: a frame under a size, clear of the dimension line,
/// or beside a line that runs up the sheet; a finish after the size; a datum
/// from the middle of the dimension line, or of a frame.
pub fn home(what: &What, host: &crate::layout::AnnInfo, h: f64) -> P2 {
    let b = host.text_box.unwrap_or(host.bounds);
    match what {
        What::Tolerance(t) => {
            let above = if t.above.trim().is_empty() {
                0.0
            } else {
                1.6 * h
            };
            let upright = host.ends.is_some_and(|[p, q]| {
                (q[0] - p[0]).abs() < (q[1] - p[1]).abs() && b.size()[0] < b.size()[1]
            });
            if upright {
                [b.max[0] + 1.2 * h, b.center()[1] - h + above]
            } else {
                let line = host
                    .ends
                    .filter(|[p, q]| (q[1] - p[1]).abs() < 0.2 * (q[0] - p[0]).abs())
                    .map_or(b.max[1], |[p, q]| p[1].max(q[1]));
                [b.min[0], b.max[1].max(line) + 0.8 * h + above]
            }
        }
        What::Datum { .. } => host.ends.map_or(b.center(), |[p, q]| geom::mid(p, q)),
        What::Weld(_) | What::Finish(_) => [b.max[0] + 1.6 * h, b.max[1]],
    }
}

/// The first letter no datum of the drawing has (never I, O or Q, which read
/// as numbers), then AA, AB, …
pub fn next_datum(d: &Drawing) -> String {
    let used: Vec<&str> = d
        .annotations
        .iter()
        .filter_map(|a| match &a.kind {
            AnnKind::Symbol(Symbol {
                what: What::Datum { letter },
                ..
            }) => Some(letter.as_str()),
            _ => None,
        })
        .collect();
    let one: Vec<char> = ('A'..='Z').filter(|c| !"IOQ".contains(*c)).collect();
    let singles = one.iter().map(|c| c.to_string());
    let pairs = one
        .iter()
        .flat_map(|a| one.iter().map(move |b| format!("{a}{b}")));
    singles
        .chain(pairs)
        .find(|l| !used.contains(&l.as_str()))
        .unwrap_or_else(|| "A".into())
}

/// The datums a drawing has, in order, each once.
pub fn datums(d: &Drawing) -> Vec<String> {
    let mut out: Vec<String> = d
        .annotations
        .iter()
        .filter_map(|a| match &a.kind {
            AnnKind::Symbol(Symbol {
                what: What::Datum { letter },
                ..
            }) => Some(letter.clone()),
            _ => None,
        })
        .filter(|l| !l.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out
}

// --------------------------------------------------------------- pictures

/// A piece of a symbol's picture, millimetres, y down.
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Line(Vec<P2>),
    Dashed(Vec<P2>),
    Fill(Vec<P2>),
    /// `at` is where the baseline starts; `size` the font's em.
    Text {
        text: String,
        at: P2,
        size: f64,
    },
}

/// A symbol's picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub prims: Vec<Prim>,
    /// Its frame, or what stands in for one.
    pub frame: Option<Bounds>,
}

/// The flattening of the pictures' curves, mm on paper.
const TOL: f64 = 0.02;

fn circle(c: P2, r: f64) -> Prim {
    Prim::Line(geom::arc_points(c, r, 0.0, TAU, TOL))
}

fn curve(a: P2, b: P2, c: P2) -> Vec<P2> {
    (0..=12)
        .map(|i| {
            let t = f64::from(i) / 12.0;
            geom::lerp(geom::lerp(a, b, t), geom::lerp(b, c, t), t)
        })
        .collect()
}

/// A characteristic's sign, its middle at `at`, for a cap height `h`.
pub fn characteristic(c: Characteristic, at: P2, h: f64) -> Vec<Prim> {
    let p = |q: P2| geom::add(at, geom::mul(q, h));
    let line = |pts: &[P2]| Prim::Line(pts.iter().copied().map(p).collect());
    let arc = |closed: bool| {
        let mut pts = geom::arc_points([0.0, 0.5], 1.0, std::f64::consts::PI, TAU / 2.0, TOL);
        if closed {
            pts.push(pts[0]);
        }
        line(&pts)
    };
    let arrow = |dx: f64| {
        let (tail, tip) = ([-0.55 + dx, 0.75], [0.55 + dx, -0.78]);
        let u = geom::norm(geom::sub(tip, tail));
        let n = geom::perp(u);
        let base = geom::sub(tip, geom::mul(u, 0.72));
        [
            line(&[tail, base]),
            Prim::Fill(vec![
                p(tip),
                p(geom::add(base, geom::mul(n, 0.14))),
                p(geom::sub(base, geom::mul(n, 0.14))),
            ]),
        ]
    };
    use Characteristic::*;
    match c {
        Straightness => vec![line(&[[-1.0, 0.0], [1.0, 0.0]])],
        Flatness => vec![line(&[
            [-1.04, 0.5],
            [0.46, 0.5],
            [1.04, -0.5],
            [-0.46, -0.5],
            [-1.04, 0.5],
        ])],
        Circularity => vec![circle(at, 0.75 * h)],
        Cylindricity => vec![
            circle(at, 0.5 * h),
            line(&[[-0.87, 0.505], [0.0, -1.005]]),
            line(&[[0.0, 1.005], [0.87, -0.505]]),
        ],
        LineProfile => vec![arc(false)],
        SurfaceProfile => vec![arc(true)],
        Angularity => vec![line(&[[0.85, -0.5], [-0.95, 0.5], [0.95, 0.5]])],
        Perpendicularity => vec![
            line(&[[-0.95, 0.75], [0.95, 0.75]]),
            line(&[[0.0, 0.75], [0.0, -0.75]]),
        ],
        Parallelism => vec![
            line(&[[-0.72, 0.75], [0.14, -0.75]]),
            line(&[[-0.14, 0.75], [0.72, -0.75]]),
        ],
        Position => vec![
            circle(at, 0.6 * h),
            line(&[[-1.0, 0.0], [1.0, 0.0]]),
            line(&[[0.0, -1.0], [0.0, 1.0]]),
        ],
        Concentricity => vec![circle(at, 0.8 * h), circle(at, 0.42 * h)],
        Symmetry => vec![
            line(&[[-0.62, -0.5], [0.62, -0.5]]),
            line(&[[-1.0, 0.0], [1.0, 0.0]]),
            line(&[[-0.62, 0.5], [0.62, 0.5]]),
        ],
        Runout => arrow(0.0).into(),
        TotalRunout => {
            let mut out: Vec<Prim> = arrow(-0.38).into();
            out.extend(arrow(0.42));
            out.push(line(&[[-0.93, 0.75], [-0.13, 0.75]]));
            out
        }
    }
}

/// A run of text and signs from `at`, the middle of its left end; and its
/// width.
struct Run {
    prims: Vec<Prim>,
    x: f64,
    y: f64,
    h: f64,
    size: f64,
}

impl Run {
    fn new(at: P2, h: f64) -> Run {
        Run {
            prims: Vec::new(),
            x: at[0],
            y: at[1],
            h,
            size: font().size_for_cap_height(h),
        }
    }

    fn text(&mut self, t: &str) {
        if t.is_empty() {
            return;
        }
        self.prims.push(Prim::Text {
            text: t.to_owned(),
            at: [self.x, self.y + self.h / 2.0],
            size: self.size,
        });
        self.x += font().width(t, self.size);
    }

    fn gap(&mut self, k: f64) {
        self.x += self.h * k;
    }

    fn modifiers(&mut self, all: &[Modified]) {
        for m in all {
            let l = m.is.letters();
            self.gap(0.3);
            if l.len() == 1 {
                let r = 0.78 * self.h;
                let c = [self.x + r, self.y];
                let size = self.size * 0.76;
                self.prims.push(circle(c, r));
                self.prims.push(Prim::Text {
                    text: l.into(),
                    at: [
                        c[0] - font().width(l, size) / 2.0,
                        c[1] + self.h * 0.76 / 2.0,
                    ],
                    size,
                });
                self.x += 2.0 * r;
                if !m.amount.is_empty() {
                    self.gap(0.3);
                }
            } else {
                self.text(l);
            }
            self.text(&m.amount);
        }
    }
}

/// What a tolerance's cell holds, its middle left at `at`.
fn zone_run(r: &Row, at: P2, h: f64) -> Run {
    let mut run = Run::new(at, h);
    if r.zone == Zone::Sphere {
        run.text("S");
        run.gap(0.1);
    }
    if r.zone != Zone::Width {
        let c = [run.x + 0.52 * h, at[1]];
        run.prims.push(circle(c, 0.46 * h));
        run.prims.push(Prim::Line(vec![
            [c[0] - 0.4 * h, c[1] + 0.62 * h],
            [c[0] + 0.4 * h, c[1] - 0.62 * h],
        ]));
        run.gap(1.2);
    }
    run.text(&r.value);
    run.modifiers(&r.modifiers);
    run
}

fn datum_run(d: &DatumRef, at: P2, h: f64) -> Run {
    let mut run = Run::new(at, h);
    run.text(&d.letter);
    run.modifiers(&d.modifiers);
    run
}

/// One cell's contents alone, centred on `at`: the panel's.
pub fn zone_cell(r: &Row, h: f64) -> (Vec<Prim>, f64) {
    let run = zone_run(r, [0.0, 0.0], h);
    (run.prims, run.x)
}

pub fn datum_cell(d: &DatumRef, h: f64) -> (Vec<Prim>, f64) {
    let run = datum_run(d, [0.0, 0.0], h);
    (run.prims, run.x)
}

/// A tolerance's frame, its top-left corner at the origin. In ASME, rows of
/// one characteristic under each other are a composite: one sign for them.
pub fn tolerance(t: &Tolerance, form: Form, h: f64) -> Picture {
    frame_of(t, form, h).0
}

/// The row a leader leaves a tolerance's right side from: the first of the
/// longest, so it starts on the frame and not beside a shorter row.
pub fn longest_row(t: &Tolerance, form: Form, h: f64) -> usize {
    let ends = frame_of(t, form, h).1;
    let far = ends.iter().copied().fold(0.0, f64::max);
    ends.iter().position(|x| *x > far - 1e-6).unwrap_or(0)
}

/// A tolerance's picture, and where each of its rows ends.
fn frame_of(t: &Tolerance, form: Form, h: f64) -> (Picture, Vec<f64>) {
    let cell = 2.0 * h;
    let sign = 1.25 * cell;
    let mut prims = Vec::new();
    let mut ends: Vec<f64> = Vec::new();
    let row_of = |i: usize| t.rows.get(i).map(|r| r.characteristic);
    let mut i = 0;
    while i < t.rows.len() {
        let mut n = 1;
        while form.asme() && row_of(i + n) == row_of(i) {
            n += 1;
        }
        let top = i as f64 * cell;
        let tall = n as f64 * cell;
        prims.push(rect([0.0, top], [sign, top + tall]));
        prims.extend(characteristic(
            t.rows[i].characteristic,
            [sign / 2.0, top + tall / 2.0],
            h,
        ));
        for (k, r) in t.rows[i..i + n].iter().enumerate() {
            let y = top + k as f64 * cell;
            let mut x = sign;
            let mut add = |make: &dyn Fn(P2) -> Run| {
                let w = make([0.0, 0.0]).x;
                let wide = (w + h).max(cell);
                prims.push(rect([x, y], [x + wide, y + cell]));
                prims.extend(make([x + (wide - w) / 2.0, y + h]).prims);
                x += wide;
            };
            add(&|at| zone_run(r, at, h));
            for d in r.used() {
                add(&|at| datum_run(d, at, h));
            }
            ends.push(x);
        }
        i += n;
    }
    let right = ends.iter().copied().fold(0.0, f64::max);
    let frame = Bounds::new([0.0, 0.0], [right, t.rows.len() as f64 * cell]);
    if !t.above.trim().is_empty() {
        let mut run = Run::new([0.0, -h], h);
        run.text(t.above.trim());
        prims.extend(run.prims);
    }
    let picture = Picture {
        prims,
        frame: Some(frame),
    };
    (picture, ends)
}

fn rect(a: P2, b: P2) -> Prim {
    Prim::Line(vec![a, [b[0], a[1]], b, [a[0], b[1]], a])
}

/// How far a datum's triangle stands off what it is on.
pub const TRIANGLE: f64 = 1.45;

/// A datum feature: a triangle on `base`, a stem along `out` and the letter
/// in a box, its middle `off` from the base. Upright whichever way it goes.
pub fn datum(base: P2, out: P2, off: f64, letter: &str, h: f64) -> Picture {
    let out = geom::norm(out);
    let side = geom::perp(out);
    let size = font().size_for_cap_height(h);
    let w = font().width(letter, size);
    let half = [(w / 2.0 + 0.5 * h).max(h), h];
    // where the stem comes into the box
    let reach = |k: usize| {
        if out[k].abs() < 1e-9 {
            f64::INFINITY
        } else {
            half[k] / out[k].abs()
        }
    };
    let inside = reach(0).min(reach(1));
    let tip = geom::add(base, geom::mul(out, TRIANGLE * h));
    let off = off.max((TRIANGLE + 0.6) * h + inside);
    let c = geom::add(base, geom::mul(out, off));
    let foot = geom::mul(side, 0.85 * h);
    let frame = Bounds::new(geom::sub(c, half), geom::add(c, half));
    Picture {
        prims: vec![
            Prim::Fill(vec![geom::add(base, foot), geom::sub(base, foot), tip]),
            Prim::Line(vec![tip, geom::sub(c, geom::mul(out, inside))]),
            rect(frame.min, frame.max),
            Prim::Text {
                text: letter.to_owned(),
                at: [c[0] - w / 2.0, c[1] + h / 2.0],
                size,
            },
        ],
        frame: Some(frame),
    }
}

/// How high a finish's long leg goes for one limit under its line.
const LEG: f64 = 3.1;

/// A surface finish, the point of its V at the origin.
pub fn finish(f: &Finish, form: Form, h: f64) -> Picture {
    let size = font().size_for_cap_height(h);
    let wide = |t: &str| font().width(t, size);
    let below: Vec<String> = [Some(&f.limit), f.second.as_ref()]
        .into_iter()
        .flatten()
        .map(|l| f.limit_said(l, form))
        .filter(|l| !l.is_empty())
        .collect();
    let above = f.process.trim();
    let slope = (std::f64::consts::PI / 6.0).tan();
    let a = 1.4 * h;
    let b = if below.len() > 1 { LEG + 1.75 } else { LEG } * h;
    let line = below
        .iter()
        .map(String::as_str)
        .chain([above])
        .map(|t| wide(t) + 0.9 * h)
        .fold(3.0 * h, f64::max);
    let top = [b * slope, -b];
    let end = [top[0] + line, -b];
    let short = [-a * slope, -a];
    let mut prims = vec![Prim::Line(vec![short, [0.0, 0.0], top, end])];
    match f.made {
        Made::Any => {}
        Made::Removed => prims.push(Prim::Line(vec![short, [a * slope, -a]])),
        Made::NotRemoved => prims.push(circle([0.0, -a * 2.0 / 3.0], a / 3.0)),
    }
    // the bar over the V tells ISO 21920-1's from ISO 1302's
    if form == Form::Iso {
        prims.push(Prim::Line(vec![
            [short[0], -2.25 * h],
            [short[0] + 1.62 * h, -2.25 * h],
        ]));
    }
    if f.around {
        prims.push(circle(top, 0.55 * h));
    }
    for (i, t) in below.iter().enumerate() {
        prims.push(Prim::Text {
            text: t.clone(),
            at: [top[0] + 0.45 * h, top[1] + (1.5 + 1.75 * i as f64) * h],
            size,
        });
    }
    if !above.is_empty() {
        prims.push(Prim::Text {
            text: above.to_owned(),
            at: [top[0] + 0.45 * h, top[1] - 0.45 * h],
            size,
        });
    }
    prims.extend(lay(f.lay, [1.45 * h, -0.62 * h], h));
    Picture {
        prims,
        frame: Some(Bounds::new([short[0], -b], [end[0], 0.0])),
    }
}

/// A lay's sign, centred on `at`.
pub fn lay(l: Lay, at: P2, h: f64) -> Vec<Prim> {
    let r = 0.55 * h;
    let p = |x: f64, y: f64| [at[0] + x * r, at[1] + y * r];
    match l {
        Lay::None => vec![],
        Lay::Parallel => vec![
            Prim::Line(vec![p(-1.0, -0.45), p(1.0, -0.45)]),
            Prim::Line(vec![p(-1.0, 0.45), p(1.0, 0.45)]),
        ],
        Lay::Perpendicular => vec![
            Prim::Line(vec![p(-1.0, 1.0), p(1.0, 1.0)]),
            Prim::Line(vec![p(0.0, 1.0), p(0.0, -1.0)]),
        ],
        Lay::Crossed => vec![
            Prim::Line(vec![p(-1.0, -1.0), p(1.0, 1.0)]),
            Prim::Line(vec![p(1.0, -1.0), p(-1.0, 1.0)]),
        ],
        _ => {
            let size = font().size_for_cap_height(h);
            vec![Prim::Text {
                text: l.sign().into(),
                at: [at[0] - font().width(l.sign(), size) / 2.0, at[1] + h / 2.0],
                size,
            }]
        }
    }
}

/// A weld's sign on the line at `at`, standing over it (`up`) or hanging
/// under it, with its contour; and its width.
pub fn weld_sign(k: WeldKind, contour: Contour, at: P2, up: bool, h: f64) -> (Vec<Prim>, f64) {
    let s = if up { -1.0 } else { 1.0 };
    let p = |q: P2| [at[0] + q[0] * h, at[1] + s * q[1] * h];
    let line = |pts: &[P2]| Prim::Line(pts.iter().copied().map(p).collect());
    // the upright is on the left, whichever side the weld is
    let (mut out, w, top) = match k {
        WeldKind::None => return (vec![], 0.0),
        WeldKind::Fillet => (vec![line(&[[0.0, 0.0], [0.0, 1.5], [1.5, 0.0]])], 1.5, 1.5),
        WeldKind::Square => (
            vec![
                line(&[[0.3, 0.0], [0.3, 1.5]]),
                line(&[[0.95, 0.0], [0.95, 1.5]]),
            ],
            1.25,
            1.5,
        ),
        WeldKind::V => (
            vec![line(&[[0.0, 1.45], [0.85, 0.0], [1.7, 1.45]])],
            1.7,
            1.45,
        ),
        WeldKind::Bevel => (
            vec![
                line(&[[0.2, 0.0], [0.2, 1.45]]),
                line(&[[0.2, 0.0], [1.2, 1.45]]),
            ],
            1.3,
            1.45,
        ),
        WeldKind::U => {
            let mut cup = curve([0.0, 1.5], [0.0, 0.6], [0.8, 0.6]);
            cup.extend(curve([0.8, 0.6], [1.6, 0.6], [1.6, 1.5]));
            (vec![line(&[[0.8, 0.0], [0.8, 0.6]]), line(&cup)], 1.6, 1.5)
        }
        WeldKind::J => (
            vec![
                line(&[[0.2, 0.0], [0.2, 1.5]]),
                line(&curve([0.2, 0.6], [1.1, 0.6], [1.1, 1.5])),
            ],
            1.2,
            1.5,
        ),
        WeldKind::Plug => (
            vec![line(&[[0.0, 0.0], [0.0, 1.1], [1.9, 1.1], [1.9, 0.0]])],
            1.9,
            1.1,
        ),
    };
    if contour != Contour::None {
        // over a fillet's slope, else over the top
        let (a, b, away) = if k == WeldKind::Fillet {
            (
                [0.32, 1.83],
                [1.83, 0.32],
                [std::f64::consts::FRAC_1_SQRT_2; 2],
            )
        } else {
            let (m, v) = (w / 2.0, top + 0.42);
            ([m - 0.8, v], [m + 0.8, v], [0.0, 1.0])
        };
        let mid = geom::mid(a, b);
        out.push(match contour {
            Contour::Convex => line(&curve(a, geom::add(mid, geom::mul(away, 0.75)), b)),
            Contour::Concave => {
                // moved out, so its middle stays clear of the sign
                let by = geom::mul(away, 0.4);
                let c = geom::sub(geom::add(mid, by), geom::mul(away, 0.75));
                line(&curve(geom::add(a, by), c, geom::add(b, by)))
            }
            _ => line(&[a, b]),
        });
    }
    (out, w * h)
}

/// A weld symbol, its leader meeting its line at the origin; `flip`: at the
/// line's right end, the line running left from there.
pub fn weld(k: &Weld, form: Form, h: f64, flip: bool) -> Picture {
    let size = font().size_for_cap_height(h);
    let wide = |t: &str| font().width(t, size);
    let iso = !form.asme();
    let both = k.arrow.kind != WeldKind::None && k.other.kind != WeldKind::None;
    // the same weld on both sides stands on one line
    let alike = both && k.arrow == k.other;
    let gap = if iso && !alike { 0.75 * h } else { 0.0 };
    // ISO: the arrow side over the solid line, the other under the dashed;
    // AWS: the arrow side under the line, the other over it
    let sides: Vec<(&WeldSide, bool, f64)> = [
        (&k.arrow, iso, 0.0),
        (&k.other, !iso, if iso { gap } else { 0.0 }),
    ]
    .into_iter()
    .filter(|(s, ..)| s.kind != WeldKind::None)
    .collect();
    let mut prims = Vec::new();
    let sizes = sides
        .iter()
        .map(|(s, ..)| wide(&s.size_said(form, k.leg)))
        .fold(0.0, f64::max);
    let start = 1.6 * h;
    let mut end = start + 4.0 * h;
    let texts = |t: &str, x: f64, y: f64| Prim::Text {
        text: t.to_owned(),
        at: [x, y],
        size,
    };
    for (s, up, y) in &sides {
        let x = start + sizes + 0.4 * h;
        let line = if *up { y - 0.35 * h } else { y + 1.35 * h };
        let said = s.size_said(form, k.leg);
        if !said.is_empty() {
            let clear = if matches!(s.kind, WeldKind::V | WeldKind::U) {
                0.6
            } else {
                0.35
            };
            prims.push(texts(&said, x - clear * h - wide(&said), line));
        }
        let (sign, w) = weld_sign(s.kind, s.contour, [x, *y], *up, h);
        prims.extend(sign);
        let clear = if s.contour == Contour::None {
            0.45
        } else {
            0.85
        };
        let mut to = x + w + clear * h;
        let long = s.length_said(form);
        if !long.is_empty() {
            prims.push(texts(&long, to, line));
            to += wide(&long);
        }
        end = end.max(to + 0.6 * h);
    }
    prims.push(Prim::Line(vec![[0.0, 0.0], [end, 0.0]]));
    if iso && !alike {
        prims.push(Prim::Dashed(vec![[0.9 * h, gap], [end - 0.2 * h, gap]]));
    }
    let (joint, far, dir) = if flip {
        (end, 0.0, -1.0)
    } else {
        (0.0, end, 1.0)
    };
    if k.round {
        prims.push(circle([joint, 0.0], 0.6 * h));
    }
    if k.site {
        let y = -3.6 * h;
        prims.push(Prim::Line(vec![[joint, 0.0], [joint, y]]));
        prims.push(Prim::Fill(vec![
            [joint, y],
            [joint + 1.5 * h, y + 0.6 * h],
            [joint, y + 1.2 * h],
        ]));
    }
    let process = k.process.trim();
    if !process.is_empty() {
        prims.push(Prim::Line(vec![
            [far + dir * h, -h],
            [far, 0.0],
            [far + dir * h, h],
        ]));
        let x = far + dir * 1.2 * h;
        let x = if flip { x - wide(process) } else { x };
        prims.push(texts(process, x, h / 2.0));
    }
    let mut out = Picture {
        prims,
        frame: Some(Bounds::new([0.0, -2.0 * h], [end, 2.0 * h])),
    };
    if flip {
        out = out.moved([-end, 0.0]);
    }
    out
}

impl Prim {
    /// Its points through `f`; a text's direction is the caller's.
    pub fn map(self, f: &impl Fn(P2) -> P2) -> Prim {
        match self {
            Prim::Line(p) => Prim::Line(p.into_iter().map(f).collect()),
            Prim::Dashed(p) => Prim::Dashed(p.into_iter().map(f).collect()),
            Prim::Fill(p) => Prim::Fill(p.into_iter().map(f).collect()),
            Prim::Text { text, at, size } => Prim::Text {
                text,
                at: f(at),
                size,
            },
        }
    }

    pub fn bounds(&self) -> Bounds {
        match self {
            Prim::Line(p) | Prim::Dashed(p) | Prim::Fill(p) => Bounds::of(p.iter().copied()),
            Prim::Text { text, at, size } => Bounds::new(
                [at[0], at[1] - font().cap_height(*size)],
                [at[0] + font().width(text, *size), at[1]],
            ),
        }
    }
}

impl Picture {
    pub fn moved(self, by: P2) -> Picture {
        Picture {
            prims: self
                .prims
                .into_iter()
                .map(|p| p.map(&|q| geom::add(q, by)))
                .collect(),
            frame: self
                .frame
                .map(|b| Bounds::new(geom::add(b.min, by), geom::add(b.max, by))),
        }
    }

    pub fn bounds(&self) -> Bounds {
        self.prims
            .iter()
            .fold(Bounds::EMPTY, |b, p| b.union(&p.bounds()))
    }
}
