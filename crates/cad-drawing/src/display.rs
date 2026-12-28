//! The display list: what a sheet shows, in paper
//! millimetres (y down, the sheet's top-left corner at the origin), as
//! strokes, fills and text runs. The screen and every export draw from
//! it, so they agree: the canvas turns it into GPU batches, SVG, PDF and
//! DXF write it out. Colours are [`Ink`]s, roles rather than colours: the
//! screen maps them to theme tokens, paper to black.

use crate::geom::{self, Bounds, P2};
use crate::model::{AnnId, SheetId, ViewId};

/// What drew an item, for picking, hovering and highlighting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Owner {
    #[default]
    None,
    /// The sheet format (border, title block): drawn, never picked while
    /// drawing.
    Format(SheetId),
    /// A projected model curve of a view (`curve` indexes the view's
    /// projection).
    Curve {
        view: ViewId,
        curve: u32,
    },
    /// A view's own body: its hatching, a detail's boundary.
    View(ViewId),
    /// A view's label ("SECTION A-A"): it drags on its own.
    Label(ViewId),
    /// The section line or detail circle a view shows on its parent.
    Callout(ViewId),
    Annotation(AnnId),
    /// A view's or sheet's sketch geometry (its geometry id).
    SketchGeo(crate::sketches::SketchOf, i32),
    /// A curve of a component hidden in a view, drawn as a ghost
    /// (Shift+H): `curve` indexes the view's ghosts.
    Ghost {
        view: ViewId,
        curve: u32,
    },
    /// A sketch's dimension (its constraint id).
    SketchDim(crate::sketches::SketchOf, u32),
}

impl Owner {
    pub fn view(&self) -> Option<ViewId> {
        match self {
            Owner::Curve { view, .. }
            | Owner::Ghost { view, .. }
            | Owner::View(view)
            | Owner::Label(view)
            | Owner::Callout(view)
            | Owner::SketchGeo(crate::sketches::SketchOf::View(view), _)
            | Owner::SketchDim(crate::sketches::SketchOf::View(view), _) => Some(*view),
            _ => None,
        }
    }
}

/// The role an item plays, which decides its colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ink {
    /// Visible edges and section outlines.
    #[default]
    Visible,
    /// Hidden edges.
    Hidden,
    /// Tangent edges, centre lines, hatching: thin model lines.
    Thin,
    /// Section and detail callouts on their parent view.
    Callout,
    Format,
    FormatText,
    /// Dimension, leader and note lines.
    Annotation,
    AnnotationText,
    /// A revision not released yet: its row and REV's word. On screen only a
    /// colour of its own; on paper the sheet format's text.
    DraftText,
    /// Revision clouds and marks.
    Revision,
    /// An exploded view's lines.
    ExplodeLine,
    /// Free sketch geometry drawn on a view or the sheet.
    Sketch,
    /// An annotation whose model reference is lost.
    Lost,
    /// A hidden component shown back faintly to be picked (Shift+H): on
    /// screen only, never exported.
    Ghost,
}

/// The exact shape a stroke flattens, when it is a circle or an arc, so
/// exports can write real arcs (DXF ARC, SVG `A`). Sheet frame (y down):
/// angles are `atan2(y, x)` there, and an arc runs from `start` through
/// `sweep` radians (positive: increasing angle, which is clockwise as the
/// sheet is seen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exact {
    Circle {
        center: P2,
        radius: f64,
    },
    Arc {
        center: P2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// The polyline drawn (curves flattened finely enough for paper).
    pub points: Vec<P2>,
    /// What the polyline stands for, when it is a circle or an arc.
    pub exact: Option<Exact>,
    /// Paper millimetres.
    pub width: f64,
    /// On and off lengths in millimetres, starting with a dash; `None` is
    /// continuous.
    pub dash: Option<Vec<f64>>,
    pub ink: Ink,
    pub owner: Owner,
    /// The colour its style gives it (paper sRGB); unset draws in its
    /// ink's colour (the theme's on screen, the paper palette in exports).
    pub color: Option<[u8; 3]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillRule {
    /// Glyphs and arrowheads.
    #[default]
    NonZero,
    /// Regions with holes given as separate rings.
    EvenOdd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fill {
    /// Closed rings (first point not repeated).
    pub rings: Vec<Vec<P2>>,
    pub rule: FillRule,
    pub ink: Ink,
    pub owner: Owner,
    /// The colour its style gives it (paper sRGB); unset draws in its
    /// ink's colour (the theme's on screen, the paper palette in exports).
    pub color: Option<[u8; 3]>,
}

/// One line of text. Layout is done: `origin` is where the baseline
/// starts, after alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub text: String,
    pub origin: P2,
    /// The baseline's direction, unit length, sheet frame (y down):
    /// `[1, 0]` reads left to right.
    pub dir: P2,
    /// The font's em size, millimetres.
    pub size: f64,
    pub ink: Ink,
    pub owner: Owner,
    /// The colour its style gives it (paper sRGB); unset draws in its
    /// ink's colour (the theme's on screen, the paper palette in exports).
    pub color: Option<[u8; 3]>,
}

impl Text {
    /// The glyphs' up direction on the sheet (y down).
    pub fn up(&self) -> P2 {
        [self.dir[1], -self.dir[0]]
    }

    /// The four corners of the run's box, baseline to cap height plus
    /// descent, for picking and gapping lines round it.
    pub fn bounds(&self) -> Bounds {
        let f = crate::text::font();
        let w = f.width(&self.text, self.size);
        let up = self.up();
        let asc = f.ascent(self.size);
        let desc = f.descent(self.size);
        let along = |t: f64, h: f64| {
            geom::add(
                geom::add(self.origin, geom::mul(self.dir, t)),
                geom::mul(up, h),
            )
        };
        Bounds::of([
            along(0.0, -desc),
            along(w, -desc),
            along(w, asc),
            along(0.0, asc),
        ])
    }
}

/// A raster picture in its box: a sheet format's logo.
/// Drawn as it is, never recoloured: a monochrome export prints it in its
/// own colours, as a pasted logo prints.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// Its box, the picture's top-left corner at `min` (y down).
    pub rect: Bounds,
    pub picture: crate::picture::Picture,
    pub ink: Ink,
    pub owner: Owner,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Stroke(Stroke),
    Fill(Fill),
    Text(Text),
    Picture(Picture),
}

