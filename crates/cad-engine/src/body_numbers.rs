//! Each solid body's part number and description: the
//! part's rule (`property.set_body_rule`), a body's own rule or one
//! configuration's text for it (`configuration.set_body`), and what each
//! comes to in the part's state and the Configuration table. What a rule
//! reads and the order the three are read in are the model's
//! (`cad_model::BodyNumbers`); here, which bodies, and what `{{body}}`
//! is for each. Nothing here builds.

use crate::doc::Doc;
use crate::part::Upto;
use crate::variables::in_step;
use crate::{Answer, Engine, refuse};
use cad_core::ids::{ConfigurationId, ObjectName};
use cad_core::properties::{BodyField, BodyNumber, BodyRole};
use cad_features::{Body, Feature, maker_of};
use cad_model::{NamedBody, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::methods::configuration as pc;
use cad_protocol::methods::property as pp;
use cad_words::engine::body_numbers as words;
use std::collections::BTreeMap;

fn is_solid(b: &Body) -> bool {
    b.shape.topology.solids > 0
}

/// Whether the feature that made body `id` made it as a copy of another:
/// a pattern's copy or a Move/Copy's, the same part as the body it copied.
/// A Mirror's image and a piece cut off are bodies of their own.
fn is_copy(doc: &cad_model::Document<Feature>, id: ObjectId) -> bool {
    if id.0 & cad_features::MADE == 0 {
        return false;
    }
    matches!(
        doc.get(maker_of(id)).map(|o| &o.data),
        Some(Feature::LinearPattern(_) | Feature::CircularPattern(_))
            | Some(Feature::MoveBodies(cad_features::MoveBodies {
                copy: true,
                ..
            }))
    )
}

/// What `{{body}}` is for `b`: its name; for a copy with no name the user
/// gave it, the name of the body it copied, through every copy of a copy,
/// so a pattern's shelves share the first shelf's number.
pub(crate) fn body_name(d: &Doc, b: &Body) -> String {
    let doc = &d.model.doc;
    let at_bar = d.bodies(Upto::Bar);
    let mut at = b;
    // a copy of a copy of ...: a few deep at most, never round
    for _ in 0..16 {
        if crate::bodies::record(doc, at.id).label.is_some() || !is_copy(doc, at.id) {
            break;
        }
        let Some(from) = at
            .from
            .or_else(|| crate::bodies::from_of(doc, &d.results.built, at.id))
        else {
            break;
        };
        match at_bar.get(from) {
            Some(source) => at = source,
            // the body it copied is not in the part now (joined, deleted)
            None => return crate::bodies::label_of(d, from),
        }
    }
    crate::bodies::label(d, at)
}

/// The solid bodies at the bar, each as its numbering reads it, when the
/// part has two or more of them: a part of one body is that one part.
/// What `body` of the bodies `at_bar` is: as the part
/// says, but a piece where the part has one solid body (it is the part),
/// and never its own part where it is a surface.
pub(crate) fn role_of<'a>(
    d: &Doc,
    at_bar: impl IntoIterator<Item = &'a Body>,
    body: &Body,
) -> BodyRole {
    let role = d.model.doc.variables().body_role(body.id);
    let own_able = is_solid(body) && at_bar.into_iter().filter(|b| is_solid(b)).nth(1).is_some();
    match role {
        BodyRole::Own if !own_able => BodyRole::Part,
        r => r,
    }
}

/// A body of the configuration showing is its own part.
pub(crate) fn own_part(d: &Doc, id: ObjectId) -> bool {
    d.model.doc.variables().body_role(id) == BodyRole::Own
}

/// A modelling helper: left out of what the part goes to.
pub(crate) fn helper(d: &Doc, id: ObjectId) -> bool {
    d.model.doc.variables().body_role(id) == BodyRole::Helper
}

/// The bodies numbered: the solids of a part of several that are their own
/// part (every solid before).
fn named(d: &Doc) -> Vec<NamedBody> {
    let at_bar = d.bodies(Upto::Bar);
    let solids: Vec<&Body> = at_bar.iter().filter(|b| is_solid(b)).collect();
    if solids.len() < 2 {
        return vec![];
    }
    solids
        .into_iter()
        .filter(|b| own_part(d, b.id))
        .map(|b| NamedBody {
            id: b.id,
            name: body_name(d, b),
        })
        .collect()
}

