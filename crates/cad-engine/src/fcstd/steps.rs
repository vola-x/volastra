//! What each kind of FreeCAD's steps is here: the tool that makes it, and how
//! its settings say what the file's do.
//!
//! Where the file's setting can be read two ways (which way a slant leans in an
//! older version, which side a thickness goes), each is tried, the likelier
//! first, and the one that comes to the file's shape is kept.

use super::{Run, Saved, Solid, Why};
use cad_core::ids::ObjectName;
use cad_fcstd::{Kind, Link, Object, Placement, Primitive};
use cad_features::{Feature, Unmade};
use cad_model::ObjectId;
use cad_protocol::methods::feature::{PickRef, ToolCall};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind as K, GeoId, GeoRef, Geometry, PointPos,
};

/// A length as good as none.
const NONE: f64 = 1e-9;

/// Which way an extrude goes to its end, and what it is.
#[derive(Clone)]
struct End {
    word: &'static str,
    length: f64,
    face: Option<PickRef>,
    /// Off the face it ends at.
    offset: f64,
}

impl Run<'_> {
    /// Step `o` made with its tool on the bodies being worked on; `parts`, the
    /// other results it is made from. The bodies are then the step's.
    pub(super) fn convert(
        &mut self,
        o: &Object,
        parts: &[Solid],
        saved: &Saved,
    ) -> Result<(), Why> {
        if o.is_on("Suppressed") {
            return self.fits(saved);
        }
        match o.kind {
            Kind::Pad => self.extrude(o, false, saved),
            Kind::Pocket => self.extrude(o, true, saved),
            Kind::Revolution => self.revolve(o, false, saved),
            Kind::Groove => self.revolve(o, true, saved),
            Kind::Fillet => self.fillet(o, saved),
            Kind::Chamfer => self.chamfer(o, saved),
            Kind::Draft => self.draft(o, saved),
            Kind::Thickness => self.thickness(o, "Base", saved),
            Kind::Hole => self.hole(o, saved),
            Kind::Loft { cut } => self.loft(o, cut, saved),
            Kind::Pipe { cut } => self.sweep(o, cut, saved),
            Kind::Primitive { shape, cut } => self.primitive(o, shape, Some(cut), saved),
            Kind::Mirrored | Kind::LinearPattern | Kind::PolarPattern | Kind::MultiTransform => {
                self.pattern(o, saved)
            }
            Kind::BodyBoolean => {
                let how = match o.whole("Type").unwrap_or(0) {
                    1 => "subtract",
                    2 => "common",
                    _ => "add",
                };
                let main = self.now.clone();
                self.combine(o, &main, &parts.concat(), how, saved)
            }
            Kind::BaseFeature => {
                self.now = parts.concat();
                self.stands(o, saved)
            }
            Kind::Solid(shape) => self.primitive(o, shape, None, saved),
            Kind::Extrusion => self.extrusion(o, saved),
            Kind::Revolve => self.revolved(o, saved),
            Kind::Cut | Kind::Fuse | Kind::Common => match parts {
                [main, tool] => {
                    let how = match o.kind {
                        Kind::Cut => "subtract",
                        Kind::Common => "common",
                        _ => "add",
                    };
                    self.combine(o, main, tool, how, saved)
                }
                _ => Err(Why::reference("two shapes to combine")),
            },
            Kind::MultiFuse | Kind::MultiCommon => {
                let Some((main, rest)) = parts.split_first() else {
                    return Err(Why::reference("shapes to combine"));
                };
                let how = if o.kind == Kind::MultiFuse {
                    "add"
                } else {
                    "common"
                };
                self.combine(o, main, &rest.concat(), how, saved)
            }
            Kind::PartFillet | Kind::PartChamfer => self.edges_by_number(o, saved),
            Kind::PartMirroring => self.mirrored_copy(o, saved),
            Kind::PartThickness => self.thickness(o, "Faces", saved),
            Kind::Compound | Kind::Refine => self.stands(o, saved),
            Kind::PartLoft => self.loft(o, false, saved),
            Kind::PartSweep => self.sweep(o, false, saved),
            Kind::Scripted if parts.iter().any(|p| !p.is_empty()) => {
                if o.has("Objects") {
                    self.copies(o, saved)
                } else {
                    self.array(o, saved)
                }
            }
            Kind::Scripted if o.is_script() => Err(Why::of(Unmade::AddOn, "")),
            Kind::Scripted => Err(Why::of(Unmade::NoSteps, "")),
            Kind::Shape => Err(Why::of(Unmade::NoSteps, "")),
            _ => Err(Why::kind(&o.type_name)),
        }
    }

    /// Whether the bodies being worked on are the file's shape.
    pub(super) fn fits(&self, saved: &Saved) -> Result<(), Why> {
        saved
            .matches(&self.shapes_of(&self.now))
            .map_err(Why::different)
    }

    /// Whether the bodies being worked on are step `o`'s, where it stands: a
    /// shape made of others is put by its own place once it is made, by a Move
    /// here.
    fn stands(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let why = match self.fits(saved) {
            Ok(()) => return Ok(()),
            Err(why) => why,
        };
        let mut place = self.own(o);
        match o.kind {
            // what a body starts from: a copy of it at a place of its own
            Kind::BaseFeature => {
                let from = o
                    .link("BaseFeature")
                    .and_then(|l| self.file.object(&l.object))
                    .map_or(Placement::NONE, |x| self.own(x));
                place = place.over(&from.inverse());
            }
            k if k.is_step() => return Err(why),
            _ => {}
        }
        if place.is_none() {
            return Err(why);
        }
        self.all_or_nothing(|run| {
            let now = run.now.clone();
            run.moved(&now, &place)?;
            run.fits(saved)
        })
        .map_err(|_| why)
    }

    /// The first of `calls` whose result is the file's shape, kept; else why
    /// the first came to something else.
    fn first_that_fits(
        &mut self,
        o: &Object,
        calls: Vec<ToolCall>,
        saved: &Saved,
    ) -> Result<(), Why> {
        let label = self.label(o);
        let mut why: Option<Why> = None;
        for call in calls {
            let tried = self.all_or_nothing(|run| {
                run.call(label.as_deref(), call)?;
                run.stands(o, saved)
            });
            match tried {
                Ok(()) => return Ok(()),
                Err(e) if self.cancel.is_cancelled() => return Err(e),
                Err(e) => why = why.or(Some(e)),
            }
        }
        Err(why.unwrap_or_else(|| Why::setting("nothing to try")))
    }

    /// The call with what it does to the bodies being worked on: adds to them
    /// or cuts them, and them alone.
    fn onto(&self, call: ToolCall, cut: bool) -> ToolCall {
        let call = call
            .with_choice("result", "solid")
            .with_choice("operation", if cut { "cut" } else { "add" })
            .with_switch("merge", !self.now.is_empty());
        if self.now.is_empty() {
            call
        } else {
            call.with_picks("only", self.whole(&self.now))
        }
    }

    // ------------------------------------------------------- profiles

    /// The sketch or the face a step sweeps, as its tool's picks, and the plane
    /// it lies on.
    fn profile(&mut self, o: &Object, property: &str) -> Result<(Vec<PickRef>, Placement), Why> {
        let link = o
            .link(property)
            .or_else(|| o.link("Sketch"))
            .cloned()
            .ok_or_else(|| Why::reference("no profile"))?;
        self.section(&link)
    }

    pub(super) fn section(&mut self, link: &Link) -> Result<(Vec<PickRef>, Placement), Why> {
        let file = self.file;
        let from = file
            .object(&link.object)
            .ok_or_else(|| Why::reference(link.object.clone()))?;
        let place = self.own(from);
        if from.kind != Kind::Sketch {
            let solid =
                from.kind == Kind::Body || from.kind.is_step() || super::is_solid(from.kind);
            if solid
                && !self.tracing
                && let [one] = link.elements.as_slice()
                && one.starts_with("Face")
                && let Ok(p) = self.pick(link)
            {
                return Ok((vec![p], place));
            }
            let (id, place) = self.trace(from, &link.elements)?;
            return Ok((vec![PickRef::whole(self.d.name_of(id))], place));
        }
        let id = self.sketch(from)?;
        let name = self.d.name_of(id);
        let some: Vec<&String> = link.elements.iter().filter(|e| !e.is_empty()).collect();
        // some of its curves are mostly all of them: whether they were, what
        // comes of it says
        if !some.iter().any(|e| e.starts_with("Face")) {
            return Ok((vec![PickRef::whole(name)], place));
        }
        // some of its regions, each a face of the shape the file keeps of them
        let inside = self
            .shape_of(&from.name, "InternalShape")
            .ok_or_else(|| Why::reference("the sketch's regions"))?;
        let state =
            crate::sketch_model::current(self.d, id).ok_or_else(|| Why::reference("the sketch"))?;
        let regions = cad_sketch::regions::Regions::find(&state.state);
        let back = place.inverse();
        let picks = some
            .iter()
            .map(|e| {
                let face = e
                    .strip_prefix("Face")
                    .and_then(|n| n.parse::<u32>().ok())
                    .ok_or_else(|| Why::setting("a profile of some of a sketch's curves"))?;
                let one = inside
                    .shape
                    .sub_shape(cad_occt::Kind::Face, face)
                    .map_err(|e| Why::reference(e.to_string()))?;
                let (_, centre) = one
                    .face_props(1)
                    .map_err(|e| Why::reference(e.to_string()))?;
                let (at, _) = cad_occt::solids::face_near(&one, centre)
                    .map_err(|e| Why::reference(e.to_string()))?;
                let p = back.place(at);
                let region = regions
                    .at([p[0], p[1]])
                    .ok_or_else(|| Why::reference("a region of the sketch"))?;
                Ok(PickRef {
                    inside: Some([p[0], p[1]]),
                    ..PickRef::of(name.clone(), &format!("Region{}", region + 1))
                })
            })
            .collect::<Result<Vec<_>, Why>>()?;
        Ok((picks, place))
    }

    // -------------------------------------------- extrudes and revolves

    /// Where an extrude ends one way: `which` is "" or "2", the side.
    fn end(&mut self, o: &Object, cut: bool, which: &str) -> Result<End, Why> {
        let name = |p: &str| format!("{p}{which}");
        let kind = o.whole(&name("Type")).unwrap_or(0);
        let length = o.number(&name("Length")).unwrap_or(0.0);
        let mut end = End {
            word: "blind",
            length,
            face: None,
            offset: 0.0,
        };
        match (kind, cut) {
            // the older two lengths are read by who asks
            (0 | 4, _) => {}
            (1, true) => end.word = "through_all",
            (2, _) => end.word = "up_to_next",
            (3, _) => {
                let to = o
                    .link(&name("UpToFace"))
                    .cloned()
                    .ok_or_else(|| Why::reference("the face it ends at"))?;
                end.face = Some(self.pick(&to)?);
                end.offset = o.number(&name("Offset")).unwrap_or(0.0);
                end.word = if end.offset.abs() > NONE {
                    "offset_from_surface"
                } else {
                    "up_to_surface"
                };
            }
            (1, false) => return Err(Why::setting("up to the last face")),
            _ => return Err(Why::setting("up to a shape")),
        }
        Ok(end)
    }

    fn extrude(&mut self, o: &Object, cut: bool, saved: &Saved) -> Result<(), Why> {
        let (profile, place) = self.profile(o, "Profile")?;
        let first = self.end(o, cut, "")?;
        // how its two sides are said: a choice of its own, or before it a
        // switch and a type of two lengths
        let sides = o.whole("SideType");
        let both = sides == Some(2) || (sides.is_none() && o.is_on("Midplane"));
        let second = if o.whole("Type") == Some(4) {
            Some(End {
                word: "blind",
                length: o.number("Length2").unwrap_or(0.0),
                face: None,
                offset: 0.0,
            })
        } else if sides == Some(1) {
            Some(self.end(o, cut, "2")?)
        } else if both && first.word != "blind" {
            Some(first.clone())
        } else {
            None
        };
        let normal = place.turned([0.0, 0.0, 1.0]);
        let flat = profile.iter().all(|p| p.element.kind().is_none());
        // which way: along the sketch's normal, a cut against it, a face's out
        // of the material or into it
        let mut way = if cut { -1.0 } else { 1.0 };
        if o.is_on("Reversed") {
            way = -way;
        }
        let mut slanted = None;
        // where it is not to be used it is the way the step went, but in an
        // older file, where it is what it was made as
        let said =
            |d: &[f64; 3]| o.is_on("UseCustomVector") || (o.has("ReferenceAxis") && *d != [1.0; 3]);
        if let Some(d) = o.vector("Direction").filter(said)
            && flat
        {
            let size = d.iter().map(|x| x * x).sum::<f64>().sqrt();
            let cos = (0..3).map(|i| d[i] * normal[i]).sum::<f64>() / size;
            if size > NONE && cos.abs() < 1.0 - 1e-9 && cos.abs() > 1e-6 {
                let pick = self.axis(place.at, d)?;
                slanted = Some((pick, 1.0 / cos.abs()));
            }
        }
        let taper = |p: &str| o.number(p).unwrap_or(0.0);
        let (lean, lean2) = (taper("TaperAngle"), taper("TaperAngle2"));
        let mut start = o.number("StartOffset").unwrap_or(0.0);
        // a second length back past the first's start is a start further on
        let (first, second) = match second {
            Some(s) if s.word == "blind" && first.word == "blind" && s.length < 0.0 => {
                start -= s.length;
                let length = first.length + s.length;
                (End { length, ..first }, None)
            }
            s => (first, s),
        };
        let mut calls = vec![];
        for turn in [1.0, -1.0] {
            for (out, out2) in [(1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0)] {
                let none = |a: f64, o: f64| a.abs() <= NONE && o < 0.0;
                if none(lean, out) || none(lean2, out2) {
                    continue;
                }
                for long in [1.0, slanted.as_ref().map_or(1.0, |s| s.1)] {
                    let way = way * turn;
                    let mut call =
                        ToolCall::of(&cad_tools::EXTRUDE).with_picks("profile", profile.clone());
                    if both && first.word == "blind" {
                        call = call
                            .with_choice("end", "mid_plane")
                            .with_param("distance", way * first.length * long);
                    } else {
                        call = ended(call, &first, way, long, false);
                        if let Some(s) = &second {
                            call = ended(call.with_switch("second", true), s, way, long, true);
                        }
                    }
                    if let Some((pick, _)) = &slanted {
                        call = call.with_picks("direction", [pick.clone()]);
                    }
                    if lean.abs() > NONE {
                        call = call
                            .with_switch("draft", true)
                            .with_param("draft", lean.abs())
                            .with_switch("draft_outward", lean * out > 0.0);
                    }
                    if second.is_some() && lean2.abs() > NONE {
                        call = call
                            .with_switch("draft2", true)
                            .with_param("draft2", lean2.abs())
                            .with_switch("draft2_outward", lean2 * out2 > 0.0);
                    }
                    if start.abs() > NONE {
                        call = call
                            .with_choice("start", "offset")
                            .with_param("start_offset", way * start);
                    }
                    let call = self.onto(call, cut);
                    if !calls.contains(&call) {
                        calls.push(call);
                    }
                }
            }
        }
        self.first_that_fits(o, calls, saved)
    }

    fn revolve(&mut self, o: &Object, cut: bool, saved: &Saved) -> Result<(), Why> {
        let (profile, _) = self.profile(o, "Profile")?;
        let axis = match o.link("ReferenceAxis").cloned() {
            Some(l) => self.pick(&l),
            None => Err(Why::reference("no axis")),
        };
        let axis = match (axis, o.vector("Base"), o.vector("Axis")) {
            (Ok(a), ..) => a,
            (Err(_), Some(at), Some(way)) => self.axis(at, way)?,
            (Err(e), ..) => return Err(e),
        };
        let kind = o.whole("Type").unwrap_or(0);
        let angle = o.number("Angle").unwrap_or(360.0);
        let second = o.number("Angle2").unwrap_or(0.0);
        let mut calls = vec![];
        let forward = if o.is_on("Reversed") { -1.0 } else { 1.0 };
        for way in [forward, -forward] {
            let call = ToolCall::of(&cad_tools::REVOLVE)
                .with_picks("profile", profile.clone())
                .with_picks("axis", [axis.clone()]);
            let call = if o.is_on("Midplane") || o.whole("SideType") == Some(2) {
                call.with_choice("end", "mid_plane")
                    .with_param("angle", angle)
            } else {
                match kind {
                    0 if o.whole("SideType") == Some(1) => call
                        .with_choice("end", "two_directions")
                        .with_param("angle", way * angle)
                        .with_param("second", second),
                    0 => call
                        .with_choice("end", "blind")
                        .with_param("angle", way * angle),
                    4 => call
                        .with_choice("end", "two_directions")
                        .with_param("angle", way * angle)
                        .with_param("second", second),
                    // through all of a groove is all the way round
                    1 if cut => call.with_choice("end", "blind").with_param("angle", 360.0),
                    _ => return Err(Why::setting("a turn up to a face")),
                }
            };
            let call = self.onto(call, cut);
            if !calls.contains(&call) {
                calls.push(call);
            }
        }
        self.first_that_fits(o, calls, saved)
    }

    // ----------------------------------------------- edges and faces

    /// The edges a fillet or a chamfer names, a face standing for those round
    /// it.
    fn edges(&mut self, o: &Object) -> Result<Vec<PickRef>, Why> {
        let links = o.links("Base").to_vec();
        let base = links
            .first()
            .map(|l| l.object.clone())
            .ok_or_else(|| Why::reference("the edges"))?;
        let shape = self
            .saved(&base)
            .ok_or_else(|| Why::reference("the step it is on"))?;
        let topology = || {
            shape
                .shape
                .describe()
                .map_err(|e| Why::reference(e.to_string()))
        };
        let mut names: Vec<String> = vec![];
        if o.is_on("UseAllEdges") {
            let t = topology()?;
            for i in 1..=t.edges.len() as u32 {
                if !t.edges[i as usize - 1].degenerated && !t.is_seam(i) {
                    names.push(format!("Edge{i}"));
                }
            }
        }
        for e in links.iter().flat_map(|l| &l.elements) {
            if let Some(f) = e.strip_prefix("Face").and_then(|n| n.parse::<u32>().ok()) {
                let t = topology()?;
                if f == 0 || f as usize > t.faces.len() {
                    return Err(Why::reference(e.clone()));
                }
                names.extend(
                    t.edges_of_face(f)
                        .iter()
                        .filter(|i| !t.edges[**i as usize - 1].degenerated && !t.is_seam(**i))
                        .map(|i| format!("Edge{i}")),
                );
            } else {
                names.push(e.clone());
            }
        }
        self.each(&base, names)
    }

    /// Elements of step `base` as picks, each once.
    fn each(&mut self, base: &str, names: Vec<String>) -> Result<Vec<PickRef>, Why> {
        let mut picks: Vec<PickRef> = vec![];
        for n in names {
            let p = self.element(base, &n)?;
            if !picks.contains(&p) {
                picks.push(p);
            }
        }
        if picks.is_empty() {
            return Err(Why::reference("nothing is selected for it"));
        }
        Ok(picks)
    }

    fn fillet(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let call = ToolCall::of(&cad_tools::FILLET)
            .with_picks("edges", self.edges(o)?)
            .with_choice("type", "fillet")
            .with_param("radius", o.number("Radius").unwrap_or(0.0));
        self.first_that_fits(o, vec![call], saved)
    }

    fn chamfer(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let size = o.number("Size").unwrap_or(0.0);
        let call = ToolCall::of(&cad_tools::FILLET)
            .with_picks("edges", self.edges(o)?)
            .with_choice("type", "chamfer");
        let calls = match o.whole("ChamferType").unwrap_or(0) {
            1 => {
                let other = o.number("Size2").unwrap_or(size);
                let two = |a, b| {
                    call.clone()
                        .with_choice("chamfer_type", "two_distances")
                        .with_param("size", a)
                        .with_param("second", b)
                };
                vec![two(size, other), two(other, size)]
            }
            2 => {
                let angle = o.number("Angle").unwrap_or(45.0);
                let at = |size: f64, angle: f64| {
                    call.clone()
                        .with_choice("chamfer_type", "angle")
                        .with_param("size", size)
                        .with_param("angle", angle)
                };
                // measured on the other face: the leg there, the angle left
                let across = size * angle.to_radians().tan();
                vec![at(size, angle), at(across, 90.0 - angle)]
            }
            _ => vec![
                call.with_choice("chamfer_type", "equal")
                    .with_param("size", size),
            ],
        };
        self.first_that_fits(o, calls, saved)
    }

    /// Fillets and chamfers that say each edge by its number and its sizes.
    fn edges_by_number(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let base = o
            .link("Base")
            .map(|l| l.object.clone())
            .ok_or_else(|| Why::reference("the shape it is on"))?;
        let entry = o
            .shape_of("Edges")
            .ok_or_else(|| Why::reference("the edges"))?;
        let bytes = self
            .file
            .entry(entry)
            .ok()
            .flatten()
            .ok_or_else(|| Why::reference("the edges"))?;
        let rows = cad_fcstd::edge_sizes(&bytes).ok_or_else(|| Why::reference("the edges"))?;
        let names = rows.iter().map(|r| format!("Edge{}", r.0)).collect();
        let picks = self.each(&base, names)?;
        if picks.len() != rows.len() {
            return Err(Why::reference("the edges"));
        }
        let label = self.label(o);
        let chamfer = o.kind == Kind::PartChamfer;
        let (_, a, b) = rows[0];
        let alike = rows
            .iter()
            .all(|r| (r.1 - a).abs() <= NONE && (r.2 - b).abs() <= NONE);
        let call = ToolCall::of(&cad_tools::FILLET).with_picks("edges", picks);
        if chamfer {
            if !alike {
                return Err(Why::setting("a size of its own for each edge"));
            }
            let call = call.with_choice("type", "chamfer");
            let two = |a, b| {
                call.clone()
                    .with_choice("chamfer_type", "two_distances")
                    .with_param("size", a)
                    .with_param("second", b)
            };
            let calls = if (a - b).abs() <= NONE {
                vec![
                    call.clone()
                        .with_choice("chamfer_type", "equal")
                        .with_param("size", a),
                ]
            } else {
                vec![two(a, b), two(b, a)]
            };
            return self.first_that_fits(o, calls, saved);
        }
        let call = call.with_choice("type", "fillet").with_param("radius", a);
        if alike && (a - b).abs() <= NONE {
            return self.first_that_fits(o, vec![call], saved);
        }
        self.all_or_nothing(|run| {
            let mut feature =
                crate::features::feature_of_call(run.d, &call, None).map_err(Why::refused)?;
            if let Feature::Fillet(f) = &mut feature {
                f.radii = rows.iter().map(|r| [r.1, r.2]).collect();
            }
            run.apply(label.as_deref(), feature)?;
            run.stands(o, saved)
        })
    }

    fn draft(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let links = o.links("Base").to_vec();
        let base = links
            .first()
            .map(|l| l.object.clone())
            .ok_or_else(|| Why::reference("the faces"))?;
        let names = links.iter().flat_map(|l| l.elements.clone()).collect();
        let faces = self.each(&base, names)?;
        let neutral = o
            .link("NeutralPlane")
            .cloned()
            .ok_or_else(|| Why::setting("a draft with no neutral plane"))?;
        let neutral = self.pick(&neutral)?;
        let angle = o.number("Angle").unwrap_or(0.0);
        let call = |a: f64| {
            ToolCall::of(&cad_tools::DRAFT)
                .with_picks("faces", faces.clone())
                .with_picks("neutral", [neutral.clone()])
                .with_param("angle", a)
        };
        let calls = vec![call(angle), call(-angle)];
        self.first_that_fits(o, calls, saved)
    }

    fn thickness(&mut self, o: &Object, property: &str, saved: &Saved) -> Result<(), Why> {
        if o.whole("Mode").unwrap_or(0) != 0 {
            return Err(Why::setting("walls on both sides"));
        }
        let links = o.links(property).to_vec();
        let base = links
            .first()
            .map(|l| l.object.clone())
            .ok_or_else(|| Why::reference("the faces"))?;
        let names = links.iter().flat_map(|l| l.elements.clone()).collect();
        let faces = self.each(&base, names)?;
        let value = o.number("Value").unwrap_or(0.0);
        let call = |walls: &str| {
            ToolCall::of(&cad_tools::SHELL)
                .with_picks("faces", faces.clone())
                .with_param("thickness", value.abs())
                .with_choice("walls", walls)
        };
        let calls = if o.is_on("Reversed") || value < 0.0 {
            vec![call("inward"), call("outward")]
        } else {
            vec![call("outward"), call("inward")]
        };
        self.first_that_fits(o, calls, saved)
    }

    // ------------------------------------------------ lofts and sweeps

    fn loft(&mut self, o: &Object, cut: bool, saved: &Saved) -> Result<(), Why> {
        let mut sections: Vec<Link> = o.link("Profile").cloned().into_iter().collect();
        sections.extend(
            o.links("Sections")
                .iter()
                .filter(|l| !l.object.is_empty())
                .cloned(),
        );
        let mut picks = vec![];
        for s in &sections {
            let whole = Link {
                elements: vec![],
                ..s.clone()
            };
            let is_sketch = self
                .file
                .object(&s.object)
                .is_some_and(|x| x.kind == Kind::Sketch);
            picks.extend(self.section(if is_sketch { &whole } else { s })?.0);
        }
        if picks.len() < 2 {
            return Err(Why::reference("the sections"));
        }
        let call = ToolCall::of(&cad_tools::LOFT)
            .with_picks("profiles", picks)
            .with_switch("ruled", o.is_on("Ruled"))
            .with_switch("closed", o.is_on("Closed"));
        let call = self.onto(call, cut);
        self.first_that_fits(o, vec![call], saved)
    }

    fn sweep(&mut self, o: &Object, cut: bool, saved: &Saved) -> Result<(), Why> {
        let profile = match o.link("Profile") {
            Some(l) => l.clone(),
            None => match o.links("Sections") {
                [one] => one.clone(),
                _ => return Err(Why::setting("a sweep through several sections")),
            },
        };
        if o.has("Profile") && o.links("Sections").iter().any(|l| !l.object.is_empty()) {
            return Err(Why::setting("a sweep through several sections"));
        }
        let mode = o.whole("Mode").unwrap_or(1);
        let frenet = if o.has("Mode") {
            match mode {
                0 | 1 => mode == 1,
                _ => return Err(Why::setting("a sweep turned by something else")),
            }
        } else {
            o.is_on("Frenet")
        };
        let (profile, _) = self.section(&profile)?;
        let mut path = vec![];
        for l in o.links("Spine").to_vec() {
            if l.elements.iter().all(String::is_empty) {
                path.push(self.pick(&l)?);
            } else {
                for e in &l.elements {
                    path.push(self.pick(&Link {
                        elements: vec![e.clone()],
                        ..l.clone()
                    })?);
                }
            }
        }
        if path.is_empty() {
            return Err(Why::reference("the path"));
        }
        let calls = [frenet, !frenet]
            .map(|natural| {
                let call = ToolCall::of(&cad_tools::SWEEP)
                    .with_picks("profile", profile.clone())
                    .with_picks("path", path.clone())
                    .with_choice("twist", if natural { "natural" } else { "minimum" });
                self.onto(call, cut)
            })
            .to_vec();
        self.first_that_fits(o, calls, saved)
    }

    // ------------------------------------------------- whole bodies

    fn combine(
        &mut self,
        o: &Object,
        main: &[ObjectId],
        tools: &[ObjectId],
        how: &str,
        saved: &Saved,
    ) -> Result<(), Why> {
        let mut all: Solid = main.to_vec();
        all.extend(tools);
        self.now = all;
        // several bodies are one here where the file has a group of them
        let (one, rest) = match main {
            [] => return Err(Why::reference("the body to combine")),
            [one] => (*one, tools.to_vec()),
            [one, more @ ..] if how == "add" || tools.is_empty() => (*one, [more, tools].concat()),
            _ => return Err(Why::setting("a body of several pieces")),
        };
        if rest.is_empty() {
            return self.stands(o, saved);
        }
        let call = ToolCall::of(&cad_tools::COMBINE)
            .with_picks("main", self.whole(&[one]))
            .with_picks("bodies", self.whole(&rest))
            .with_choice("combine", how);
        self.first_that_fits(o, vec![call], saved)
    }

    fn mirrored_copy(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let at = o.vector("Base").unwrap_or([0.0; 3]);
        let normal = o.vector("Normal").unwrap_or([0.0, 0.0, 1.0]);
        let was = self.now.clone();
        let label = self.label(o);
        self.all_or_nothing(|run| {
            let plane = run.plane_through(at, normal)?;
            let call = ToolCall::of(&cad_tools::MIRROR)
                .with_choice("of", "bodies")
                .with_picks("bodies", run.whole(&was))
                .with_picks("plane", [plane])
                .with_switch("merge", false);
            run.call(label.as_deref(), call)?;
            // the image alone: what it was made from goes
            let call = ToolCall::of(&cad_tools::DELETE_BODY).with_picks("bodies", run.whole(&was));
            run.call(None, call)?;
            run.stands(o, saved)
        })
    }

    /// A plane through `at` square to `normal`: a standard one, else one put
    /// there.
    fn plane_through(&mut self, at: [f64; 3], normal: [f64; 3]) -> Result<PickRef, Why> {
        let size = normal.iter().map(|x| x * x).sum::<f64>().sqrt();
        if size <= NONE {
            return Err(Why::reference("a plane square to nothing"));
        }
        let n = normal.map(|x| x / size);
        for name in crate::doc::PLANES {
            if let Some((_, m)) = crate::features::standard_plane(name) {
                let along: f64 = (0..3).map(|i| m[i] * n[i]).sum();
                let off: f64 = (0..3).map(|i| m[i] * at[i]).sum();
                if along.abs() > 1.0 - 1e-12 && off.abs() < 1e-7 {
                    return Ok(PickRef::whole(ObjectName(name.into())));
                }
            }
        }
        let side = if n[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let y = cross(n, side);
        let l = y.iter().map(|x| x * x).sum::<f64>().sqrt();
        let y = y.map(|x| x / l);
        let plane = cad_features::Plane {
            origin: at,
            x_axis: cross(y, n),
            y_axis: y,
            normal: n,
        };
        Ok(PickRef::whole(self.fixed_plane(&plane)))
    }

    // ------------------------------------------------------ patterns

    fn pattern(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let file = self.file;
        let transforms: Vec<&Object> = if o.kind == Kind::MultiTransform {
            o.links("Transformations")
                .iter()
                .filter_map(|l| file.object(&l.object))
                .collect()
        } else {
            vec![o]
        };
        let whole = o.whole("TransformMode") == Some(1)
            || o.links("Originals").iter().all(|l| l.object.is_empty());
        let mut of: Vec<ObjectName> = vec![];
        if !whole {
            for l in o.links("Originals") {
                let made = self.features.get(&l.object).cloned().unwrap_or_default();
                let feature =
                    made.iter().rev().find(|id| {
                        self.d.model.doc.get(**id).is_some_and(|x| {
                            !matches!(x.data, Feature::Sketch(_) | Feature::Datum(_))
                        })
                    });
                let id = feature.ok_or_else(|| Why::reference(l.object.clone()))?;
                of.push(self.d.name_of(*id));
            }
        }
        if transforms.is_empty() {
            return self.fits(saved);
        }
        // each of them read a few ways, tried together
        let mut ways: Vec<Vec<ToolCall>> = vec![];
        for t in &transforms {
            ways.push(self.transform(t)?);
        }
        let label = self.label(o);
        let mut why = None;
        let most = ways.iter().map(Vec::len).max().unwrap_or(1);
        for k in 0..most {
            let tried = self.all_or_nothing(|run| {
                let mut of = of.clone();
                for (i, w) in ways.iter().enumerate() {
                    let last = i + 1 == ways.len();
                    let call = w[k.min(w.len() - 1)].clone();
                    let only = run.whole(&run.now);
                    let call = if whole {
                        call.with_choice("of", "bodies").with_picks("bodies", only)
                    } else {
                        call.with_choice("of", "features")
                            .with_picks("features", of.iter().cloned().map(PickRef::whole))
                            .with_picks("only", only)
                    };
                    let id = run.call(label.as_deref().filter(|_| last), call)?;
                    of.push(run.d.name_of(id));
                }
                run.together(saved)
            });
            match tried {
                Ok(()) => return Ok(()),
                Err(e) => why = why.or(Some(e)),
            }
        }
        // features that add and features that cut are copied apart here, in
        // their order
        if let ([one], [_, _, ..]) = (ways.as_slice(), of.as_slice()) {
            for way in one {
                let tried = self.all_or_nothing(|run| {
                    for (i, f) in of.iter().enumerate() {
                        let only = run.whole(&run.now);
                        let call = way
                            .clone()
                            .with_choice("of", "features")
                            .with_picks("features", [PickRef::whole(f.clone())])
                            .with_picks("only", only);
                        run.call(label.as_deref().filter(|_| i + 1 == of.len()), call)?;
                    }
                    run.together(saved)
                });
                if tried.is_ok() {
                    return Ok(());
                }
            }
        }
        Err(why.unwrap_or_else(|| Why::setting("a pattern of nothing")))
    }

    /// Copies of other solids, put at a place of their own, larger or smaller.
    fn copies(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let from = match o.links("Objects") {
            [one] => self.file.object(&one.object).map(|x| self.own(x)),
            _ => None,
        };
        let own = self.own(o);
        let scale = o.vector("Scale").unwrap_or([1.0; 3]);
        let sized = scale.iter().any(|s| (s - 1.0).abs() > 1e-9);
        let label = self.label(o);
        let mut why = None;
        // one is put there instead of where it was, several over it
        let instead = own.over(&from.unwrap_or(Placement::NONE).inverse());
        for place in [instead, own, Placement::NONE] {
            let tried = self.all_or_nothing(|run| {
                if sized {
                    let even = scale.iter().all(|s| (s - scale[0]).abs() < 1e-12);
                    let call = ToolCall::of(&cad_tools::SCALE)
                        .with_picks("bodies", run.whole(&run.now))
                        .with_choice("scale_about", "origin")
                        .with_switch("uniform", even);
                    let call = if even {
                        call.with_param("factor", scale[0])
                    } else {
                        call.with_param("x", scale[0])
                            .with_param("y", scale[1])
                            .with_param("z", scale[2])
                    };
                    run.call(label.as_deref(), call)?;
                }
                let now = run.now.clone();
                run.moved(&now, &place)?;
                run.together(saved)
            });
            match tried {
                Ok(()) => return Ok(()),
                Err(e) => why = why.or(Some(e)),
            }
        }
        Err(why.unwrap_or_else(|| Why::reference("what it copies")))
    }

    /// Solids in rows, or round an axis.
    fn array(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let count = |p: &str| o.whole(p).unwrap_or(1).clamp(1, 1000) as f64;
        let long = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
        let mut calls = vec![];
        match o.whole("ArrayType").unwrap_or(0) {
            0 => {
                for (n, by) in [
                    ("NumberX", "IntervalX"),
                    ("NumberY", "IntervalY"),
                    ("NumberZ", "IntervalZ"),
                ] {
                    let way = o.vector(by).unwrap_or([0.0; 3]);
                    if count(n) > 1.0 && long(way) > NONE {
                        let axis = self.axis([0.0; 3], way)?;
                        // an axis there already runs one way, whichever was asked
                        calls.push([1.0, -1.0].map(|turn| {
                            ToolCall::of(&cad_tools::LINEAR_PATTERN)
                                .with_picks("direction", [axis.clone()])
                                .with_param("spacing", turn * long(way))
                                .with_param("count", count(n))
                        }));
                    }
                }
            }
            1 => {
                let angle = o.number("Angle").unwrap_or(360.0);
                let way = o.vector("Axis").unwrap_or([0.0, 0.0, 1.0]);
                let axis = self.axis(o.vector("Center").unwrap_or([0.0; 3]), way)?;
                let n = count("NumberPolar");
                let round = (angle.abs() - 360.0).abs() < 1e-9;
                calls.push([1.0, -1.0].map(|turn| {
                    let call = ToolCall::of(&cad_tools::CIRCULAR_PATTERN)
                        .with_picks("axis", [axis.clone()])
                        .with_param("count", n);
                    if round {
                        call.with_param("angle", turn * angle)
                            .with_switch("equal", true)
                    } else {
                        call.with_param("angle", turn * angle / (n - 1.0).max(1.0))
                            .with_switch("equal", false)
                    }
                }));
            }
            _ => return Err(Why::setting("an array of circles")),
        }
        let label = self.label(o);
        let place = self.own(o);
        let mut why = None;
        // each of up to three directions one way or the other
        for ways in 0..1usize << calls.len() {
            let tried = self.all_or_nothing(|run| {
                for (i, c) in calls.iter().enumerate() {
                    let call = c[ways >> i & 1]
                        .clone()
                        .with_choice("of", "bodies")
                        .with_picks("bodies", run.whole(&run.now));
                    run.call(label.as_deref().filter(|_| i == 0), call)?;
                }
                let now = run.now.clone();
                run.moved(&now, &place)?;
                run.together(saved)
            });
            match tried {
                Ok(()) => return Ok(()),
                Err(e) => why = why.or(Some(e)),
            }
        }
        Err(why.unwrap_or_else(|| Why::setting("an array of nothing")))
    }

    /// Whether the bodies being worked on are the file's shape, as they are or
    /// joined into one.
    fn together(&mut self, saved: &Saved) -> Result<(), Why> {
        let why = match self.fits(saved) {
            Ok(()) => return Ok(()),
            Err(why) => why,
        };
        let Some((one, rest)) = self.now.split_first().filter(|(_, r)| !r.is_empty()) else {
            return Err(why);
        };
        let call = ToolCall::of(&cad_tools::COMBINE)
            .with_picks("main", self.whole(&[*one]))
            .with_picks("bodies", self.whole(rest))
            .with_choice("combine", "add");
        self.all_or_nothing(|run| {
            run.call(None, call)?;
            run.fits(saved)
        })
        .map_err(|e| {
            log::debug!("not joined into one: {}", e.detail);
            why
        })
    }

    /// One of a pattern's transformations as a call with nothing to copy yet,
    /// the likelier reading first.
    fn transform(&mut self, t: &Object) -> Result<Vec<ToolCall>, Why> {
        let count = t.whole("Occurrences").unwrap_or(2).clamp(1, 10_000) as f64;
        let way = if t.is_on("Reversed") { -1.0 } else { 1.0 };
        // 0: over all of it; 1: from one to the next
        let mode = t.whole("Mode").unwrap_or(0);
        match t.kind {
            Kind::Mirrored => {
                let link = t.link("MirrorPlane").cloned();
                let link = link.ok_or_else(|| Why::reference("the plane it mirrors in"))?;
                let plane = self.mirror_plane(&link)?;
                Ok(vec![
                    ToolCall::of(&cad_tools::MIRROR)
                        .with_picks("plane", [plane])
                        .with_switch("merge", true),
                ])
            }
            Kind::LinearPattern => {
                if t.whole("Occurrences2").is_some_and(|n| n > 1) {
                    return Err(Why::setting("a second direction"));
                }
                if t.links("Spacings").len() > 1 {
                    return Err(Why::setting("spacings of its own"));
                }
                let link = t.link("Direction").cloned();
                let link = link.ok_or_else(|| Why::reference("the way it goes"))?;
                let direction = self.direction(&link)?;
                let spacing = if mode == 1 {
                    t.number("Offset").unwrap_or(0.0)
                } else {
                    t.number("Length").unwrap_or(0.0) / (count - 1.0).max(1.0)
                };
                let call = |s: f64| {
                    ToolCall::of(&cad_tools::LINEAR_PATTERN)
                        .with_picks("direction", [direction.clone()])
                        .with_param("spacing", s)
                        .with_param("count", count)
                };
                Ok(vec![call(way * spacing), call(-way * spacing)])
            }
            Kind::PolarPattern => {
                let link = t.link("Axis").cloned();
                let link = link.ok_or_else(|| Why::reference("the axis it goes round"))?;
                let axis = self.pick(&link)?;
                let angle = t.number("Angle").unwrap_or(360.0);
                let round = (angle.abs() - 360.0).abs() < 1e-9;
                // all the way round, the last is one step short of the first
                let step = if mode == 1 {
                    t.number("Offset").unwrap_or(0.0)
                } else if round {
                    angle / count
                } else {
                    angle / (count - 1.0).max(1.0)
                };
                let call = |way: f64| {
                    let call = ToolCall::of(&cad_tools::CIRCULAR_PATTERN)
                        .with_picks("axis", [axis.clone()])
                        .with_param("count", count);
                    if round && mode != 1 {
                        call.with_param("angle", way * angle)
                            .with_switch("equal", true)
                    } else {
                        call.with_param("angle", way * step)
                            .with_switch("equal", false)
                    }
                };
                Ok(vec![call(way), call(-way)])
            }
            _ => Err(Why::kind(&t.type_name)),
        }
    }

    /// The way a pattern goes: an edge, an axis, or a flat face's normal.
    fn direction(&mut self, link: &Link) -> Result<PickRef, Why> {
        self.pick(link)
    }

    /// The plane a mirror is in: a plane, a flat face, or through a line of a
    /// sketch square to it.
    fn mirror_plane(&mut self, link: &Link) -> Result<PickRef, Why> {
        let file = self.file;
        let Some(o) = file.object(&link.object).filter(|o| o.kind == Kind::Sketch) else {
            return self.pick(link);
        };
        let p = self.own(o);
        let element = link.elements.first().map(String::as_str).unwrap_or("");
        let (at, along) = match element {
            "H_Axis" => ([0.0; 2], [1.0, 0.0]),
            "V_Axis" => ([0.0; 2], [0.0, 1.0]),
            "" | "N_Axis" => return self.plane_through(p.at, p.turned([0.0, 0.0, 1.0])),
            e => {
                let n = e.strip_prefix("Axis").and_then(|n| n.parse::<usize>().ok());
                let line = o
                    .curves("Geometry")
                    .iter()
                    .filter(|c| c.construction)
                    .filter_map(|c| match &c.shape {
                        cad_fcstd::sketch::Shape::Line(a, b) => Some((*a, *b)),
                        _ => None,
                    })
                    .nth(n.ok_or_else(|| Why::reference(e.to_owned()))?);
                let (a, b) = line.ok_or_else(|| Why::reference(e.to_owned()))?;
                (a, [b[0] - a[0], b[1] - a[1]])
            }
        };
        self.plane_through(
            p.place([at[0], at[1], 0.0]),
            p.turned([-along[1], along[0], 0.0]),
        )
    }

    // ------------------------------------------------------ solids

    /// A sketch drawn on `place` for a step the file has no sketch of.
    fn drawn(&mut self, place: &Placement, draw: Drawing) -> Result<PickRef, Why> {
        let want = super::sketch::plane_of(place);
        let id = self.draw(&want, None, draw.curves, draw.relations)?;
        Ok(PickRef::whole(self.d.name_of(id)))
    }

    /// A solid by its sizes: its section drawn with them, and extruded or
    /// turned. `cut` is said for a body's own; none is a body by itself.
    fn primitive(
        &mut self,
        o: &Object,
        shape: Primitive,
        cut: Option<bool>,
        saved: &Saved,
    ) -> Result<(), Why> {
        let place = self.own(o);
        let n = |p: &str| {
            o.number(p)
                .ok_or_else(|| Why::setting("a size the file does not say"))
        };
        let is = |p: &str, v: f64| o.number(p).is_none_or(|x| (x - v).abs() < 1e-9);
        enum Made {
            Tall(f64),
            Round(f64),
        }
        let (on, draw, made) = match shape {
            Primitive::Box => (
                place,
                Drawing::rectangle(n("Length")?, n("Width")?),
                Made::Tall(n("Height")?),
            ),
            Primitive::Cylinder
                if is("Angle", 360.0) && is("FirstAngle", 0.0) && is("SecondAngle", 0.0) =>
            {
                (
                    place,
                    Drawing::circle([0.0; 2], n("Radius")?),
                    Made::Tall(n("Height")?),
                )
            }
            Primitive::Prism if is("FirstAngle", 0.0) && is("SecondAngle", 0.0) => {
                let sides = o.whole("Polygon").unwrap_or(6).clamp(3, 1000) as usize;
                (
                    place,
                    Drawing::polygon(sides, n("Circumradius")?),
                    Made::Tall(n("Height")?),
                )
            }
            Primitive::Cone => {
                let (a, b, h) = (n("Radius1")?, n("Radius2")?, n("Height")?);
                (
                    upright(&place),
                    Drawing::cone(a, b, h),
                    Made::Round(n("Angle").unwrap_or(360.0)),
                )
            }
            Primitive::Sphere if is("Angle1", -90.0) && is("Angle2", 90.0) => (
                upright(&place),
                Drawing::half_disc(n("Radius")?),
                Made::Round(n("Angle3").unwrap_or(360.0)),
            ),
            Primitive::Torus if is("Angle1", -180.0) && is("Angle2", 180.0) => (
                upright(&place),
                Drawing::circle([n("Radius1")?, 0.0], n("Radius2")?),
                Made::Round(n("Angle3").unwrap_or(360.0)),
            ),
            // a slice of one: its half section turned part of the way
            Primitive::Cylinder if is("FirstAngle", 0.0) && is("SecondAngle", 0.0) => {
                let r = n("Radius")?;
                (
                    upright(&place),
                    Drawing::cone(r, r, n("Height")?),
                    Made::Round(n("Angle")?),
                )
            }
            _ => return Err(Why::setting("a solid of that shape")),
        };
        let label = self.label(o);
        self.all_or_nothing(|run| {
            let sketch = run.drawn(&on, draw)?;
            let axis = match made {
                Made::Round(_) => Some(run.axis(place.at, place.turned([0.0, 0.0, 1.0]))?),
                Made::Tall(_) => None,
            };
            let mut why = None;
            for way in [1.0, -1.0] {
                let call = match made {
                    Made::Tall(h) => ToolCall::of(&cad_tools::EXTRUDE)
                        .with_picks("profile", [sketch.clone()])
                        .with_choice("end", "blind")
                        .with_param("distance", way * h),
                    Made::Round(a) => ToolCall::of(&cad_tools::REVOLVE)
                        .with_picks("profile", [sketch.clone()])
                        .with_picks("axis", axis.clone())
                        .with_choice("end", "blind")
                        .with_param("angle", way * a),
                };
                let call = run.onto(call, cut.unwrap_or(false));
                let tried = run.all_or_nothing(|run| {
                    run.call(label.as_deref(), call)?;
                    run.fits(saved)
                });
                match tried {
                    Ok(()) => return Ok(()),
                    Err(e) => why = why.or(Some(e)),
                }
            }
            Err(why.unwrap_or_else(|| Why::setting("a solid of that shape")))
        })
    }

    /// An extrude that is a solid of its own.
    fn extrusion(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let (profile, place) = self.profile(o, "Base")?;
        let normal = place.turned([0.0, 0.0, 1.0]);
        let dir = o.vector("Dir").unwrap_or(normal);
        let size = dir.iter().map(|x| x * x).sum::<f64>().sqrt();
        let (mut fwd, back) = (
            o.number("LengthFwd").unwrap_or(0.0),
            o.number("LengthRev").unwrap_or(0.0),
        );
        // with no length said, its direction's own
        if fwd.abs() <= NONE && back.abs() <= NONE {
            fwd = size;
        }
        if size <= NONE {
            return Err(Why::reference("the way it goes"));
        }
        let cos: f64 = (0..3).map(|i| dir[i] * normal[i]).sum::<f64>() / size;
        let slanted = if cos.abs() < 1.0 - 1e-9 {
            Some(self.axis(place.at, dir)?)
        } else {
            None
        };
        let mut way = if cos < 0.0 { -1.0 } else { 1.0 };
        if o.is_on("Reversed") {
            way = -way;
        }
        let lean = o.number("TaperAngle").unwrap_or(0.0);
        let lean2 = o.number("TaperAngleRev").unwrap_or(0.0);
        let mut calls = vec![];
        for turn in [1.0, -1.0] {
            for out in [1.0, -1.0] {
                let way = way * turn;
                let mut call =
                    ToolCall::of(&cad_tools::EXTRUDE).with_picks("profile", profile.clone());
                if o.is_on("Symmetric") {
                    call = call
                        .with_choice("end", "mid_plane")
                        .with_param("distance", way * fwd);
                } else {
                    call = call
                        .with_choice("end", "blind")
                        .with_param("distance", way * fwd);
                    if back.abs() > NONE {
                        call = call
                            .with_switch("second", true)
                            .with_choice("end2", "blind")
                            .with_param("second", back);
                    }
                }
                if let Some(p) = &slanted {
                    call = call.with_picks("direction", [p.clone()]);
                }
                if lean.abs() > NONE {
                    call = call
                        .with_switch("draft", true)
                        .with_param("draft", lean.abs())
                        .with_switch("draft_outward", lean * out > 0.0);
                }
                if back.abs() > NONE && lean2.abs() > NONE {
                    call = call
                        .with_switch("draft2", true)
                        .with_param("draft2", lean2.abs())
                        .with_switch("draft2_outward", lean2 * out > 0.0);
                }
                let call = self.onto(call, false);
                if !calls.contains(&call) {
                    calls.push(call);
                }
            }
        }
        self.first_that_fits(o, calls, saved)
    }

    /// A revolve that is a solid of its own.
    fn revolved(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let (profile, _) = self.profile(o, "Source")?;
        let axis = self.axis(
            o.vector("Base").unwrap_or([0.0; 3]),
            o.vector("Axis").unwrap_or([0.0, 0.0, 1.0]),
        )?;
        let angle = o.number("Angle").unwrap_or(360.0);
        let end = if o.is_on("Symmetric") {
            "mid_plane"
        } else {
            "blind"
        };
        let calls = [1.0, -1.0]
            .map(|way| {
                let call = ToolCall::of(&cad_tools::REVOLVE)
                    .with_picks("profile", profile.clone())
                    .with_picks("axis", [axis.clone()])
                    .with_choice("end", end)
                    .with_param("angle", way * angle);
                self.onto(call, false)
            })
            .to_vec();
        self.first_that_fits(o, calls, saved)
    }

    // -------------------------------------------------------- holes

    /// A hole: ours, where the file's sizes are one of its own; else cut with
    /// circles as large as the file says, at the places its sketch has.
    fn hole(&mut self, o: &Object, saved: &Saved) -> Result<(), Why> {
        let file = self.file;
        let link = o
            .link("Profile")
            .cloned()
            .ok_or_else(|| Why::reference("no places"))?;
        let from = file
            .object(&link.object)
            .filter(|x| x.kind == Kind::Sketch)
            .ok_or_else(|| Why::setting("holes at a face's edges"))?;
        let id = self.sketch(from)?;
        let places = self.d.name_of(id);
        let through = o.whole("DepthType") == Some(1);
        let size = |p: &str| o.number(p).unwrap_or(0.0);
        let (wide, deep) = (size("Diameter"), size("Depth"));
        let cut = o.whole("HoleCutType").unwrap_or(0);
        let kinds: &[&str] = match cut {
            0 => &["simple", "tapped"],
            _ => &["counterbore", "countersink"],
        };
        let mut calls = vec![];
        for kind in kinds {
            for (screw, fit) in screws(kind, wide) {
                let call = ToolCall::of(&cad_tools::HOLE)
                    .with_picks("positions", [PickRef::whole(places.clone())])
                    .with_picks("only", self.whole(&self.now))
                    .with_choice("hole", kind)
                    .with_choice("size", &screw)
                    .with_choice("fit", fit);
                calls.push(if through {
                    call.with_choice("end", "through_all")
                } else {
                    call.with_choice("end", "blind").with_param("depth", deep)
                });
            }
        }
        let first = match self.first_that_fits(o, calls, saved) {
            Ok(()) => return Ok(()),
            Err(why) => why,
        };
        if o.is_on("ModelThread") {
            return Err(Why::setting("a thread cut into it"));
        }
        // circles at its places, and what is cut with them
        let ways = if o.is_on("Reversed") {
            [1.0, -1.0]
        } else {
            [-1.0, 1.0]
        };
        let label = self.label(o);
        for way in ways {
            let tried = self.all_or_nothing(|run| {
                let ring = run.ringed(from, id, wide)?;
                let call = ToolCall::of(&cad_tools::EXTRUDE).with_picks("profile", [ring]);
                let call = if through {
                    call.with_choice("end", "through_all")
                        .with_param("distance", way * 10.0)
                } else {
                    call.with_choice("end", "blind")
                        .with_param("distance", way * deep)
                };
                let call = run.onto(call, true);
                run.call(label.as_deref(), call)?;
                if cut != 0 {
                    let head = size("HoleCutDiameter");
                    let ring = run.ringed(from, id, head)?;
                    let call = ToolCall::of(&cad_tools::EXTRUDE)
                        .with_picks("profile", [ring])
                        .with_choice("end", "blind");
                    let call = if cut == 2 {
                        let lean = 0.5 * size("HoleCutCountersinkAngle");
                        let deep = 0.5 * (head - wide) / lean.to_radians().tan();
                        call.with_param("distance", way * deep)
                            .with_switch("draft", true)
                            .with_param("draft", lean)
                            .with_switch("draft_outward", false)
                    } else {
                        call.with_param("distance", way * size("HoleCutDepth"))
                    };
                    let call = run.onto(call, true);
                    run.call(None, call)?;
                }
                run.fits(saved)
            });
            if tried.is_ok() {
                return Ok(());
            }
        }
        // else one with a point at its end, or tapered: its half section
        // turned about each place
        if !through && self.drilled(o, from, saved).is_ok() {
            return Ok(());
        }
        Err(if first.detail == "nothing to try" {
            Why::setting("a hole's sizes, or the point at its end")
        } else {
            first
        })
    }

    /// A blind hole as its half section turned about the axis at each of its
    /// places: a point at its end, a taper and its head all in one.
    fn drilled(&mut self, o: &Object, from: &Object, saved: &Saved) -> Result<(), Why> {
        let size = |p: &str| o.number(p).unwrap_or(0.0);
        let (at, _) = hole_places(from);
        let (r, deep) = (size("Diameter") / 2.0, size("Depth"));
        // each place is a cut of its own
        if at.is_empty() || at.len() > 24 || r <= NONE || deep <= NONE {
            return Err(Why::setting("a hole's sizes, or the point at its end"));
        }
        // in by so much for each millimetre down
        let slope = match size("TaperedAngle") {
            a if o.is_on("Tapered") && a > 0.0 && a < 180.0 => 1.0 / a.to_radians().tan(),
            _ => 0.0,
        };
        let angled = o.whole("DrillPoint") == Some(1);
        let flat = ((180.0 - size("DrillPointAngle")) / 2.0).to_radians().tan();
        let label = self.label(o);
        let plane = self.own(from);
        // what the head's depth is of a countersink is not one thing in every
        // version
        for more in [size("HoleCutDepth"), 0.0] {
            let mut points = vec![[0.0, 0.0]];
            let head = size("HoleCutDiameter") / 2.0;
            match o.whole("HoleCutType").unwrap_or(0) {
                0 => points.push([r, 0.0]),
                1 => {
                    let down = size("HoleCutDepth");
                    points.extend([[head, 0.0], [head, -down], [r - slope * down, -down]]);
                }
                _ => {
                    let lean = (size("HoleCutCountersinkAngle") / 2.0).to_radians().tan();
                    // where the cone meets the wall
                    let to = more + (head - r + slope * more) / (lean - slope);
                    points.push([head, 0.0]);
                    if more > NONE {
                        points.push([head, -more]);
                    }
                    points.push([r - slope * to, -to]);
                }
            }
            let whole_depth = o.is_on("DrillForDepth") && angled;
            let shoulder = if whole_depth { deep - r * flat } else { deep };
            points.push([r - slope * deep, -shoulder]);
            points.push([
                0.0,
                if angled {
                    -shoulder - r * flat
                } else {
                    -shoulder
                },
            ]);
            if points.iter().flatten().any(|v| !v.is_finite()) || points.iter().any(|p| p[0] < 0.0)
            {
                continue;
            }
            for up in if o.is_on("Reversed") {
                [-1.0, 1.0]
            } else {
                [1.0, -1.0]
            } {
                let points: Vec<[f64; 2]> = points.iter().map(|p| [p[0], up * p[1]]).collect();
                let tried = self.all_or_nothing(|run| {
                    for (i, (_, c)) in at.iter().enumerate() {
                        let here = plane.over(&Placement {
                            at: [c[0], c[1], 0.0],
                            ..Placement::NONE
                        });
                        let sketch = run.drawn(&upright(&here), Drawing::section(&points))?;
                        let axis = run.axis(here.at, here.turned([0.0, 0.0, 1.0]))?;
                        let call = ToolCall::of(&cad_tools::REVOLVE)
                            .with_picks("profile", [sketch])
                            .with_picks("axis", [axis])
                            .with_choice("end", "blind")
                            .with_param("angle", 360.0);
                        let call = run.onto(call, true);
                        run.call(label.as_deref().filter(|_| i == 0), call)?;
                    }
                    run.fits(saved)
                });
                if tried.is_ok() {
                    return Ok(());
                }
            }
        }
        Err(Why::setting("a hole's sizes, or the point at its end"))
    }

    /// Circles `wide` across at the places sketch `from` (`id` here) has for
    /// holes, about the centres of what is drawn there and following them.
    fn ringed(&mut self, from: &Object, id: ObjectId, wide: f64) -> Result<PickRef, Why> {
        let (at, points) = hole_places(from);
        if at.is_empty() || wide <= NONE {
            return Err(Why::reference("the places of the holes"));
        }
        let on = self.d.name_of(id);
        let links: Vec<String> = at
            .iter()
            .map(|(i, _)| format!("{}{i}", if points { "Start" } else { "Geo" }))
            .collect();
        let place = self.own(from);
        let support = self.support(from);
        let made = self.rings(
            &super::sketch::plane_of(&place),
            support,
            &on,
            &links,
            &at,
            wide,
        )?;
        Ok(PickRef::whole(self.d.name_of(made)))
    }
}

