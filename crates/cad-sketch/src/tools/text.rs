//! Text: words lettered in a sketch as their
//! outlines, to extrude or cut. Each letter's outlines are lines and Bézier
//! splines end to end, closed, as the script's text shape draws them
//! (`cad-script`'s `lettering`), so Extrude takes each letter as regions.
//!
//! The words are typed in the tool's pane, its one row of text: while the tool
//! runs every key that types goes there (`Editor::type_char`), so a letter is
//! never taken as a tool's key. Its fields are the capitals' height and the
//! baseline's rotation, typed as any tool's. The letters follow the pointer,
//! the baseline starting at it, and a click (or Enter) puts them down, one
//! undo step, as one text entity (`SketchOp::AddEntity`):
//! its curves held and moved by its base point, which Extrude takes whole;
//! the tool stays for another, which a click puts down. Enter then finishes,
//! until the words or how they look change.
//!
//! The font is the drawings' (`cad-drawing`'s IBM Plex Sans), which this
//! crate cannot reach (that crate uses this one): the app hands in its outlines
//! ([`Letters`]).

use super::{
    Field, FieldKind, Pane, PaneChoice, PaneText, Preview, SketchTool, ToolContext, ToolEvent,
    ToolOutput,
};
use cad_protocol::sketch::{EntitySource, Geometry, Point2, SketchOp};
use cad_words::sketch::tools_text as words;

/// A piece of a letter's outline in the font's frame, mm, the baseline on
/// y = 0 from x = 0: a line, or a Bézier curve by its control points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Line([Point2; 2]),
    Quad([Point2; 3]),
    Cubic([Point2; 4]),
}

/// Words' outlines in a font and style ("" its Regular), capitals `height`
/// tall, outline by outline, each closed; an error says why the font cannot
/// letter them (it is not on this computer, it has no such letter), in words
/// for the pane.
pub type Letters = fn(&str, &str, &str, f64) -> Result<Vec<Vec<Stroke>>, cad_words::Text>;

/// The capitals' height a Text starts at, mm.
pub const HEIGHT: f64 = 10.0;

/// The font a Text starts in: the drawings', always on this computer
/// (bundled).
pub const FONT: &str = "IBM Plex Sans";

pub struct TextTool {
    letters: Letters,
    words: String,
    /// The family and style it letters in, "" the family's Regular.
    font: String,
    style: String,
    /// Why the words cannot be lettered in that font, said in the pane.
    refused: Option<cad_words::Text>,
    /// A family pointed at in the font list: the letters shown in it until
    /// the pointer leaves; never put down.
    preview: Option<String>,
    height: f64,
    /// Degrees, the baseline's turn from the sketch's x.
    angle: f64,
    height_locked: bool,
    angle_locked: bool,
    cursor: Option<Point2>,
    /// The words' outlines at `height`, worked out once a change.
    outlines: Vec<Vec<Stroke>>,
    /// They are put down as they are now: Enter is the tool's OK.
    down: bool,
}

impl TextTool {
    pub fn new(letters: Letters) -> Self {
        TextTool {
            letters,
            words: String::new(),
            font: FONT.to_owned(),
            style: String::new(),
            refused: None,
            preview: None,
            height: HEIGHT,
            angle: 0.0,
            height_locked: false,
            angle_locked: false,
            cursor: None,
            outlines: vec![],
            down: false,
        }
    }

    fn outline_again(&mut self) {
        self.refused = None;
        self.outlines = if self.words.trim().is_empty() {
            vec![]
        } else {
            let (font, style) = match &self.preview {
                Some(f) => (f.as_str(), ""),
                None => (self.font.as_str(), self.style.as_str()),
            };
            match (self.letters)(font, style, &self.words, self.height) {
                Ok(o) => o,
                Err(why) => {
                    self.refused = Some(why);
                    vec![]
                }
            }
        };
    }

    /// Each outline's curves placed with their baseline from `p`.
    fn placed(&self, p: Point2) -> Vec<Vec<Geometry>> {
        let (s, c) = self.angle.to_radians().sin_cos();
        let place =
            |q: Point2| -> Point2 { [p[0] + c * q[0] - s * q[1], p[1] + s * q[0] + c * q[1]] };
        self.outlines
            .iter()
            .map(|o| {
                o.iter()
                    .filter_map(|s| curve(*s, &place))
                    .collect::<Vec<_>>()
            })
            .filter(|o: &Vec<Geometry>| !o.is_empty())
            .collect()
    }

