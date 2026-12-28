//! Units: the one place a value meets the unit a person
//! reads and types it in. Everything inside the app is in millimetres
//! and degrees (masses in kilograms), the engine, the files and every
//! expression kept; a document's [`Units`] is how it reads at the edge,
//! and every label, field, panel, drawing and export of a value goes
//! through it:
//!
//! - [`Units::show`]: a value and what it measures ([`Quantity`]) as it
//!   reads, `2 in`, `30°`, `0.284 lb/in³`; [`Units::number`] without the
//!   unit (a dimension's text), [`Units::field`] to type over.
//! - [`Units::read`]: what is typed into a value: a bare number in the
//!   document's unit, any unit written as such (`10mm` in an inch part).
//! - [`Units::keep`] and [`Units::typed`]: an expression as kept and as
//!   typed. A kept expression is in millimetres, so a file means the same
//!   whatever unit it is read in: `=width/2 + 1` typed in inches is kept
//!   `=width/2 + 1in` and reads back as typed, and a variable with no
//!   unit used as a length is one in the unit it was typed in
//!   (equations: bare numbers in the document's units, without
//!   a part's lengths changing when its unit does).
//!
//! Each document keeps its unit, a new one taking Settings'; mass and density
//! follow the length as the usual unit systems do (mm and cm: g, m: kg, in and
//! ft: lb); decimals only. A density in millimetres reads in g/cm³, as
//! materials are given, not g/mm³.

use crate::document::Variable;
use crate::expr::{self, ExprError, Kind, Node, Op, Spanned};
use cad_words::Shown;
use cad_words::core::units as words;
use serde::{Deserialize, Serialize};
use std::fmt;

/// A length in millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Length(pub f64);

impl Length {
    pub const ZERO: Length = Length(0.0);

    pub fn mm(value: f64) -> Self {
        Length(value)
    }

    pub fn from_unit(value: f64, unit: LengthUnit) -> Self {
        Length(value * unit.mm())
    }

    /// Value expressed in `unit`.
    pub fn to(self, unit: LengthUnit) -> f64 {
        self.0 / unit.mm()
    }
}

/// An angle in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Angle(pub f64);

impl Angle {
    pub fn deg(value: f64) -> Self {
        Angle(value)
    }

    /// 360°: a circular pattern's angle unless told.
    pub fn whole_turn() -> Self {
        Angle(360.0)
    }

    pub fn from_radians(value: f64) -> Self {
        Angle(value.to_degrees())
    }

    pub fn to_radians(self) -> f64 {
        self.0.to_radians()
    }
}

/// A length unit: a document's (Settings', Get Started's, a drawing's)
/// and what a typed number may say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LengthUnit {
    #[default]
    Mm,
    Cm,
    M,
    In,
    Ft,
}

impl LengthUnit {
    pub const ALL: [LengthUnit; 5] = [
        LengthUnit::Mm,
        LengthUnit::Cm,
        LengthUnit::M,
        LengthUnit::In,
        LengthUnit::Ft,
    ];

    /// Millimetres per unit.
    pub fn mm(self) -> f64 {
        match self {
            LengthUnit::Mm => 1.0,
            LengthUnit::Cm => 10.0,
            LengthUnit::M => 1000.0,
            LengthUnit::In => 25.4,
            LengthUnit::Ft => 304.8,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            LengthUnit::Mm => "mm",
            LengthUnit::Cm => "cm",
            LengthUnit::M => "m",
            LengthUnit::In => "in",
            LengthUnit::Ft => "ft",
        }
    }

    /// The unit inside a sentence: "millimetres".
    pub fn in_words(self) -> &'static str {
        match self {
            LengthUnit::Mm => words::MILLIMETRES.text(),
            LengthUnit::Cm => words::CENTIMETRES.text(),
            LengthUnit::M => words::METRES.text(),
            LengthUnit::In => words::INCHES.text(),
            LengthUnit::Ft => words::FEET.text(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LengthUnit::Mm => words::MILLIMETRES_MM.text(),
            LengthUnit::Cm => words::CENTIMETRES_CM.text(),
            LengthUnit::M => words::METRES_M.text(),
            LengthUnit::In => words::INCHES_IN.text(),
            LengthUnit::Ft => words::FEET_FT.text(),
        }
    }