/// The XZ plane of `place`, to draw a section on that is turned about its Z.
fn upright(place: &Placement) -> Placement {
    use std::f64::consts::FRAC_1_SQRT_2;
    place.over(&Placement {
        at: [0.0; 3],
        turn: [FRAC_1_SQRT_2, 0.0, 0.0, FRAC_1_SQRT_2],
    })
}

/// Where sketch `from` has holes, by the curve each is at: the centres of its
/// circles and arcs; or, with none, its points (`true`).
fn hole_places(from: &Object) -> (Vec<(usize, [f64; 2])>, bool) {
    use cad_fcstd::sketch::Shape as S;
    let middles = |points: bool| -> Vec<(usize, [f64; 2])> {
        from.curves("Geometry")
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.construction)
            .filter_map(|(i, c)| match &c.shape {
                S::Circle { centre, .. } | S::Arc { centre, .. } if !points => Some((i, *centre)),
                S::Point(at) if points => Some((i, *at)),
                _ => None,
            })
            .collect()
    };
    let round = middles(false);
    if round.is_empty() {
        (middles(true), true)
    } else {
        (round, false)
    }
}

/// The screws whose hole of `kind` is `wide` across, and its fit.
fn screws(kind: &str, wide: f64) -> Vec<(String, &'static str)> {
    use cad_features::{CLEARANCE, THREADS};
    let same = |a: f64| (a - wide).abs() < 1e-6;
    if kind == "tapped" {
        return THREADS
            .iter()
            .filter(|t| same(t.tap_drill))
            .map(|t| (format!("M{}", t.diameter), "normal"))
            .collect();
    }
    CLEARANCE
        .iter()
        .flat_map(|[screw, close, normal, loose]| {
            [(*close, "close"), (*normal, "normal"), (*loose, "loose")]
                .into_iter()
                .filter(|(w, _)| same(*w))
                .map(move |(_, fit)| (format!("M{screw}"), fit))
        })
        .collect()
}