/// Each solid body's number and description in the configuration showing,
/// for the part's state.
pub(crate) fn listing(d: &Doc) -> Vec<BodyNumber> {
    let bodies = named(d);
    if bodies.is_empty() {
        return vec![];
    }
    let vars = d.model.doc.variables();
    let mut names = vars.body_names(None, &d.label);
    bodies
        .iter()
        .map(|b| BodyNumber {
            body: crate::part::body_id_name(&d.model.doc, b.id),
            part_number: vars.body_text(&mut names, b, BodyField::PartNumber),
            description: vars.body_text(&mut names, b, BodyField::Description),
        })
        .collect()
}

/// The part's rule, for the part's state: none where it has one solid body
/// or fewer, so the Properties panel shows no Bodies section.
pub(crate) fn rule(d: &Doc) -> Option<[String; 2]> {
    // where a body is its own part
    (!named(d).is_empty()).then(|| {
        let r = &d.model.doc.variables().bodies;
        [
            r.rule(BodyField::PartNumber).to_owned(),
            r.rule(BodyField::Description).to_owned(),
        ]
    })
}

/// The solid bodies configuration `id` has, as it was last built: what the
/// table says a configuration lacks. None: not known (never built, or out
/// of date and not kept).
fn bodies_in(d: &Doc, id: ConfigurationId) -> Option<Vec<ObjectId>> {
    if d.model.configurations().showing == id {
        return Some(
            d.bodies(Upto::Bar)
                .iter()
                .filter(|b| is_solid(b))
                .map(|b| b.id)
                .collect(),
        );
    }
    if crate::configurations::status(d, id) == cad_core::document::ConfigurationStatus::OutOfDate {
        return None;
    }
    match &d.built.get(&id)?.stored {
        crate::configurations::Stored::Here(built) => {
            let doc = d.model.configuration_fresh(Some(id))?;
            let b = crate::part::fold(&doc, built, Upto::Bar);
            Some(b.iter().filter(|b| is_solid(b)).map(|b| b.id).collect())
        }
        crate::configurations::Stored::File { bodies, .. } => Some(
            bodies
                .iter()
                .filter(|b| b.kind != "surface")
                .map(|b| ObjectId(b.id))
                .collect(),
        ),
        crate::configurations::Stored::None => None,
    }
}

/// Every body with a text of its own somewhere: its own rule or one
/// configuration's; none whose feature was deleted before that forgot it.
fn said_of(d: &Doc) -> Vec<ObjectId> {
    let vars = d.model.doc.variables();
    let mut out: Vec<ObjectId> = vars.bodies.own.keys().copied().collect();
    for c in &vars.configurations.list {
        out.extend(c.bodies.keys().copied());
    }
    out.sort();
    out.dedup();
    out.retain(|b| !crate::bodies::maker_gone(&d.model.doc, *b));
    out
}

/// The table's rows: each solid body of the configuration showing, then
/// one another configuration has or one with a text of its own, a row per
/// field; a cell per configuration in `ids`.
pub(crate) fn rows(d: &Doc, ids: &[ConfigurationId]) -> Vec<pc::BodyRow> {
    let mut bodies = named(d);
    let doc = &d.model.doc;
    let had: Vec<Option<Vec<ObjectId>>> = ids.iter().map(|id| bodies_in(d, *id)).collect();
    if bodies.is_empty() && said_of(d).is_empty() {
        return vec![];
    }
    let mut more: Vec<ObjectId> = said_of(d);
    for h in had.iter().flatten() {
        more.extend(h.iter().copied());
    }
    for id in more {
        // only a body that is its own part has a number
        if bodies.iter().any(|b| b.id == id) || !own_part(d, id) {
            continue;
        }
        // a body the configuration showing lacks (its feature left out
        // here): called as its maker or the user names it
        bodies.push(NamedBody {
            id,
            name: crate::bodies::label_of(d, id),
        });
    }
    let vars = doc.variables();
    let mut names: Vec<_> = ids
        .iter()
        .map(|id| vars.body_names(Some(*id), &d.label))
        .collect();
    let mut out = vec![];
    for b in &bodies {
        for field in BodyField::ALL {
            out.push(pc::BodyRow {
                body: crate::part::body_id_name(doc, b.id),
                label: b.name.clone(),
                field,
                all: vars
                    .bodies
                    .own
                    .get(&b.id)
                    .and_then(|t| t.get(field))
                    .map(str::to_owned),
                rule: vars.bodies.rule(field).to_owned(),
                cells: names
                    .iter_mut()
                    .map(|n| vars.body_text(n, b, field))
                    .collect(),
                absent: had
                    .iter()
                    .map(|h| h.as_ref().is_some_and(|h| !h.contains(&b.id)))
                    .collect(),
            });
        }
    }
    out
}

