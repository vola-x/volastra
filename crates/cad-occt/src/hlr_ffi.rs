//! The bridge's hidden-line projection for drawings (`cpp/hlr.cpp`),
//! decoded by `hlr.rs`: a cxx bridge of its own.

#[allow(clippy::module_inception, clippy::too_many_arguments)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// A 2D curve in the view frame, or a section region's.
    #[derive(Clone, Debug, Default)]
    struct HlrCurve {
        /// 0 a line, 1 a circle, 2 an arc, 3 an ellipse, 4 an elliptic
        /// arc, 5 a polyline.
        kind: u8,
        /// A line's ends (x0 y0 x1 y1); a circle's centre and radius; an
        /// arc's and its start and end angles; an ellipse's centre, major
        /// and minor radii and rotation; an elliptic arc's and its start
        /// and end parameters; a polyline's points, x and y each.
        data: Vec<f64>,
        visible: bool,
        /// 0 sharp, 1 tangent (smooth), 2 silhouette (a curved face's
        /// outline). (`class` is C++'s.)
        cls: u8,
        /// What model element it draws: 0 none, 1 an edge, 2 a face.
        source: u8,
        /// The source's body (0-based) and its index on it (1-based).
        body: u32,
        index: u32,
    }

    /// A model vertex as the view shows it.
    #[derive(Clone, Debug, Default)]
    struct HlrPoint {
        at: [f64; 2],
        visible: bool,
        body: u32,
        index: u32,
    }

    #[derive(Clone, Debug, Default)]
    struct HlrLoop {
        curves: Vec<HlrCurve>,
    }

    /// A face the section plane cut: its outer loop, then its holes.
    #[derive(Clone, Debug, Default)]
    struct HlrRegion {
        loops: Vec<HlrLoop>,
        body: u32,
    }

    #[derive(Clone, Debug, Default)]
    struct HlrResult {
        curves: Vec<HlrCurve>,
        points: Vec<HlrPoint>,
        regions: Vec<HlrRegion>,
        /// Nothing was left to project (a section past the model).
        empty: bool,
        /// The lines of bodies wholly behind others were left out.
        hidden_left_out: bool,
        /// Where the time went, ms: the cuts, HLR itself, reading its
        /// pieces, the vertices.
        cut_ms: f64,
        /// HLR's data built (its outlines found), within `hlr_ms`.
        update_ms: f64,
        hlr_ms: f64,
        walk_ms: f64,
        /// How many threads the hiding was split across.
        shares: u32,
        points_ms: f64,
    }

    /// An element's geometry as a drawing reference gives it.
    #[derive(Clone, Debug, Default)]
    struct ElementGeom {
        /// 0 a point, 1 a line, 2 a circle, 3 a sampled curve, 4 a plane,
        /// 5 a cylinder, 6 another surface; 255 none.
        kind: u8,
        /// A point; a line's ends; a circle's centre, axis and radius, and
        /// an arc's start and end points after them; a curve's points; a
        /// plane's point and outward normal; a cylinder's point on its
        /// axis, axis and radius; a surface's centre.
        data: Vec<f64>,
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/hlr.h");

        type Shape = crate::ffi::ffi::Shape;
        type CancelFlag = crate::ffi::ffi::CancelFlag;
        type KeptMeshes;

        fn new_kept_meshes() -> UniquePtr<KeptMeshes>;

        fn hlr_project(
            model: &Shape,
            toward: [f64; 3],
            right: [f64; 3],
            planes: &[f64],
            whole: &[u32],
            threads: u32,
            deflection: f64,
            hidden_at_most: u32,
            meshes: &KeptMeshes,
            cancel: &CancelFlag,
        ) -> Result<HlrResult>;

        fn element_geometry(
            shape: &Shape,
            kinds: &[u8],
            indices: &[u32],
        ) -> Result<Vec<ElementGeom>>;
    }
}
