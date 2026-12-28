//! Fills as triangles for the screen: arrowheads, solid hatches and
//! glyphs. Glyphs are tessellated once per glyph in ems and placed per
//! run, so a sheet full of text costs a lookup per glyph.

use crate::display::{Fill, FillRule, Text};
use crate::geom::{self, P2};
use crate::text::font;
use lyon_tessellation::geom::point;
use lyon_tessellation::path::Path;
use lyon_tessellation::{BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Triangles covering closed rings.
pub fn fill_rings(rings: &[Vec<P2>], rule: FillRule, tol: f64) -> Vec<[P2; 3]> {
    let mut b = Path::builder();
    let mut any = false;
    for r in rings {
        if r.len() < 3 {
            continue;
        }
        b.begin(point(r[0][0] as f32, r[0][1] as f32));
        for p in &r[1..] {
            b.line_to(point(p[0] as f32, p[1] as f32));
        }
        b.end(true);
        any = true;
    }
    if !any {
        return Vec::new();
    }
    let path = b.build();
    let mut buffers: VertexBuffers<P2, u32> = VertexBuffers::new();
    let opts = FillOptions::tolerance(tol as f32).with_fill_rule(match rule {
        FillRule::NonZero => lyon_tessellation::FillRule::NonZero,
        FillRule::EvenOdd => lyon_tessellation::FillRule::EvenOdd,
    });
    let ok = FillTessellator::new().tessellate_path(
        &path,
        &opts,
        &mut BuffersBuilder::new(&mut buffers, |v: FillVertex| {
            let p = v.position();
            [p.x as f64, p.y as f64]
        }),
    );
    if ok.is_err() {
        return Vec::new();
    }
    buffers
        .indices
        .chunks_exact(3)
        .map(|t| {
            [
                buffers.vertices[t[0] as usize],
                buffers.vertices[t[1] as usize],
                buffers.vertices[t[2] as usize],
            ]
        })
        .collect()
}

pub fn fill(f: &Fill) -> Vec<[P2; 3]> {
    fill_rings(&f.rings, f.rule, 0.01)
}

/// A glyph's triangles in ems (y up), tessellated once.
fn glyph(id: u32) -> std::sync::Arc<Vec<[P2; 3]>> {
    type Cache = Mutex<HashMap<u32, std::sync::Arc<Vec<[P2; 3]>>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(c) = cache.lock()
        && let Some(t) = c.get(&id)
    {
        return t.clone();
    }
    let rings = font().glyph_rings(id, 0.004);
    let tris = std::sync::Arc::new(fill_rings(&rings, FillRule::NonZero, 0.002));
    if let Ok(mut c) = cache.lock() {
        c.insert(id, tris.clone());
    }
    tris
}

/// A line of text's triangles in ems, from the start of its baseline, y
/// up: to be laid anywhere (a plane's name lying in the plane in the
/// model's view).
pub fn line(text: &str) -> Vec<[P2; 3]> {
    let mut out = Vec::new();
    let mut x = 0.0;
    for g in font().glyphs(text) {
        out.extend(glyph(g.id).iter().map(|t| t.map(|p| [x + p[0], p[1]])));
        x += g.advance;
    }
    out
}

/// A text run's triangles on the sheet.
pub fn text(t: &Text) -> Vec<[P2; 3]> {
    let up = t.up();
    let mut out = Vec::new();
    let mut x = 0.0;
    for g in font().glyphs(&t.text) {
        let tris = glyph(g.id);
        let place = |p: P2| {
            geom::add(
                geom::add(t.origin, geom::mul(t.dir, (x + p[0]) * t.size)),
                geom::mul(up, p[1] * t.size),
            )
        };
        out.extend(
            tris.iter()
                .map(|tri| [place(tri[0]), place(tri[1]), place(tri[2])]),
        );
        x += g.advance;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{Ink, Owner};

    fn area(tris: &[[P2; 3]]) -> f64 {
        tris.iter()
            .map(|t| geom::cross(geom::sub(t[1], t[0]), geom::sub(t[2], t[0])).abs() / 2.0)
            .sum()
    }

    #[test]
    fn holes_stay_open() {
        let outer = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let hole = vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]];
        let t = fill_rings(&[outer, hole], FillRule::EvenOdd, 0.01);
        assert!((area(&t) - 96.0).abs() < 1e-3);
    }

    #[test]
    fn text_tessellates_where_it_is() {
        let t = Text {
            text: "O".into(),
            origin: [10.0, 10.0],
            dir: [1.0, 0.0],
            size: 10.0,
            ink: Ink::AnnotationText,
            owner: Owner::None,
            color: None,
        };
        let tris = text(&t);
        assert!(!tris.is_empty());
        let b = geom::Bounds::of(tris.iter().flatten().copied());
        assert!(b.max[1] <= 10.2 && b.min[1] < 4.0);
        // the counter of the O is open: less area than its box
        assert!(area(&tris) < b.size()[0] * b.size()[1] * 0.6);
    }
}
