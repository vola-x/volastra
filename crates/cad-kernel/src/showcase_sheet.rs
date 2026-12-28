//! A sheet metal enclosure, through the protocol as the app would: a
//! base, four walls with mitred corners, an open hem along the front wall's top, a lip on
//! part of the back wall with its reliefs, holes in every panel, the side walls' top
//! corners rounded, and a V notch where every bend's line meets the edge, for
//! the brake. Every size is here and the flat is worked by hand from them,
//! which
//! `cad-engine/tests/sheet_enclosure.rs` holds the engine to. At full size it
//! is a document of its own, the part to cut and bend (`make
//! sheet-proof`); at half size it stands behind the showcase part. The app's engine only.

use super::{Builder, Frame, ShowcaseError, Step, circle_ops, fail, near, rectangle_ops};
use crate::KernelClient;
use cad_core::document::DocumentState;
use cad_core::ids::ObjectName;
use cad_core::sheet_metal::{BendRule, BendTable};
use cad_protocol::methods::{feature, sketch};

/// The document's label, and so its tab's.
pub const LABEL: &str = "Enclosure";

/// The outside of the folded part, mm: along x, along y, and up.
pub const WIDTH: f64 = 200.0;
pub const DEPTH: f64 = 120.0;
pub const HEIGHT: f64 = 40.0;
pub const THICKNESS: f64 = 2.0;
/// Inner radius of every bend, the hem's too: one punch folds the whole part.
pub const RADIUS: f64 = 2.0;
/// Between two walls at a corner.
pub const WALL_GAP: f64 = 1.0;
/// Inside the front wall's hem: twice the radius.
pub const HEM_GAP: f64 = 4.0;
/// How far the hem reaches back down from its fold's outer face.
pub const HEM_LENGTH: f64 = 12.0;
/// The back wall's lip, from its outer sharp.
pub const LIP_LENGTH: f64 = 15.0;
/// How far the lip stops short of each end of the back wall's top edge.
pub const LIP_OFFSET: f64 = 50.0;
/// The side walls' top corners.
pub const CORNER_ROUND: f64 = 5.0;
/// How far each bend's V notch reaches in from the edge: square at its
/// point, twice that across.
pub const NOTCH: f64 = 1.0;
/// Radius and centre (x, y) of each hole in the base.
pub const BASE_HOLES: [(f64, [f64; 2]); 5] = [
    (3.0, [20.0, 20.0]),
    (3.0, [180.0, 20.0]),
    (3.0, [20.0, 100.0]),
    (3.0, [180.0, 100.0]),
    (15.0, [100.0, 60.0]),
];
/// The right wall's hole: radius and centre (y, z).
pub const RIGHT_HOLE: (f64, [f64; 2]) = (4.0, [60.0, 20.0]);
/// The left wall's rectangle: its size (along y, along z) and centre (y, z).
pub const LEFT_CUT: ([f64; 2], [f64; 2]) = ([30.0, 12.0], [60.0, 20.0]);
/// The front wall's hole: radius and centre (x, z).
pub const FRONT_HOLE: (f64, [f64; 2]) = (2.5, [100.0, 16.0]);
/// The back wall's holes: radius and centre (x, z) of each.
pub const BACK_HOLES: [(f64, [f64; 2]); 2] = [(2.5, [60.0, 20.0]), (2.5, [140.0, 20.0])];

/// The rule its bends take: steel's table, as a part made of steel would have it. At a
/// radius equal to the thickness it reads DIN 6935's 0.65, K 0.325.
pub fn rule() -> BendRule {
    BendRule::Material {
        name: "Steel".into(),
        table: BendTable::din_6935(),
        from: None,
    }
}

/// Builds the enclosure at full size in a document of its own.
pub async fn build(k: &KernelClient) -> Result<DocumentState, ShowcaseError> {
    let doc = k
        .doc_new(LABEL, true)
        .await
        .map_err(|e| fail(None, "New Part", e))?
        .id;
    let mut b = Builder {
        k,
        doc,
        part: ObjectName::from(""),
        step: "New Part",
        all: true,
    };
    b.enclosure(1.0, [0.0, 0.0])
        .await
        .map_err(|message| ShowcaseError {
            doc: Some(doc),
            step: b.step,
            message,
        })?;
    k.doc_tree(doc)
        .await
        .map_err(|e| fail(Some(doc), "the tree", e))
}

