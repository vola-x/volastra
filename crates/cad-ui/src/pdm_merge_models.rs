//! The three models over a merge's columns: each branch as it is, and the
//! merge between them, turned together by the part's own camera, each in its
//! own materials and finishes (`pdm_merge_looks`). What asks for the eye is
//! lit over them: a conflict not resolved, the one the arrows are at the
//! stronger, and a new feature. GPUI-free: `viewport` draws them.

use crate::app_state::OpenDocument;
use crate::pdm_docs::AsDefault;
use crate::pdm_merge::{Merging, Which};
use cad_core::ids::{ConfigurationId, ElementName, ObjectName};
use cad_protocol::merge::{Change, Lines, Row, Side, What};
use cad_protocol::methods::configuration::MeshBody;
use cad_render::pick::PickId;
use cad_render::scene::{Scene, Shading};
use cad_theme::{Rgba, Theme};
use std::collections::{BTreeMap, HashMap};

/// A branch, or the common version, as a model beside the merge.
pub struct Look {
    pub scene: Scene,
    /// Each feature's faces, by their pick ids in `scene`; an assembly's, each
    /// component's.
    pub(crate) faces: HashMap<ObjectName, Vec<u32>>,
    /// An algorithmic part's: the line of its script that made each feature.
    pub(crate) lines: BTreeMap<ObjectName, u32>,
    /// A version's bodies, for their looks ([`Look::paint`]); none of the part
    /// as it showed, whose scene has them.
    pub(crate) bodies: Vec<MeshBody>,
    /// Taken from the version's own tab: the configuration it showed there
    /// (none: it has one).
    pub(crate) of_tab: Option<Option<ConfigurationId>>,
}

/// How a model beside the merge stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    Here,
    Coming,
    /// It could not be read.
    Failed,
}

impl Look {
    /// The part as it shows now.
    pub(crate) fn of_part(d: &OpenDocument) -> Look {
        if d.state.assembly.is_some() {
            return Look::of_assembly(d);
        }
        let mut faces: HashMap<ObjectName, Vec<u32>> = HashMap::new();
        for ((object, element), maker) in &d.face_makers {
            if let Some(id) = pick_id(&d.scene, object, element) {
                faces.entry(maker.clone()).or_default().push(id);
            }
        }
        let algo = d.state.algo.as_ref();
        Look {
            scene: d.scene.picture(),
            faces,
            lines: algo.map(|a| a.lines.clone()).unwrap_or_default(),
            bodies: vec![],
            of_tab: None,
        }
    }

    /// Another version of `d`, as the engine meshed it.
    pub(crate) fn of_version(d: &OpenDocument, v: &AsDefault) -> Look {
        if d.state.assembly.is_some() {
            return Look::of_assembly_version(v);
        }
        let scene = d.version_scene(v).picture();
        let part = ObjectName::from("Part");
        let mut faces: HashMap<ObjectName, Vec<u32>> = HashMap::new();
        for f in &v.shape.result.faces {
            if let Some(maker) = &f.made_by
                && let Some(id) = pick_id(&scene, &part, &f.element)
            {
                faces.entry(maker.clone()).or_default().push(id);
            }
        }
        Look {
            scene,
            faces,
            lines: v.lines.clone(),
            bodies: v.bodies.clone(),
            of_tab: None,
        }
    }
}

pub(crate) fn pick_id(scene: &Scene, object: &ObjectName, element: &ElementName) -> Option<u32> {
    let slot = scene.slot_of(object)?;
    let (kind, index) = element.parse()?;
    Some(PickId::element(slot, kind, index).encode())
}

/// The features `lines` says a line among `these` made.
fn made_on<'a>(lines: &'a BTreeMap<ObjectName, u32>, these: Option<&Lines>) -> Vec<&'a ObjectName> {
    let Some(these) = these else { return vec![] };
    (lines.iter())
        .filter(|(_, line)| these.has(**line))
        .map(|(name, _)| name)
        .collect()
}

/// What `r`'s feature is called in one of the three.
fn name_in(r: &Row, which: Which) -> Option<&ObjectName> {
    let [base, ours, theirs] = crate::pdm_merge_assembly::names(&r.what)?;
    Some(match which {
        Which::Side(Side::Ours) => ours,
        Which::Side(Side::Theirs) => theirs,
        Which::Base => base,
    })
}