/// The body whose lasting id is named `name`: one at the bar, one another
/// configuration has, or one with a text of its own.
fn body_named(d: &Doc, name: &ObjectName) -> Result<ObjectId, RpcError> {
    let doc = &d.model.doc;
    let mut ids: Vec<ObjectId> = d.bodies(Upto::Bar).iter().map(|b| b.id).collect();
    ids.extend(said_of(d));
    let all = d.model.configurations();
    for c in &all.list {
        if let Some(b) = bodies_in(d, c.id) {
            ids.extend(b);
        }
    }
    ids.into_iter()
        .find(|id| &crate::part::body_id_name(doc, *id) == name)
        .ok_or_else(|| refuse(words::THAT_BODY_IS_NO_LONGER_IN))
}

/// `property.set_body_rule`.
pub fn set_rule(e: &mut Engine, p: pp::SetBodyRuleParams) -> Answer {
    in_step(e, p.doc, "Edit Body Rule", |d, _| {
        d.model.set_body_rule(p.field, &p.text);
        Ok(())
    })
}

/// `property.set_body_role`: every body named must be the
/// part's, and only a solid of a part of several is its own part.
pub fn set_role(e: &mut Engine, p: pp::SetBodyRoleParams) -> Answer {
    let d = e.doc(p.doc)?;
    if d.assembly.is_some() {
        return Err(refuse(words::ONLY_A_PARTS_BODIES_CAN_BE));
    }
    let mut ids = vec![];
    for name in &p.bodies {
        ids.push(body_named(d, name)?);
    }
    if ids.is_empty() {
        return Err(refuse(words::WHICH_BODIES));
    }
    if p.role == BodyRole::Own {
        let at_bar = d.bodies(Upto::Bar);
        if at_bar.iter().filter(|b| is_solid(b)).count() < 2 {
            return Err(refuse(words::THE_PART_HAS_ONE_SOLID_BODY));
        }
        if let Some(b) = at_bar.iter().find(|b| ids.contains(&b.id) && !is_solid(b)) {
            return Err(refuse(words::body_is_a_surface_body_only(
                crate::bodies::label(d, b),
            )));
        }
    }
    let step = match p.role {
        BodyRole::Part => "Make Body Part of This Part",
        BodyRole::Own => "Make Body Its Own Part",
        BodyRole::Helper => "Make Body a Modelling Helper",
    };
    in_step(e, p.doc, step, |d, _| {
        d.model.set_body_role(&ids, p.role);
        Ok(())
    })
}

/// `configuration.set_body`.
pub fn set_body(e: &mut Engine, p: pc::SetBodyParams) -> Answer {
    let body = body_named(e.doc(p.doc)?, &p.body)?;
    in_step(e, p.doc, "Edit Body Number", |d, _| {
        d.model
            .set_body_text(p.id, body, p.field, &p.text)
            .map_err(|e| refuse(e.0))
    })
}

/// Each solid body's number and description in configuration `id`, by its
/// lasting id: what a file's manifest and an assembly using the part read. Empty for a part of one solid body.
#[allow(dead_code)]
pub(crate) fn numbers_in(
    d: &Doc,
    id: Option<ConfigurationId>,
) -> BTreeMap<ObjectName, [String; 2]> {
    let vars = d.model.doc.variables();
    let mut names = vars.body_names(id, &d.label);
    named(d)
        .iter()
        .map(|b| {
            (
                crate::part::body_id_name(&d.model.doc, b.id),
                [
                    vars.body_text(&mut names, b, BodyField::PartNumber).shown,
                    vars.body_text(&mut names, b, BodyField::Description).shown,
                ],
            )
        })
        .collect()
}

/// [`numbers_in`] by the body's name as text: what a file keeps and an
/// assembly reads.
pub(crate) fn numbers_as(d: &Doc, id: Option<ConfigurationId>) -> cad_files::BodyNumbers {
    if d.assembly.is_some() {
        return Default::default();
    }
    numbers_in(d, id)
        .into_iter()
        .map(|(k, v)| (k.0, v))
        .collect()
}

// The checks: one number on bodies of different shapes
// is a clash; one body of one shape under several numbers could be one part.