impl Builder<'_> {
    /// The enclosure at `scale`, the low corner of its outside at `at` on the Top Plane;
    /// its body's lasting id.
    pub(super) async fn enclosure(&mut self, scale: f64, [x0, y0]: [f64; 2]) -> Step<ObjectName> {
        let mm = |v: f64| v * scale;
        let (w, d, h, t) = (mm(WIDTH), mm(DEPTH), mm(HEIGHT), mm(THICKNESS));
        let mut known = self.body_ids().await?;

        self.step = "the enclosure's base";
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        let corners =
            [[x0, y0], [x0 + w, y0], [x0 + w, y0 + d], [x0, y0 + d]].map(|p| frame.local(p, 0.0));
        self.apply(&s, "Enclosure Base", rectangle_ops(corners))
            .await?;
        // a K typed, then the sheet's Bend Rule a table, as the app does it: a call
        // carries no table
        self.call(
            feature::ToolCall::of(&cad_tools::BASE_FLANGE)
                .with_picks("profile", [feature::PickRef::whole(s.clone())])
                .with_param("sheet_thickness", t)
                .with_param("radius", mm(RADIUS))
                .with_param("k", 0.4)
                .with_param("depth", 0.0)
                .with_choice("sheet_side", "one")
                .with_switch("mid_depth", false),
        )
        .await?;
        let body = self.new_body(&mut known).await?;
        let name = self.body(&body).await?;
        self.k
            .part_set_sheet_rule(cad_protocol::methods::part::SetSheetRuleParams {
                doc: self.doc,
                body: name,
                rule: rule(),
            })
            .await
            .map_err(|e| e.to_string())?;

        self.step = "the enclosure's walls";
        let edges = self
            .edges_in(&self.body(&body).await?, |p| {
                let along = |i: usize, v: f64| p.iter().all(|q| near(q[i], v));
                along(2, t)
                    && (along(1, y0) || along(1, y0 + d) || along(0, x0) || along(0, x0 + w))
            })
            .await?;
        self.call(flange(edges, h, 0.0, mm(WALL_GAP))).await?;

        self.step = "the enclosure's hem";
        let edges = self.wall_top(&body, y0 + t, h).await?;
        self.call(
            feature::ToolCall::of(&cad_tools::HEM)
                .with_picks("edges", edges.iter().map(feature::PickRef::from))
                .with_choice("hem_kind", "open")
                .with_param("length", mm(HEM_LENGTH))
                .with_param("hem_gap", mm(HEM_GAP))
                .with_param("hem_radius", 0.0)
                .with_param("hem_angle", 0.0)
                .with_choice("hem_position", "inside")
                .with_switch("flip", false)
                .with_param("start_offset", 0.0)
                .with_param("end_offset", 0.0)
                .with_choice("relief", "rectangular"),
        )
        .await?;

        self.step = "the enclosure's lip";
        let edges = self.wall_top(&body, y0 + d - t, h).await?;
        self.call(flange(edges, mm(LIP_LENGTH), mm(LIP_OFFSET), mm(WALL_GAP)))
            .await?;

        self.step = "the enclosure's base holes";
        let (s, frame) = self.sketch_on_plane(sketch::BasePlane::Xy).await?;
        for (r, [x, y]) in BASE_HOLES {
            let centre = frame.local([x0 + mm(x), y0 + mm(y)], 0.0);
            self.apply(&s, "Hole", circle_ops(centre, mm(r))).await?;
        }
        self.normal_cut(&s).await?;

        self.step = "the enclosure's right wall hole";
        let (r, [y, z]) = RIGHT_HOLE;
        let right = [1.0, 0.0, 0.0];
        let (s, frame) = self.on_wall(&body, right, x0 + w).await?;
        let centre = frame.local3([x0 + w, y0 + mm(y), mm(z)]);
        self.apply(&s, "Hole", circle_ops(centre, mm(r))).await?;
        self.normal_cut(&s).await?;

        self.step = "the enclosure's left wall cut";
        let ([long, high], [y, z]) = LEFT_CUT;
        let left = [-1.0, 0.0, 0.0];
        let (s, frame) = self.on_wall(&body, left, -x0).await?;
        let (y, z, a, b) = (y0 + mm(y), mm(z), mm(long) / 2.0, mm(high) / 2.0);
        let corners = [
            [y - a, z - b],
            [y + a, z - b],
            [y + a, z + b],
            [y - a, z + b],
        ]
        .map(|[y, z]| frame.local3([x0, y, z]));
        self.apply(&s, "Cut", rectangle_ops(corners)).await?;
        self.normal_cut(&s).await?;

        self.step = "the enclosure's front wall hole";
        let (r, [x, z]) = FRONT_HOLE;
        let (s, frame) = self.on_wall(&body, [0.0, -1.0, 0.0], -y0).await?;
        let centre = frame.local3([x0 + mm(x), y0, mm(z)]);
        self.apply(&s, "Hole", circle_ops(centre, mm(r))).await?;
        self.normal_cut(&s).await?;

        self.step = "the enclosure's back wall holes";
        let (s, frame) = self.on_wall(&body, [0.0, 1.0, 0.0], y0 + d).await?;
        for (r, [x, z]) in BACK_HOLES {
            let centre = frame.local3([x0 + mm(x), y0 + d, mm(z)]);
            self.apply(&s, "Hole", circle_ops(centre, mm(r))).await?;
        }
        self.normal_cut(&s).await?;

        self.step = "the enclosure's rounded corners";
        let object = self.body(&body).await?;
        let edges = [
            self.wall_face(&object, right, x0 + w).await?,
            self.wall_face(&object, left, -x0).await?,
        ];
        self.call(
            feature::ToolCall::of(&cad_tools::BREAK_CORNER)
                .with_picks("edges", edges.iter().map(feature::PickRef::from))
                .with_choice("corner_kind", "round")
                .with_param("size", mm(CORNER_ROUND)),
        )
        .await?;

        // a marker for the brake where every bend's line meets the edge: All Bends, the
        // base standing for the sheet
        self.step = "the enclosure's bend notches";
        let object = self.body(&body).await?;
        let base = self.wall_face(&object, [0.0, 0.0, 1.0], t).await?;
        self.call(
            feature::ToolCall::of(&cad_tools::BEND_NOTCH)
                .with_picks("bends", [feature::PickRef::from(&base)])
                .with_switch("all_bends", true)
                .with_choice("notch_shape", "v")
                .with_param("notch_depth", mm(NOTCH)),
        )
        .await?;
        Ok(body)
    }

    /// A wall's top edge along x, on its inner face at `y`.
    async fn wall_top(&self, body: &ObjectName, y: f64, h: f64) -> Step<Vec<feature::ElementRef>> {
        self.edges_in(&self.body(body).await?, |p| {
            p.iter().all(|q| near(q[2], h) && near(q[1], y))
        })
        .await
    }

    /// The flat face looking along `out`, at `along` that way.
    async fn wall_face(
        &self,
        object: &ObjectName,
        out: [f64; 3],
        along: f64,
    ) -> Step<feature::ElementRef> {
        let dot = |a: [f64; 3]| a[0] * out[0] + a[1] * out[1] + a[2] * out[2];
        self.face_in(object, |c, n| dot(n) > 0.99 && near(dot(c), along))
            .await
    }

    /// A new sketch on a wall's outer face: where a person would draw what to cut there.
    async fn on_wall(
        &self,
        body: &ObjectName,
        out: [f64; 3],
        along: f64,
    ) -> Step<(ObjectName, Frame)> {
        let object = self.body(body).await?;
        let face = self.wall_face(&object, out, along).await?;
        self.sketch(sketch::SketchSupport::Face {
            object: face.object,
            element: face.element,
        })
        .await
    }

    async fn normal_cut(&self, s: &ObjectName) -> Step<()> {
        self.call(
            feature::ToolCall::of(&cad_tools::NORMAL_CUT)
                .with_picks("profile", [feature::PickRef::whole(s.clone())]),
        )
        .await
        .map(|_| ())
    }

    /// Takes the corners off where the enclosure's back bends meet the side walls': the
    /// relief a person would add where the flange's own is not enough. The showcase's, as
    /// the tool has a place there; what it takes is not worked by hand here but in
    /// `sheet_flanges.rs`.
    pub(super) async fn enclosure_reliefs(
        &mut self,
        body: &ObjectName,
        scale: f64,
        [x0, y0]: [f64; 2],
    ) -> Step<()> {
        self.step = "the enclosure's corner reliefs";
        let mm = |v: f64| v * scale;
        let (w, d, t) = (mm(WIDTH), mm(DEPTH), mm(THICKNESS));
        // bends start `r + t` in, and a corner's own relief goes `t` further
        let inset = mm(RADIUS) + t + t;
        let object = self.body(body).await?;
        let mut corners = vec![];
        for x in [x0 + inset, x0 + w - inset] {
            corners.extend(
                self.edges_in(&object, |p| {
                    p.iter()
                        .all(|q| near(q[0], x) && near(q[1], y0 + d - inset))
                })
                .await?,
            );
        }
        self.call(
            feature::ToolCall::of(&cad_tools::CORNER_RELIEF)
                .with_picks("corners", corners.iter().map(feature::PickRef::from))
                .with_choice("relief_shape", "circular")
                .with_param("relief_size", 0.0),
        )
        .await
        .map(|_| ())
    }
}

/// A right-angle flange with its outer face on the edge, `offset` short of each end.
fn flange(
    edges: Vec<feature::ElementRef>,
    length: f64,
    offset: f64,
    gap: f64,
) -> feature::ToolCall {
    feature::ToolCall::of(&cad_tools::EDGE_FLANGE)
        .with_picks("edges", edges.iter().map(feature::PickRef::from))
        .with_param("length", length)
        .with_param("angle", 90.0)
        .with_choice("flange_from", "outer")
        .with_choice("flange_position", "inside")
        .with_switch("flip", false)
        .with_param("radius", 0.0)
        .with_param("start_offset", offset)
        .with_param("end_offset", offset)
        .with_choice("relief", "rectangular")
        .with_param("relief_width", 0.0)
        .with_param("relief_depth", 0.0)
        .with_param("gap", gap)
}