    /// The decimals a drawing in this unit shows unless told otherwise: a tenth of a millimetre (ISO's), .123 for inches
    /// (ANSI's); choosing a unit brings them, as a unit system brings its
    /// decimals.
    pub fn precision(self) -> u8 {
        match self {
            LengthUnit::Mm => 1,
            LengthUnit::Cm => 2,
            LengthUnit::M | LengthUnit::In | LengthUnit::Ft => 3,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text.trim().to_ascii_lowercase().as_str() {
            "mm" | "millimeter" | "millimetre" | "millimeters" | "millimetres" => LengthUnit::Mm,
            "cm" | "centimeter" | "centimetre" => LengthUnit::Cm,
            "m" | "meter" | "metre" | "meters" | "metres" => LengthUnit::M,
            "in" | "inch" | "inches" | "\"" => LengthUnit::In,
            "ft" | "foot" | "feet" | "'" => LengthUnit::Ft,
            _ => return None,
        })
    }

    /// The expression language's word for it.
    pub fn word(self) -> expr::Unit {
        match self {
            LengthUnit::Mm => expr::Unit::Mm,
            LengthUnit::Cm => expr::Unit::Cm,
            LengthUnit::M => expr::Unit::M,
            LengthUnit::In => expr::Unit::In,
            LengthUnit::Ft => expr::Unit::Ft,
        }
    }

    /// The mass unit a document in this length reads masses in, as the
    /// usual unit systems pair them (MMGS, CGS, MKS, IPS).
    pub fn mass(self) -> MassUnit {
        match self {
            LengthUnit::Mm | LengthUnit::Cm => MassUnit::G,
            LengthUnit::M => MassUnit::Kg,
            LengthUnit::In | LengthUnit::Ft => MassUnit::Lb,
        }
    }
}

impl fmt::Display for LengthUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.suffix())
    }
}

/// A mass unit: the one a document's length brings ([`LengthUnit::mass`]),
/// the one a mass's size wants ([`Units::show_mass`]), or the one chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MassUnit {
    G,
    Kg,
    /// A tonne, a thousand kilograms.
    T,
    Lb,
}

impl MassUnit {
    pub const ALL: [MassUnit; 4] = [MassUnit::G, MassUnit::Kg, MassUnit::T, MassUnit::Lb];

    pub fn label(self) -> &'static str {
        match self {
            MassUnit::G => words::GRAMS_G.text(),
            MassUnit::Kg => words::KILOGRAMS_KG.text(),
            MassUnit::T => words::TONNES_T.text(),
            MassUnit::Lb => words::POUNDS_LB.text(),
        }
    }

    /// The unit its suffix names.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.suffix() == text)
    }

    /// The decimals a label shows of a mass in it.
    fn decimals(self) -> usize {
        match self {
            MassUnit::G => 2,
            MassUnit::Kg | MassUnit::T | MassUnit::Lb => 3,
        }
    }

    /// Kilograms per unit.
    pub fn kg(self) -> f64 {
        match self {
            MassUnit::G => 1e-3,
            MassUnit::Kg => 1.0,
            MassUnit::T => 1000.0,
            MassUnit::Lb => 0.453_592_37,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            MassUnit::G => "g",
            MassUnit::Kg => "kg",
            MassUnit::T => "t",
            MassUnit::Lb => "lb",
        }
    }
}

/// Kilograms per mass word typed: g, kg, t, lb, oz.
fn mass_word(word: &str) -> Option<f64> {
    Some(match word.to_ascii_lowercase().as_str() {
        "g" | "gram" | "grams" => 1e-3,
        "kg" | "kilogram" | "kilograms" => 1.0,
        "t" | "tonne" | "tonnes" => 1000.0,
        "lb" | "lbs" | "pound" | "pounds" => 0.453_592_37,
        "oz" | "ounce" | "ounces" => 0.028_349_523_125,
        _ => return None,
    })
}

