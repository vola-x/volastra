//! The bridge's attacher half (`cpp/attach.cpp`), a cxx bridge of its own
//! so the sections growing the bridge beside it touch other files; decoded
//! by `attach.rs`.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// Where an attachment puts what it places: its origin and its axes,
    /// unit vectors in the world (FreeCAD's placement).
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct AttachFrame {
        origin: [f64; 3],
        x: [f64; 3],
        y: [f64; 3],
        z: [f64; 3],
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/attach.h");

        type Shape = crate::ffi::ffi::Shape;
        type Attachment;

        fn new_attachment() -> UniquePtr<Attachment>;
        fn attach_shape(
            a: Pin<&mut Attachment>,
            shape: &Shape,
            placement: [f64; 12],
            whole: bool,
        ) -> Result<()>;
        fn attach_plane(a: Pin<&mut Attachment>, placement: [f64; 12]) -> Result<()>;
        fn attach_line(
            a: Pin<&mut Attachment>,
            placement: [f64; 12],
            base_direction: [f64; 3],
        ) -> Result<()>;
        fn attach_point(a: Pin<&mut Attachment>, placement: [f64; 12]) -> Result<()>;
        fn attach_place(
            a: &Attachment,
            mode: u8,
            reversed: bool,
            parameter: f64,
            precision: f64,
        ) -> Result<AttachFrame>;
        fn face_centre_of_mass(face: &Shape) -> Result<[f64; 3]>;
        fn first_circle_edge(face: &Shape) -> Result<UniquePtr<Shape>>;
        fn face_vertex_points(face: &Shape) -> Result<Vec<f64>>;
        fn edge_ends(edge: &Shape) -> Result<[f64; 6]>;
        fn shape_placement(shape: &Shape) -> Result<[f64; 12]>;
    }
}
