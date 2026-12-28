//! A format laid on one sheet: its definition ([`FormatDef`]) worked out
//! for the sheet's paper and the drawing's projection angle, in sheet
//! millimetres. The layout draws it (`layout.rs`, `Ctx::format`), the
//! editor picks in it (Edit Sheet Format) and fills its fields in, and
//! Standard 3 View keeps views clear of it ([`Format::room`]). Every piece
//! says what of the format drew it ([`Part`]).

use super::def::*;
use crate::display::Exact;
use crate::geom::{self, Bounds, P2};
use crate::picture::Picture;
use crate::standard::Projection;
use std::f64::consts::TAU;

/// How finely a format's circles are flattened, mm.
const TOL: f64 = 0.02;

/// What of a format drew a piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// The border and its centring marks.
    Border,
    /// The zones' ticks and labels.
    Zones,
    Mark(MarkId),
}

/// Where a block's marks go on this sheet: its point, and how much it is
/// squeezed across to fit (1 unless it is wider than the border).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockXform {
    pub origin: P2,
    pub kx: f64,
}

impl BlockXform {
    pub fn to_sheet(&self, p: P2) -> P2 {
        [self.origin[0] + p[0] * self.kx, self.origin[1] + p[1]]
    }

    pub fn to_block(&self, s: P2) -> P2 {
        [(s[0] - self.origin[0]) / self.kx, s[1] - self.origin[1]]
    }

    /// A move on the sheet as a move of the block's marks.
    pub fn delta_to_block(&self, d: P2) -> P2 {
        [d[0] / self.kx, d[1]]
    }
}

/// A block as placed on this sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedBlock {
    pub id: MarkId,
    pub name: String,
    pub anchor: Anchor,
    pub frame: Frame,
    pub xform: BlockXform,
    /// Its marks' extent on the sheet; empty with none.
    pub bounds: Bounds,
    pub keep_clear: bool,
}

/// A title block field on this sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// The variable name (`part_number`).
    pub name: String,
    /// What the cell says above the value (`PART NO.`).
    pub label: String,
    /// The value when the sheet sets none; may hold `{{...}}`.
    pub default: String,
    /// The cell, sheet millimetres.
    pub cell: Bounds,
    /// Capital height of the value.
    pub height: f64,
    pub label_height: f64,
    pub align: HAlign,
    pub show_label: bool,
    pub mark: MarkId,
}

/// What a piece of a format is.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Stroke {
        points: Vec<P2>,
        exact: Option<Exact>,
        weight: Weight,
    },
    /// Filled in the format's ink.
    Fill { rings: Vec<Vec<P2>> },
    /// Text, its `{{...}}` not yet filled in (the layout does that).
    Text {
        text: String,
        at: P2,
        height: f64,
        align: Align,
        /// Degrees, counter-clockwise as seen.
        angle: f64,
    },
    /// The field `fields[i]`: its label and value.
    Field(usize),
    /// The projection symbol in its box.
    Symbol(Bounds),
    Picture {
        /// The picture's own box, kept to its proportions if it says so.
        rect: Bounds,
        picture: Picture,
    },
}

/// One piece, in the order it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub part: Part,
    pub shape: Shape,
}

/// A format on one sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    /// The key the sheet links it by.
    pub id: String,
    pub title: String,
    /// The paper, mm.
    pub size: P2,
    /// The border's frame; the paper's edges when it has none.
    pub border: Bounds,
    /// Whether it has a border.
    pub framed: bool,
    pub projection: Projection,
    pub pieces: Vec<Piece>,
    pub fields: Vec<Field>,
    /// The first projection symbol's box, and the angle it shows.
    pub symbol: Option<(Bounds, Projection)>,
    /// Where views are kept clear of: the blocks that say so (a title
    /// block), together. A point in the border's bottom-right corner when
    /// none do.
    pub title_block: Bounds,
    pub blocks: Vec<PlacedBlock>,
}

/// One line of text as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    /// Where the baseline starts.
    pub origin: P2,
    /// The baseline's direction (sheet frame, y down).
    pub dir: P2,
    /// The font's em size.
    pub size: f64,
}

