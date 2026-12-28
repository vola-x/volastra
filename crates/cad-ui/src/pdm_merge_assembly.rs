//! What a merge says of an assembly: the settings of its components, mates
//! and component patterns in the user's words, and the three models with a
//! component lit whole. GPUI-free.

use crate::app_algo_args::shown;
use crate::app_state::{AppState, OpenDocument};
use crate::pdm_docs::{AsDefault, Line};
use crate::pdm_merge::{Merging, Which};
use crate::pdm_merge_looks::Seen;
use crate::pdm_merge_models::Look;
use crate::pdm_merge_rows::{bare, on_off};
use cad_core::algo::Declared;
use cad_core::assembly::{LinkedBody, MateKind};
use cad_core::ids::ObjectName;
use cad_core::units::{Quantity, Units};
use cad_protocol::merge::{AssemblyField, Row, Side, What};
use cad_protocol::methods::configuration::MeshBody;
use cad_render::looks::LookParams;
use cad_render::scene::Scene;
use cad_words::ui::pdm_merge as words;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// What setting `field` is called.
pub(crate) fn field_word(field: AssemblyField) -> cad_words::Msg {
    use AssemblyField as F;
    match field {
        F::Name => words::NAME,
        F::Suppressed => words::SUPPRESSED,
        F::Part => words::PART,
        F::Version => words::VERSION,
        F::Body => words::BODY,
        F::Configuration => words::CONFIGURATION,
        F::Fixed => words::FIXED,
        F::Flexible => words::FLEXIBLE,
        F::Position => words::POSITION,
        F::MeshQuality => words::MESH_QUALITY,
        F::Mate => words::MATE_TYPE,
        F::First => words::FIRST_SELECTION,
        F::Second => words::SECOND_SELECTION,
        F::Alignment => words::ALIGNMENT,
        F::Distance => words::DISTANCE,
        F::Angle => words::ANGLE,
        F::Flip => words::FLIP,
        F::DistanceLimits | F::AngleLimits => words::LIMITS,
        F::AlignAxes => words::ALIGN_AXES,
        F::Components => words::COMPONENTS,
        F::Direction => words::DIRECTION,
        F::Spacing => words::SPACING,
        F::Instances => words::INSTANCES,
        F::EqualSpacing => words::EQUAL_SPACING,
        F::Skipped => words::INSTANCES_TO_SKIP,
        F::Direction2 => words::DIRECTION_2,
        F::Rows => words::DIRECTION_2_INSTANCES_AND_SPACING,
        F::Flip2 => words::FLIP_DIRECTION_2,
    }
}

/// An argument's value `v` as the Arguments panel has it: "60 mm", "=stair/2";
/// its default where it is not set.
pub(crate) fn argument_said(declared: Option<&Declared>, v: Option<&str>, units: Units) -> String {
    let default = || match declared {
        Some(d) => shown(d, &d.default, units),
        None => words::THE_PARTS_DEFAULT.text().to_owned(),
    };
    let Some(v) = v else {
        return default();
    };
    match (declared, serde_json::from_str(v)) {
        (Some(d), Ok(v)) => shown(d, &v, units),
        (None, Ok(serde_json::Value::String(s))) => s,
        _ => v.to_owned(),
    }
}

/// The components, mates and patterns, the components first as the tree has
/// them.
pub(crate) fn is_mate(r: &Row) -> bool {
    matches!(r.what, What::Mate { .. })
}

