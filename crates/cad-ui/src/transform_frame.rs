//! Where Move, Rotate, Scale and Duplicate stand and which way their axes go (Orientation and
//! Pivot): one answer for the gizmo, the values typed, and what turns and scales about. GPUI-free.
//!
//! - **Orientation**: Normal (the active item's own: a face's, a flat
//!   curve's plane, a line along it), Pivot (the way the pivot was placed
//!   with V, on a face its normal), Construction Plane (the plane clicked in
//!   the tree, which Normal To and the Curves' drawing go to; else the Top
//!   Plane's), World. One without an answer (a body whole has no normal) is
//!   World's.
//! - **Pivot**: Bbox (the middle of the box round everything selected),
//!   Median (the average of each item's own middle), Active (the last
//!   selected item's middle); a pivot placed with V stands in for all three
//!   until it is taken away.

use cad_render::gizmo::{Gizmo, frame_along};
use cad_words::ui::transform_frame as words;
use glam::DVec3;

/// The X, Y and normal of a plane facing `normal` that says no X of its own
/// (a flat face): X the part's, or the part's Y for a plane facing X, as the
/// standard planes have them. The engine's own (`cad_core::frame`), so
/// the preview and the build agree.
pub fn plane_axes(normal: DVec3) -> [DVec3; 3] {
    cad_core::frame::plane_axes(normal.to_array()).map(DVec3::from_array)
}

/// Which way its axes go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    Normal,
    Pivot,
    ConstructionPlane,
    #[default]
    World,
}

impl Orientation {
    pub const ALL: [Orientation; 4] = [
        Orientation::Normal,
        Orientation::Pivot,
        Orientation::ConstructionPlane,
        Orientation::World,
    ];

    /// The one after it, as W goes round them.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|o| *o == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// As a command names it.
    pub fn word(self) -> &'static str {
        match self {
            Orientation::Normal => "normal",
            Orientation::Pivot => "pivot",
            Orientation::ConstructionPlane => "plane",
            Orientation::World => "world",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.word() == word)
    }

    /// As its card shows it: short, the rest in its tooltip.
    pub fn label(self) -> &'static str {
        self.label_msg().text()
    }

    /// Its label as a message, to go into a sentence and follow the language.
    pub fn label_msg(self) -> cad_words::Msg {
        match self {
            Orientation::Normal => words::NORMAL,
            Orientation::Pivot => words::PIVOT,
            Orientation::ConstructionPlane => words::PLANE,
            Orientation::World => words::WORLD,
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Orientation::Normal => words::ALONG_WHAT_IS_SELECTED_LAST_A.text(),
            Orientation::Pivot => words::THE_WAY_THE_PIVOT_WAS_PLACED.text(),
            Orientation::ConstructionPlane => {
                words::THE_CONSTRUCTION_PLANES_THE_PLANE_CLICKED.text()
            }
            Orientation::World => words::THE_PARTS_X_Y_AND_Z.text(),
        }
    }
}

/// Where it stands: the engine's own (`cad_core::frame`), which a
/// body's Move/Copy and Scale stand by too.
pub use cad_core::frame::Pivot;

/// What a pivot's choice says of itself in the card.
pub fn pivot_tip(pivot: Pivot) -> &'static str {
    match pivot {
        Pivot::Bbox => words::THE_MIDDLE_OF_THE_BOX_ROUND.text(),
        Pivot::Median => words::THE_AVERAGE_OF_THE_MIDDLES_OF.text(),
        Pivot::Active => words::THE_MIDDLE_OF_WHAT_WAS_SELECTED.text(),
    }
}

/// One thing selected, in selection order (the last the active one): the box
/// round it and the way it faces, if it has one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub lo: DVec3,
    pub hi: DVec3,
    /// A face's normal, a flat curve's plane's, a line's direction.
    pub normal: Option<DVec3>,
}

impl Item {
    /// Round `points`, facing `normal`.
    pub fn round(points: &[DVec3], normal: Option<DVec3>) -> Option<Self> {
        let first = *points.first()?;
        let (lo, hi) = points
            .iter()
            .fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        Some(Self { lo, hi, normal })
    }

