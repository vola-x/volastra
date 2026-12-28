//! Opens FreeCAD's assemblies as assemblies.
//!
//! What the file holds is read first ([`plan`]), then built from the inside
//! out: each different part once, by the converter of parts, then each
//! assembly of the components it holds. All of it is kept in the assembly's own
//! file (`crate::inside`), so nothing is written where the user did not ask.
//!
//! Where the file has a component is where it is here: a place is multiplied
//! out from the file's own numbers and never solved for. A joint is made of
//! mates after that (`crate::assembly::joined`), and only where they leave
//! every component there. An older add-on's relations are not read.

use super::plan::{self, Def, Holds, Plan, What};
use super::*;
use crate::assembly::joined::{self, Ask, Frame, Joint, Miss};
use cad_core::assembly::{PartLink, Placement as Place};
use cad_features::assembly::Component;
use cad_protocol::methods::doc::MadeIn;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A joint of the file, and what became of it.
#[derive(Clone, Debug)]
pub struct JointCame {
    pub label: String,
    /// What the file calls its kind.
    pub kind: String,
    /// How many mates hold it here, or why none does.
    pub came: Result<usize, NoJoint>,
    /// More of it, for the measuring program.
    pub detail: String,
}

/// Why a joint has no mates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NoJoint {
    /// No mate does what it does.
    Kind,
    /// How far it lets the components go is not what a mate's limits can say.
    Limits,
    /// It holds nothing in the file either.
    Off,
    /// One of the things it holds is not there.
    Lost,
    /// The components are not where it would put them.
    Apart,
    /// What it is on cannot be mated so.
    Nothing,
    /// It is on a sketch or a plane drawn in the assembly.
    Drawn,
    /// With the others, it would move something.
    Against,
}

impl NoJoint {
    /// In the user's words, after the joint's name.
    pub fn said(self) -> Text {
        match self {
            NoJoint::Kind => words::JOINT_TYPE,
            NoJoint::Limits => words::JOINT_LIMITS,
            NoJoint::Off => words::JOINT_OFF,
            NoJoint::Lost => words::JOINT_LOST,
            NoJoint::Apart => words::JOINT_APART,
            NoJoint::Nothing => words::JOINT_NOTHING,
            NoJoint::Drawn => words::JOINT_DRAWN,
            NoJoint::Against => words::JOINT_AGAINST,
        }
        .into()
    }
}

/// What opening an assembly came to.
#[derive(Default)]
pub struct AssemblyReport {
    /// Each different part, and what became of its steps.
    pub parts: Vec<(String, Report)>,
    /// What `doc.open` says of each.
    told: Vec<(String, MadeIn)>,
    /// What came to no body, being lines or points alone.
    pub bare: Vec<String>,
    /// The parts that are the shape the file keeps of them, and why.
    pub kept: Vec<plan::LeftOut>,
    /// How many components the assembly and those in it hold, and how many of
    /// them are where the file has them.
    pub placed: usize,
    pub right: usize,
    pub sub_assemblies: usize,
    pub grounded: usize,
    /// The components of files not found, by the file's name.
    pub lost: Vec<String>,
    pub left_out: Vec<plan::LeftOut>,
    pub joints: Vec<JointCame>,
    /// Its parts are held by relations of an add-on's, which are not read.
    pub add_ons_relations: bool,
    /// The furthest any point of a component went as the mates were solved, mm.
    pub moved: f64,
}

impl AssemblyReport {
    /// What `doc.open` says of it.
    pub(super) fn told(&self) -> MadeIn {
        use cad_protocol::methods::doc::{AssemblyMadeIn, FixedStep, NotMade, UnlikeBody};
        let mut out = MadeIn {
            program: "FreeCAD".into(),
            ..Default::default()
        };
        for (label, said) in &self.told {
            out.steps += said.steps;
            out.relations_left_out += said.relations_left_out;
            out.copies_left_out += said.copies_left_out;
            out.unlike
                .extend(said.unlike.iter().cloned().map(|b| UnlikeBody {
                    part: Some(label.clone()),
                    ..b
                }));
            out.fixed
                .extend(said.fixed.iter().cloned().map(|f| FixedStep {
                    part: Some(label.clone()),
                    ..f
                }));
        }
        let not_made = |l: &plan::LeftOut| NotMade {
            name: l.label.clone(),
            why: l.why.clone(),
        };
        let joints = self.joints.iter().filter_map(|j| {
            Some(NotMade {
                name: j.label.clone(),
                why: j.came.err()?.said(),
            })
        });
        out.assembly = Some(AssemblyMadeIn {
            joints: self.joints.len() as u32,
            joints_left_out: joints.collect(),
            left_out: self.left_out.iter().map(not_made).collect(),
            shapes: self.kept.iter().map(not_made).collect(),
            add_ons_relations: self.add_ons_relations,
        });
        out
    }
}