impl AppState {
    /// A setting's value `v`, as the engine keeps it, as the user reads it.
    pub(crate) fn merge_assembly_value(
        &self,
        field: AssemblyField,
        v: Option<&str>,
        units: Units,
    ) -> String {
        use AssemblyField as F;
        let word = |m: cad_words::Msg| m.text().to_owned();
        let Some(v) = v else {
            return word(words::NONE);
        };
        let measured = |q| match v.parse::<f64>() {
            Ok(x) => units.show(x, q).to_string(),
            Err(_) => bare(v),
        };
        match field {
            F::Suppressed
            | F::Fixed
            | F::Flexible
            | F::Flip
            | F::Flip2
            | F::AlignAxes
            | F::EqualSpacing => on_off(v == "true"),
            F::Version => self.merge_version_said(Path::new(v)),
            F::Body if v.is_empty() => word(words::ALL_BODIES),
            F::Configuration if v.is_empty() => word(words::THE_PARTS_DEFAULT),
            F::First | F::Second | F::Direction | F::Direction2 if v.is_empty() => {
                word(words::THE_ASSEMBLYS_OWN)
            }
            F::Rows => match v.split_once(" × ") {
                Some((n, gap)) => {
                    let gap = gap.parse::<f64>().map_or_else(
                        |_| bare(gap),
                        |x| units.show(x, Quantity::Length).to_string(),
                    );
                    format!("{} × {gap}", bare(n))
                }
                None => v.to_owned(),
            },
            F::MeshQuality => word(if v == "fast" {
                words::FAST
            } else {
                words::NORMAL
            }),
            F::Mate => MateKind::ALL
                .into_iter()
                .find(|k| serde_json::json!(k).as_str() == Some(v))
                .map_or_else(|| v.to_owned(), |k| k.shown().to_owned()),
            F::Alignment => word(if v == "aligned" {
                words::ALIGNED
            } else {
                words::ANTI_ALIGNED
            }),
            F::DistanceLimits | F::AngleLimits => {
                let q = match field {
                    F::AngleLimits => Quantity::Angle,
                    _ => Quantity::Length,
                };
                let end = |v: &str| match v.parse::<f64>() {
                    _ if v.is_empty() => None,
                    Ok(x) => Some(units.show(x, q).to_string()),
                    Err(_) => Some(bare(v)),
                };
                (v.split_once(".."))
                    .and_then(|(l, m)| crate::assembly_edit::ends_text(end(l), end(m)))
                    .map_or_else(|| word(words::NONE), |t| t.to_string())
            }
            F::Distance | F::Spacing => measured(Quantity::Length),
            F::Angle => measured(Quantity::Angle),
            F::Instances => bare(v),
            _ if v.is_empty() => word(words::NONE),
            _ => v.to_owned(),
        }
    }

    /// Which version of its item the file at `path` is: "v3", and the branch
    /// where it follows one: "main · v3"; a file of nobody's by its name.
    fn merge_version_said(&self, path: &Path) -> String {
        if cad_core::assembly::kept_inside(path) {
            return cad_words::ui::virtual_docs::VIRTUAL.text().to_owned();
        }
        let name = || {
            path.file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let Some(l) = self.pdm_file_link(path) else {
            return name();
        };
        let known = self.pdm.details.get(&l.item);
        let number = known
            .and_then(|d| d.version(l.version))
            .map(|v| words::v_number(&v.number).to_string());
        let branch = match l.line {
            Line::Branch(b) => self.merge_branch(l.item, b).map(|b| b.name.clone()),
            Line::Main => Some(words::LATEST_RELEASE.text().to_owned()),
            Line::Version => None,
        };
        match (branch, number) {
            (Some(b), Some(n)) => words::name_and_version(&b, &n).to_string(),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => name(),
        }
    }

    /// Asks for what the versions of the parts used in the merge are, where it
    /// is not known here: their rows name them by number.
    pub(crate) fn merge_versions_wanted(&mut self, m: &[String]) {
        let items: BTreeSet<_> = m
            .iter()
            .filter_map(|p| self.pdm_file_link(Path::new(p)))
            .map(|l| l.item)
            .filter(|i| !self.pdm.details.contains_key(i))
            .collect();
        for item in items {
            self.pdm_load_item(item);
        }
    }
}

/// The files a merge's rows name versions by.
pub(crate) fn version_files(rows: &[Row]) -> Vec<String> {
    use cad_protocol::merge::{Unit, UnitIs};
    let of = |u: &Unit| match &u.is {
        UnitIs::Assembly {
            field: AssemblyField::Version,
            values,
        }
        | UnitIs::Drawing {
            field: cad_protocol::merge::DrawingField::Version,
            values,
            ..
        } => [&values.base, &values.ours, &values.theirs]
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
        _ => vec![],
    };
    rows.iter()
        .flat_map(|r| {
            let asked = r.conflict.iter().flat_map(|c| &c.units);
            r.units.iter().chain(asked)
        })
        .flat_map(of)
        .collect()
}

impl Look {
    /// The assembly as it shows now, each component's faces by its name.
    pub(crate) fn of_assembly(d: &OpenDocument) -> Look {
        let scene = d.scene.picture();
        let faces = components_faces(d);
        Look {
            scene,
            faces,
            lines: Default::default(),
            bodies: vec![],
            of_tab: None,
        }
    }