/// What a solid is wherever it sits: two that one can
/// be moved onto (turned and shifted, never mirrored) have the same key. Its
/// volume, area and counts; its moments of inertia about its principal axes;
/// and which hand it is, from its third moments along those axes (0 where
/// they do not say: a body with a plane of symmetry, or two equal moments).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShapeKey {
    volume: f64,
    area: f64,
    counts: [u32; 3],
    moments: [f64; 3],
    hand: i8,
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1e-9)
}

impl ShapeKey {
    /// The same shape: every measure alike within what a copy's arithmetic
    /// leaves, and of the same hand where both say one.
    fn same(&self, o: &ShapeKey) -> bool {
        let big = self.moments[2].max(o.moments[2]).max(1e-9);
        self.counts == o.counts
            && close(self.volume, o.volume, 1e-5)
            && close(self.area, o.area, 1e-5)
            && (0..3).all(|i| (self.moments[i] - o.moments[i]).abs() <= 1e-4 * big)
            && (self.hand == 0 || o.hand == 0 || self.hand == o.hand)
    }
}

/// The eigenvalues of symmetric `m`, smallest first, and their unit
/// vectors as columns (Jacobi's rotations).
fn eigen(mut m: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let (mut p, mut q, mut big) = (0, 1, 0.0);
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            if m[i][j].abs() > big {
                (p, q, big) = (i, j, m[i][j].abs());
            }
        }
        let scale = m[0][0].abs() + m[1][1].abs() + m[2][2].abs();
        if big <= 1e-15 * scale.max(1e-300) {
            break;
        }
        let theta = (m[q][q] - m[p][p]) / (2.0 * m[p][q]);
        let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
        let t = if theta == 0.0 { 1.0 } else { t };
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        for row in &mut m {
            let (mkp, mkq) = (row[p], row[q]);
            row[p] = c * mkp - s * mkq;
            row[q] = s * mkp + c * mkq;
        }
        let (mp, mq) = (m[p], m[q]);
        m[p] = std::array::from_fn(|k| c * mp[k] - s * mq[k]);
        m[q] = std::array::from_fn(|k| s * mp[k] + c * mq[k]);
        for row in &mut v {
            let (vp, vq) = (row[p], row[q]);
            row[p] = c * vp - s * vq;
            row[q] = s * vp + c * vq;
        }
    }
    let mut order = [0usize, 1, 2];
    order.sort_by(|a, b| m[*a][*a].total_cmp(&m[*b][*b]));
    let values = order.map(|i| m[i][i]);
    let mut vectors = [[0.0; 3]; 3];
    for (col, &i) in order.iter().enumerate() {
        for row in 0..3 {
            vectors[row][col] = v[row][i];
        }
    }
    (values, vectors)
}

/// Which hand `shape` is, from its oriented mesh: its third moments along
/// its principal axes (`axes`' columns) fix each axis's sense, and the
/// frame they make is then right- or left-handed. 0 where an axis's third
/// moment is too small to fix it (a plane of symmetry across it).
fn hand_of(shape: &cad_occt::Shape, centre: [f64; 3], axes: [[f64; 3]; 3], size: f64) -> i8 {
    let Ok(mesh) = cad_occt::sections::mesh(shape, (size * 2e-3).max(1e-3)) else {
        return 0;
    };
    let along = |p: [f64; 3]| -> [f64; 3] {
        let d = [p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]];
        [0, 1, 2].map(|k| d[0] * axes[0][k] + d[1] * axes[1][k] + d[2] * axes[2][k])
    };
    let nodes: Vec<[f64; 3]> = mesh.nodes.iter().map(|p| along(*p)).collect();
    // each triangle's tetrahedron from the centre: its signed volume, and
    // the integral of x³ over it (V/20 of the complete cubic of its corners)
    let (mut volume, mut second, mut third) = (0.0, [0.0; 3], [0.0; 3]);
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| nodes[i as usize]);
        let v = (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0;
        volume += v;
        for k in 0..3 {
            let (x, y, z) = (a[k], b[k], c[k]);
            second[k] += v / 10.0 * (x * x + y * y + z * z + x * y + y * z + z * x);
            third[k] += v / 20.0
                * (x * x * x
                    + y * y * y
                    + z * z * z
                    + x * x * (y + z)
                    + y * y * (x + z)
                    + z * z * (x + y)
                    + x * y * z);
        }
    }
    if volume.abs() < 1e-12 {
        return 0;
    }
    let mut sense = [0.0; 3];
    for k in 0..3 {
        let sigma = (second[k] / volume).abs().sqrt().max(1e-12);
        let skew = third[k] / (volume * sigma.powi(3));
        if skew.abs() < 0.02 {
            return 0;
        }
        sense[k] = skew.signum();
    }
    let col = |k: usize| {
        [
            axes[0][k] * sense[k],
            axes[1][k] * sense[k],
            axes[2][k] * sense[k],
        ]
    };
    let (x, y, z) = (col(0), col(1), col(2));
    let det = x[0] * (y[1] * z[2] - y[2] * z[1]) - x[1] * (y[0] * z[2] - y[2] * z[0])
        + x[2] * (y[0] * z[1] - y[1] * z[0]);
    if det > 0.0 { 1 } else { -1 }
}