/// A document built, in the folder all of them wait in to be put where they are
/// used.
struct Made {
    path: PathBuf,
    label: String,
    assembly: bool,
    /// Where it is in what the plan places, for one an add-on brought in: that
    /// may have been its own place there, or none.
    inside: Placement,
}

pub(super) fn place_of(p: &Placement) -> Place {
    Place::new(
        glam::DQuat::from_array(p.turn),
        glam::DVec3::from_array(p.at),
    )
}

/// The app's section for a document kept in an assembly's file: what it is, and
/// its name.
fn section(assembly: bool, label: &str) -> serde_json::Value {
    let kind = if assembly { "assembly" } else { "part" };
    serde_json::json!({ "kind": kind, "version": 2, "name": label })
}

/// The assembly in the file at `path`, new and unsaved, called `label`; and
/// what became of what it holds.
pub fn open_assembly(
    id: cad_core::ids::DocId,
    path: &Path,
    bytes: Vec<u8>,
    label: &str,
    reads: &crate::algo::Reads,
    cancel: &Cancel,
) -> Result<(Doc, AssemblyReport), Text> {
    open_read(id, path, read(bytes, label)?, label, reads, cancel)
}

pub(super) fn open_read(
    id: cad_core::ids::DocId,
    path: &Path,
    file: File,
    label: &str,
    reads: &crate::algo::Reads,
    cancel: &Cancel,
) -> Result<(Doc, AssemblyReport), Text> {
    let plan = Plan::read(path, file, label)?;
    let mut out = AssemblyReport {
        left_out: plan.left_out.clone(),
        add_ons_relations: (plan.files.list.iter()).any(|s| plan::has_add_ons_relations(&s.file)),
        ..Default::default()
    };
    let stock = crate::inside::Folder::new();
    // the parts, side by side
    let of_parts: Vec<usize> = (0..plan.defs.len())
        .filter(|k| !matches!(plan.defs[*k].what, What::Assembly(_) | What::Lost(_)))
        .collect();
    let parts = crate::side_by_side::side_by_side(of_parts.len(), &|k| {
        let def = &plan.defs[of_parts[k]];
        // what a file holds may be nothing a tool ever met: one part that
        // stops there is left out, not the assembly
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            part(&plan, def, &stock, cancel)
        }))
        .unwrap_or_else(|_| Err(words::DID_NOT_BUILD.into()))
    });
    if cancel.is_cancelled() {
        return Err(words::STOPPED.into());
    }
    let mut made: Vec<Option<Made>> = plan.defs.iter().map(|_| None).collect();
    for (k, part) in of_parts.into_iter().zip(parts) {
        let def = &plan.defs[k];
        match part {
            Ok(Some(p)) => {
                match p.kept {
                    Some(why) => out.kept.push(plan::LeftOut {
                        label: def.label.clone(),
                        why,
                    }),
                    None => {
                        out.told.push((def.label.clone(), p.said));
                        out.parts.push((def.label.clone(), p.report));
                    }
                }
                made[k] = Some(p.made);
            }
            Ok(None) => out.bare.push(def.label.clone()),
            Err(why) => out.left_out.push(plan::LeftOut {
                label: def.label.clone(),
                why,
            }),
        }
    }
    // then the assemblies: what is in one came before it
    let top = plan.defs.len().saturating_sub(1);
    for (k, def) in plan.defs.iter().enumerate() {
        let What::Assembly(holds) = &def.what else {
            continue;
        };
        if cancel.is_cancelled() {
            return Err(words::STOPPED.into());
        }
        let own = if k == top {
            id
        } else {
            cad_core::ids::DocId(0)
        };
        let mut d = Doc::new(own, &def.label);
        d.assembly = Some(Default::default());
        let mark = d.model.begin_outside();
        let came = fill(&mut d, &plan, holds, &made, reads, &mut out);
        d.model.end_outside(mark);
        d.modified = false;
        came?;
        if k == top {
            if out.placed == 0 && out.lost.is_empty() {
                return Err(words::HOLDS_NO_PART.into());
            }
            return Ok((d, out));
        }
        out.sub_assemblies += 1;
        d.data.insert("file".into(), section(true, &def.label));
        let path = stock.file(&d.uid, true);
        crate::files::write_apart(&d, &path)?;
        made[k] = Some(Made {
            path,
            label: def.label.clone(),
            assembly: true,
            inside: Placement::NONE,
        });
    }
    Err(words::HOLDS_NO_PART.into())
}