    /// Another version of an assembly, as the engine meshed it.
    pub(crate) fn of_assembly_version(v: &AsDefault) -> Look {
        let mut scene = Scene::new();
        let whole = ObjectName::from("Assembly");
        scene.upsert(&whole, &v.shape);
        let of: BTreeMap<&ObjectName, &ObjectName> = v
            .bodies
            .iter()
            .filter_map(|b| Some((&b.id, b.component.as_ref()?)))
            .collect();
        let mut faces: HashMap<ObjectName, Vec<u32>> = HashMap::new();
        for f in &v.shape.result.faces {
            if let Some(c) = f.body.as_ref().and_then(|b| of.get(b))
                && let Some(id) = crate::pdm_merge_models::pick_id(&scene, &whole, &f.element)
            {
                faces.entry((*c).clone()).or_default().push(id);
            }
        }
        Look {
            scene,
            faces,
            lines: Default::default(),
            bodies: v.bodies.clone(),
            of_tab: None,
        }
    }
}

/// The looks of a version's bodies as the display state `seen` gives them. What
/// a component's part shows of them is known here of the parts the merge uses:
/// a body the same there is drawn as there, another in its own material.
pub(crate) fn version_looks<'a>(
    d: &OpenDocument,
    which: Which,
    bodies: &'a [MeshBody],
    seen: &Seen,
) -> HashMap<&'a ObjectName, Option<LookParams>> {
    let Some(m) = &d.merging else {
        return HashMap::new();
    };
    let at = match which {
        Which::Base => 0,
        Which::Side(Side::Ours) => 1,
        Which::Side(Side::Theirs) => 2,
    };
    // what the merge calls each of the version's components
    let called: HashMap<&ObjectName, &ObjectName> = (m.rows.iter())
        .filter_map(|r| names(&r.what))
        .map(|n| (n[at], n[1]))
        .collect();
    looks_in(d, bodies, seen, &called)
}

/// `bodies`, each component's own.
fn by_component(bodies: &[MeshBody]) -> BTreeMap<&ObjectName, Vec<&MeshBody>> {
    let mut of: BTreeMap<&ObjectName, Vec<&MeshBody>> = BTreeMap::new();
    for b in bodies {
        if let Some(c) = &b.component {
            of.entry(c).or_default().push(b);
        }
    }
    of
}

/// The assembly as `v`, its default configuration solved and meshed apart,
/// shows in its default display state: what
/// `assembly_state::default_picture` is while that configuration shows.
pub(crate) fn picture_as(d: &OpenDocument, v: &AsDefault) -> Scene {
    let state = d.display.default_state();
    let mut hidden: BTreeSet<ObjectName> = BTreeSet::new();
    for (name, bodies) in by_component(&v.bodies) {
        let (visible, inside) = state.component_shows(name);
        if !visible {
            hidden.extend(bodies.iter().map(|b| b.id.clone()));
            continue;
        }
        let c = d.state.assembly.as_ref().and_then(|a| a.component(name));
        let linked = d.assembly.as_ref().map(|v| &v.linked);
        let Some((c, l)) = c.and_then(|c| Some((c, linked?.get(&c.part.key())?))) else {
            continue;
        };
        let inside: Vec<_> = inside.into_iter().collect();
        let drawn = l.drawn_hiding(
            c.sub.as_deref(),
            state.shows.get(name).copied(),
            state.finish_over(name, c.seed()),
            state.body_finishes_over(name, c.seed()),
            &inside,
        );
        let there: Vec<_> = (l.bodies.iter().zip(&drawn.bodies))
            .filter(|(b, _)| c.body.as_ref().is_none_or(|only| &b.id == only))
            .collect();
        // both list a part's bodies in the order of its mesh, where it is the
        // same configuration of the part
        if there.len() == bodies.len() {
            let gone = bodies.iter().zip(there).filter(|(_, (_, x))| x.hidden);
            hidden.extend(gone.map(|(b, _)| b.id.clone()));
        }
    }
    let mut scene = Scene::new();
    scene.set_hidden_bodies(hidden);
    scene.upsert(&ObjectName::from("Assembly"), &v.shape);
    let seen = Seen {
        library: d.library.clone(),
        state: state.clone(),
    };
    let looks = looks_in(d, &v.bodies, &seen, &HashMap::new());
    crate::part_state::set_looks(&mut scene.objects, &looks);
    scene.picture()
}