/// How much of the app's own unit of `q` a unit written after a number
/// is: `kg`, `lb` for a mass; `g/cm³`, `kg/m3` for a density; `in²`,
/// `mm2` for an area; `cm³` for a volume.
fn per_word(word: &str, q: Quantity) -> Option<f64> {
    let w = word.trim().to_ascii_lowercase().replace(' ', "");
    let power = |w: &str, n: char, digit: &str| {
        w.strip_suffix(n)
            .or_else(|| w.strip_suffix(&format!("^{digit}")))
            .or_else(|| w.strip_suffix(digit))
            .and_then(LengthUnit::parse)
            .map(LengthUnit::mm)
    };
    match q {
        Quantity::Mass => mass_word(&w),
        Quantity::Area => power(&w, '²', "2").map(|l| l * l),
        Quantity::Volume => power(&w, '³', "3").map(|l| l * l * l),
        Quantity::Density => {
            let (m, l) = w.split_once('/')?;
            let l = power(l, '³', "3")? / 1000.0;
            Some(mass_word(m)? / (l * l * l))
        }
        Quantity::Length => LengthUnit::parse(&w).map(LengthUnit::mm),
        _ => None,
    }
}

/// Where the unit written after a number starts: its first letter, but
/// not the `e` of an exponent (`1.2e-3`, `5E4`), which is the number's, as
/// a density's field writes one.
fn unit_start(t: &str) -> Option<usize> {
    let b = t.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    t.char_indices().find_map(|(i, c)| {
        if !c.is_alphabetic() {
            return None;
        }
        let exponent = matches!(c, 'e' | 'E')
            && i > 0
            && (b[i - 1].is_ascii_digit() || b[i - 1] == b'.')
            && (digit(i + 1) || (matches!(b.get(i + 1), Some(b'+' | b'-')) && digit(i + 2)));
        (!exponent).then_some(i)
    })
}

/// A number as typed into a mass or a density: commas only between
/// thousands ("7,850", "1,200.5"), spaces and underscores ignored. "1,5"
/// is refused, as every other field refuses it: it read as 15.
pub fn plain_number(num: &str) -> Option<f64> {
    let num = num.replace(['_', ' '], "");
    let whole = num.split('.').next().unwrap_or_default();
    let digits = whole.trim_start_matches(['-', '+']);
    let mut groups = digits.split(',');
    let first = groups.next().unwrap_or_default();
    let grouped = digits.contains(',');
    if grouped && !(1..=3).contains(&first.len()) {
        return None;
    }
    if groups.any(|g| g.len() != 3 || !g.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    num.replace(',', "").parse().ok()
}

/// What a value measures, so it reads in its unit. Each is kept in
/// the app's own units: millimetres, mm², mm³, degrees, kilograms, kg/m³
/// (a material's density, as libraries give it) and kg·mm² (inertia, as
/// the engine gives it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quantity {
    Length,
    Angle,
    /// A count, a ratio, a factor: no unit.
    Number,
    Area,
    Volume,
    Mass,
    Density,
    /// A moment or product of inertia.
    Inertia,
}

impl From<Kind> for Quantity {
    fn from(k: Kind) -> Quantity {
        match k {
            Kind::Length => Quantity::Length,
            Kind::Angle => Quantity::Angle,
            Kind::Number => Quantity::Number,
        }
    }
}

impl Quantity {
    /// The kind of expression a field of it takes, if it takes one.
    pub fn kind(self) -> Option<Kind> {
        match self {
            Quantity::Length => Some(Kind::Length),
            Quantity::Angle => Some(Kind::Angle),
            Quantity::Number => Some(Kind::Number),
            _ => None,
        }
    }
}

/// What a value names: the document's variables (each one's value in
/// the app's units, and its kind), for reading and keeping expressions.
pub trait Scope {
    fn value(&self, name: &str) -> Option<f64>;
    fn kind(&self, name: &str) -> Option<Kind>;
}

/// No variables: a field outside a document, or one that takes none.
pub struct NoScope;