/// Lays text out on its point: each line's run, the lines 1.6 capital
/// heights apart (ISO 3098's spacing, rounded up for legibility on
/// prints).
pub fn text_runs(text: &str, at: P2, height: f64, align: Align, angle: f64) -> Vec<Run> {
    let f = crate::text::font();
    let size = f.size_for_cap_height(height);
    let cap = f.cap_height(size);
    let a = angle.to_radians();
    let dir = [a.cos(), -a.sin()];
    let up = [dir[1], -dir[0]];
    let lines: Vec<&str> = text.split('\n').collect();
    let pitch = height * 1.6;
    let span = pitch * (lines.len().saturating_sub(1)) as f64;
    // the first baseline's drop below the point
    let first = match align.v {
        VAlign::Baseline => 0.0,
        VAlign::Top => cap,
        VAlign::Middle => cap / 2.0 - span / 2.0,
        VAlign::Bottom => -span - f.descent(size),
    };
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let w = f.width(line, size);
            let along = match align.h {
                HAlign::Left => 0.0,
                HAlign::Centre => -w / 2.0,
                HAlign::Right => -w,
            };
            let down = first + pitch * i as f64;
            let origin = geom::add(geom::add(at, geom::mul(dir, along)), geom::mul(up, -down));
            Run {
                text: (*line).to_owned(),
                origin,
                dir,
                size,
            }
        })
        .collect()
}

/// A run's box on the sheet (baseline to cap height, plus descent).
pub fn run_bounds(r: &Run) -> Bounds {
    crate::display::Text {
        text: r.text.clone(),
        origin: r.origin,
        dir: r.dir,
        size: r.size,
        ink: crate::display::Ink::FormatText,
        owner: crate::display::Owner::None,
        color: None,
    }
    .bounds()
}

impl FormatDef {
    /// The border's frame on a paper, and whether there is one.
    pub fn frame(&self, size: P2) -> (Bounds, bool) {
        match &self.border {
            Some(b) => {
                let m = b.margins;
                (
                    Bounds::new([m.left, m.top], [size[0] - m.right, size[1] - m.bottom]),
                    true,
                )
            }
            None => (Bounds::new([0.0, 0.0], size), false),
        }
    }

    /// Where each block goes on a paper.
    pub fn xform(&self, block: &Block, size: P2) -> BlockXform {
        let (border, _) = self.frame(size);
        let frame = match block.frame {
            Frame::Border => border,
            Frame::Paper => Bounds::new([0.0, 0.0], size),
        };
        let origin = geom::add(block.anchor.on(&frame), block.offset);
        let mut kx = 1.0;
        if block.fit_width {
            let b = local_bounds(block);
            let w = b.size()[0];
            let room = border.size()[0];
            if w > room && w > 0.0 && room > 0.0 {
                kx = room / w;
            }
        }
        BlockXform { origin, kx }
    }