/// The looks of a version's bodies in `seen`, `called` what the assembly here
/// calls a component the version calls otherwise.
fn looks_in<'a>(
    d: &OpenDocument,
    bodies: &'a [MeshBody],
    seen: &Seen,
    called: &HashMap<&ObjectName, &ObjectName>,
) -> HashMap<&'a ObjectName, Option<LookParams>> {
    let mut out = HashMap::new();
    let (Some(a), Some(v)) = (&d.state.assembly, &d.assembly) else {
        return out;
    };
    for (name, bodies) in by_component(bodies) {
        let here = called.get(name).copied().unwrap_or(name);
        let c = a.components.iter().find(|c| &c.name == here);
        let linked = c.and_then(|c| v.linked.get(&c.part.key()));
        let looks = c
            .and_then(|c| crate::assembly_state::component_drawn(&seen.state, &v.linked, c).1)
            .unwrap_or_default();
        // both list a part's bodies in the order of its mesh
        let own = |b: &&LinkedBody| {
            c.and_then(|c| c.body.as_ref())
                .is_none_or(|only| &b.id == only)
        };
        let there: Vec<&LinkedBody> = linked
            .map(|l| l.bodies.iter().filter(own).collect())
            .unwrap_or_default();
        let alike = there.len() == bodies.len();
        for (i, b) in bodies.into_iter().enumerate() {
            let same = (there.get(i))
                .filter(|x| alike && x.material == b.material && x.finish == b.finish);
            let look = match same.and_then(|x| looks.get(&x.mesh)) {
                Some(look) => *look,
                None => {
                    let over = seen.state.finishes.get(here).cloned();
                    let finish = over.unwrap_or_else(|| b.finish.clone());
                    std::iter::once(&*seen.library)
                        .chain(v.linked.values().map(|l| &*l.library))
                        .find_map(|l| l.look(b.material.as_deref(), finish.as_deref()))
                        .map(|l| LookParams::from_look(&l))
                }
            };
            out.insert(&b.id, look);
        }
    }
    out
}

/// Every component's faces in the view, by its name; a pattern's its copies'.
pub(crate) fn components_faces(d: &OpenDocument) -> HashMap<ObjectName, Vec<u32>> {
    let Some(a) = &d.state.assembly else {
        return HashMap::new();
    };
    let mut out: HashMap<ObjectName, Vec<u32>> = HashMap::new();
    for c in &a.components {
        let of = crate::assembly_state::component_faces(d, &c.name);
        if let Some(p) = &c.pattern {
            out.entry(p.pattern.clone())
                .or_default()
                .extend(of.iter().copied());
        }
        out.insert(c.name.clone(), of);
    }
    out
}

/// What a component's or a pattern's row is called in the assembly's files.
pub(crate) fn names(what: &What) -> Option<[&ObjectName; 3]> {
    match what {
        What::Feature {
            name,
            in_base,
            in_theirs,
            ..
        }
        | What::Component {
            name,
            in_base,
            in_theirs,
            ..
        }
        | What::Mate {
            name,
            in_base,
            in_theirs,
            ..
        }
        | What::ComponentPattern {
            name,
            in_base,
            in_theirs,
            ..
        } => Some([
            in_base.as_ref().unwrap_or(name),
            name,
            in_theirs.as_ref().unwrap_or(name),
        ]),
        _ => None,
    }
}

impl Merging {
    /// The files its components' versions are named by, once each.
    pub(crate) fn version_files(&self) -> Vec<String> {
        let mut all = version_files(&self.rows);
        all.extend(version_files(&self.others));
        all.sort();
        all.dedup();
        all
    }
}