impl Scope for NoScope {
    fn value(&self, _: &str) -> Option<f64> {
        None
    }
    fn kind(&self, _: &str) -> Option<Kind> {
        None
    }
}

/// A document's variables as a [`Scope`]: `&Vars(doc.variables())`.
pub struct Vars<'a>(pub &'a [Variable]);

impl Scope for Vars<'_> {
    fn value(&self, name: &str) -> Option<f64> {
        self.0
            .iter()
            .find(|v| v.name == name && v.error.is_none())
            .map(|v| v.value)
    }

    fn kind(&self, name: &str) -> Option<Kind> {
        let source = |n: &str| {
            self.0
                .iter()
                .find(|v| v.name == n)
                .map(|v| v.expression.clone())
        };
        self.0
            .iter()
            .any(|v| v.name == name)
            .then(|| expr::kind_of_variable(name, &source))
    }
}

/// A document's units: kept with it, a new one taking
/// Settings'. Every value shown or typed in the document goes through
/// its [`Units::show`] and [`Units::read`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Units {
    pub length: LengthUnit,
    /// The unit every mass reads in, where the user chose one; none: the one
    /// its size wants ([`Units::mass_unit`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<MassUnit>,
}

/// Functions whose value is of their arguments' kind, so a bare number
/// among their arguments is a length where they are one.
const KEEPS_KIND: [&str; 6] = ["min", "max", "abs", "round", "floor", "ceil"];

impl Units {
    /// Millimetres: a document from before units, and the app's own.
    pub const MM: Units = Units {
        length: LengthUnit::Mm,
        mass: None,
    };

    pub fn of(length: LengthUnit) -> Units {
        Units { length, mass: None }
    }

    /// The unit a mass is typed in and an inertia reads in: the one chosen,
    /// else the length's.
    pub fn mass(self) -> MassUnit {
        self.mass.unwrap_or(self.length.mass())
    }

    /// The unit a mass of `kg` reads in: the one chosen; else, where the units are metric, grams
    /// below a kilogram, kilograms from one and tonnes from ten (a car stays in kilograms, a
    /// building does not); a pound stays a pound.
    pub fn mass_unit(self, kg: f64) -> MassUnit {
        self.mass.unwrap_or(match self.length.mass() {
            MassUnit::Lb => MassUnit::Lb,
            _ if kg.abs() >= 1e4 => MassUnit::T,
            _ if kg.abs() >= 1.0 => MassUnit::Kg,
            _ => MassUnit::G,
        })
    }

    /// The units a density reads in: the document's mass over its length
    /// cubed, but g/cm³ in millimetres, as materials are given, where
    /// g/mm³ made a plastic 1.24e-3.
    fn density_units(self) -> (MassUnit, LengthUnit) {
        match self.length {
            LengthUnit::Mm => (MassUnit::G, LengthUnit::Cm),
            l => (l.mass(), l),
        }
    }

    /// How much of the app's own unit one shown unit of `q` is.
    pub fn per(self, q: Quantity) -> f64 {
        let l = self.length.mm();
        let m = self.mass().kg();
        let (dm, dl) = self.density_units();
        match q {
            Quantity::Length => l,
            Quantity::Area => l * l,
            Quantity::Volume => l * l * l,
            Quantity::Mass => m,
            // kg/m³ inside; the length in metres
            Quantity::Density => dm.kg() / (dl.mm() / 1000.0).powi(3),
            Quantity::Inertia => m * l * l,
            Quantity::Angle | Quantity::Number => 1.0,
        }
    }

    /// `v` (the app's units) in the shown unit.
    pub fn shown(self, v: f64, q: Quantity) -> f64 {
        v / self.per(q)
    }

    /// `v` in the shown unit in the app's units.
    pub fn internal(self, v: f64, q: Quantity) -> f64 {
        v * self.per(q)
    }

    /// The unit `q` reads in: `in`, `in²`, `lb/in³`, `°`, none.
    pub fn suffix(self, q: Quantity) -> String {
        let l = self.length.suffix();
        let m = self.mass().suffix();
        let (dm, dl) = self.density_units();
        match q {
            Quantity::Length => l.into(),
            Quantity::Area => format!("{l}²"),
            Quantity::Volume => format!("{l}³"),
            Quantity::Mass => m.into(),
            Quantity::Density => format!("{}/{}³", dm.suffix(), dl.suffix()),
            Quantity::Inertia => format!("{m}·{l}²"),
            Quantity::Angle => "°".into(),
            Quantity::Number => String::new(),
        }
    }