    /// The format on a paper of `size` (mm), keyed `id`, for a drawing
    /// projecting at `projection`.
    pub fn resolve(&self, id: &str, size: P2, projection: Projection) -> Format {
        let (border, framed) = self.frame(size);
        let mut pieces = Vec::new();
        if framed {
            let b = border;
            pieces.push(Piece {
                part: Part::Border,
                shape: Shape::Stroke {
                    points: vec![
                        b.min,
                        [b.max[0], b.min[1]],
                        b.max,
                        [b.min[0], b.max[1]],
                        b.min,
                    ],
                    exact: None,
                    weight: Weight::Thick,
                },
            });
            if self.border.is_some_and(|b| b.centring_marks) {
                let c = border.center();
                // ISO 5457: from the paper's edge to 5 mm inside the frame
                for (a, z) in [
                    ([c[0], 0.0], [c[0], b.min[1] + 5.0]),
                    ([c[0], size[1]], [c[0], b.max[1] - 5.0]),
                    ([0.0, c[1]], [b.min[0] + 5.0, c[1]]),
                    ([size[0], c[1]], [b.max[0] - 5.0, c[1]]),
                ] {
                    pieces.push(stroke(Part::Border, vec![a, z], Weight::Thick));
                }
            }
        }
        if let Some(z) = &self.zones
            && z.size.is_finite()
            && z.size > 0.0
        {
            zones(z, &border, &mut pieces);
        }
        let mut fields = Vec::new();
        let mut symbol = None;
        let mut blocks = Vec::new();
        let mut title_block = Bounds::EMPTY;
        for block in &self.blocks {
            let x = self.xform(block, size);
            let mut bounds = Bounds::EMPTY;
            for m in &block.marks {
                let part = Part::Mark(m.id);
                let at = |p: P2| x.to_sheet(p);
                let before = pieces.len();
                match &m.kind {
                    MarkKind::Line { from, to, weight } => {
                        pieces.push(stroke(part, vec![at(*from), at(*to)], *weight));
                    }
                    MarkKind::Rect {
                        min,
                        max,
                        weight,
                        filled,
                    } => {
                        let r = Bounds::new(at(*min), at(*max));
                        let ring = r.corners().to_vec();
                        if *filled {
                            pieces.push(Piece {
                                part,
                                shape: Shape::Fill {
                                    rings: vec![ring.clone()],
                                },
                            });
                        }
                        let mut pts = ring;
                        pts.push(r.min);
                        pieces.push(stroke(part, pts, *weight));
                    }
                    MarkKind::Circle {
                        centre,
                        radius,
                        weight,
                        filled,
                    } => {
                        // squeezed, a circle keeps its shape and moves
                        let c = at(*centre);
                        let pts = geom::arc_points(c, *radius, 0.0, TAU, TOL);
                        if *filled {
                            let mut ring = pts.clone();
                            ring.pop();
                            pieces.push(Piece {
                                part,
                                shape: Shape::Fill { rings: vec![ring] },
                            });
                        }
                        pieces.push(Piece {
                            part,
                            shape: Shape::Stroke {
                                points: pts,
                                exact: Some(Exact::Circle {
                                    center: c,
                                    radius: *radius,
                                }),
                                weight: *weight,
                            },
                        });
                    }
                    MarkKind::Arc {
                        centre,
                        radius,
                        start,
                        sweep,
                        weight,
                    } => {
                        // counter-clockwise as seen is clockwise in the
                        // sheet's y-down frame
                        let c = at(*centre);
                        let (s, w) = (-start.to_radians(), -sweep.to_radians());
                        pieces.push(Piece {
                            part,
                            shape: Shape::Stroke {
                                points: geom::arc_points(c, *radius, s, w, TOL),
                                exact: Some(Exact::Arc {
                                    center: c,
                                    radius: *radius,
                                    start: s,
                                    sweep: w,
                                }),
                                weight: *weight,
                            },
                        });
                    }
                    MarkKind::Polyline {
                        points,
                        closed,
                        weight,
                        filled,
                    } => {
                        let mut pts: Vec<P2> = points.iter().map(|p| at(*p)).collect();
                        if *filled && *closed && pts.len() >= 3 {
                            pieces.push(Piece {
                                part,
                                shape: Shape::Fill {
                                    rings: vec![pts.clone()],
                                },
                            });
                        }
                        if *closed && let Some(first) = pts.first().copied() {
                            pts.push(first);
                        }
                        pieces.push(stroke(part, pts, *weight));
                    }
                    MarkKind::Text {
                        at: p,
                        text,
                        height,
                        align,
                        angle,
                    } => pieces.push(Piece {
                        part,
                        shape: Shape::Text {
                            text: text.clone(),
                            at: at(*p),
                            height: *height,
                            align: *align,
                            angle: *angle,
                        },
                    }),
                    MarkKind::Field(f) => {
                        pieces.push(Piece {
                            part,
                            shape: Shape::Field(fields.len()),
                        });
                        fields.push(Field {
                            name: f.name.clone(),
                            label: f.label.clone(),
                            default: f.default.clone(),
                            cell: Bounds::new(at(f.min), at(f.max)),
                            height: f.height,
                            label_height: f.label_height,
                            align: f.align,
                            show_label: f.show_label,
                            mark: m.id,
                        });
                    }
                    MarkKind::Symbol { min, max } => {
                        let cell = Bounds::new(at(*min), at(*max));
                        symbol.get_or_insert((cell, projection));
                        pieces.push(Piece {
                            part,
                            shape: Shape::Symbol(cell),
                        });
                    }
                    MarkKind::Picture {
                        min,
                        max,
                        picture,
                        keep_aspect,
                    } => {
                        let cell = Bounds::new(at(*min), at(*max));
                        let rect = if *keep_aspect {
                            fit_aspect(cell, picture.aspect())
                        } else {
                            cell
                        };
                        pieces.push(Piece {
                            part,
                            shape: Shape::Picture {
                                rect,
                                picture: picture.clone(),
                            },
                        });
                    }
                }
                for p in &pieces[before..] {
                    bounds = bounds.union(&shape_bounds(&p.shape, &fields));
                }
            }
            if block.keep_clear {
                title_block = title_block.union(&bounds);
            }
            blocks.push(PlacedBlock {
                id: block.id,
                name: block.name.clone(),
                anchor: block.anchor,
                frame: block.frame,
                xform: x,
                bounds,
                keep_clear: block.keep_clear,
            });
        }
        if title_block.is_empty() {
            title_block = Bounds::new(border.max, border.max);
        }
        Format {
            id: id.into(),
            title: self.title.clone(),
            size,
            border,
            framed,
            projection,
            pieces,
            fields,
            symbol,
            title_block,
            blocks,
        }
    }
}