/// A part of the plan, built.
struct Part {
    made: Made,
    report: Report,
    /// What `doc.open` says of it.
    said: MadeIn,
    /// It is the shape kept of it, and why: its file was not found, or has
    /// another shape by now.
    kept: Option<Text>,
}

/// A part of the plan built and written in `stock`; none where nothing solid
/// came of it.
fn part(
    plan: &Plan,
    def: &Def,
    stock: &crate::inside::Folder,
    cancel: &Cancel,
) -> Result<Option<Part>, Text> {
    let built = |file: usize, home: Option<&str>| -> Result<(Doc, Report), Text> {
        let file = &plan.files.list[file].file;
        let home = home.and_then(|n| file.object(n));
        let mut d = Doc::new(cad_core::ids::DocId(0), &def.label);
        let mark = d.model.begin_outside();
        let report = make(&mut d, file, home, cancel);
        d.model.end_outside(mark);
        Ok((d, report?))
    };
    let mut inside = Placement::NONE;
    let (d, report, kept) = match &def.what {
        What::Part(file, home) => {
            let (d, r) = built(*file, home.as_deref())?;
            (d, r, None)
        }
        What::Kept(file, name) => {
            let (d, r) = built(*file, Some(name))?;
            (d, r, Some(words::FILE_NOT_FOUND.into()))
        }
        What::Brought { part, like } => {
            let (d, r) = built(part.0, part.1.as_deref())?;
            let own = (part.1.as_deref())
                .and_then(|n| plan.files.list[part.0].file.object(n))
                .and_then(|o| o.placement("Placement"));
            let at = own
                .into_iter()
                .chain([Placement::NONE])
                .find(|at| is_like(plan, &d, like, at));
            if let Some(at) = at {
                inside = at;
                (d, r, None)
            } else {
                let (d, r) = built(like.0, Some(&like.1))?;
                (d, r, Some(words::FILE_HAS_CHANGED.into()))
            }
        }
        What::Assembly(_) | What::Lost(_) => return Ok(None),
    };
    if d.bodies(Upto::Bar).iter().next().is_none() {
        return Ok(None);
    }
    let said = told(&d, &report);
    let mut d = d;
    d.data.insert("file".into(), section(false, &def.label));
    let path = stock.file(&d.uid, false);
    crate::files::write_apart(&d, &path)?;
    Ok(Some(Part {
        made: Made {
            path,
            label: def.label.clone(),
            assembly: false,
            inside,
        },
        report,
        said,
        kept,
    }))
}

/// Whether the bodies `d` shows, put `at` in the frame of object `like`, are the shape
/// it keeps.
fn is_like(plan: &Plan, d: &Doc, like: &(usize, String), at: &Placement) -> bool {
    let file = &plan.files.list[like.0].file;
    let shape = || {
        let o = file.object(&like.1)?;
        let bytes = file.entry(o.shape_entry()?).ok()??;
        let put = o.placement("Placement").unwrap_or(Placement::NONE);
        saved::moved(&saved::read(&bytes).ok()?, &put.over(at).inverse()).ok()
    };
    // it brought in what showed
    let hidden: Vec<&str> = (d.data.get("view"))
        .and_then(|v| v["hidden"].as_array())
        .map(|a| a.iter().filter_map(|n| n.as_str()).collect())
        .unwrap_or_default();
    let shows = |id| {
        let name = crate::part::body_id_name(&d.model.doc, id);
        !hidden.contains(&format!("body:{name}").as_str())
    };
    let ours: Vec<Shape> = d
        .bodies(Upto::Bar)
        .iter()
        .filter(|b| shows(b.id))
        .map(|b| b.shape.shape.clone())
        .collect();
    shape().is_none_or(|s| Saved::new(s).matches(&ours).is_ok())
}