    /// The decimals a label shows of `q` (trailing zeros dropped): about
    /// a hundredth of a millimetre in every unit (MMGS .12,
    /// IPS .123). Densities and inertias read to four figures instead.
    fn decimals(self, q: Quantity) -> usize {
        match q {
            Quantity::Angle => 2,
            Quantity::Number => 3,
            Quantity::Mass => self.mass().decimals(),
            _ => match self.length {
                LengthUnit::Mm => 2,
                LengthUnit::Cm | LengthUnit::In => 3,
                LengthUnit::Ft => 4,
                LengthUnit::M => 5,
            },
        }
    }

    /// `v` as a label writes its number, without the unit: `2`, `0.375`. To
    /// be read: `Shown` draws it with the language's decimal mark, and
    /// `Shown::kept` is what may be stored, sent or read back.
    pub fn number(self, v: f64, q: Quantity) -> Shown {
        let shown = self.shown(v, q);
        Shown::new(match q {
            Quantity::Density | Quantity::Inertia => figures(shown, 4),
            _ => expr::format_number(shown, self.decimals(q)),
        })
    }

    /// The one way a value reads: `2 in`, `30°`, `1.5 in²`, `12`; a mass in
    /// the unit its size wants ([`Units::mass_unit`]).
    pub fn show(self, v: f64, q: Quantity) -> Shown {
        if q == Quantity::Mass {
            let unit = self.mass_unit(v);
            let n = expr::format_number(v / unit.kg(), unit.decimals());
            return Shown::new(format!("{n} {}", unit.suffix()));
        }
        let number = self.number(v, q);
        let n = number.kept();
        match q {
            Quantity::Number => number,
            Quantity::Angle => Shown::new(format!("{n}°")),
            _ => Shown::new(format!("{n} {}", self.suffix(q))),
        }
    }

    /// A mass as a title block or a note reads it: in the
    /// unit its size wants ([`Units::mass_unit`]), to four figures, a whole
    /// number past them, so a part of a few kilograms reads in kilograms, not
    /// thousands of grams.
    pub fn show_mass(self, kg: f64) -> Shown {
        let unit = self.mass_unit(kg);
        let (v, unit) = (kg / unit.kg(), unit.suffix());
        let whole = if v.abs() >= 1.0 {
            v.abs().log10().floor() as i32 + 1
        } else {
            1
        };
        Shown::new(format!(
            "{} {unit}",
            expr::format_number(v, (4 - whole).max(0) as usize)
        ))
    }

    /// A mass, an area or a volume of something that may be a screw or a
    /// boat, as an assembly's Mass Properties lists it:
    /// square and cubic metres (a tenth of one is enough) and
    /// cubic centimetres once there are as many, where the
    /// units are metric; else as [`Units::show`] has it.
    pub fn show_any_size(self, v: f64, q: Quantity) -> Shown {
        let metric = matches!(self.length, LengthUnit::Mm | LengthUnit::Cm | LengthUnit::M);
        match q {
            Quantity::Area if metric && v.abs() >= 1e6 => {
                Shown::new(format!("{} m²", expr::format_number(v * 1e-6, 2)))
            }
            Quantity::Volume if metric && v.abs() >= 1e8 => {
                Shown::new(format!("{} m³", expr::format_number(v * 1e-9, 3)))
            }
            // (a hundred cubic centimetres: six figures of the millimetre's)
            Quantity::Volume if metric && v.abs() >= 1e5 => {
                Shown::new(format!("{} cm³", expr::format_number(v * 1e-3, 1)))
            }
            _ => self.show(v, q),
        }
    }