fn stroke(part: Part, points: Vec<P2>, weight: Weight) -> Piece {
    Piece {
        part,
        shape: Shape::Stroke {
            points,
            exact: None,
            weight,
        },
    }
}

/// A box of `aspect` (width over height) as large as fits in `cell`,
/// centred in it.
pub fn fit_aspect(cell: Bounds, aspect: f64) -> Bounds {
    let [w, h] = cell.size();
    if !(aspect.is_finite() && aspect > 0.0) || w <= 0.0 || h <= 0.0 {
        return cell;
    }
    let (fw, fh) = if w / h > aspect {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    };
    let c = cell.center();
    Bounds::new(
        [c[0] - fw / 2.0, c[1] - fh / 2.0],
        [c[0] + fw / 2.0, c[1] + fh / 2.0],
    )
}

/// A block's marks' extent in its own millimetres (text by its point).
pub(crate) fn local_bounds(block: &Block) -> Bounds {
    let mut b = Bounds::EMPTY;
    for m in &block.marks {
        match &m.kind {
            MarkKind::Circle { centre, radius, .. } | MarkKind::Arc { centre, radius, .. } => {
                b = b.union(&Bounds::new(*centre, *centre).inflate(*radius));
            }
            k => {
                for p in k.points() {
                    b.add(p);
                }
            }
        }
    }
    b
}

/// A piece's extent on the sheet.
pub(crate) fn shape_bounds(s: &Shape, fields: &[Field]) -> Bounds {
    match s {
        Shape::Stroke { points, .. } => Bounds::of(points.iter().copied()),
        Shape::Fill { rings } => Bounds::of(rings.iter().flatten().copied()),
        Shape::Text {
            text,
            at,
            height,
            align,
            angle,
        } => text_runs(text, *at, *height, *align, *angle)
            .iter()
            .fold(Bounds::EMPTY, |b, r| b.union(&run_bounds(r))),
        Shape::Field(i) => fields.get(*i).map(|f| f.cell).unwrap_or(Bounds::EMPTY),
        Shape::Symbol(b) => *b,
        Shape::Picture { rect, .. } => *rect,
    }
}

/// The zones' ticks and labels along the border.
fn zones(z: &Zones, border: &Bounds, pieces: &mut Vec<Piece>) {
    let [zw, zh] = border.size();
    let nx = ((zw / z.size).round() as usize).max(2);
    let ny = ((zh / z.size).round() as usize).max(2);
    let letters: Vec<char> = z.letters.chars().collect();
    let letter = |j: usize| {
        if letters.is_empty() {
            String::new()
        } else {
            letters[j % letters.len()].to_string()
        }
    };
    let from_far = matches!(z.start, ZoneStart::BottomRight);
    let label = |text: String, at: P2| Piece {
        part: Part::Zones,
        shape: Shape::Text {
            text,
            at,
            height: z.height,
            align: Align::CENTRE,
            angle: 0.0,
        },
    };
    let tick = |a: P2, b: P2| stroke(Part::Zones, vec![a, b], Weight::Thin);
    for i in 0..=nx {
        let x = border.min[0] + zw * i as f64 / nx as f64;
        if i > 0 && i < nx {
            pieces.push(tick([x, border.min[1]], [x, border.min[1] - z.tick]));
            pieces.push(tick([x, border.max[1]], [x, border.max[1] + z.tick]));
        }
        if i < nx {
            let cx = x + zw / nx as f64 / 2.0;
            let n = if from_far { nx - i } else { i + 1 };
            for y in [border.min[1] - z.label_at, border.max[1] + z.label_at] {
                pieces.push(label(n.to_string(), [cx, y]));
            }
        }
    }
    for j in 0..=ny {
        let y = border.min[1] + zh * j as f64 / ny as f64;
        if j > 0 && j < ny {
            pieces.push(tick([border.min[0], y], [border.min[0] - z.tick, y]));
            pieces.push(tick([border.max[0], y], [border.max[0] + z.tick, y]));
        }
        if j < ny {
            let cy = y + zh / ny as f64 / 2.0;
            let l = letter(if from_far { ny - 1 - j } else { j });
            pieces.push(label(l.clone(), [border.min[0] - z.label_at, cy]));
            pieces.push(label(l, [border.max[0] + z.label_at, cy]));
        }
    }
}