/// An extrude's call with one of its ends.
fn ended(call: ToolCall, end: &End, way: f64, long: f64, second: bool) -> ToolCall {
    let [word, distance, offset, past, face] = if second {
        [
            "end2",
            "second",
            "second_offset",
            "offset_past2",
            "end2_face",
        ]
    } else {
        ["end", "distance", "offset", "offset_past", "end_face"]
    };
    let way = if second { 1.0 } else { way };
    let call = call.with_choice(word, end.word);
    let call = match end.word {
        "blind" => call.with_param(distance, way * end.length * long),
        "offset_from_surface" => call
            .with_param(offset, way * end.offset.abs())
            .with_switch(past, end.offset > 0.0),
        _ => call.with_param(distance, way * 10.0),
    };
    match &end.face {
        Some(f) => call.with_picks(face, [f.clone()]),
        None => call,
    }
}

/// A section drawn for a step the file has no sketch of, with its sizes.
struct Drawing {
    curves: Vec<Geometry>,
    relations: Vec<Constraint>,
}

fn at(curve: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: GeoId(curve),
        pos,
    }
}

const ORIGIN: GeoRef = GeoRef {
    geo: GeoId(-1),
    pos: PointPos::Start,
};

fn related(kind: K, first: GeoRef, second: Option<GeoRef>, value: Option<f64>) -> Constraint {
    Constraint {
        id: ConstraintId(0),
        kind,
        first,
        second,
        third: None,
        value,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    }
}