    /// The text a field opens on to be typed over: its number in the
    /// shown unit, to a ten-thousandth of a millimetre, no unit (a bare
    /// number is the document's).
    pub fn field(self, v: f64, q: Quantity) -> String {
        let decimals = match q {
            Quantity::Length | Quantity::Area | Quantity::Volume => match self.length {
                LengthUnit::Mm => 4,
                LengthUnit::Cm => 5,
                LengthUnit::In => 6,
                LengthUnit::Ft | LengthUnit::M => 7,
            },
            Quantity::Mass => 6,
            Quantity::Density | Quantity::Inertia => return figures(self.shown(v, q), 6),
            Quantity::Angle | Quantity::Number => 4,
        };
        expr::format_number(self.shown(v, q), decimals)
    }

    /// The one way typed text reads as a value of `q`, in the app's
    /// units: a bare number in the document's unit, any unit written
    /// converted (`10mm`, `1/2in`, `2 kg`), arithmetic, and for a length,
    /// an angle or a number the document's variables (`scope`).
    pub fn read(self, text: &str, q: Quantity, scope: &dyn Scope) -> Result<f64, ExprError> {
        match q {
            Quantity::Length | Quantity::Angle | Quantity::Number => {
                let kind = q.kind().unwrap_or_default();
                let kept = self.keep(text, kind, scope);
                expr::value_of(&kept, kind, &|n| scope.value(n))
            }
            _ => {
                // a number, perhaps with thousands marked ("7,850"), and
                // perhaps its unit ("2.7 g/cm³", "3 lb", "12 in²")
                let t = text.trim();
                let (num, word) = match unit_start(t) {
                    Some(i) => (t[..i].trim(), t[i..].trim()),
                    None => (t, ""),
                };
                let v = match plain_number(num) {
                    Some(v) => v,
                    None => expr::value_of(num, Kind::Number, &|_| None)?,
                };
                let per = if word.is_empty() {
                    self.per(q)
                } else {
                    per_word(word, q).ok_or_else(|| {
                        ExprError::Unit(words::word_is_not_a_unit_of(self.suffix(q), word))
                    })?
                };
                Ok(v * per)
            }
        }
    }

    /// `text` typed in this document as a field of `kind` keeps it (in
    /// millimetres): each bare length given the document's unit
    /// (`=width/2 + 1` in inches is `=width/2 + 1in`), a millimetre taken
    /// off. Unchanged in a millimetre document, and in any for an angle or
    /// a number.
    pub fn keep(self, text: &str, kind: Kind, scope: &dyn Scope) -> String {
        rebase(text, kind, self.length, LengthUnit::Mm, scope, true)
    }

    /// An expression as kept, as it is typed in this document: what
    /// [`Units::keep`] did undone (`=width/2 + 1in` reads `=width/2 + 1`
    /// in inches, a bare length kept in millimetres reads `5mm`).
    pub fn typed(self, kept: &str, kind: Kind, scope: &dyn Scope) -> String {
        rebase(kept, kind, LengthUnit::Mm, self.length, scope, true)
    }

    /// A variable's text as kept: as [`Units::keep`], of the kind its
    /// text says (a length when it names one or a length's unit; a plain
    /// number stays a number, a length only where it is used as one).
    /// A unit is taken off only where the text stays a length without
    /// it: a variable's text is all that says it is one, so `3in` in
    /// inches stays `3in` and `76.2mm` in millimetres `76.2mm` (taken
    /// off, either would be the number it was not), where `=len/2 + 1in`
    /// reads `=len/2 + 1`.
    pub fn keep_variable(self, text: &str, scope: &dyn Scope) -> String {
        variable_rebase(text, self.length, LengthUnit::Mm, scope)
    }

    /// A variable's text as typed in this document ([`Units::typed`]),
    /// its units taken off as [`Units::keep_variable`] says.
    pub fn typed_variable(self, kept: &str, scope: &dyn Scope) -> String {
        variable_rebase(kept, LengthUnit::Mm, self.length, scope)
    }
}