impl Format {
    /// The field whose cell holds a sheet point.
    pub fn field_at(&self, p: P2) -> Option<usize> {
        self.fields.iter().position(|f| f.cell.contains(p))
    }

    /// The zone a sheet point is in ("C4"), as a format with zones names
    /// it; none outside the border or with no zones.
    pub fn zone_at(&self, def: &FormatDef, p: P2) -> Option<String> {
        let z = def.zones.as_ref()?;
        let b = self.border;
        if !b.contains(p) {
            return None;
        }
        let [zw, zh] = b.size();
        let nx = ((zw / z.size).round() as usize).max(2);
        let ny = ((zh / z.size).round() as usize).max(2);
        let i = (((p[0] - b.min[0]) / zw * nx as f64) as usize).min(nx - 1);
        let j = (((p[1] - b.min[1]) / zh * ny as f64) as usize).min(ny - 1);
        let letters: Vec<char> = z.letters.chars().collect();
        let (n, l) = match z.start {
            ZoneStart::TopLeft => (i + 1, j),
            ZoneStart::BottomRight => (nx - i, ny - 1 - j),
        };
        Some(format!("{}{n}", letters.get(l % letters.len().max(1))?))
    }

    /// Where views go: inside the border, clear of the blocks that keep
    /// views away (a title block along the bottom lowers the room's
    /// bottom to its top; one down a side narrows it).
    pub fn room(&self) -> Bounds {
        let mut r = self.border;
        for b in self
            .blocks
            .iter()
            .filter(|b| b.keep_clear && !b.bounds.is_empty())
        {
            let [fx, fy] = b.anchor.fractions();
            if fy >= 1.0 {
                r.max[1] = r.max[1].min(b.bounds.min[1]);
            } else if fy <= 0.0 {
                r.min[1] = r.min[1].max(b.bounds.max[1]);
            } else if fx <= 0.0 {
                r.min[0] = r.min[0].max(b.bounds.max[0]);
            } else if fx >= 1.0 {
                r.max[0] = r.max[0].min(b.bounds.min[0]);
            }
        }
        r
    }

    /// A piece's extent on the sheet.
    pub fn piece_bounds(&self, p: &Piece) -> Bounds {
        shape_bounds(&p.shape, &self.fields)
    }

    /// A part's extent: every piece it drew.
    pub fn part_bounds(&self, part: Part) -> Bounds {
        self.pieces
            .iter()
            .filter(|p| p.part == part)
            .fold(Bounds::EMPTY, |b, p| b.union(&self.piece_bounds(p)))
    }