impl Drawing {
    /// Straight lines round `points`, each ending where the next starts.
    fn round(points: &[[f64; 2]]) -> Drawing {
        let n = points.len();
        let curves = (0..n)
            .map(|i| Geometry::Line {
                start: points[i],
                end: points[(i + 1) % n],
            })
            .collect();
        let relations = (0..n as i32)
            .map(|i| {
                let next = at((i + 1) % n as i32, PointPos::Start);
                related(K::Coincident, at(i, PointPos::End), Some(next), None)
            })
            .collect();
        Drawing { curves, relations }
    }

    fn with(mut self, more: impl IntoIterator<Item = Constraint>) -> Drawing {
        self.relations.extend(more);
        self
    }

    fn rectangle(length: f64, width: f64) -> Drawing {
        let whole = |i| at(i, PointPos::None);
        Drawing::round(&[[0.0, 0.0], [length, 0.0], [length, width], [0.0, width]]).with([
            related(K::Coincident, at(0, PointPos::Start), Some(ORIGIN), None),
            related(K::Horizontal, whole(0), None, None),
            related(K::Vertical, whole(1), None, None),
            related(K::Horizontal, whole(2), None, None),
            related(K::Vertical, whole(3), None, None),
            related(K::Distance, whole(0), None, Some(length)),
            related(K::Distance, whole(1), None, Some(width)),
        ])
    }