/// `shape`'s key; none where it cannot be weighed.
fn key_of(shape: &cad_topo::NamedShape) -> Option<ShapeKey> {
    use cad_occt::Kind;
    let s = &shape.shape;
    let m = s.mass_properties().ok()?;
    let i = m.inertia;
    let (moments, axes) = eigen([[i[0], i[1], i[2]], [i[3], i[4], i[5]], [i[6], i[7], i[8]]]);
    let size = (0..3).map(|k| m.high[k] - m.low[k]).fold(0.0_f64, f64::max);
    // two moments alike leave their axes anywhere in a plane: no hand
    let big = moments[2].abs().max(1e-12);
    let distinct = (moments[1] - moments[0]).abs() > 1e-4 * big
        && (moments[2] - moments[1]).abs() > 1e-4 * big;
    let hand = if distinct {
        hand_of(s, m.centre, axes, size)
    } else {
        0
    };
    Some(ShapeKey {
        volume: m.volume,
        area: m.area,
        counts: [
            s.count(Kind::Face),
            s.count(Kind::Edge),
            s.count(Kind::Vertex),
        ],
        moments,
        hand,
    })
}

type Faces = std::sync::Arc<Vec<cad_topo::Element>>;

/// Each shape's key, by the faces it has (a shape rebuilt has new ones),
/// kept while the shape is; and the checks as the document last stood.
#[derive(Default)]
pub(crate) struct Cache(std::sync::Mutex<CacheInner>);

#[derive(Default)]
struct CacheInner {
    keys: std::collections::HashMap<usize, (Faces, Option<ShapeKey>)>,
    /// The keys of bodies a file keeps of a configuration not read
    /// ([`Weigh::kept_key`]), each read once.
    kept: std::collections::HashMap<String, Option<ShapeKey>>,
    /// The kept configurations whose file could not be read for them
    /// ([`Weigh::group`]): moved, or saved since by another program.
    unread: std::collections::HashSet<String>,
    checks: Option<(u64, Option<cad_core::properties::BodyChecks>)>,
}

/// What a body checked is weighed by, where its shape must be weighed: its
/// shape, or its entry among the bodies a file keeps of a configuration that
/// was not read since it opened.
enum Weigh {
    Shape(cad_topo::NamedShape),
    Kept {
        path: std::path::PathBuf,
        stamp: String,
        configuration: u64,
        bodies: std::sync::Arc<Vec<cad_files::BodyEntry>>,
        at: usize,
    },
    Nothing,
}

impl Weigh {
    /// A kept body's configuration as the cache names it: its file's save
    /// and the configuration.
    fn group(&self) -> String {
        match self {
            Weigh::Kept {
                path,
                stamp,
                configuration,
                ..
            } => format!("{}|{stamp}|{configuration}", path.display()),
            _ => String::new(),
        }
    }

    /// A kept body's key in the cache: its configuration's and its name
    /// there.
    fn kept_key(&self) -> String {
        match self {
            Weigh::Kept { bodies, at, .. } => format!("{}|{}", self.group(), bodies[*at].name),
            _ => String::new(),
        }
    }
}

