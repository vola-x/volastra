//! Points the drawing makes itself, named so an anchor can hold one
//! (`sketch:12:pt:0`) and find it again, live: an Intersection point's
//! (where two edges meet carried on). Lifted into the view's plane so the
//! measuring code treats them as it treats the model's. Drawing sketch
//! geometry is the part sketcher's now: its dimensions are the
//! sketch's own constraints.

use crate::geom::{self, P2};
use crate::model::AnnId;
use cad_core::ids::ElementName;
use cad_protocol::methods::drawing::{Curve2, ElementGeometry, ViewFrame};

/// The element name an anchor on a sketch part carries.
pub fn element(ann: AnnId, edge: bool, i: usize) -> ElementName {
    ElementName(format!(
        "sketch:{}:{}:{i}",
        ann.0,
        if edge { "edge" } else { "pt" }
    ))
}

/// What a sketch element name says: the annotation, an edge or a point,
/// and which.
pub fn parse(e: &ElementName) -> Option<(AnnId, bool, usize)> {
    let mut it = e.as_str().strip_prefix("sketch:")?.split(':');
    let ann = AnnId(it.next()?.parse().ok()?);
    let edge = match it.next()? {
        "edge" => true,
        "pt" => false,
        _ => return None,
    };
    Some((ann, edge, it.next()?.parse().ok()?))
}

pub fn is_sketch(e: &ElementName) -> bool {
    e.as_str().starts_with("sketch:")
}

/// A point of the view's plane in the model's space (depth 0).
pub fn lift(frame: &ViewFrame, p: P2) -> [f64; 3] {
    let (r, u) = (frame.right, frame.up());
    [
        r[0] * p[0] + u[0] * p[1],
        r[1] * p[0] + u[1] * p[1],
        r[2] * p[0] + u[2] * p[1],
    ]
}

/// A curve of the view's plane as model geometry.
pub fn lift_curve(frame: &ViewFrame, c: &Curve2) -> Option<ElementGeometry> {
    Some(match c {
        Curve2::Line { start, end } => ElementGeometry::Line {
            start: lift(frame, *start),
            end: lift(frame, *end),
        },
        Curve2::Circle { center, radius } => ElementGeometry::Circle {
            center: lift(frame, *center),
            axis: frame.toward_viewer,
            radius: *radius,
            start: None,
            end: None,
        },
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => ElementGeometry::Circle {
            center: lift(frame, *center),
            axis: frame.toward_viewer,
            radius: *radius,
            start: Some(lift(frame, geom::polar(*center, *radius, *start))),
            end: Some(lift(frame, geom::polar(*center, *radius, *end))),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways() {
        let e = element(AnnId(12), true, 3);
        assert_eq!(e.as_str(), "sketch:12:edge:3");
        assert_eq!(parse(&e), Some((AnnId(12), true, 3)));
        assert_eq!(parse(&ElementName("Edge3".into())), None);
    }
}