/// The components `holds` says, put in `d`, an empty assembly, and its joints
/// made.
fn fill(
    d: &mut Doc,
    plan: &Plan,
    holds: &Holds,
    made: &[Option<Made>],
    reads: &crate::algo::Reads,
    out: &mut AssemblyReport,
) -> Result<(), Text> {
    let folder = crate::inside::folder_of(d);
    let mut links: HashMap<usize, PartLink> = HashMap::new();
    let mut count: HashMap<usize, u32> = HashMap::new();
    // each use's component, and where the file has it
    let mut names: Vec<Option<ObjectName>> = vec![];
    let mut wanted: Vec<(ObjectName, Place)> = vec![];
    let mut lost = serde_json::Map::new();
    for u in &holds.uses {
        let def = &plan.defs[u.def];
        let link = match links.get(&u.def) {
            Some(l) => l.clone(),
            None => {
                let link = match (&def.what, &made[u.def]) {
                    (What::Lost(at), _) => {
                        if !out.lost.contains(&def.label) {
                            out.lost.push(def.label.clone());
                        }
                        PartLink {
                            label: def.label.clone(),
                            path: Some(at.clone()),
                            ..Default::default()
                        }
                    }
                    (_, Some(m)) => {
                        // a document kept in one assembly is that one's alone
                        let uid = uuid::Uuid::now_v7().to_string();
                        let path = folder.file(&uid, m.assembly);
                        let new = cad_files::AsNew {
                            uid: &uid,
                            label: Some(&m.label),
                            sections: &BTreeMap::new(),
                        };
                        crate::inside::copy_to(&m.path, &path, Some(&new))?;
                        PartLink {
                            label: m.label.clone(),
                            path: Some(path),
                            uid: Some(uid),
                            ..Default::default()
                        }
                    }
                    _ => {
                        names.push(None);
                        continue;
                    }
                };
                links.insert(u.def, link.clone());
                link
            }
        };
        let instance = count.entry(u.def).or_default();
        *instance += 1;
        let shown = u.label.clone().unwrap_or_else(|| def.label.clone());
        let name = crate::assembly::component_name(d, &shown);
        let inside = (made[u.def].as_ref()).map_or(Placement::NONE, |m| m.inside);
        let placement = place_of(&u.at.over(&inside));
        let at = d.model.doc.order().len();
        let id = d.model.add(
            &name,
            &shown,
            Feature::Component(Component {
                part: link,
                instance: *instance,
                placement,
                fixed: u.grounded,
                hidden: vec![],
                mesh: Default::default(),
                pattern: None,
                body: None,
                kept: None,
            }),
            Some(at),
        );
        if !u.shown {
            let _ = d.model.set(id, |o| o.visible = false);
        }
        out.grounded += usize::from(u.grounded);
        if let Some(of) = &u.of {
            lost.insert(name.clone(), serde_json::json!(of));
        }
        wanted.push((ObjectName(name.clone()), placement));
        names.push(Some(ObjectName(name)));
    }
    if !lost.is_empty() {
        d.data.insert(LOST.into(), lost.into());
    }
    crate::assembly::load_parts(&BTreeMap::new(), reads, d);
    crate::assembly::hide_as_inserted(d);
    joints(d, plan, holds, &names, out);
    crate::assembly::refresh(d);
    // where each is now, as the assembly says it, against the file
    let now = crate::assembly::view(d);
    for (name, place) in wanted {
        out.placed += 1;
        let there = now.placement_of(&name);
        out.right += usize::from(there.is_some_and(|p| p.near(&place, joined::SETTLE)));
    }
    Ok(())
}

/// The joints of the assembly `holds` is of, made of mates in `d`.
fn joints(
    d: &mut Doc,
    plan: &Plan,
    holds: &Holds,
    names: &[Option<ObjectName>],
    out: &mut AssemblyReport,
) {
    let file = &plan.files.list[holds.of.0].file;
    let mut asked: Vec<Ask> = vec![];
    let mut came: Vec<(JointCame, Option<usize>)> = vec![];
    for name in &holds.joints {
        let Some(o) = file.object(name) else { continue };
        let said = plan::said_joint(o);
        let one = joint_of(&said).and_then(|joint| {
            let side = |k: usize| -> Result<Frame, NoJoint> {
                let s = said.sides[k].as_ref().ok_or(NoJoint::Lost)?;
                let (at, inside) = plan.side_on(holds, s).ok_or(NoJoint::Lost)?;
                let component = match at {
                    Some(at) => names[at].clone().ok_or(NoJoint::Lost)?,
                    None => ObjectName(crate::assembly::OWN.into()),
                };
                let frame = inside.over(&s.at);
                let kind = ElementName(s.element.clone())
                    .parse()
                    .map(|(k, _)| match k {
                        cad_core::ids::ElementKind::Face => cad_topo::Kind::Face,
                        cad_core::ids::ElementKind::Edge => cad_topo::Kind::Edge,
                        cad_core::ids::ElementKind::Vertex => cad_topo::Kind::Vertex,
                    });
                let on = frame.over(&s.offset.inverse());
                Ok(Frame {
                    component,
                    at: place_of(&frame),
                    on: (kind, place_of(&on)),
                })
            };
            let (first, second) = (side(0)?, side(1)?);
            if first.component == second.component {
                return Err(NoJoint::Nothing);
            }
            Ok(Ask {
                joint,
                first,
                second,
                within: said.within,
            })
        });
        let (result, at) = match one {
            Ok(ask) => {
                asked.push(ask);
                (Ok(0), Some(asked.len() - 1))
            }
            Err(why) => (Err(why), None),
        };
        came.push((
            JointCame {
                label: said.label,
                kind: said.kind,
                came: result,
                detail: said
                    .sides
                    .iter()
                    .flatten()
                    .map(|s| format!("{} {}", s.way.join("."), s.element))
                    .collect::<Vec<_>>()
                    .join(" | "),
            },
            at,
        ));
    }
    if !asked.is_empty() {
        let joined = joined::join(d, &asked);
        out.moved = out.moved.max(joined.moved);
        for (c, at) in &mut came {
            if let Some(at) = at {
                c.came = match &joined.made[*at] {
                    Ok(mates) => Ok(mates.len()),
                    Err(Miss::Apart(off, turned)) => {
                        c.detail += &format!(": {off:.4} mm, {turned:.4} deg apart");
                        Err(NoJoint::Apart)
                    }
                    Err(Miss::Nothing(off, turned)) => {
                        c.detail += &format!(": {off:.4} mm, {turned:.4} deg apart");
                        let Ask {
                            first: a,
                            second: b,
                            ..
                        } = &asked[*at];
                        let own = |f: &Frame| f.component.as_str() == crate::assembly::OWN;
                        Err(if own(a) || own(b) {
                            NoJoint::Drawn
                        } else {
                            NoJoint::Nothing
                        })
                    }
                    Err(Miss::Past) => Err(NoJoint::Apart),
                    Err(Miss::Limits) => Err(NoJoint::Limits),
                    Err(Miss::Against) => Err(NoJoint::Against),
                };
            }
        }
    }
    out.joints.extend(came.into_iter().map(|(c, _)| c));
}