impl CacheInner {
    /// The keys of the kept bodies `kept` names that are not kept yet, read
    /// from their files, a configuration's together; where its file cannot
    /// be read the configuration is unread, and its bodies weigh nothing.
    fn fill_kept(&mut self, kept: &[&Weigh], pool: Option<&rayon::ThreadPool>) {
        use rayon::prelude::*;
        let mut by_configuration: BTreeMap<String, Vec<&Weigh>> = BTreeMap::new();
        for w in kept {
            if matches!(w, Weigh::Kept { .. }) && !self.kept.contains_key(&w.kept_key()) {
                let group = by_configuration.entry(w.group()).or_default();
                if !group.iter().any(|x| x.kept_key() == w.kept_key()) {
                    group.push(*w);
                }
            }
        }
        for (name, group) in by_configuration {
            let Some(Weigh::Kept {
                path,
                stamp,
                configuration,
                ..
            }) = group.first()
            else {
                continue;
            };
            let entries: Vec<&cad_files::BodyEntry> = group
                .iter()
                .filter_map(|w| match w {
                    Weigh::Kept { bodies, at, .. } => Some(&bodies[*at]),
                    _ => None,
                })
                .collect();
            let keys: Vec<Option<ShapeKey>> =
                match crate::published::kept_shapes(path, *configuration, stamp, &entries) {
                    Ok(shapes) => {
                        let go = || shapes.par_iter().map(key_of).collect::<Vec<_>>();
                        match pool {
                            Some(pool) => pool.install(go),
                            None => go(),
                        }
                    }
                    Err(_) => {
                        self.unread.insert(name);
                        vec![None; group.len()]
                    }
                };
            for (w, k) in group.iter().zip(keys) {
                self.kept.insert(w.kept_key(), k);
            }
        }
    }

    fn key(&mut self, shape: &cad_topo::NamedShape) -> Option<ShapeKey> {
        let at = std::sync::Arc::as_ptr(&shape.faces) as usize;
        if let Some((_, k)) = self.keys.get(&at) {
            return *k;
        }
        let k = key_of(shape);
        self.keys.insert(at, (shape.faces.clone(), k));
        k
    }

    /// The keys of `shapes` not kept yet, worked out side by side on `pool`
    /// (the document's, else rayon's own). Each key is the shape's own: its
    /// mass properties and a mesh of a copy of it, the same values on any
    /// thread. A body of few faces keeps few of the mesher's threads busy,
    /// so one key after another left most cores waiting: the temple's
    /// Wreath, 25 leaves of 4 faces each, took 9 of its rebuild's 10 s here.
    fn fill(&mut self, shapes: &[&cad_topo::NamedShape], pool: Option<&rayon::ThreadPool>) {
        use rayon::prelude::*;
        let mut asked = std::collections::HashSet::new();
        let todo: Vec<&cad_topo::NamedShape> = shapes
            .iter()
            .copied()
            .filter(|s| {
                let at = std::sync::Arc::as_ptr(&s.faces) as usize;
                !self.keys.contains_key(&at) && asked.insert(at)
            })
            .collect();
        if todo.len() < 2 {
            return;
        }
        let go = || todo.par_iter().map(|s| key_of(s)).collect::<Vec<_>>();
        let made = match pool {
            Some(pool) => pool.install(go),
            None => go(),
        };
        for (s, k) in todo.into_iter().zip(made) {
            let at = std::sync::Arc::as_ptr(&s.faces) as usize;
            self.keys.insert(at, (s.faces.clone(), k));
        }
    }
}

/// What the document stands as for the checks: its version, its variables,
/// the bodies at the bar and what each configuration was built from.
fn stamp(d: &Doc) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    d.model.doc.version().hash(&mut h);
    (std::ptr::from_ref(d.model.doc.variables()) as usize).hash(&mut h);
    for b in d.bodies(Upto::Bar).iter() {
        (std::sync::Arc::as_ptr(&b.shape.faces) as usize).hash(&mut h);
    }
    for (id, k) in &d.built {
        id.0.hash(&mut h);
        k.fingerprint.hash(&mut h);
    }
    h.finish()
}

/// The checks of the part's body numbers over every configuration built as
/// it now is; none for a part of one solid body. Kept
/// until the document changes, each shape's key until the shape goes.
/// [`checks`] as the document's state tells them. A part whose file keeps
/// none (saved before they were kept, `Doc::checks_unkept`) has the first
/// worked out as it was saved kept beside that save's results
/// (`results_cache::keep_checks`): an assembly reading the file then has
/// them, and an Add to Imbrex opens the part once, not at every Add.
pub(crate) fn checks_told(d: &Doc) -> Option<cad_core::properties::BodyChecks> {
    use std::sync::atomic::Ordering::Relaxed;
    let found = checks(d);
    if d.checks_unkept.load(Relaxed) && !d.modified && d.due.is_none() {
        d.checks_unkept.store(false, Relaxed);
        if let (Some(dir), Some(stamp)) = (
            cad_model::Options::from_env().results_cache,
            d.stamp.as_deref(),
        ) {
            crate::results_cache::keep_checks(
                &dir,
                &d.uid,
                stamp,
                &found.clone().unwrap_or_default(),
            );
        }
    }
    found
}

