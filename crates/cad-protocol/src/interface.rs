//! Interfaces between parts (draft; `cad_core::interface`):
//! a part marks the sketches, planes, axes, points and surfaces other parts may use, and a part edited
//! in an assembly takes copies of them. The app carries an item from the
//! assembly's engine to the part's: no engine reads another part's model for
//! it, and no solid goes over.

use crate::sketch::{GeometryItem, Space, SpaceShape};
use cad_core::assembly::Placement;
use cad_core::ids::{ConfigurationId, DocId, ObjectName};
use cad_core::interface::{InterfaceRow, InterfaceSource, InterfaceUse, PartSources};
use serde::{Deserialize, Serialize};

/// Offers a part's sketches, planes, axes, points and surface bodies (by
/// `Body::id`) to other parts, or stops
/// ([`OfferParams`]) -> `DocumentState`. One undo step (`Add to Interface`,
/// `Remove from Interface`); nothing builds. Refused for a copy
/// of another part's item, the part's own planes, axes and origin, and anything
/// else.
pub const OFFER: &str = "interface.offer";
/// Puts copies of other parts' items in a part, before its own features, or
/// changes copies the part has to the items as they are now ([`UseParams`]) ->
/// [`UseResult`]. One undo step for all of them (`Use <item>`, `Update
/// <item>`). Refused for an item of a part that has a copy of this one's,
/// directly or through others (`cad_core::interface::way_back`): what each part
/// uses is as [`UseParams::parts`] says, else as this engine has it open, else
/// as its file lists it.
pub const USE: &str = "interface.use";
/// A step of an open sketch that refers to other parts' items the part has no
/// copy of yet ([`ApplyParams`]) -> [`ApplyResult`]: the copies are made and
/// the step applied to them, in one undo step, or neither. The step names an
/// item by its [`UseItem::name`], as `sketch.underlay` did.
pub const APPLY: &str = "interface.apply";
/// Makes a copy an ordinary sketch or plane of the part, where it is
/// ([`BreakParams`]) -> `DocumentState`. One undo step (`Break Link`).
pub const BREAK: &str = "interface.break";
/// What a part offers in each of its configurations ([`OfferedParams`]) ->
/// [`OfferedResult`]: what a commit to the PDM lists. A configuration not
/// built is built as far as the last item it offers, and not kept.
pub const OFFERED: &str = "interface.offered";
/// What items of the parts in an assembly are, at any depth, by
/// [`InterfaceRow::key`] ([`ReadParams`]) -> [`ReadResult`]. Reads only what
/// the assembly's engine holds.
pub const READ: &str = "assembly.interface";

/// An item whole: a plane is its frame, an axis runs along its frame's normal,
/// a point is its frame's origin, a sketch its curves on it, a surface its
/// shape. The curves
/// are the sketch's own, construction lines too, with no relations,
/// dimensions, control points or model geometry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InterfaceItem {
    #[serde(flatten)]
    pub row: InterfaceRow,
    /// Origin, x, y and normal, in the part it is of.
    pub frame: [[f64; 3]; 4],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curves: Vec<GeometryItem>,
    /// Each curve's lasting tag in its sketch: a copy's curves keep them, so
    /// what is built on a curve finds it again after an Update.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<u64>,
    /// A 3D sketch's: where each curve is, in the part it is of, which are
    /// joined and what each was drawn on; `curves` are they seen from the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<Box<Space>>,
    /// A surface's shape and its elements' ids, where it is in the part it is
    /// of: `cad_features::base::encode`'s bytes in base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    /// A surface as the view draws it: only in [`ReadResult`], and never sent
    /// back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<Box<DrawnSurface>>,
}

/// A surface's triangles and edges, in the part it is of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DrawnSurface {
    pub triangles: Vec<[[f32; 3]; 3]>,
    pub edges: Vec<Vec<[f32; 3]>>,
}

impl InterfaceItem {
    /// A 3D sketch's curves where its part sits at `at`.
    pub fn space_at(&self, at: &Placement) -> Option<Box<Space>> {
        let mut space = self.space.clone()?;
        let point = |p: &mut [f64; 3]| *p = at.point((*p).into()).to_array();
        let vector = |v: &mut [f64; 3]| *v = at.vector((*v).into()).to_array();
        for shape in &mut space.geometry {
            match shape {
                SpaceShape::Point { at } => point(at),
                SpaceShape::Line { start, end } => [start, end].into_iter().for_each(point),
                SpaceShape::BSpline { poles, .. } => poles.iter_mut().for_each(point),
                SpaceShape::Circle { center, .. } => point(center),
                SpaceShape::Arc {
                    start,
                    center,
                    end,
                    normal,
                } => {
                    [start, center, end].into_iter().for_each(point);
                    vector(normal);
                }
                SpaceShape::WholeCircle {
                    start,
                    center,
                    normal,
                } => {
                    [start, center].into_iter().for_each(point);
                    vector(normal);
                }
                SpaceShape::Face => {}
            }
        }
        space.drawn.iter_mut().flatten().for_each(vector);
        Some(space)
    }
}

/// A part's interface as its file keeps it and as it goes to an assembly.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WholeInterface {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<InterfaceItem>,
    /// Its copies of other parts' items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<InterfaceUse>,
}

impl WholeInterface {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.uses.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfferParams {
    pub doc: DocId,
    pub objects: Vec<ObjectName>,
    pub on: bool,
}

/// One item to use, as the app sends it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UseItem {
    /// What the app calls it while the part has no copy of it: an open
    /// sketch's underlay and its steps name it so. Empty where nothing does.
    #[serde(default, skip_serializing_if = "unnamed")]
    pub name: ObjectName,
    pub source: InterfaceSource,
    pub item: InterfaceItem,
    /// The copy to put it in; none: a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<ObjectName>,
    /// Where the source sits in the part; none: where the copy has it (a new
    /// one: at the part's origin).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<Placement>,
}

fn unnamed(name: &ObjectName) -> bool {
    name.as_str().is_empty()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UseParams {
    pub doc: DocId,
    pub items: Vec<UseItem>,
    /// What other parts have copies of, as the app has them: those open, saved
    /// or not, and those of the assembly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartSources>,
}

/// The copies, one for each item sent, in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UseResult {
    pub objects: Vec<ObjectName>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApplyParams {
    pub items: Vec<UseItem>,
    /// [`UseParams::parts`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<PartSources>,
    /// Copies that go with the step, where it undoes the one that brought them
    /// in: gone after it, but for one something still uses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub out: Vec<ObjectName>,
    /// Copies `out` took in this transaction that the step refers to again (a
    /// Redo): back before it, each as it was, by its own name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<ObjectName>,
    /// Its fields beside `items`: a request names its document at the top,
    /// which says the engine it goes to.
    #[serde(flatten)]
    pub step: crate::methods::sketch::ApplyParams,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApplyResult {
    /// The copies, one for each item sent, in order, then those put back.
    pub objects: Vec<ObjectName>,
    pub step: crate::methods::sketch::ApplyResult,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BreakParams {
    pub doc: DocId,
    pub objects: Vec<ObjectName>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfferedParams {
    pub doc: DocId,
}

/// One entry per configuration, in the part's order; none where the part
/// offers nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OfferedResult {
    pub configurations: Vec<OfferedAs>,
}

/// What a part offers as one configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfferedAs {
    pub configuration: ConfigurationId,
    /// The part's default.
    pub default: bool,
    pub items: Vec<InterfaceRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadParams {
    pub doc: DocId,
    pub keys: Vec<String>,
}

/// The items found; one the assembly no longer has is left out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReadResult {
    pub items: Vec<InterfaceItem>,
}