/// A variable's text from `from` to `to`, its kind kept: `to`'s units
/// taken off only where it is still a length without them.
fn variable_rebase(text: &str, from: LengthUnit, to: LengthUnit, scope: &dyn Scope) -> String {
    let kind = variable_kind(text, scope);
    let stripped = rebase(text, kind, from, to, scope, true);
    if variable_kind(&stripped, scope) == kind {
        stripped
    } else {
        rebase(text, kind, from, to, scope, false)
    }
}

/// The kind a variable's text says, a plain number where it says none.
fn variable_kind(text: &str, scope: &dyn Scope) -> Kind {
    expr::parse(text)
        .ok()
        .and_then(|e| e.kind(&|n| scope.kind(n)))
        .unwrap_or(Kind::Number)
}

/// `v` to `n` significant figures, trailing zeros dropped, in powers of
/// ten outside a thousandth to ten thousand (a 10 mm steel cube's inertia
/// is 1.308e-7 kg·m²).
fn figures(v: f64, n: i32) -> String {
    let a = v.abs();
    if a < 1e-15 {
        "0".into()
    } else if (1e-3..1e4).contains(&a) {
        let decimals = (n - 1 - a.log10().floor() as i32).max(0) as usize;
        expr::format_number(v, decimals)
    } else {
        format!("{v:.*e}", (n - 1) as usize)
    }
}

/// `text`, a length expression in `from`, written in `to`: each length
/// with no unit (a number, or a variable with none) given `from`'s, and
/// with `strip` each `to` written taken off, the rest as typed. Unchanged
/// when the two are one, for any other kind, and for a text that does not
/// read.
fn rebase(
    text: &str,
    kind: Kind,
    from: LengthUnit,
    to: LengthUnit,
    scope: &dyn Scope,
    strip: bool,
) -> String {
    if kind != Kind::Length || from == to {
        return text.to_owned();
    }
    let Ok(tree) = expr::parse_spanned(text) else {
        return text.to_owned();
    };
    let mut r = Rebase {
        text,
        from: from.word(),
        to: to.word(),
        scope,
        strip,
        edits: Vec::new(),
    };
    r.length(&tree);
    let mut edits = r.edits;
    edits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (start, end, with) in edits {
        out.replace_range(start..end, &with);
    }
    out
}

struct Rebase<'a> {
    text: &'a str,
    from: expr::Unit,
    to: expr::Unit,
    scope: &'a dyn Scope,
    /// Whether `to`'s unit written is taken off (a field's text, whose
    /// field says its kind) or kept (a variable's, which says its own).
    strip: bool,
    /// Bytes to replace and with what, an insertion an empty range.
    edits: Vec<(usize, usize, String)>,
}

impl Rebase<'_> {
    /// Whether `n` has no length of its own: a number, a variable with no
    /// unit, a ratio of two lengths.
    fn bare(&self, n: &Spanned) -> bool {
        n.expr().kind(&|v| self.scope.kind(v)) != Some(Kind::Length)
    }

    /// `n` stands where a length does.
    fn length(&mut self, n: &Spanned) {
        if self.bare(n) {
            self.tag(n);
            return;
        }
        match &n.node {
            Node::Group(a) | Node::Neg(a) => self.length(a),
            Node::Bin(Op::Add | Op::Sub, a, b) => {
                self.length(a);
                self.length(b);
            }
            Node::Bin(Op::Mul, a, b) => match (self.bare(a), self.bare(b)) {
                (false, true) => self.length(a),
                (true, false) => self.length(b),
                _ => {}
            },
            Node::Bin(Op::Div, a, b) if self.bare(b) => self.length(a),
            Node::Unit(a, u, word) if self.strip && *u == self.to && self.bare(a) => {
                self.strip(a, word)
            }
            Node::Call(name, args) if KEEPS_KIND.contains(&name.as_str()) => {
                args.iter().for_each(|a| self.length(a))
            }
            _ => {}
        }
    }

    /// Whether a unit written straight after `n` scales all of it: a
    /// number as written, a group, either negated.
    fn takes_unit(&self, n: &Spanned) -> bool {
        match &n.node {
            Node::Num(_) => {
                self.text[n.span.clone()].starts_with(|c: char| c.is_ascii_digit() || c == '.')
            }
            Node::Group(_) => true,
            Node::Neg(a) => self.takes_unit(a),
            _ => false,
        }
    }

    /// `from`'s unit after `n`, in parentheses where it would not scale
    /// all of it.
    fn tag(&mut self, n: &Spanned) {
        let word = self.from.word();
        if self.takes_unit(n) {
            self.edits.push((n.span.end, n.span.end, word.into()));
        } else {
            self.edits.push((n.span.start, n.span.start, "(".into()));
            self.edits
                .push((n.span.end, n.span.end, format!("){word}")));
        }
    }

    /// The unit written after `a` taken off, and the parentheses round a
    /// lone name or number with it (`(width)in` is `width`).
    fn strip(&mut self, a: &Spanned, word: &std::ops::Range<usize>) {
        self.edits.push((a.span.end, word.end, String::new()));
        if let Node::Group(inner) = &a.node
            && matches!(inner.node, Node::Name(_) | Node::Num(_) | Node::Call(..))
        {
            self.edits
                .push((a.span.start, a.span.start + 1, String::new()));
            self.edits.push((a.span.end - 1, a.span.end, String::new()));
        }
    }
}

