//! The bridge's STEP half (`cpp/step.cpp`), decoded by `step.rs`: a cxx
//! bridge of its own, so sections that grow the bridge beside it touch
//! other files.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// How a file is read into what makes bodies.
    #[derive(Clone, Copy, Debug)]
    struct StepOptions {
        /// The parts the file hides are read too.
        hidden: bool,
        /// Loose faces and open shells sewn where their edges meet.
        sew: bool,
        /// How near edges must be to be sewn (mm).
        sew_tolerance: f64,
    }

    /// A placed product of the file: its names, and how many bodies it
    /// makes.
    struct StepLeafInfo {
        /// Its product's name, as the file gives it (trimmed).
        product: String,
        /// Its placement's name, else its product's.
        instance: String,
        /// The names of the assemblies it is in, nearest first, a line
        /// each.
        within: String,
        pieces: u32,
        /// Its loose faces.
        faces: u32,
        /// The file's names of its solids and surface models, in the
        /// file's order; empty for one it names nothing.
        items: Vec<String>,
    }

    /// One body of a placed product.
    struct StepPieceInfo {
        /// 0 a solid, 1 a surface.
        kind: u8,
        /// The file's own name for the solid or surface model it came
        /// from; empty where it gives none.
        name: String,
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/step.h");

        type Shape = crate::ffi::ffi::Shape;
        type CancelFlag = crate::ffi::ffi::CancelFlag;

        /// How far a read or a write is, as OCCT reports it.
        type StepProgress;
        fn new_step_progress() -> SharedPtr<StepProgress>;
        fn fraction(self: &StepProgress) -> f64;

        /// A file as read: its placed products and their bodies.
        type StepRead;
        fn read_step(
            bytes: &[u8],
            options: &StepOptions,
            cancel: &CancelFlag,
            progress: &StepProgress,
        ) -> Result<UniquePtr<StepRead>>;
        fn leaf_count(self: &StepRead) -> u32;
        fn leaf(self: &StepRead, index: u32) -> Result<StepLeafInfo>;
        fn leaf_shape(self: &StepRead, index: u32) -> Result<UniquePtr<Shape>>;
        /// The `index`-th solid (1-based, map order) of `shape`.
        fn nth_solid(shape: &Shape, index: u32) -> Result<UniquePtr<Shape>>;
        fn piece(self: &StepRead, leaf: u32, index: u32) -> Result<StepPieceInfo>;
        fn piece_shape(self: &StepRead, leaf: u32, index: u32) -> Result<UniquePtr<Shape>>;
        fn curves_left(self: &StepRead) -> u32;
        fn points_left(self: &StepRead) -> u32;

        /// A file being made.
        type StepWriter;
        fn new_step_writer() -> Result<UniquePtr<StepWriter>>;
        fn add_part(self: Pin<&mut StepWriter>, name: &str, shape: &Shape) -> Result<i32>;
        fn add_assembly(self: Pin<&mut StepWriter>, name: &str) -> Result<i32>;
        fn add_component(
            self: Pin<&mut StepWriter>,
            assembly: i32,
            child: i32,
            instance: &str,
            location: [f64; 12],
        ) -> Result<()>;
        fn set_colour(self: Pin<&mut StepWriter>, product: i32, rgb: [u8; 3]) -> Result<()>;
        fn write(
            self: Pin<&mut StepWriter>,
            system: &str,
            cancel: &CancelFlag,
            progress: &StepProgress,
        ) -> Result<UniquePtr<CxxVector<u8>>>;
    }
}