    /// The part under a sheet point, for Edit Sheet Format: a line within
    /// `tol` first (the nearest), then text, a picture or a symbol whose
    /// box holds it, then a field's cell, then a filled shape. The border
    /// and the zones answer last, near their lines.
    pub fn part_at(&self, p: P2, tol: f64) -> Option<Part> {
        let mut best: Option<(f64, Part)> = None;
        let mut boxed: Option<Part> = None;
        let mut cell: Option<Part> = None;
        let mut filled: Option<Part> = None;
        let mut frame: Option<(f64, Part)> = None;
        for piece in &self.pieces {
            match &piece.shape {
                Shape::Stroke { points, .. } => {
                    let d = geom::dist_to_polyline(p, points);
                    if d <= tol {
                        let slot = if matches!(piece.part, Part::Mark(_)) {
                            &mut best
                        } else {
                            &mut frame
                        };
                        if slot.is_none_or(|(e, _)| d < e) {
                            *slot = Some((d, piece.part));
                        }
                    }
                }
                Shape::Text { .. } | Shape::Symbol(_) | Shape::Picture { .. } => {
                    if self.piece_bounds(piece).inflate(tol / 2.0).contains(p) {
                        if matches!(piece.part, Part::Mark(_)) {
                            boxed = Some(piece.part);
                        } else if frame.is_none() {
                            frame = Some((tol, piece.part));
                        }
                    }
                }
                Shape::Field(i) => {
                    if self.fields.get(*i).is_some_and(|f| f.cell.contains(p)) {
                        cell = Some(piece.part);
                    }
                }
                Shape::Fill { rings } => {
                    if geom::inside_rings(p, rings) {
                        filled = Some(piece.part);
                    }
                }
            }
        }
        best.map(|(_, x)| x)
            .or(boxed)
            .or(cell)
            .or(filled)
            .or(frame.map(|(_, x)| x))
    }

    /// The marks a box takes: wholly inside it, or (`crossing`, a box
    /// dragged right to left) touching it.
    pub fn parts_in(&self, b: &Bounds, crossing: bool) -> Vec<MarkId> {
        let mut out: Vec<MarkId> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for piece in &self.pieces {
            if let Part::Mark(id) = piece.part {
                seen.insert(id);
            }
        }
        for id in seen {
            let pb = self.part_bounds(Part::Mark(id));
            if pb.is_empty() {
                continue;
            }
            let takes = if crossing {
                b.intersects(&pb)
            } else {
                b.contains(pb.min) && b.contains(pb.max)
            };
            if takes {
                out.push(id);
            }
        }
        out
    }

    /// The block whose marks' extent holds a sheet point (the last drawn,
    /// on top, where two overlap).
    pub fn block_at(&self, p: P2) -> Option<MarkId> {
        self.blocks
            .iter()
            .rev()
            .find(|b| !b.bounds.is_empty() && b.bounds.contains(p))
            .map(|b| b.id)
    }

    /// The block a mark is in.
    pub fn block_of(&self, def: &FormatDef, mark: MarkId) -> Option<&PlacedBlock> {
        let (b, _) = def.mark(mark)?;
        self.blocks.iter().find(|x| x.id == b.id)
    }

    /// Points drawing snaps to in Edit Sheet Format: every line's ends and
    /// middle, boxes' corners and middles of sides, circles' centres, the
    /// border's corners and middles, each block's point.
    pub fn snap_points(&self) -> Vec<P2> {
        let mut out = Vec::new();
        let corners = |b: &Bounds, out: &mut Vec<P2>| {
            for a in Anchor::ALL {
                out.push(a.on(b));
            }
        };
        corners(&self.border, &mut out);
        for piece in &self.pieces {
            match &piece.shape {
                Shape::Stroke { points, exact, .. } => match exact {
                    Some(Exact::Circle { center, .. }) => out.push(*center),
                    Some(Exact::Arc {
                        center,
                        radius,
                        start,
                        sweep,
                    }) => {
                        out.push(*center);
                        out.push(geom::polar(*center, *radius, *start));
                        out.push(geom::polar(*center, *radius, start + sweep));
                    }
                    None => {
                        for w in points.windows(2) {
                            out.push(w[0]);
                            out.push(geom::mid(w[0], w[1]));
                        }
                        if let Some(l) = points.last() {
                            out.push(*l);
                        }
                    }
                },
                Shape::Field(i) => {
                    if let Some(f) = self.fields.get(*i) {
                        corners(&f.cell, &mut out);
                    }
                }
                Shape::Symbol(b) | Shape::Picture { rect: b, .. } => corners(b, &mut out),
                Shape::Text { at, .. } => out.push(*at),
                Shape::Fill { .. } => {}
            }
        }
        for b in &self.blocks {
            out.push(b.xform.origin);
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        out.dedup_by(|a, b| geom::dist(*a, *b) < 1e-9);
        out
    }
}