#[cfg(test)]
mod mass_reading_tests {
    use super::*;

    /// A millimetre part reads and types a density in g/cm³, as materials
    /// are given; a bare number typed is one of those.
    #[test]
    fn a_density_reads_in_g_per_cm3_in_millimetres() {
        let mm = Units::MM;
        assert_eq!(mm.show(7850.0, Quantity::Density), "7.85 g/cm³");
        assert_eq!(mm.field(1050.0, Quantity::Density), "1.05");
        let read = |t: &str| mm.read(t, Quantity::Density, &NoScope).unwrap();
        assert!((read("1.24") - 1240.0).abs() < 1e-9);
        // a unit written converts, after a number with an exponent too
        assert!((read("1.05e-3 g/mm3") - 1050.0).abs() < 1e-9);
        assert!((read("1.05e3 kg/m³") - 1050.0).abs() < 1e-9);
        assert!((read("7.85E0") - 7850.0).abs() < 1e-9);
        assert!((read("2 g/cm3") - 2000.0).abs() < 1e-9);
        // the other units as before: mass over length cubed
        let m = Units::of(LengthUnit::M);
        assert_eq!(m.show(7850.0, Quantity::Density), "7850 kg/m³");
    }

    /// A mass reads in grams below a kilogram and kilograms from one, to
    /// four figures, a pound a pound.
    #[test]
    fn a_mass_reads_in_the_unit_its_size_wants() {
        let mm = Units::MM;
        assert_eq!(mm.show_mass(3.21587), "3.216 kg");
        assert_eq!(mm.show_mass(1_540.4), "1540 kg");
        assert_eq!(mm.show_mass(20_000.4), "20 t");
        assert_eq!(mm.show_mass(39_394_949.0), "39395 t");
        assert_eq!(mm.show_mass(0.1824), "182.4 g");
        assert_eq!(mm.show_mass(0.00785), "7.85 g");
        assert_eq!(mm.show_mass(1.0), "1 kg");
        let inches = Units::of(LengthUnit::In);
        assert_eq!(inches.show_mass(MassUnit::Lb.kg() * 12.3456), "12.35 lb");
        assert_eq!(mm.show(4.3052, Quantity::Mass), "4.305 kg");
        // one chosen is every mass's, whatever the length's
        let kg = Units {
            mass: Some(MassUnit::Kg),
            ..mm
        };
        assert_eq!(kg.show_mass(0.1824), "0.182 kg");
        assert_eq!(kg.show_mass(20_000.4), "20000 kg");
        assert_eq!(kg.show(7850.0, Quantity::Density), "7.85 g/cm³");
        let t = Units {
            mass: MassUnit::parse("t"),
            ..inches
        };
        assert_eq!(t.show_mass(2_500.0), "2.5 t");
        assert_eq!(t.read("3 kg", Quantity::Mass, &NoScope).unwrap(), 3.0);
        assert_eq!(serde_json::to_string(&mm).unwrap(), r#"{"length":"mm"}"#);
    }
}