    pub fn middle(&self) -> DVec3 {
        (self.lo + self.hi) * 0.5
    }
}

/// A pivot placed with V: where, and the way it faces there (a face's normal).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub at: DVec3,
    pub normal: Option<DVec3>,
}

/// The choices, as its card and keys set them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Choice {
    pub orientation: Orientation,
    pub pivot: Pivot,
    pub placed: Option<Placed>,
}

impl Choice {
    /// Where it stands for `items`.
    pub fn centre(&self, items: &[Item]) -> Option<DVec3> {
        if let Some(p) = self.placed {
            return Some(p.at);
        }
        let boxes: Vec<([f64; 3], [f64; 3])> = items
            .iter()
            .map(|i| (i.lo.to_array(), i.hi.to_array()))
            .collect();
        self.pivot.among(&boxes).map(DVec3::from_array)
    }

    pub fn axes(&self, items: &[Item], plane: Option<[DVec3; 3]>) -> [DVec3; 3] {
        let along = |n: Option<DVec3>| {
            n.and_then(DVec3::try_normalize)
                .map(frame_along)
                .unwrap_or(Gizmo::WORLD)
        };
        match self.orientation {
            Orientation::World => Gizmo::WORLD,
            Orientation::Normal => along(items.last().and_then(|i| i.normal)),
            Orientation::Pivot => along(self.placed.and_then(|p| p.normal)),
            Orientation::ConstructionPlane => plane.unwrap_or(Gizmo::WORLD),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<Item> {
        vec![
            Item::round(&[DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0)], None).unwrap(),
            Item::round(
                &[DVec3::new(20.0, 0.0, 0.0), DVec3::new(20.0, 30.0, 0.0)],
                Some(DVec3::Y),
            )
            .unwrap(),
        ]
    }

    #[test]
    fn each_pivot_stands_where_expected() {
        let items = items();
        let mut c = Choice::default();
        assert_eq!(c.centre(&items), Some(DVec3::new(10.0, 15.0, 0.0)));
        c.pivot = Pivot::Median;
        // (5, 0) and (20, 15)
        assert_eq!(c.centre(&items), Some(DVec3::new(12.5, 7.5, 0.0)));
        c.pivot = Pivot::Active;
        assert_eq!(c.centre(&items), Some(DVec3::new(20.0, 15.0, 0.0)));
        c.placed = Some(Placed {
            at: DVec3::splat(4.0),
            normal: None,
        });
        assert_eq!(c.centre(&items), Some(DVec3::splat(4.0)));
        assert_eq!(Choice::default().centre(&[]), None);
    }

    #[test]
    fn each_orientation_turns_the_axes_and_w_goes_round_them() {
        let items = items();
        let mut c = Choice::default();
        assert_eq!(c.axes(&items, None), Gizmo::WORLD);
        c.orientation = Orientation::Normal;
        let a = c.axes(&items, None);
        assert!((a[2] - DVec3::Y).length() < 1e-12);
        assert!(a[0].dot(a[1]).abs() < 1e-12 && a[0].cross(a[1]).dot(a[2]) > 0.0);
        // nothing placed: the pivot has no way of its own
        c.orientation = Orientation::Pivot;
        assert_eq!(c.axes(&items, None), Gizmo::WORLD);
        c.placed = Some(Placed {
            at: DVec3::ZERO,
            normal: Some(DVec3::X * 3.0),
        });
        assert!((c.axes(&items, None)[2] - DVec3::X).length() < 1e-12);
        c.orientation = Orientation::ConstructionPlane;
        let front = [DVec3::X, DVec3::Z, -DVec3::Y];
        assert_eq!(c.axes(&items, Some(front)), front);
        assert_eq!(Orientation::World.next(), Orientation::Normal);
        assert_eq!(Orientation::Normal.next(), Orientation::Pivot);
        for o in Orientation::ALL {
            assert_eq!(Orientation::parse(o.word()), Some(o));
        }
    }
}
