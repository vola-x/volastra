//! Named styles for linework, hatching, fonts and dimensions. Each style
//! may be based on another and leaves unset what it inherits; the chain
//! ends at the standard's defaults (the Styles tab's "Inherit"). Paper
//! values only: widths and heights in millimetres. Screen colours come
//! from the theme; a style's colour is for paper (exports).

use crate::RenameError;
use crate::standard::Standard;
use cad_words::drawing::style as words;
use serde::{Deserialize, Serialize};

/// ISO 128 line types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineType {
    #[default]
    Continuous,
    Dashed,
    /// Long dash, dot: centre lines and cut lines.
    Chain,
    /// Long dash, two dots: phantom lines.
    DoubleChain,
    Dotted,
}

impl LineType {
    pub const ALL: [LineType; 5] = [
        LineType::Continuous,
        LineType::Dashed,
        LineType::Chain,
        LineType::DoubleChain,
        LineType::Dotted,
    ];

    /// Its name in the language showing. [`label`](Self::label) is what
    /// commands send and read.
    pub fn shown(self) -> &'static str {
        match self {
            LineType::Continuous => words::CONTINUOUS,
            LineType::Dashed => words::DASHED,
            LineType::Chain => words::CHAIN,
            LineType::DoubleChain => words::DOUBLE_CHAIN,
            LineType::Dotted => words::DOTTED,
        }
        .text()
    }

    pub fn label(self) -> &'static str {
        match self {
            LineType::Continuous => "Continuous",
            LineType::Dashed => "Dashed",
            LineType::Chain => "Chain",
            LineType::DoubleChain => "Double chain",
            LineType::Dotted => "Dotted",
        }
    }

    /// The on/off pattern for line width `d` (ISO 128-20 element lengths
    /// in multiples of d, with a floor so thin lines still read), times
    /// `scale`.
    pub fn pattern(self, d: f64, scale: f64) -> Option<Vec<f64>> {
        let d = d.max(0.25) * scale;
        match self {
            LineType::Continuous => None,
            LineType::Dashed => Some(vec![12.0 * d, 3.0 * d]),
            LineType::Chain => Some(vec![24.0 * d, 3.0 * d, 0.5 * d, 3.0 * d]),
            LineType::DoubleChain => {
                Some(vec![24.0 * d, 3.0 * d, 0.5 * d, 3.0 * d, 0.5 * d, 3.0 * d])
            }
            LineType::Dotted => Some(vec![0.5 * d, 3.0 * d]),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LineStyle {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Paper colour, `#rrggbb`; unset is black.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_type: Option<LineType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash_scale: Option<f64>,
    /// DXF layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Left out of exports (construction).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_export: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HatchPattern {
    #[default]
    Lines,
    Cross,
    Solid,
    None,
}

impl HatchPattern {
    pub const ALL: [HatchPattern; 4] = [
        HatchPattern::Lines,
        HatchPattern::Cross,
        HatchPattern::Solid,
        HatchPattern::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HatchPattern::Lines => words::LINES_ISO_GENERAL.text(),
            HatchPattern::Cross => words::CROSS_HATCH.text(),
            HatchPattern::Solid => words::SOLID.text(),
            HatchPattern::None => words::NONE.text(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HatchStyle {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<HatchPattern>,
    /// Degrees from horizontal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// Paper millimetres between lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    /// The line style the hatch is drawn with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// How the next part of an assembly section differs: added to the
    /// angle, degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate_angle: Option<f64>,
    /// The material it stands for, shown in the Styles tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextCase {
    #[default]
    AsTyped,
    Upper,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FontStyle {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Capital height, millimetres (ISO 3098 h).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_factor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<TextCase>,
    /// Embedded in PDF; otherwise its outlines are written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embed: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arrow {
    #[default]
    Filled,
    Open,
    Tick,
    Dot,
}

impl Arrow {
    pub const ALL: [Arrow; 4] = [Arrow::Filled, Arrow::Open, Arrow::Tick, Arrow::Dot];

    pub fn label(self) -> &'static str {
        match self {
            Arrow::Filled => words::FILLED.text(),
            Arrow::Open => words::OPEN.text(),
            Arrow::Tick => words::ARCHITECTURAL_TICK.text(),
            Arrow::Dot => words::DOT.text(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DimStyle {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Text capital height, millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow: Option<Arrow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_width: Option<f64>,
    /// Between the object and an extension line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f64>,
    /// Of an extension line past the dimension line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overshoot: Option<f64>,
    /// Decimals shown; unset all the way down, the drawing's Precision: a style that sets it overrides the drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precision: Option<u8>,
    /// Drop trailing zeros (`12.50` reads `12.5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_zeros: Option<bool>,
    /// The line style dimension lines use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// A line style with every field settled.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub width: f64,
    pub line_type: LineType,
    pub dash_scale: f64,
    pub color: Option<String>,
    pub layer: String,
    pub export: bool,
}

impl Line {
    pub fn dash(&self) -> Option<Vec<f64>> {
        self.line_type.pattern(self.width, self.dash_scale)
    }

    /// Its colour as sRGB, when it has one (`#rrggbb`).
    pub fn rgb(&self) -> Option<[u8; 3]> {
        self.color.as_deref().and_then(parse_rgb)
    }
}

/// Colours offered for linework (drafting's usual ones, readable on white
/// paper); any `#rrggbb` can be typed too.
pub const LINE_COLOURS: [(cad_words::Msg, &str); 10] = [
    (words::BLACK, "#000000"),
    (words::GREY, "#808080"),
    (words::RED, "#c62828"),
    (words::ORANGE, "#e65100"),
    (words::YELLOW, "#f9a825"),
    (words::GREEN, "#2e7d32"),
    (words::CYAN, "#00838f"),
    (words::BLUE, "#1565c0"),
    (words::PURPLE, "#6a1b9a"),
    (words::MAGENTA, "#ad1457"),
];

/// `#rrggbb` (or `rrggbb`) as sRGB.
pub fn parse_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hatch {
    pub pattern: HatchPattern,
    pub angle: f64,
    pub spacing: f64,
    pub line: String,
    pub alternate_angle: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub height: f64,
    pub width_factor: f64,
    pub case: TextCase,
    pub embed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dim {
    pub text_height: f64,
    pub arrow: Arrow,
    pub arrow_length: f64,
    pub arrow_width: f64,
    pub gap: f64,
    pub overshoot: f64,
    /// `None`: the drawing's (Drawing Properties › Precision).
    pub precision: Option<u8>,
    pub trim_zeros: bool,
    pub line: String,
}

/// The roles drawing content takes its linework from, by style name.
pub mod role {
    pub const VISIBLE: &str = "Visible edges";
    pub const HIDDEN: &str = "Hidden edges";
    pub const TANGENT: &str = "Tangent edges";
    pub const CENTRE: &str = "Centre lines";
    pub const CUT: &str = "Cut lines";
    pub const SKETCH: &str = "Sketch";
    /// Sketch construction geometry: printed as this style says.
    pub const CONSTRUCTION: &str = "Construction";
    pub const ANNOTATION: &str = "Annotation";
    pub const FORMAT: &str = "Border";
    pub const FORMAT_THIN: &str = "Title block";
    pub const HATCH: &str = "General";
    pub const TEXT: &str = "Annotation text";
    pub const TITLE_TEXT: &str = "Title block text";
    pub const LABEL_TEXT: &str = "View labels";
    /// A flat pattern's bend lines folding toward the reader and away: thin, as ISO 128-24 draws bend lines (01.1), the
    /// downs dashed so they read apart; on the flat DXF's layers.
    /// An exploded view's lines.
    pub const EXPLODE: &str = "Explode lines";
    pub const BEND_UP: &str = "Bend lines up";
    pub const BEND_DOWN: &str = "Bend lines down";
}

/// The four kinds of style, each its own section of the Styles tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleKind {
    Line,
    Hatch,
    Font,
    Dimension,
}

impl StyleKind {
    /// In the order the Styles tab shows them.
    pub const ALL: [StyleKind; 4] = [
        StyleKind::Line,
        StyleKind::Hatch,
        StyleKind::Font,
        StyleKind::Dimension,
    ];

    /// The name used in commands: `line`, `hatch`, `font`, `dimension`.
    pub fn arg(self) -> &'static str {
        match self {
            StyleKind::Line => "line",
            StyleKind::Hatch => "hatch",
            StyleKind::Font => "font",
            StyleKind::Dimension => "dimension",
        }
    }

    pub fn parse(s: &str) -> Option<StyleKind> {
        StyleKind::ALL.into_iter().find(|k| k.arg() == s)
    }

    /// "line style", for "New line style".
    pub fn noun(self) -> &'static str {
        match self {
            StyleKind::Line => words::LINE_STYLE.text(),
            StyleKind::Hatch => words::HATCH_STYLE.text(),
            StyleKind::Font => words::FONT_STYLE.text(),
            StyleKind::Dimension => words::DIMENSION_STYLE.text(),
        }
    }
}

/// A folder of one kind of style. Styles name their folder; a folder's
/// place in this list is its place in its section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleFolder {
    pub kind: StyleKind,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Styles {
    pub lines: Vec<LineStyle>,
    pub hatches: Vec<HatchStyle>,
    pub fonts: Vec<FontStyle>,
    pub dims: Vec<DimStyle>,
    /// Folders the Styles tab shows, even when empty.
    #[serde(default)]
    pub folders: Vec<StyleFolder>,
    /// The dimension style new dimensions use.
    pub dim_default: String,
}

impl Styles {
    /// How many styles there are, of every kind (what a template's
    /// Settings list says).
    pub fn count(&self) -> usize {
        self.lines.len() + self.hatches.len() + self.fonts.len() + self.dims.len()
    }
}

fn line(name: &str, width: f64, t: LineType, layer: &str) -> LineStyle {
    LineStyle {
        name: name.into(),
        width: Some(width),
        line_type: Some(t),
        layer: Some(layer.into()),
        ..Default::default()
    }
}

impl Styles {
    /// The styles a new drawing starts with: ISO 128 widths (0.5 / 0.25)
    /// or ASME Y14.2's (0.6 / 0.3), and 3.5 mm or 0.12 in (3 mm) text.
    pub fn for_standard(standard: Standard) -> Styles {
        let (thick, thin, text) = match standard {
            Standard::Iso => (0.5, 0.25, 3.5),
            Standard::Ansi => (0.6, 0.3, 3.0),
        };
        let dim_name = match standard {
            Standard::Iso => "ISO 3.5",
            Standard::Ansi => "ANSI 0.12",
        };
        use role::*;
        Styles {
            lines: vec![
                line(VISIBLE, thick, LineType::Continuous, "VISIBLE"),
                line(HIDDEN, thin + 0.1, LineType::Dashed, "HIDDEN"),
                line(TANGENT, thin, LineType::Continuous, "TANGENT"),
                line(CENTRE, thin, LineType::Chain, "CENTRE"),
                line(CUT, thick, LineType::Chain, "CUT"),
                line(SKETCH, thin + 0.1, LineType::Continuous, "SKETCH"),
                line(CONSTRUCTION, thin, LineType::Chain, "CONSTRUCTION"),
                line(ANNOTATION, thin, LineType::Continuous, "DIMENSIONS"),
                line(FORMAT, thick + 0.2, LineType::Continuous, "FORMAT"),
                line(FORMAT_THIN, thin, LineType::Continuous, "FORMAT"),
                line(EXPLODE, thin, LineType::Chain, "EXPLODE"),
                line(BEND_UP, thin, LineType::Continuous, "BEND_UP"),
                line(BEND_DOWN, thin, LineType::Dashed, "BEND_DOWN"),
            ],
            hatches: vec![HatchStyle {
                name: HATCH.into(),
                pattern: Some(HatchPattern::Lines),
                angle: Some(45.0),
                spacing: Some(2.5),
                line: Some(TANGENT.into()),
                alternate_angle: Some(90.0),
                material: Some("Any".into()),
                ..Default::default()
            }],
            fonts: vec![
                FontStyle {
                    name: TEXT.into(),
                    height: Some(text),
                    width_factor: Some(1.0),
                    case: Some(TextCase::AsTyped),
                    embed: Some(true),
                    ..Default::default()
                },
                FontStyle {
                    name: TITLE_TEXT.into(),
                    based_on: Some(TEXT.into()),
                    height: Some(text - 0.5),
                    ..Default::default()
                },
                FontStyle {
                    name: LABEL_TEXT.into(),
                    based_on: Some(TEXT.into()),
                    height: Some(text + 1.5),
                    case: Some(TextCase::Upper),
                    ..Default::default()
                },
            ],
            dims: vec![DimStyle {
                name: dim_name.into(),
                text_height: Some(text),
                arrow: Some(Arrow::Filled),
                arrow_length: Some(3.0),
                arrow_width: Some(1.0),
                gap: Some(1.0),
                overshoot: Some(2.0),
                // the drawing's Precision decides
                precision: None,
                // ISO 129-1 drops a millimetre's trailing zeros; ASME
                // Y14.5 keeps an inch's (1.250, as many places as asked)
                trim_zeros: Some(standard == Standard::Iso),
                line: Some(ANNOTATION.into()),
                ..Default::default()
            }],
            folders: Vec::new(),
            dim_default: dim_name.into(),
        }
    }

    fn chain<'a, T>(
        list: &'a [T],
        name: &str,
        get_name: impl Fn(&T) -> &str,
        based_on: impl Fn(&T) -> Option<&str>,
    ) -> Vec<&'a T> {
        let mut out = Vec::new();
        let mut next = Some(name.to_owned());
        while let Some(n) = next.take() {
            let Some(s) = list.iter().find(|s| get_name(s) == n) else {
                break;
            };
            if out.iter().any(|o: &&T| get_name(o) == get_name(s)) {
                break; // a loop: stop rather than spin
            }
            out.push(s);
            next = based_on(s).map(str::to_owned);
        }
        out
    }

    /// The standard's line styles this drawing lacks by name, added as the
    /// standard has them: a drawing from before a role was added gets it
    /// when it first needs it (the bend lines).
    pub fn add_missing_lines(&mut self, standard: Standard) {
        for l in Styles::for_standard(standard).lines {
            if !self.lines.iter().any(|x| x.name == l.name) {
                self.lines.push(l);
            }
        }
    }

    pub fn line(&self, name: &str) -> Line {
        let chain = Self::chain(&self.lines, name, |s| &s.name, |s| s.based_on.as_deref());
        let pick = |f: &dyn Fn(&LineStyle) -> Option<f64>| chain.iter().find_map(|s| f(s));
        Line {
            width: pick(&|s| s.width).unwrap_or(0.35),
            line_type: chain.iter().find_map(|s| s.line_type).unwrap_or_default(),
            dash_scale: pick(&|s| s.dash_scale).unwrap_or(1.0),
            color: chain.iter().find_map(|s| s.color.clone()),
            layer: chain
                .iter()
                .find_map(|s| s.layer.clone())
                .unwrap_or_else(|| "0".into()),
            export: !chain.iter().find_map(|s| s.no_export).unwrap_or(false),
        }
    }

    pub fn hatch(&self, name: &str) -> Hatch {
        let chain = Self::chain(&self.hatches, name, |s| &s.name, |s| s.based_on.as_deref());
        Hatch {
            pattern: chain.iter().find_map(|s| s.pattern).unwrap_or_default(),
            angle: chain.iter().find_map(|s| s.angle).unwrap_or(45.0),
            spacing: chain.iter().find_map(|s| s.spacing).unwrap_or(2.5),
            line: chain
                .iter()
                .find_map(|s| s.line.clone())
                .unwrap_or_else(|| role::TANGENT.into()),
            alternate_angle: chain.iter().find_map(|s| s.alternate_angle).unwrap_or(90.0),
        }
    }

    pub fn font(&self, name: &str) -> Font {
        let chain = Self::chain(&self.fonts, name, |s| &s.name, |s| s.based_on.as_deref());
        Font {
            height: chain.iter().find_map(|s| s.height).unwrap_or(3.5),
            width_factor: chain.iter().find_map(|s| s.width_factor).unwrap_or(1.0),
            case: chain.iter().find_map(|s| s.case).unwrap_or_default(),
            embed: chain.iter().find_map(|s| s.embed).unwrap_or(true),
        }
    }

    pub fn dim(&self, name: &str) -> Dim {
        let chain = Self::chain(&self.dims, name, |s| &s.name, |s| s.based_on.as_deref());
        let f = |g: &dyn Fn(&DimStyle) -> Option<f64>| chain.iter().find_map(|s| g(s));
        Dim {
            text_height: f(&|s| s.text_height).unwrap_or(3.5),
            arrow: chain.iter().find_map(|s| s.arrow).unwrap_or_default(),
            arrow_length: f(&|s| s.arrow_length).unwrap_or(3.0),
            arrow_width: f(&|s| s.arrow_width).unwrap_or(1.0),
            gap: f(&|s| s.gap).unwrap_or(1.0),
            overshoot: f(&|s| s.overshoot).unwrap_or(2.0),
            precision: chain.iter().find_map(|s| s.precision),
            trim_zeros: chain.iter().find_map(|s| s.trim_zeros).unwrap_or(true),
            line: chain
                .iter()
                .find_map(|s| s.line.clone())
                .unwrap_or_else(|| role::ANNOTATION.into()),
        }
    }

    /// The styles of a kind, in order: (name, folder).
    /// Whether the named style sets a number itself (otherwise it takes
    /// it from the style it is based on, or the standard's).
    pub fn sets(&self, kind: StyleKind, name: &str, which: &str) -> bool {
        match kind {
            StyleKind::Line => {
                self.lines
                    .iter()
                    .find(|s| s.name == name)
                    .is_some_and(|s| match which {
                        "width" => s.width.is_some(),
                        "dash_scale" => s.dash_scale.is_some(),
                        _ => true,
                    })
            }
            StyleKind::Hatch => self
                .hatches
                .iter()
                .find(|s| s.name == name)
                .is_some_and(|s| match which {
                    "angle" => s.angle.is_some(),
                    "spacing" => s.spacing.is_some(),
                    "alternate_angle" => s.alternate_angle.is_some(),
                    _ => true,
                }),
            StyleKind::Font => {
                self.fonts
                    .iter()
                    .find(|s| s.name == name)
                    .is_some_and(|s| match which {
                        "height" => s.height.is_some(),
                        "width_factor" => s.width_factor.is_some(),
                        _ => true,
                    })
            }
            StyleKind::Dimension => {
                self.dims
                    .iter()
                    .find(|s| s.name == name)
                    .is_some_and(|s| match which {
                        "text_height" => s.text_height.is_some(),
                        "arrow_length" => s.arrow_length.is_some(),
                        "arrow_width" => s.arrow_width.is_some(),
                        "gap" => s.gap.is_some(),
                        "overshoot" => s.overshoot.is_some(),
                        "precision" => s.precision.is_some(),
                        _ => true,
                    })
            }
        }
    }

    pub fn entries(&self, kind: StyleKind) -> Vec<(String, Option<String>)> {
        fn of<T>(
            v: &[T],
            f: impl Fn(&T) -> (String, Option<String>),
        ) -> Vec<(String, Option<String>)> {
            v.iter().map(f).collect()
        }
        match kind {
            StyleKind::Line => of(&self.lines, |s| (s.name.clone(), s.folder.clone())),
            StyleKind::Hatch => of(&self.hatches, |s| (s.name.clone(), s.folder.clone())),
            StyleKind::Font => of(&self.fonts, |s| (s.name.clone(), s.folder.clone())),
            StyleKind::Dimension => of(&self.dims, |s| (s.name.clone(), s.folder.clone())),
        }
    }

    pub fn has(&self, kind: StyleKind, name: &str) -> bool {
        self.entries(kind).iter().any(|e| e.0 == name)
    }

    pub fn folders_of(&self, kind: StyleKind) -> impl Iterator<Item = &str> {
        self.folders
            .iter()
            .filter(move |f| f.kind == kind)
            .map(|f| f.name.as_str())
    }

    /// A free name: `stem`, else `stem 2`, `stem 3`…
    pub fn free_name(&self, kind: StyleKind, stem: &str) -> String {
        let taken = |n: &str| self.has(kind, n) || self.folders_of(kind).any(|f| f == n);
        if !taken(stem) {
            return stem.to_owned();
        }
        (2..)
            .map(|i| format!("{stem} {i}"))
            .find(|n| !taken(n))
            .unwrap_or_default()
    }

    /// A new style of `kind` based on `base` (or on Inherit), in `folder`.
    /// Returns its name.
    pub fn add(&mut self, kind: StyleKind, base: Option<&str>, folder: Option<&str>) -> String {
        let stem = match kind {
            StyleKind::Line => "Line style",
            StyleKind::Hatch => "Hatch style",
            StyleKind::Font => "Font style",
            StyleKind::Dimension => "Dimension style",
        };
        let name = self.free_name(kind, stem);
        let (based_on, folder) = (base.map(str::to_owned), folder.map(str::to_owned));
        match kind {
            StyleKind::Line => self.lines.push(LineStyle {
                name: name.clone(),
                based_on,
                folder,
                ..Default::default()
            }),
            StyleKind::Hatch => self.hatches.push(HatchStyle {
                name: name.clone(),
                based_on,
                folder,
                ..Default::default()
            }),
            StyleKind::Font => self.fonts.push(FontStyle {
                name: name.clone(),
                based_on,
                folder,
                ..Default::default()
            }),
            StyleKind::Dimension => self.dims.push(DimStyle {
                name: name.clone(),
                based_on,
                folder,
                ..Default::default()
            }),
        }
        name
    }

    /// A new, empty folder at the end of its section. Returns its name.
    pub fn add_folder(&mut self, kind: StyleKind) -> String {
        let name = self.free_name(kind, "Folder");
        self.folders.push(StyleFolder {
            kind,
            name: name.clone(),
        });
        name
    }

    /// Renames a style, and every style that names it (based on, the line
    /// a hatch or dimension style draws with, the default dimension style).
    pub fn rename(&mut self, kind: StyleKind, from: &str, to: &str) -> Result<(), RenameError> {
        let to = to.trim();
        if to.is_empty() {
            return Err(RenameError::Blank("style"));
        }
        if to == from {
            return Ok(());
        }
        if self.has(kind, to) {
            return Err(RenameError::Taken {
                kind: kind.noun(),
                name: to.to_owned(),
            });
        }
        if !self.has(kind, from) {
            return Err(RenameError::Missing {
                kind: kind.noun(),
                name: from.to_owned(),
            });
        }
        let fix = |n: &mut Option<String>| {
            if n.as_deref() == Some(from) {
                *n = Some(to.to_owned());
            }
        };
        match kind {
            StyleKind::Line => {
                for s in &mut self.lines {
                    if s.name == from {
                        s.name = to.to_owned();
                    }
                    fix(&mut s.based_on);
                }
                for h in &mut self.hatches {
                    fix(&mut h.line);
                }
                for d in &mut self.dims {
                    fix(&mut d.line);
                }
            }
            StyleKind::Hatch => {
                for s in &mut self.hatches {
                    if s.name == from {
                        s.name = to.to_owned();
                    }
                    fix(&mut s.based_on);
                }
            }
            StyleKind::Font => {
                for s in &mut self.fonts {
                    if s.name == from {
                        s.name = to.to_owned();
                    }
                    fix(&mut s.based_on);
                }
            }
            StyleKind::Dimension => {
                for s in &mut self.dims {
                    if s.name == from {
                        s.name = to.to_owned();
                    }
                    fix(&mut s.based_on);
                }
                if self.dim_default == from {
                    self.dim_default = to.to_owned();
                }
            }
        }
        Ok(())
    }

    /// Renames a folder; its styles follow.
    pub fn rename_folder(
        &mut self,
        kind: StyleKind,
        from: &str,
        to: &str,
    ) -> Result<(), RenameError> {
        let to = to.trim();
        if to.is_empty() {
            return Err(RenameError::Blank("folder"));
        }
        if to == from {
            return Ok(());
        }
        if self.folders_of(kind).any(|f| f == to) {
            return Err(RenameError::Taken {
                kind: "folder",
                name: to.to_owned(),
            });
        }
        for f in &mut self.folders {
            if f.kind == kind && f.name == from {
                f.name = to.to_owned();
            }
        }
        self.set_folders(kind, |f| {
            if f.as_deref() == Some(from) {
                *f = Some(to.to_owned());
            }
        });
        Ok(())
    }

    /// Deletes a folder; its styles move up to the section.
    pub fn delete_folder(&mut self, kind: StyleKind, name: &str) {
        self.folders.retain(|f| !(f.kind == kind && f.name == name));
        self.set_folders(kind, |f| {
            if f.as_deref() == Some(name) {
                *f = None;
            }
        });
    }

    fn set_folders(&mut self, kind: StyleKind, mut each: impl FnMut(&mut Option<String>)) {
        match kind {
            StyleKind::Line => self.lines.iter_mut().for_each(|s| each(&mut s.folder)),
            StyleKind::Hatch => self.hatches.iter_mut().for_each(|s| each(&mut s.folder)),
            StyleKind::Font => self.fonts.iter_mut().for_each(|s| each(&mut s.folder)),
            StyleKind::Dimension => self.dims.iter_mut().for_each(|s| each(&mut s.folder)),
        }
    }

    /// Moves a style into `folder` (None: the section), just before
    /// `before` when given, else after the folder's last style.
    pub fn move_style(
        &mut self,
        kind: StyleKind,
        name: &str,
        folder: Option<&str>,
        before: Option<&str>,
    ) {
        fn shift<T>(
            v: &mut Vec<T>,
            name: &str,
            folder: Option<&str>,
            before: Option<&str>,
            key: impl Fn(&T) -> &str,
            dir: impl Fn(&mut T) -> &mut Option<String>,
        ) {
            let Some(i) = v.iter().position(|s| key(s) == name) else {
                return;
            };
            let mut s = v.remove(i);
            *dir(&mut s) = folder.map(str::to_owned);
            let at = match before.and_then(|b| v.iter().position(|x| key(x) == b)) {
                Some(j) => j,
                None => v
                    .iter_mut()
                    .rposition(|x| dir(x).as_deref() == folder)
                    .map(|j| j + 1)
                    .unwrap_or(v.len()),
            };
            v.insert(at, s);
        }
        match kind {
            StyleKind::Line => shift(
                &mut self.lines,
                name,
                folder,
                before,
                |s| &s.name,
                |s| &mut s.folder,
            ),
            StyleKind::Hatch => shift(
                &mut self.hatches,
                name,
                folder,
                before,
                |s| &s.name,
                |s| &mut s.folder,
            ),
            StyleKind::Font => shift(
                &mut self.fonts,
                name,
                folder,
                before,
                |s| &s.name,
                |s| &mut s.folder,
            ),
            StyleKind::Dimension => shift(
                &mut self.dims,
                name,
                folder,
                before,
                |s| &s.name,
                |s| &mut s.folder,
            ),
        }
    }

    /// Moves a folder to just before another (None: the end of its section).
    pub fn move_folder(&mut self, kind: StyleKind, name: &str, before: Option<&str>) {
        let Some(i) = self
            .folders
            .iter()
            .position(|f| f.kind == kind && f.name == name)
        else {
            return;
        };
        let f = self.folders.remove(i);
        let at = before
            .and_then(|b| {
                self.folders
                    .iter()
                    .position(|x| x.kind == kind && x.name == b)
            })
            .unwrap_or(self.folders.len());
        self.folders.insert(at, f);
    }

    /// The styles a drawing of `standard` starts with cannot be renamed,
    /// moved or deleted: drawings and roles name them.
    pub fn is_builtin(standard: Standard, kind: StyleKind, name: &str) -> bool {
        Styles::for_standard(standard).has(kind, name)
    }

    /// The dimension style new dimensions take.
    pub fn default_dim(&self) -> Dim {
        self.dim(&self.dim_default)
    }

    /// Who uses a line style: the styles based on it and the roles that
    /// name it, for the panel's "Used by".
    pub fn line_users(&self, name: &str) -> Vec<String> {
        let mut out: Vec<String> = self
            .lines
            .iter()
            .filter(|s| s.based_on.as_deref() == Some(name))
            .map(|s| s.name.clone())
            .collect();
        out.extend(
            self.hatches
                .iter()
                .filter(|h| h.line.as_deref() == Some(name))
                .map(|h| words::hatch_name(&h.name).to_string()),
        );
        out.extend(
            self.dims
                .iter()
                .filter(|d| d.line.as_deref() == Some(name))
                .map(|d| words::dimensions_name(&d.name).to_string()),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_follows_everything_that_names_the_style() {
        let mut st = Styles::for_standard(Standard::Iso);
        let mine = st.add(StyleKind::Line, Some(role::VISIBLE), None);
        assert_eq!(mine, "Line style");
        let kid = st.add(StyleKind::Line, Some(&mine), None);
        assert_eq!(kid, "Line style 2");
        st.hatches[0].line = Some(mine.clone());
        st.rename(StyleKind::Line, &mine, "Heavy").unwrap();
        assert!(st.has(StyleKind::Line, "Heavy"));
        assert_eq!(
            st.lines
                .iter()
                .find(|l| l.name == kid)
                .unwrap()
                .based_on
                .as_deref(),
            Some("Heavy")
        );
        assert_eq!(st.hatches[0].line.as_deref(), Some("Heavy"));
        assert!(
            st.rename(StyleKind::Line, "Heavy", role::VISIBLE).is_err(),
            "names are unique"
        );
        assert!(st.rename(StyleKind::Line, "Heavy", "  ").is_err());
        let d = st.dim_default.clone();
        st.rename(StyleKind::Dimension, &d, "Mine").unwrap();
        assert_eq!(st.dim_default, "Mine");
    }

    #[test]
    fn folders_belong_to_their_section_and_keep_order() {
        let mut st = Styles::for_standard(Standard::Iso);
        let f = st.add_folder(StyleKind::Font);
        assert_eq!(f, "Folder");
        assert_eq!(st.folders_of(StyleKind::Line).count(), 0);
        let a = st.add(StyleKind::Font, None, None);
        let b = st.add(StyleKind::Font, None, None);
        st.move_style(StyleKind::Font, &b, Some(&f), None);
        st.move_style(StyleKind::Font, &a, Some(&f), Some(&b));
        let inside: Vec<String> = st
            .entries(StyleKind::Font)
            .into_iter()
            .filter(|e| e.1.as_deref() == Some(f.as_str()))
            .map(|e| e.0)
            .collect();
        assert_eq!(inside, vec![a.clone(), b.clone()]);
        st.rename_folder(StyleKind::Font, &f, "Mine").unwrap();
        assert!(
            st.entries(StyleKind::Font)
                .iter()
                .any(|e| e.0 == a && e.1.as_deref() == Some("Mine"))
        );
        st.delete_folder(StyleKind::Font, "Mine");
        assert!(st.entries(StyleKind::Font).iter().all(|e| e.1.is_none()));
        assert!(Styles::is_builtin(
            Standard::Iso,
            StyleKind::Line,
            role::VISIBLE
        ));
        assert!(!Styles::is_builtin(Standard::Iso, StyleKind::Font, &a));
    }

    #[test]
    fn styles_inherit_what_they_leave_unset() {
        let mut s = Styles::for_standard(Standard::Iso);
        s.lines.push(LineStyle {
            name: "Heavy hidden".into(),
            based_on: Some(role::HIDDEN.into()),
            width: Some(0.7),
            ..Default::default()
        });
        let l = s.line("Heavy hidden");
        assert_eq!(l.width, 0.7);
        assert_eq!(l.line_type, LineType::Dashed);
        assert_eq!(l.layer, "HIDDEN");
        assert_eq!(s.line_users(role::HIDDEN), vec!["Heavy hidden".to_string()]);
        assert_eq!(s.font(role::TITLE_TEXT).height, 3.0);
        assert_eq!(s.font(role::LABEL_TEXT).case, TextCase::Upper);
        assert_eq!(s.default_dim().text_height, 3.5);
        // a loop in the chain stops instead of spinning
        s.lines.push(LineStyle {
            name: "Loop".into(),
            based_on: Some("Loop".into()),
            ..Default::default()
        });
        assert_eq!(s.line("Loop").width, 0.35);
    }

    #[test]
    fn dashes_scale_with_the_line() {
        let p = LineType::Dashed.pattern(0.35, 1.0).unwrap();
        assert!((p[0] - 4.2).abs() < 1e-9 && (p[1] - 1.05).abs() < 1e-9);
        assert!(LineType::Continuous.pattern(0.5, 1.0).is_none());
    }
}