    fn output(&self, ctx: &ToolContext<'_>) -> ToolOutput {
        let mut out = ToolOutput {
            hint: if let Some(why) = &self.refused {
                why.clone()
            } else if self.outlines.is_empty() {
                words::TYPE_THE_TEXT_THEN_CLICK_WHERE.into()
            } else {
                words::CLICK_WHERE_THE_TEXTS_BASELINE_STARTS.into()
            },
            fields: self.fields(),
            ..Default::default()
        };
        if let Some(p) = self.cursor {
            for g in self.placed(p).into_iter().flatten() {
                out.preview.push(Preview::Geometry {
                    geometry: g,
                    construction: ctx.construction,
                });
            }
            out.preview.push(Preview::Vertex(p));
        }
        out
    }

    fn fields(&self) -> Vec<Field> {
        let p = self.cursor.unwrap_or([0.0, 0.0]);
        vec![
            Field {
                label: words::HEIGHT,
                kind: FieldKind::Length,
                value: self.height,
                locked: self.height_locked,
                at: [p[0], p[1] + self.height],
            },
            Field {
                label: words::ROTATION,
                kind: FieldKind::Angle,
                value: self.angle,
                locked: self.angle_locked,
                at: p,
            },
        ]
    }

    /// The letters put down where the pointer is, one text entity: its curves in its own frame, the baseline from
    /// 0, 0, its box from there to the capitals' height at the end of the
    /// last letter, its base point where the pointer is, turned by Rotation.
    fn place(&mut self, ctx: &ToolContext<'_>) -> ToolOutput {
        let Some(p) = self.cursor else {
            return self.output(ctx);
        };
        // a font pointed at is shown, never put down
        if self.preview.take().is_some() {
            self.outline_again();
        }
        if self.outlines.is_empty() {
            let mut out = self.output(ctx);
            if self.refused.is_none() {
                out.hint = words::TYPE_THE_TEXT_FIRST.into();
            }
            return out;
        }
        let (local, bounds) = in_own_frame(&self.outlines, self.height);
        let mut out = self.output(ctx);
        out.commit = vec![SketchOp::AddEntity {
            source: EntitySource::Text {
                words: self.words.clone(),
                font: self.font.clone(),
                style: self.style.clone(),
                height: self.height,
            },
            local,
            bounds,
            at: p,
            rotation: self.angle,
            scale: 1.0,
            free_scale: false,
            copy: None,
            construction: vec![],
        }];
        out.commit_name = words::TEXT;
        self.down = true;
        out
    }
}

/// Words lettered as a text entity's curves in its own frame: the baseline from 0, 0, and its box from there to the
/// capitals' `height` at the end of the last letter. None for no letters; an
/// error where the font cannot letter them.
#[allow(clippy::type_complexity)]
pub fn lettered(
    letters: Letters,
    font: &str,
    style: &str,
    words: &str,
    height: f64,
) -> Result<Option<(Vec<Geometry>, [Point2; 2])>, cad_words::Text> {
    // no words, or a height not above nothing (or not a number)
    if words.trim().is_empty() || height.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return Ok(None);
    }
    let outlines = letters(font, style, words, height)?;
    Ok((!outlines.is_empty()).then(|| in_own_frame(&outlines, height)))
}

/// Outlines as curves in their own frame and the box they make, the
/// capitals `height` tall.
fn in_own_frame(outlines: &[Vec<Stroke>], height: f64) -> (Vec<Geometry>, [Point2; 2]) {
    let same = |q: Point2| q;
    let local: Vec<Geometry> = outlines
        .iter()
        .flat_map(|o| o.iter().filter_map(|s| curve(*s, &same)))
        .collect();
    let width = outlines
        .iter()
        .flatten()
        .flat_map(|s| match s {
            Stroke::Line(q) => q.to_vec(),
            Stroke::Quad(q) => q.to_vec(),
            Stroke::Cubic(q) => q.to_vec(),
        })
        .map(|q| q[0])
        .fold(0.0_f64, f64::max);
    (local, [[0.0, 0.0], [width, height]])
}