/// The joint here that is the one the file says; why there is none.
fn joint_of(said: &plan::Said) -> Result<Joint, NoJoint> {
    let joint = match said.kind.as_str() {
        "Fixed" => Joint::Fixed,
        "Revolute" => Joint::Revolute,
        "Cylindrical" => Joint::Cylindrical,
        "Slider" => Joint::Slider,
        "Ball" => Joint::Ball,
        "Distance" => Joint::Distance(said.distance),
        "Parallel" => Joint::Parallel,
        "Perpendicular" => Joint::Perpendicular,
        "Angle" if said.angle.rem_euclid(360.0) < 1e-9 => Joint::Parallel,
        "Angle" => Joint::Angle(said.angle),
        _ => return Err(NoJoint::Kind),
    };
    if said.off {
        return Err(NoJoint::Off);
    }
    Ok(joint)
}

/// Every part an assembly opened holds, through all that is in it: its name and
/// where it is, as a matrix by rows. For the measuring program.
pub fn leaves(d: &Doc) -> Vec<(String, [f64; 12])> {
    use cad_core::assembly::InnerComponent;
    fn down(at: Place, inner: &[InnerComponent], out: &mut Vec<(String, [f64; 12])>) {
        for c in inner {
            let here = at.then(&c.placement);
            match &c.sub {
                Some(sub) => down(here, sub, out),
                None => out.push((c.label.clone(), crate::assembly::matrix_of(&here))),
            }
        }
    }
    let mut out = vec![];
    for c in crate::assembly::view(d).components {
        match &c.sub {
            Some(sub) => down(c.placement, sub, &mut out),
            None => out.push((c.label.clone(), crate::assembly::matrix_of(&c.placement))),
        }
    }
    out
}