pub(crate) fn checks(d: &Doc) -> Option<cad_core::properties::BodyChecks> {
    let showing = named(d);
    if showing.is_empty() {
        return None;
    }
    let mut cache = d.body_keys.0.lock().unwrap_or_else(|e| e.into_inner());
    let stamp = stamp(d);
    if let Some((s, c)) = &cache.checks
        && *s == stamp
    {
        return c.clone();
    }
    // the keys of shapes no longer anywhere go
    cache
        .keys
        .retain(|_, (faces, _)| std::sync::Arc::strong_count(faces) > 1);
    let doc = &d.model.doc;
    let vars = doc.variables();
    let all = d.model.configurations();
    // (body, configuration, number, what it is weighed by) of each solid
    // body checked
    let mut seen: Vec<(ObjectId, Option<ConfigurationId>, String, Weigh)> = vec![];
    let mut unchecked = vec![];
    let at_bar = d.bodies(Upto::Bar);
    let mut names = vars.body_names(None, &d.label);
    let here = all.many().then_some(all.showing);
    // a configuration made to show something (the boat's Cutaway, a cut and
    // bodies deleted) is no product: its bodies are not held to the others'
    // numbers
    let display = |id: ConfigurationId| all.get(id).is_some_and(|c| c.display_only);
    let showing_counts = !(all.many() && display(all.showing));
    for b in showing.iter().filter(|_| showing_counts) {
        let shape = at_bar
            .get(b.id)
            .map_or(Weigh::Nothing, |body| Weigh::Shape(body.shape.clone()));
        let number = vars.body_text(&mut names, b, BodyField::PartNumber).shown;
        seen.push((b.id, here, number, shape));
    }
    // called as in the configuration showing, where it is there
    let name_of = |id: ObjectId| {
        showing
            .iter()
            .find(|n| n.id == id)
            .map_or_else(|| crate::bodies::label_of(d, id), |n| n.name.clone())
    };
    for c in all
        .list
        .iter()
        .filter(|c| c.id != all.showing && !c.display_only)
    {
        if crate::configurations::status(d, c.id)
            == cad_core::document::ConfigurationStatus::OutOfDate
        {
            unchecked.push(c.id);
            continue;
        }
        let mut names = vars.body_names(Some(c.id), &d.label);
        match d.built.get(&c.id).map(|k| &k.stored) {
            Some(crate::configurations::Stored::Here(built)) => {
                let Some(there) = d.model.configuration_fresh(Some(c.id)) else {
                    unchecked.push(c.id);
                    continue;
                };
                let bodies = crate::part::fold(&there, built, Upto::Bar);
                for body in bodies.iter().filter(|b| is_solid(b) && own_part(d, b.id)) {
                    let nb = NamedBody {
                        id: body.id,
                        name: name_of(body.id),
                    };
                    let number = vars.body_text(&mut names, &nb, BodyField::PartNumber).shown;
                    seen.push((
                        body.id,
                        Some(c.id),
                        number,
                        Weigh::Shape(body.shape.clone()),
                    ));
                }
            }
            // kept in the file built as the part now is, not read since it was
            // opened: its bodies as the manifest lists them,
            // a shape read only where it is weighed
            Some(crate::configurations::Stored::File {
                path,
                stamp,
                bodies,
            }) => {
                for (k, body) in bodies
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.kind != "surface" && own_part(d, ObjectId(b.id)))
                {
                    let id = ObjectId(body.id);
                    let nb = NamedBody {
                        id,
                        name: name_of(id),
                    };
                    let number = vars.body_text(&mut names, &nb, BodyField::PartNumber).shown;
                    let kept = Weigh::Kept {
                        path: path.clone(),
                        stamp: stamp.clone(),
                        configuration: c.id.0,
                        bodies: bodies.clone(),
                        at: k,
                    };
                    seen.push((id, Some(c.id), number, kept));
                }
            }
            _ => unchecked.push(c.id),
        }
    }
    // only what a check needs is weighed: a number given more than once,
    // and a body whose number differs between configurations
    let mut per_number: BTreeMap<&str, usize> = BTreeMap::new();
    let mut per_body: BTreeMap<ObjectId, std::collections::BTreeSet<&str>> = BTreeMap::new();
    for (b, _, n, _) in &seen {
        *per_number.entry(n.as_str()).or_default() += 1;
        per_body.entry(*b).or_default().insert(n.as_str());
    }
    let wanted: Vec<bool> = seen
        .iter()
        .map(|(b, _, n, _)| {
            (!n.trim().is_empty() && per_number[n.as_str()] > 1) || per_body[b].len() > 1
        })
        .collect();
    let shapes: Vec<&cad_topo::NamedShape> = seen
        .iter()
        .zip(&wanted)
        .filter(|(_, want)| **want)
        .filter_map(|((_, _, _, w), _)| match w {
            Weigh::Shape(s) => Some(s),
            _ => None,
        })
        .collect();
    cache.fill(&shapes, d.pool.as_deref());
    // the kept bodies weighed: read once for each save of the file
    let kept: Vec<&Weigh> = seen
        .iter()
        .zip(&wanted)
        .filter(|(_, want)| **want)
        .map(|((_, _, _, w), _)| w)
        .collect();
    cache.fill_kept(&kept, d.pool.as_deref());
    // a configuration whose file could not be read for it is not checked
    for (_, c, _, w) in seen
        .iter()
        .zip(&wanted)
        .filter(|(_, w)| **w)
        .map(|(x, _)| x)
    {
        if matches!(w, Weigh::Kept { .. })
            && cache.unread.contains(&w.group())
            && let Some(c) = c
            && !unchecked.contains(c)
        {
            unchecked.push(*c);
        }
    }
    let seen: Vec<(ObjectId, Option<ConfigurationId>, String, Option<ShapeKey>)> = seen
        .into_iter()
        .zip(wanted)
        .map(|((b, c, n, weigh), want)| {
            let key = match weigh {
                _ if !want => None,
                Weigh::Shape(s) => cache.key(&s),
                Weigh::Kept { .. } => cache.kept.get(&weigh.kept_key()).copied().flatten(),
                Weigh::Nothing => None,
            };
            (b, c, n, key)
        })
        .collect();
    let name = |id: ObjectId| crate::part::body_id_name(doc, id);
    // a clash: a number whose bodies are not all one shape
    let mut by_number: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (k, (_, _, n, _)) in seen.iter().enumerate() {
        if !n.trim().is_empty() {
            by_number.entry(n.as_str()).or_default().push(k);
        }
    }
    let mut out = cad_core::properties::BodyChecks {
        unchecked,
        ..Default::default()
    };
    for (number, ks) in &by_number {
        let keys: Vec<ShapeKey> = ks.iter().filter_map(|k| seen[*k].3).collect();
        if keys.windows(2).all(|w| w[0].same(&w[1])) && keys.iter().all(|k| k.same(&keys[0])) {
            continue;
        }
        let mut bodies: Vec<ObjectName> = vec![];
        let mut configurations: Vec<ConfigurationId> = vec![];
        for k in ks {
            let (b, c, _, _) = &seen[*k];
            let n = name(*b);
            if !bodies.contains(&n) {
                bodies.push(n);
            }
            if let Some(c) = c
                && !configurations.contains(c)
            {
                configurations.push(*c);
            }
        }
        out.clashes.push(cad_core::properties::BodyClash {
            number: (*number).to_owned(),
            bodies,
            configurations,
        });
    }
    // one body, one shape in every configuration checked, several numbers
    if all.many() {
        let mut by_body: BTreeMap<ObjectId, Vec<usize>> = BTreeMap::new();
        for (k, (b, _, _, _)) in seen.iter().enumerate() {
            by_body.entry(*b).or_default().push(k);
        }
        for (b, ks) in by_body {
            let mut numbers: Vec<String> = vec![];
            for k in &ks {
                if !numbers.contains(&seen[*k].2) {
                    numbers.push(seen[*k].2.clone());
                }
            }
            let keys: Vec<Option<ShapeKey>> = ks.iter().map(|k| seen[*k].3).collect();
            let one_shape = keys
                .iter()
                .all(|k| matches!((k, keys[0]), (Some(a), Some(b)) if a.same(&b)));
            if ks.len() > 1 && numbers.len() > 1 && one_shape {
                out.alike.push(cad_core::properties::BodyAlike {
                    body: name(b),
                    numbers,
                });
            }
        }
    }
    cache.checks = Some((stamp, Some(out.clone())));
    Some(out)
}