/// `s` as a sketch curve placed by `place`: a line, or a Bézier as the
/// B-spline it is; none for a line of no length.
fn curve(s: Stroke, place: &dyn Fn(Point2) -> Point2) -> Option<Geometry> {
    match s {
        Stroke::Line([a, b]) => {
            let (a, b) = (place(a), place(b));
            ((a[0] - b[0]).hypot(a[1] - b[1]) > 1e-9).then_some(Geometry::Line { start: a, end: b })
        }
        Stroke::Quad(p) => Some(bezier(p.iter().map(|q| place(*q)).collect())),
        Stroke::Cubic(p) => Some(bezier(p.iter().map(|q| place(*q)).collect())),
    }
}

/// One Bézier span by its control points as a B-spline: its degree one less
/// than its points, its ends clamped.
fn bezier(poles: Vec<Point2>) -> Geometry {
    let degree = poles.len() as u32 - 1;
    Geometry::BSpline {
        weights: vec![1.0; poles.len()],
        poles,
        knots: vec![0.0, 1.0],
        multiplicities: vec![degree + 1, degree + 1],
        degree,
        periodic: false,
    }
}

impl SketchTool for TextTool {
    fn id(&self) -> &'static str {
        "sketch.text"
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Move(p) => self.cursor = Some(p),
            ToolEvent::Click(p) => {
                self.cursor = Some(p);
                return self.place(ctx);
            }
            // put down already: it went down again, over the first where
            // the pointer had not moved
            ToolEvent::Confirm if self.down => {
                return ToolOutput {
                    done: true,
                    ..Default::default()
                };
            }
            ToolEvent::Confirm => return self.place(ctx),
            ToolEvent::SetField { index: 0, value } => {
                match value {
                    Some(h) if h > 0.0 => {
                        self.down &= self.height == h;
                        self.height = h;
                        self.height_locked = true;
                    }
                    Some(_) => {}
                    None => self.height_locked = false,
                }
                self.outline_again();
            }
            ToolEvent::SetField { index: 1, value } => match value {
                Some(a) => {
                    self.down &= self.angle == a;
                    self.angle = a;
                    self.angle_locked = true;
                }
                None => self.angle_locked = false,
            },
            ToolEvent::SetField { .. } | ToolEvent::Finish => {}
            ToolEvent::Cancel => {
                let mut out = self.output(ctx);
                out.done = true;
                return out;
            }
        }
        self.output(ctx)
    }

    fn busy(&self) -> bool {
        false
    }

    fn fields_idle(&self) -> bool {
        true
    }

    /// The words typed in its pane (`words`), its font picked (`font`, its
    /// Regular) and its style (`style`).
    fn option(&mut self, name: &str, value: &str) -> bool {
        self.down &= match name {
            "words" => self.words == value,
            "font" => self.font == value,
            "style" => self.style == value,
            _ => true,
        };
        match name {
            "words" => self.words = value.to_owned(),
            "font" => {
                self.font = value.to_owned();
                self.style = String::new();
                self.preview = None;
            }
            "preview" => self.preview = (!value.is_empty()).then(|| value.to_owned()),
            "style" => self.style = value.to_owned(),
            _ => return false,
        }
        self.outline_again();
        true
    }

    fn pane(&self) -> Option<Pane> {
        Some(Pane {
            title: words::TEXT.text(),
            icon: "sketch-text",
            editing: false,
            boxes: vec![],
            switches: vec![],
            text: Some(PaneText {
                id: "words",
                label: words::TEXT.text(),
                value: self.words.clone(),
                waiting: words::TYPE_THE_TEXT.text(),
                why_not: None,
            }),
            changed: None,
            choices: vec![
                PaneChoice {
                    id: "font",
                    label: words::FONT.text(),
                    value: self.font.clone(),
                    why_not: None,
                },
                PaneChoice {
                    id: "style",
                    label: words::STYLE.text(),
                    value: self.style.clone(),
                    why_not: None,
                },
            ],
            warning: self.refused.clone(),
            note: None,
            list: None,
            groups: vec![],
            click: None,
            tab: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SketchModel;
    use crate::tools::test_support::ctx;
    use cad_protocol::sketch::SketchState;

    /// A square of a letter, its four sides end to end, and a C of two
    /// curves: as the drawings' font hands in outlines.
    fn letters(
        _font: &str,
        _style: &str,
        words: &str,
        height: f64,
    ) -> Result<Vec<Vec<Stroke>>, cad_words::Text> {
        let h = height;
        Ok(words
            .chars()
            .enumerate()
            .filter(|(_, c)| !c.is_whitespace())
            .map(|(i, _)| {
                let x = i as f64 * h;
                vec![
                    Stroke::Line([[x, 0.0], [x + h, 0.0]]),
                    Stroke::Quad([[x + h, 0.0], [x + h, h / 2.0], [x + h, h]]),
                    Stroke::Line([[x + h, h], [x, h]]),
                    Stroke::Cubic([[x, h], [x, 0.6 * h], [x, 0.3 * h], [x, 0.0]]),
                ]
            })
            .collect())
    }

    /// Enter puts the words down once, then finishes; words changed since
    /// are another text.
    #[test]
    fn enter_finishes_once_the_words_are_down() {
        let model = SketchModel::default();
        let cx = ctx(&model);
        let mut t = TextTool::new(letters);
        assert!(t.option("words", "AB"));
        assert_eq!(t.handle(ToolEvent::Click([5.0, 2.0]), &cx).commit.len(), 1);
        t.handle(ToolEvent::Move([5.5, 2.0]), &cx);
        let out = t.handle(ToolEvent::Confirm, &cx);
        assert!(out.commit.is_empty() && out.done);
        assert!(t.option("words", "ABC"));
        let out = t.handle(ToolEvent::Confirm, &cx);
        assert!(out.commit.len() == 1 && !out.done);
    }

    /// Nothing typed puts nothing down; typed, a click puts each letter's
    /// outline down where the pointer is, its pieces joined end to end and
    /// closed, as tall as asked and turned as asked.
    #[test]
    fn text_puts_down_each_letters_closed_outline() {
        let model = SketchModel::default();
        let cx = ctx(&model);
        let mut t = TextTool::new(letters);
        let out = t.handle(ToolEvent::Click([5.0, 2.0]), &cx);
        assert!(out.commit.is_empty(), "nothing typed puts nothing down");
        assert!(t.option("words", "AB"));
        assert_eq!(
            t.pane().and_then(|p| p.text).map(|x| x.value),
            Some("AB".into())
        );
        t.handle(
            ToolEvent::SetField {
                index: 0,
                value: Some(4.0),
            },
            &cx,
        );
        t.handle(
            ToolEvent::SetField {
                index: 1,
                value: Some(90.0),
            },
            &cx,
        );
        let out = t.handle(ToolEvent::Click([5.0, 2.0]), &cx);
        assert_eq!(out.commit_name, "Text");
        // one text entity: its letters in its own frame,
        // its box from the baseline's start to the capitals' height, its
        // base point at the click, turned a quarter
        let [
            SketchOp::AddEntity {
                source,
                local,
                bounds,
                at,
                rotation,
                ..
            },
        ] = out.commit.as_slice()
        else {
            panic!("{:?}", out.commit);
        };
        assert!(
            matches!(source, EntitySource::Text { words, height, .. } if words == "AB" && *height == 4.0)
        );
        assert_eq!(local.len(), 8);
        assert_eq!(*bounds, [[0.0, 0.0], [8.0, 4.0]]);
        assert_eq!((*at, *rotation), ([5.0, 2.0], 90.0));
        // put in a sketch, the first letter's baseline runs up from the click
        let mut state = SketchState::default();
        let mut expression = |_: &mut SketchState, _, _| {
            Err(crate::ops::Refusal::NotBuilt(cad_words::Text::verbatim(
                "no",
            )))
        };
        let mut ops_ctx = crate::ops::Ctx {
            journal: &mut crate::ops::NoJournal,
            expression: &mut expression,
            links: crate::ops::Refusal::NotBuilt(cad_words::Text::verbatim("no")),
            picked: vec![],
            plane: None,
        };
        crate::ops::apply(&mut state, out.commit.clone(), &mut ops_ctx).unwrap();
        let first = state.entities[0].curves[0];
        match &state.geometry[first.0 as usize].geometry {
            Geometry::Line { start, end } => {
                assert!((start[0] - 5.0).abs() < 1e-9 && (start[1] - 2.0).abs() < 1e-9);
                assert!(
                    (end[0] - 5.0).abs() < 1e-9 && (end[1] - 6.0).abs() < 1e-9,
                    "{end:?}"
                );
            }
            g => panic!("{g:?}"),
        }
        assert!(!out.done, "the tool stays for another");
        assert!(t.handle(ToolEvent::Cancel, &cx).done);
    }
}