impl Item {
    pub fn owner(&self) -> Owner {
        match self {
            Item::Stroke(s) => s.owner,
            Item::Fill(f) => f.owner,
            Item::Text(t) => t.owner,
            Item::Picture(p) => p.owner,
        }
    }

    pub fn ink(&self) -> Ink {
        match self {
            Item::Stroke(s) => s.ink,
            Item::Fill(f) => f.ink,
            Item::Text(t) => t.ink,
            Item::Picture(p) => p.ink,
        }
    }

    /// The colour its style gives it, if any.
    pub fn color(&self) -> Option<[u8; 3]> {
        match self {
            Item::Stroke(s) => s.color,
            Item::Fill(f) => f.color,
            Item::Text(t) => t.color,
            Item::Picture(_) => None,
        }
    }

    pub fn bounds(&self) -> Bounds {
        match self {
            Item::Stroke(s) => Bounds::of(s.points.iter().copied()).inflate(s.width / 2.0),
            Item::Fill(f) => Bounds::of(f.rings.iter().flatten().copied()),
            Item::Text(t) => t.bounds(),
            Item::Picture(p) => p.rect,
        }
    }
}

/// One sheet's content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetDisplay {
    pub sheet: SheetId,
    pub name: String,
    /// Width and height, millimetres.
    pub size: P2,
    pub items: Vec<Item>,
}

/// The pieces of a dashed polyline that are drawn: dashes follow the
/// polyline round its corners, so a hidden circle dashes evenly.
pub fn dashes(points: &[P2], pattern: &[f64]) -> Vec<Vec<P2>> {
    let total: f64 = pattern.iter().sum();
    if pattern.len() < 2 || total <= 1e-9 {
        return vec![points.to_vec()];
    }
    let mut out = Vec::new();
    let mut cur: Vec<P2> = Vec::new();
    let mut k = 0usize; // index into the pattern
    let mut left = pattern[0]; // of the current dash or gap
    for w in points.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut seg = geom::dist(a, b);
        while seg > 1e-12 {
            let on = k.is_multiple_of(2);
            let step = left.min(seg);
            let next = geom::lerp(a, b, step / seg);
            if on {
                if cur.is_empty() {
                    cur.push(a);
                }
                cur.push(next);
            }
            seg -= step;
            left -= step;
            a = next;
            if left <= 1e-12 {
                if on && cur.len() >= 2 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
                k = (k + 1) % pattern.len();
                left = pattern[k];
            }
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashes_follow_corners() {
        let pts = [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0]];
        let d = dashes(&pts, &[2.0, 1.0]);
        // 0-2 on, 2-3 off, then 3,0 -> 3,2 on, 3,2 -> 3,3 off
        assert_eq!(d.len(), 2);
        assert_eq!(d[0], vec![[0.0, 0.0], [2.0, 0.0]]);
        assert!(geom::dist(d[1][0], [3.0, 0.0]) < 1e-9);
        assert!(geom::dist(*d[1].last().unwrap(), [3.0, 2.0]) < 1e-9);
        // a dash running round a corner stays one piece
        let d = dashes(&pts, &[4.0, 1.0]);
        assert_eq!(d[0].len(), 3);
    }
}