/// What an assembly opened holds, a line each, as its tree lists it: for the
/// measuring program.
pub fn outline(d: &Doc) -> Vec<String> {
    let a = crate::assembly::view(d);
    let mut out: Vec<String> = a
        .components
        .iter()
        .map(|c| {
            format!(
                "{}{} dof {} at {:?} {:?}",
                c.display_name(),
                if c.fixed { " (f)" } else { "" },
                c.dof,
                c.placement.translation,
                c.placement.rotation,
            )
        })
        .collect();
    out.extend(a.mates.iter().map(|m| {
        let side = |r: &cad_core::assembly::MateRef| {
            let datum = r.datum.map(|d| d.kept_name()).unwrap_or_default();
            format!(
                "{} {}{datum}",
                a.owner_name(&r.component),
                r.element.as_str()
            )
        };
        format!(
            "{} {} | {} {:?} {:?}",
            m.label,
            side(&m.first),
            side(&m.second),
            m.value,
            m.status
        )
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::assembly::{Component as Shown, MateKind};
    use cad_occt::{Boolean, Curve3};
    use std::io::Write;

    /// A plate 20 by 20 by 5 with a peg of radius 5 standing 20 high on it,
    /// where the made-up file has it: 7 up.
    fn peg() -> Shape {
        let stop = cad_occt::Cancel::new();
        let plate = Shape::plane_face([0.0; 3], [0.0, 0.0, 1.0], 10.0).unwrap();
        let round = Curve3 {
            kind: 1,
            normal: [0.0, 0.0, 1.0],
            x_axis: [1.0, 0.0, 0.0],
            radius: 5.0,
            ..Default::default()
        };
        let (wires, _) = cad_occt::sketch_wires(&[round]).unwrap();
        let disc = cad_occt::make_faces(&wires).unwrap().shape;
        let up = |s: &Shape, by: f64| {
            let put = [0.0, 0.0, by];
            cad_occt::prism(s, put, &stop).unwrap().shape
        };
        let (plate, peg) = (up(&plate, 5.0), up(&disc, 25.0));
        let both = cad_occt::solids::boolean_plain(Boolean::Fuse, &[&plate], &[&peg], &stop);
        let lift = Placement {
            at: [0.0, 0.0, 7.0],
            ..Placement::NONE
        };
        saved::moved(&both.unwrap().shape, &lift).unwrap()
    }

    /// The made-up assembly, its joint of `kind` on `on` of each side, the
    /// second frame turned `turned` degrees about X and `low` up; with what
    /// `also` replaces.
    fn file(kind: &str, on: [&str; 2], turned: f64, low: f64, also: &[(&str, &str)]) -> Vec<u8> {
        let half = turned.to_radians() / 2.0;
        let mut xml = include_str!("../../tests/files/fcstd-assembly.xml").to_owned();
        for (mark, with) in also {
            xml = xml.replace(mark, with);
        }
        for (mark, with) in [
            ("{kind}", kind),
            ("{on1}", on[0]),
            ("{on2}", on[1]),
            ("{low}", &low.to_string()),
            ("{q0}", &half.sin().to_string()),
            ("{q3}", &half.cos().to_string()),
            ("{distance}", "0"),
            ("{angle}", "0"),
            ("{off}", "false"),
        ] {
            xml = xml.replace(mark, with);
        }
        // the limits not set, their numbers there all the same
        for end in ["LengthMin", "LengthMax", "AngleMin", "AngleMax"] {
            xml = xml.replace(&format!("{{has {end}}}"), "false");
            xml = xml.replace(&format!("{{{end}}}"), "5");
        }
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let options = zip::write::SimpleFileOptions::default();
        out.start_file("Document.xml", options).unwrap();
        out.write_all(xml.as_bytes()).unwrap();
        out.start_file("Peg.brp", options).unwrap();
        out.write_all(peg().to_brep_text().unwrap().as_bytes())
            .unwrap();
        out.finish().unwrap().into_inner()
    }

    fn opened(bytes: Vec<u8>) -> (Doc, AssemblyReport) {
        let folder = std::env::temp_dir().join("no-such-folder");
        let path = folder.join("Made Up.FCStd");
        let id = cad_core::ids::DocId(1);
        open_assembly(
            id,
            &path,
            bytes,
            "Made Up",
            &Default::default(),
            &Cancel::default(),
        )
        .unwrap()
    }

    fn named<'a>(all: &'a [Shown], label: &str) -> &'a Shown {
        let found = all.iter().find(|c| c.label.starts_with(label));
        found.unwrap_or_else(|| panic!("no {label}"))
    }

    /// The top circle of the peg, and the edge of its foot: found by where they
    /// are, as their numbers are the kernel's.
    fn rings() -> [String; 2] {
        let shape = peg();
        let mut out = [String::new(), String::new()];
        for e in 1..=shape.count(cad_occt::Kind::Edge) {
            let points = cad_occt::sweeps::edge_discretized(&shape, e, 5).unwrap();
            let round = |p: &[f64; 3]| (p[0].hypot(p[1]) - 5.0).abs() < 1e-6;
            if points.iter().all(round) {
                let high = |z: f64| points.iter().all(|p| (p[2] - z).abs() < 1e-6);
                if high(7.0 + 25.0) {
                    out[0] = format!("Edge{e}");
                }
                if high(7.0) || high(7.0 + 5.0) {
                    out[1] = format!("Edge{e}");
                }
            }
        }
        out
    }

    #[test]
    fn components_are_where_the_file_has_them() {
        let (d, report) = opened(file("Fixed", ["Edge1", "Edge1"], 0.0, 0.0, &[]));
        // one shape, used six times, is one part
        assert_eq!(report.parts.len(), 1);
        assert_eq!(report.sub_assemblies, 1);
        assert_eq!((report.placed, report.right), (7, 7));
        let flat = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let quarter = [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let want = [
            (flat, [0.0, 0.0, 0.0]),
            (flat, [0.0, 0.0, 25.0]),
            // in its holder, over the part's own place
            (quarter, [100.0, 10.0, 7.0]),
            // the two of the row
            (flat, [50.0, 0.0, 0.0]),
            (flat, [50.0, 30.0, 0.0]),
            // of a file that is not there
            (flat, [0.0, 0.0, 90.0]),
        ];
        let came = leaves(&d);
        assert_eq!(came.len(), want.len());
        for ((name, m), (turn, at)) in came.iter().zip(want) {
            for i in 0..3 {
                for j in 0..3 {
                    assert!(
                        (m[4 * i + j] - turn[3 * i + j]).abs() < 1e-9,
                        "{name} {m:?}"
                    );
                }
                assert!((m[4 * i + 3] - at[i]).abs() < 1e-9, "{name} {m:?}");
            }
        }
        // what is not there is a missing part, looked for beside the assembly
        assert_eq!(report.lost, ["Lever"]);
        let a = crate::assembly::view(&d);
        let gone = named(&a.components, "Gone");
        assert!(gone.part.missing);
        assert!(
            gone.part
                .path
                .as_ref()
                .unwrap()
                .ends_with("parts/Lever.FCStd")
        );
        // and one no part can be made of is said
        assert_eq!(report.left_out.len(), 1);
        assert_eq!(report.left_out[0].label, "Larger");
        assert!(!d.modified);
    }

    /// Each joint leaves as much free as it does there, and moves nothing.
    #[test]
    fn a_joint_becomes_mates_that_leave_as_much_free() {
        let [top, foot] = rings();
        let round = [top.as_str(), foot.as_str()];
        for (kind, turned, low, free) in [
            ("Fixed", 0.0, 0.0, 0),
            ("Fixed", 180.0, 0.0, 0),
            ("Revolute", 0.0, 0.0, 1),
            ("Revolute", 180.0, 0.0, 1),
            ("Slider", 0.0, 12.0, 1),
            ("Cylindrical", 0.0, 12.0, 2),
            ("Ball", 40.0, 0.0, 3),
            ("Parallel", 0.0, 3.0, 4),
            ("Perpendicular", 90.0, 3.0, 5),
        ] {
            let (d, report) = opened(file(kind, round, turned, low, &[]));
            let [joint] = &report.joints[..] else {
                panic!("{:?}", report.joints)
            };
            assert!(joint.came.is_ok(), "{kind} {turned}: {joint:?}");
            let a = crate::assembly::view(&d);
            assert!(named(&a.components, "Base").fixed);
            let arm = named(&a.components, "Arm");
            assert_eq!(arm.dof, free, "{kind} {turned}");
            assert_eq!(report.right, report.placed, "{kind}");
        }
    }

    /// What sets a joint's ends in the file, each where it has one.
    fn ends(of: &str, [least, most]: joined::Ends) -> Vec<(String, String)> {
        [("Min", least), ("Max", most)]
            .into_iter()
            .filter_map(|(which, at)| Some((format!("{of}{which}"), at?)))
            .flat_map(|(end, at)| {
                let set = (format!("{{has {end}}}"), "true".to_owned());
                [set, (format!("{{{end}}}"), at.to_string())]
            })
            .collect()
    }

    fn marks(of: &[(String, String)]) -> Vec<(&str, &str)> {
        of.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
    }

    /// A joint's limits are its mates': as far each way as there, from where the
    /// parts are, in the file's own numbers where the mate can say them.
    #[test]
    fn a_joint_keeps_how_far_it_goes() {
        let [top, foot] = rings();
        let round = [top.as_str(), foot.as_str()];
        // the mates with limits, each with what it reads, and how free the arm is
        let of = |kind: &str, low: f64, limits: &[(String, String)]| {
            let (d, report) = opened(file(kind, round, 0.0, low, &marks(limits)));
            assert_eq!(report.right, report.placed, "{kind} {limits:?}");
            assert!(report.joints[0].came.is_ok(), "{kind}: {:?}", report.joints);
            let a = crate::assembly::view(&d);
            let limited: Vec<_> = (a.mates.iter())
                .filter_map(|m| Some((m.kind, m.value?, m.limits.clone()?)))
                .collect();
            (limited, named(&a.components, "Arm").dof)
        };
        let near = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-6,
            (a, b) => a == b,
        };
        for ends_at in [
            [Some(-20.0), Some(90.0)],
            [Some(-20.0), None],
            [None, Some(270.0)],
        ] {
            let (limited, free) = of("Revolute", 0.0, &ends("Angle", ends_at));
            let [(MateKind::Angle, now, l)] = &limited[..] else {
                panic!("{limited:?}")
            };
            assert!(
                near(l.least, ends_at[0]) && near(l.most, ends_at[1]),
                "{l:?}"
            );
            assert!(now.rem_euclid(360.0).min(360.0 - now.rem_euclid(360.0)) < 1e-6);
            assert_eq!(free, 1);
        }
        // the arm is 12 along
        for ends_at in [
            [Some(0.0), Some(30.0)],
            [Some(2.0), None],
            [None, Some(40.0)],
        ] {
            let (limited, free) = of("Slider", 12.0, &ends("Length", ends_at));
            let [(MateKind::Distance, now, l)] = &limited[..] else {
                panic!("{limited:?}")
            };
            let room = |a: Option<f64>, b: Option<f64>| a.zip(b).map(|(a, b)| (a - b).abs());
            let there = Some(12.0);
            let mut want = ends_at.map(|e| room(e, there));
            let got = [room(l.least, Some(*now)), room(l.most, Some(*now))];
            if !near(got[0], want[0]) {
                want.reverse();
            }
            assert!(
                near(got[0], want[0]) && near(got[1], want[1]),
                "{l:?} at {now}"
            );
            assert!(*now >= 0.0 && l.least.is_none_or(|l| l >= 0.0), "{l:?}");
            assert_eq!(free, 1);
        }
        let slide = ends("Length", [Some(0.0), Some(30.0)]);
        let both = [slide, ends("Angle", [Some(-5.0), None])].concat();
        let (limited, free) = of("Cylindrical", 12.0, &both);
        assert_eq!((limited.len(), free), (2, 2));
        // a turn and more keeps it from nowhere; its two ends in one place hold
        // it there, written either way round
        let wide = ends("Angle", [Some(-185.0), Some(185.0)]);
        assert_eq!(of("Revolute", 0.0, &wide), (vec![], 1));
        let shut = ends("Angle", [Some(0.0), Some(0.0)]);
        assert_eq!(of("Revolute", 0.0, &shut), (vec![], 0));
        let shut = ends("Length", [Some(12.0), Some(12.0)]);
        assert_eq!(of("Slider", 12.0, &shut), (vec![], 0));
        let crossed = ends("Angle", [Some(90.0), Some(-20.0)]);
        let (limited, _) = of("Revolute", 0.0, &crossed);
        assert!(near(limited[0].2.least, Some(-20.0)));
        // a joint of another kind has none, whatever it says
        assert_eq!(of("Ball", 0.0, &both), (vec![], 3));
    }

    /// A joint that is not met, past its limits, off, broken or of a kind there is no
    /// mate for leaves the parts where they are, free, and says why.
    #[test]
    fn a_joint_that_would_be_wrong_is_left_out() {
        let [top, foot] = rings();
        let round = [top.as_str(), foot.as_str()];
        let of = |kind, low, also: &[(&str, &str)]| {
            let (d, report) = opened(file(kind, round, 0.0, low, also));
            assert_eq!(report.right, report.placed);
            let a = crate::assembly::view(&d);
            assert_eq!(named(&a.components, "Arm").dof, 6);
            assert!(a.mates.is_empty());
            report.joints[0].came.unwrap_err()
        };
        assert_eq!(of("Revolute", 0.5, &[]), NoJoint::Apart);
        let past = ends("Angle", [Some(10.0), Some(20.0)]);
        assert_eq!(of("Revolute", 0.0, &marks(&past)), NoJoint::Apart);
        assert_eq!(of("Revolute", 0.0, &[("{off}", "true")]), NoJoint::Off);
        assert_eq!(
            of("Revolute", 0.0, &[("Arm.{on2}", "Arm.?Edge9")]),
            NoJoint::Lost
        );
        assert_eq!(of("Gears", 0.0, &[]), NoJoint::Kind);
    }

    /// A file that holds itself, or asks for a million parts, stops.
    #[test]
    fn a_hostile_file_ends() {
        let itself = [(
            r#"<XLink file="" stamp="" name="Peg"/></Property>
      <Property name="LinkTransform""#,
            r#"<XLink file="" stamp="" name="Assembly"/></Property>
      <Property name="LinkTransform""#,
        )];
        let (_, report) = opened(file("Fixed", ["Edge1", "Edge1"], 0.0, 0.0, &itself));
        assert!(report.left_out.iter().any(|l| l.label == "Assembly"));

        let many = [
            (
                r#"<Integer value="2"/>"#,
                r#"<Integer value="2000000000"/>"#,
            ),
            (r#"<Link value="Row_i0"/><Link value="Row_i1"/>"#, ""),
        ];
        let bytes = file("Fixed", ["Edge1", "Edge1"], 0.0, 0.0, &many);
        let refused = open_assembly(
            cad_core::ids::DocId(1),
            Path::new("Many.FCStd"),
            bytes,
            "Many",
            &Default::default(),
            &Cancel::default(),
        );
        assert!(refused.is_err());
    }
}
