//! # cad-render
//!
//! The 3D viewport, independent of any UI framework. The UI (GPUI) owns the
//! `wgpu::Device` and a render target texture and calls [`Renderer::render`]
//! each frame; everything else here is plain data.
//!
//! - [`camera`]: orbit camera, standard views, fit, sketch-plane alignment.
//! - [`scene`]: what to draw: objects with meshes, visibility, highlight state.
//! - [`pick`]: 32-bit pick ids written by the ID pass; object slot + element.
//! - [`manipulator`]: drag handles (an arrow and its tip) and the drag math.
//! - [`gizmo`]: the shared transform gizmo (arrows, plane squares, a centre
//!   circle, rings): which handle is under the pointer, how a drag of it
//!   moves, and what to paint, in pixels.
//! - [`overlays`]: datum planes, origin triad, sketch grid, plane picking and
//!   the view navigator's layout, built on the CPU per frame.
//! - [`raypick`]: faces, edges and vertices of solids under the cursor (CPU).
//! - [`boxpick`]: what of the solids shows in a box dragged over the view
//!   (window or crossing), for box selection (CPU).
//! - [`renderer`]: the pipelines. Mesh (shaded faces), lines (edges, sketch
//!   geometry), and the ID pass used for picking.
//! - [`effects`]: shadows and ambient occlusion: their qualities, the
//!   shadow map's view of the scene, AO's radius and samples.
//! - [`environment`]: lighting the Render look from an HDR image: its
//!   key taken out, its irradiance and blurred reflections.
//! - [`refine`]: the view refined while it is still (a trial): frames
//!   shifted a fraction of a pixel, averaged.
//! - [`samples`]: shapes to show a material on.
//! - [`sheet`]: the 2D drawing canvas: a pan/zoom camera over
//!   paper millimetres and a renderer for layered triangles and wide lines,
//!   fed from the drawing's display list.
//!
//! The sketcher draws inside this viewport, with the camera looking down the
//! sketch normal; sketch lines are just `LineSet`s in sketch-plane coordinates
//! transformed by the sketch placement.

pub mod boxpick;
pub mod camera;
pub mod effects;
pub mod environment;
pub mod face_boxes;
pub mod gizmo;
pub mod grain;
mod line_levels;
pub mod looks;
pub mod manipulator;
pub mod overlays;
pub mod pick;
pub(crate) mod pipelines;
pub mod raypick;
pub mod refine;
pub mod renderer;
pub mod samples;
pub mod scene;
pub mod sheet;
pub mod sheet_picture;
pub mod thumbnail;

pub use camera::{Camera, Projection, StandardView};
pub use pick::{PickId, PickKind};
pub use renderer::{Renderer, RendererConfig};
pub use scene::{
    DataSurface, FillSet, Highlight, ImagePixels, KeptFill, LineSet, MeshData, RenderObject, Scene,
    SceneImage,
};
pub use sheet::{
    LineWeights, SheetCamera, SheetLayer, SheetLine, SheetRenderer, SheetScene, SheetVertex,
};