/// The features coloured: the conflict the arrows are at, the others not
/// resolved, and the new ones.
fn marked(m: &Merging) -> [Vec<&Row>; 3] {
    let mut out: [Vec<&Row>; 3] = Default::default();
    for r in &m.rows {
        let open = r.conflict.as_ref().is_some_and(|c| !c.answered);
        if open && m.current.as_ref() == Some(&r.key) {
            out[0].push(r);
        } else if open {
            out[1].push(r);
        } else if r.change == Some(Change::Added) {
            out[2].push(r);
        }
    }
    out
}

/// A scene dressed as the three are, its faces `ids` lit.
fn dress(scene: &mut Scene, ids: [Vec<u32>; 3], theme: &Theme) {
    let [current, open, new] = ids;
    scene.selected = current;
    scene.preselected = None;
    scene.preselected_also = None;
    scene.preselected_set = open;
    scene.created = new;
    scene.created_color = Some(theme.ui.success.with_alpha(0.4));
    scene.through = Default::default();
    scene.shading = Shading::Materials;
    scene.hide_edges = false;
    scene.shadows = false;
    scene.occlusion = false;
    scene.ground = false;
    scene.wireframe = false;
    scene.section = None;
    scene.draft = None;
    scene.flat_background = true;
}

/// The model `which` for this frame.
pub(crate) fn sync_side(m: &mut Merging, which: Which, theme: &Theme) {
    let marks = marked(m);
    let Some(key) = m.look_key(which) else { return };
    let ids = {
        let look = &m.looks[&key];
        // before both there was nothing to choose between
        marks.map(|rows| {
            rows.into_iter()
                .filter(|_| which != Which::Base)
                .flat_map(|r| match name_in(r, which) {
                    Some(name) => vec![name],
                    None => {
                        let these = crate::pdm_merge_script::lines_in(&r.what, which);
                        made_on(&look.lines, these)
                    }
                })
                .filter_map(|name| look.faces.get(name))
                .flatten()
                .copied()
                .collect()
        })
    };
    if let Some(look) = m.looks.get_mut(&key) {
        dress(&mut look.scene, ids, theme);
    }
}

/// The merge itself: the part's own scene, its bodies alone.
pub(crate) fn sync_merged(d: &mut OpenDocument, theme: &Theme) {
    let Some(m) = &d.merging else { return };
    let marks = marked(m);
    let mut which: HashMap<&ObjectName, usize> = HashMap::new();
    for (i, rows) in marks.iter().enumerate() {
        for r in rows {
            if let Some(n) = name_in(r, Which::Side(Side::Ours)) {
                which.insert(n, i);
            }
            if let (What::Lines { merged, .. }, Some(algo)) = (&r.what, &d.state.algo) {
                which.extend(
                    made_on(&algo.lines, Some(merged))
                        .into_iter()
                        .map(|n| (n, i)),
                );
            }
        }
    }
    let mut ids: [Vec<u32>; 3] = Default::default();
    if !which.is_empty() && d.state.assembly.is_some() {
        let faces = crate::pdm_merge_assembly::components_faces(d);
        for (name, i) in &which {
            ids[*i].extend(faces.get(*name).into_iter().flatten().copied());
        }
    } else if !which.is_empty() {
        for ((object, element), maker) in &d.face_makers {
            if let Some(i) = which.get(maker)
                && let Some(id) = pick_id(&d.scene, object, element)
            {
                ids[*i].push(id);
            }
        }
    }
    // the map's order is not one: the same ids each frame are the same list
    ids.iter_mut().for_each(|l| l.sort_unstable());
    let s = &mut d.scene;
    dress(s, ids, theme);
    s.fills.clear();
    s.kept_fills.clear();
    s.images.clear();
    s.overlays.clear();
}

/// What a column stands on: the merge's own lifted a little from the two
/// beside it.
pub(crate) fn ground(theme: &Theme, merged: bool) -> Rgba {
    if merged {
        theme.ui.bg_surface.mix(theme.ui.text, 0.045)
    } else {
        theme.ui.bg_surface
    }
}

/// The theme the models draw in: on their column's own ground, a conflict in
/// the warning's colour.
pub(crate) fn theme_on(theme: &Theme, ground: Rgba) -> Theme {
    let mut t = theme.clone();
    let warn = theme.ui.warning;
    t.cad.viewport_bg_top = ground;
    t.cad.viewport_bg_bottom = ground;
    t.cad.face_selected = warn.with_alpha(0.6);
    t.cad.edge_selected = warn;
    t.cad.face_preselected = warn.with_alpha(0.3);
    t.cad.edge_preselected = warn;
    t
}