    fn circle(centre: [f64; 2], radius: f64) -> Drawing {
        let middle = at(0, PointPos::Mid);
        let mut relations = vec![related(
            K::Diameter,
            at(0, PointPos::None),
            None,
            Some(2.0 * radius),
        )];
        if centre == [0.0; 2] {
            relations.push(related(K::Coincident, middle, Some(ORIGIN), None));
        } else {
            let on = at(-1, PointPos::None);
            relations.push(related(K::PointOnCurve, middle, Some(on), None));
            relations.push(related(K::DistanceX, ORIGIN, Some(middle), Some(centre[0])));
        }
        Drawing {
            curves: vec![Geometry::Circle {
                center: centre,
                radius,
            }],
            relations,
        }
    }

    fn polygon(sides: usize, radius: f64) -> Drawing {
        let points: Vec<[f64; 2]> = (0..sides)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / sides as f64;
                [radius * t.cos(), radius * t.sin()]
            })
            .collect();
        Drawing::round(&points)
    }

    /// Half a cone's section, its axis along the sketch's Y.
    fn cone(bottom: f64, top: f64, height: f64) -> Drawing {
        let mut points = vec![[0.0, 0.0]];
        if bottom > NONE {
            points.push([bottom, 0.0]);
        }
        if top > NONE {
            points.push([top, height]);
        }
        points.push([0.0, height]);
        let last = points.len() as i32 - 1;
        let mut out = Drawing::round(&points).with([
            related(K::Coincident, at(0, PointPos::Start), Some(ORIGIN), None),
            related(K::Vertical, at(last, PointPos::None), None, None),
            related(K::Distance, at(last, PointPos::None), None, Some(height)),
        ]);
        if bottom > NONE {
            out = out.with([
                related(K::Horizontal, at(0, PointPos::None), None, None),
                related(K::Distance, at(0, PointPos::None), None, Some(bottom)),
            ]);
        }
        if top > NONE {
            let line = at(last - 1, PointPos::None);
            out = out.with([
                related(K::Horizontal, line, None, None),
                related(K::Distance, line, None, Some(top)),
            ]);
        }
        out
    }

    /// A section of straight lines from the origin back to it, its last along
    /// the sketch's Y; upright and level lines held so, and each distance from
    /// the axes that this leaves open a dimension.
    fn section(points: &[[f64; 2]]) -> Drawing {
        let n = points.len();
        let mut out = Drawing::round(points).with([related(
            K::Coincident,
            at(0, PointPos::Start),
            Some(ORIGIN),
            None,
        )]);
        let line = |i: usize| at(i as i32, PointPos::None);
        for i in 1..n {
            for axis in 0..2 {
                let v = points[i][axis];
                let kind = [K::Vertical, K::Horizontal][axis];
                if v == points[i - 1][axis] {
                    out = out.with([related(kind, line(i - 1), None, None)]);
                } else if i == n - 1 && v == 0.0 {
                    out = out.with([related(kind, line(i), None, None)]);
                } else {
                    let end = at(i as i32, PointPos::Start);
                    let (a, b) = if v < 0.0 {
                        (end, ORIGIN)
                    } else {
                        (ORIGIN, end)
                    };
                    let kind = [K::DistanceX, K::DistanceY][axis];
                    out = out.with([related(kind, a, Some(b), Some(v.abs()))]);
                }
            }
        }
        out
    }

    fn half_disc(radius: f64) -> Drawing {
        use std::f64::consts::FRAC_PI_2;
        let (arc, line) = (0, 1);
        Drawing {
            curves: vec![
                Geometry::Arc {
                    center: [0.0; 2],
                    radius,
                    start_angle: -FRAC_PI_2,
                    end_angle: FRAC_PI_2,
                },
                Geometry::Line {
                    start: [0.0, radius],
                    end: [0.0, -radius],
                },
            ],
            relations: vec![
                related(K::Coincident, at(arc, PointPos::Mid), Some(ORIGIN), None),
                related(
                    K::Coincident,
                    at(arc, PointPos::End),
                    Some(at(line, PointPos::Start)),
                    None,
                ),
                related(
                    K::Coincident,
                    at(line, PointPos::End),
                    Some(at(arc, PointPos::Start)),
                    None,
                ),
                related(
                    K::PointOnCurve,
                    at(arc, PointPos::Start),
                    Some(at(-2, PointPos::None)),
                    None,
                ),
                related(
                    K::PointOnCurve,
                    at(arc, PointPos::End),
                    Some(at(-2, PointPos::None)),
                    None,
                ),
                related(K::Radius, at(arc, PointPos::None), None, Some(radius)),
            ],
        }
    }
}
