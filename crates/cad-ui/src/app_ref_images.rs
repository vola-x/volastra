//! A part's reference images in the app (the model
//! `cad_core::ref_images`, the tool `crate::ref_images`): the
//! Reference Image tool's commands, its picture read off the UI thread, the
//! images drawn and found under the pointer, their rows' commands (Edit,
//! Hide and Show, Delete) and what the part's file keeps of them. Each
//! change to the images is one step of the part's Undo
//! (`AppStep::RefImages`); Hide and Show are what shows, as a body's are. A
//! child module of `app_state` (declared there).

use super::*;
use crate::ref_images::{CornerDrag, Field, KeptPicture, Picture, Read, RefImageTool};
use cad_core::ref_images::{self as model, ImageId, PictureId, RefImage, RefImages};
use cad_render::SceneImage;
use cad_words::StepName;
use cad_words::ui::app_ref_images as words;
use serde_json::json;
use std::sync::Arc;

/// The section of a part's file listing its reference images.
pub const IMAGES_SECTION: &str = "reference_images";
/// The section holding their pictures, each file's bytes as text by the
/// picture's number.
pub const PICTURES_SECTION: &str = "reference_pictures";

/// The key that hides an image in `OpenDocument::hidden`, by its number:
/// Hide's Undo, Show All and the file's view take it as every key.
pub fn image_key(id: ImageId) -> ObjectName {
    ObjectName::from(format!("refimage:{id}").as_str())
}

/// The Outliner's key saying the Reference Images folder is folded.
pub const FOLDED_KEY: &str = "__ref_images_folded";

/// A picture read on its thread, for a document: for its tool (a file
/// chosen) or for what its file kept.
pub struct ReadDone {
    doc: DocId,
    picture: PictureId,
    for_tool: bool,
    result: Result<Read, cad_words::Text>,
}

/// The pictures being read, and their answers (`AppState::ref_reads`).
pub struct Reads {
    tx: crossbeam_channel::Sender<ReadDone>,
    rx: crossbeam_channel::Receiver<ReadDone>,
}

impl Default for Reads {
    fn default() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self { tx, rx }
    }
}

impl OpenDocument {
    /// Whether an image is hidden (its eye).
    pub fn ref_image_hidden(&self, id: ImageId) -> bool {
        self.hidden.contains(&image_key(id))
    }

    /// The plane `image` lies on, where the part has it before the bar.
    pub fn ref_image_frame(&self, plane: &ObjectName) -> Option<[DVec3; 4]> {
        self.plane_frame(plane)
    }

    /// A number for a picture no image or step of this session has had.
    fn new_picture(&mut self) -> PictureId {
        let past = self.ref_pictures.keys().map(|k| k + 1).max().unwrap_or(0);
        let id = self.ref_images.next_picture.max(past);
        self.ref_images.next_picture = id + 1;
        id
    }

    /// A number for an image no image of this session has had.
    fn new_image(&mut self) -> ImageId {
        let id = self.ref_images.next.max(self.ref_id_floor);
        self.ref_id_floor = id + 1;
        self.ref_images.next = id + 1;
        id
    }

    /// The images the view draws: each shown, on a plane the part has, its
    /// picture read; the one the tool changes as the tool has it, a new
    /// one too.
    pub fn ref_scene_images(&self) -> Vec<SceneImage> {
        let hash = |what: (u32, u32, u32)| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&(self.id.0, what), &mut h);
            std::hash::Hasher::finish(&h)
        };
        // an image's own key, and its picture's, which a new image shares
        // with what OK makes of it: the picture is uploaded once
        let key = |image: u32| hash((0, image, 0));
        let picture_key = |picture: PictureId| hash((1, 0, picture));
        let mut out = Vec::new();
        let editing = self.ref_image_tool.as_ref().and_then(|t| t.editing);
        for i in &self.ref_images.images {
            // (the Reference Geometry switch off: none)
            if Some(i.id) == editing || self.ref_image_hidden(i.id) || !self.references {
                continue;
            }
            let (Some(frame), Some(pixels)) = (
                self.ref_image_frame(&i.plane),
                self.ref_pictures
                    .get(&i.picture)
                    .and_then(|p| p.pixels.clone()),
            ) else {
                continue;
            };
            out.push(crate::ref_images::scene_image(
                key(i.id),
                picture_key(i.picture),
                pixels,
                &frame,
                &i.rect,
                i.opacity,
            ));
        }
        if let Some(t) = &self.ref_image_tool
            && let (Some(plane), Some(picture)) = (&t.plane, t.picture)
            && let Some(frame) = self.ref_image_frame(plane)
            && let Some(pixels) = self
                .ref_pictures
                .get(&picture)
                .and_then(|p| p.pixels.clone())
        {
            out.push(crate::ref_images::scene_image(
                key(t.editing.unwrap_or(u32::MAX)),
                picture_key(picture),
                pixels,
                &frame,
                &t.rect,
                t.opacity,
            ));
        }
        out
    }

    /// The image the tool shows, where it lies in the model.
    pub fn ref_tool_quad(&self) -> Option<[DVec3; 4]> {
        let t = self.ref_image_tool.as_ref()?;
        t.picture?;
        let frame = self.ref_image_frame(t.plane.as_ref()?)?;
        Some(crate::ref_images::quad(&frame, &t.rect))
    }

    /// The tool's gizmo: at the middle of the image it
    /// shows, the plane's X and Y arrows and the square between them, which
    /// move the image over its plane and keep its size. None while the
    /// plane box takes clicks, or before the picture shows.
    pub fn ref_image_gizmo(&self) -> Option<cad_render::gizmo::Gizmo> {
        let t = self.ref_image_tool.as_ref()?;
        if t.picking_plane || t.viewing {
            return None;
        }
        t.picture?;
        let [o, x, y, n] = self.ref_image_frame(t.plane.as_ref()?)?;
        let [x1, y1, x2, y2] = t.rect;
        let mut g = cad_render::gizmo::Gizmo::translate(
            o + x * (0.5 * (x1 + x2)) + y * (0.5 * (y1 + y2)),
            [x, y, n],
        );
        g.arrows = [true, true, false];
        g.planes = [false, false, true];
        g.free = false;
        Some(g)
    }

    /// The corner of the image the tool shows under (`px`, `py`) of a `w` x
    /// `h` view, the nearest.
    pub fn ref_corner_at(&self, px: f64, py: f64, w: f64, h: f64) -> Option<usize> {
        if self.ref_image_tool.as_ref()?.viewing {
            return None;
        }
        let quad = self.ref_tool_quad()?;
        let mut best: Option<(f64, usize)> = None;
        for (k, p) in quad.into_iter().enumerate() {
            let Some((x, y)) = self.camera.project(p, w, h) else {
                continue;
            };
            let far = (x - px).hypot(y - py);
            if far <= plane_size::PLANE_HANDLE_PX && best.is_none_or(|b| far < b.0) {
                best = Some((far, k));
            }
        }
        best.map(|(_, k)| k)
    }

    /// The image shown under (`px`, `py`) of a `w` x `h` view, the nearest
    /// to the eye: what a double-click there opens.
    pub fn ref_image_at(&self, px: f64, py: f64, w: f64, h: f64) -> Option<ImageId> {
        let eye = self.camera.eye();
        let mut best: Option<(f64, ImageId)> = None;
        for i in &self.ref_images.images {
            if self.ref_image_hidden(i.id) || !self.references {
                continue;
            }
            let Some([o, x, y, n]) = self.ref_image_frame(&i.plane) else {
                continue;
            };
            let Some(hit) = self.camera.pick_plane(px, py, w, h, o, n) else {
                continue;
            };
            let (u, v) = ((hit - o).dot(x), (hit - o).dot(y));
            let r = i.rect;
            if u < r[0] || u > r[2] || v < r[1] || v > r[3] {
                continue;
            }
            let far = hit.distance(eye);
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, i.id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Why reference images cannot change here; none where they can.
    fn ref_images_refused(&self) -> Option<cad_words::Text> {
        if self.state.assembly.is_some() || self.state.part.is_none() {
            return Some(words::REFERENCE_IMAGES_ARE_A_PARTS_OPEN.into());
        }
        if self.state.algo.is_some() {
            return Some(words::AN_ALGORITHMIC_PARTS_FILE_IS_ITS.into());
        }
        if self.state.template {
            return Some(words::A_SKETCH_ENTITY_TEMPLATE_KEEPS_NO.into());
        }
        if self.session().is_some()
            || self.feature_tool.is_some()
            || self.curves_gesture.is_some()
            || self.curves_move.is_some()
            || self.curves_fit.is_some()
            || !matches!(self.mode, Mode::Model)
        {
            return Some(FINISH_FIRST.into());
        }
        None
    }

    /// The bytes the part's pictures come to, as its file keeps them.
    fn ref_pictures_size(&self, also: Option<PictureId>) -> usize {
        let mut used = self.ref_images.pictures();
        used.extend(also);
        used.iter()
            .filter_map(|p| self.ref_pictures.get(p))
            .map(|p| p.text.len())
            .sum()
    }
}

impl AppState {
    /// The Reference Image tool of the part showing, while it runs.
    pub fn ref_image_tool(&self) -> Option<&RefImageTool> {
        self.active()?.ref_image_tool.as_ref()
    }

    fn ref_tool_mut(&mut self) -> Option<&mut RefImageTool> {
        self.active_mut()?.ref_image_tool.as_mut()
    }

    /// The tool's commands and its rows'; `None` for any other command.
    pub(super) fn ref_image_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let image = || {
            args.get("image")
                .and_then(Value::as_u64)
                .map(|i| i as ImageId)
                .ok_or_else(|| cad_words::Text::from(words::SAY_WHICH_REFERENCE_IMAGE))
        };
        Some(match id {
            "ref_image.new" => self.ref_image_begin(),
            "ref_image.edit" => image().and_then(|i| self.ref_image_edit(i)),
            "ref_image.choose" => self.ref_image_choose(),
            "ref_image.file" => self.ref_image_file(args),
            "ref_image.plane" => {
                let plane = args
                    .get("plane")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .ok_or_else(|| cad_words::Text::from(words::SAY_WHICH_PLANE));
                plane.and_then(|p| self.ref_image_plane(p))
            }
            "ref_image.box" => {
                let t = self.ref_tool_mut()?;
                t.picking_plane = true;
                self.say_status(words::CLICK_A_PLANE, false);
                Ok(())
            }
            "ref_image.unpick" => {
                let t = self.ref_tool_mut()?;
                t.plane = None;
                t.picking_plane = true;
                Ok(())
            }
            "ref_image.type" => {
                let field = args
                    .get("field")
                    .and_then(Value::as_str)
                    .and_then(Field::from_word)
                    .unwrap_or(Field::Edge(model::Edge::X1));
                self.ref_image_type(field)
            }
            "ref_image.aspect" => {
                let t = self.ref_tool_mut()?;
                t.toggle_aspect();
                Ok(())
            }
            "ref_image.rect" => {
                let rect = args
                    .get("rect")
                    .and_then(|v| serde_json::from_value::<[f64; 4]>(v.clone()).ok())
                    .filter(model::sound)
                    .ok_or_else(|| cad_words::Text::from(words::A_REFERENCE_IMAGES_EDGES_ARE_X1));
                rect.and_then(|r| {
                    let t = self
                        .ref_tool_mut()
                        .ok_or(cad_words::Text::from(words::START_REFERENCE_IMAGE_FIRST))?;
                    t.drag_to(r);
                    Ok(())
                })
            }
            "ref_image.accept" => self.ref_image_accept(),
            "ref_image.cancel" => self.ref_image_cancel(),
            "ref_image.toggle_visible" => image().and_then(|i| self.ref_image_toggle(i)),
            "ref_image.delete" => image().and_then(|i| self.ref_image_delete(i)),
            _ => return None,
        })
    }

    /// Reference Image: a plane selected is the one it goes on, else it
    /// waits for one; with a plane, the file panel asks for the picture.
    fn ref_image_begin(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if let Some(why) = d.ref_images_refused() {
            return Err(why);
        }
        let doc = d.id;
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let plane = d.selected_plane().cloned();
        d.selection.clear();
        let has_plane = plane.is_some();
        d.ref_image_tool = Some(RefImageTool::new(plane));
        if has_plane {
            self.ref_image_choose()?;
        } else {
            self.say_status(words::CLICK_A_PLANE_FOR_THE_IMAGE, false);
        }
        Ok(())
    }

    /// The tool opened on an image, to change it: a double-click on its row
    /// or on it in the view, or its menu's Edit.
    fn ref_image_edit(&mut self, id: ImageId) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.ref_image_tool.as_ref().and_then(|t| t.editing) == Some(id) {
            return Ok(());
        }
        if d.ref_image_tool.is_some() {
            return Err(FINISH_FIRST.into());
        }
        if let Some(why) = d.ref_images_refused() {
            return Err(why);
        }
        let image = d
            .ref_images
            .get(id)
            .cloned()
            .ok_or(cad_words::Text::from(words::NO_SUCH_REFERENCE_IMAGE))?;
        let doc = d.id;
        let viewing = self.only_looks(doc);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let mut t = RefImageTool::editing(&image);
        t.viewing = viewing;
        // its plane gone: a click picks another (Re-attach)
        if d.plane_of(&image.plane).is_none() && !viewing {
            t.plane = None;
            t.picking_plane = true;
            t.error = Some(words::ITS_PLANE_IS_MISSING_CLICK_ANOTHER.into());
        }
        d.ref_image_tool = Some(t);
        d.selection.clear();
        Ok(())
    }

    /// The file panel, asking for a picture.
    fn ref_image_choose(&mut self) -> Result<(), cad_words::Text> {
        if self.ref_image_tool().is_none() {
            return Err(words::START_REFERENCE_IMAGE_FIRST.into());
        }
        self.files.dialogs.push(crate::files::FileDialog::Pick {
            prompt: words::CHOOSE.text(),
            command: "ref_image.file",
            args: json!({}),
        });
        Ok(())
    }

    /// `ref_image.file {path}`: the picture read on a thread of its own,
    /// the panel saying so; it shows once read (`take_ref_reads`).
    fn ref_image_file(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .map(std::path::PathBuf::from)
            .ok_or(cad_words::Text::from(words::SAY_WHICH_FILE))?;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.ref_image_tool.is_none() {
            return Err(words::START_REFERENCE_IMAGE_FIRST.into());
        }
        let picture = d.new_picture();
        let doc = d.id;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("picture")
            .to_owned();
        if let Some(t) = d.ref_image_tool.as_mut() {
            t.reading = Some((picture, name.clone()));
            t.error = None;
        }
        let tx = self.ref_reads.tx.clone();
        let wake = self.worker.waker();
        let spawned = std::thread::Builder::new()
            .name("cad-ref-image".into())
            .spawn(move || {
                let result = std::fs::read(&path)
                    .map_err(|e| words::name_could_not_be_read_e(&e, &name))
                    .and_then(|bytes| {
                        if bytes.len() > crate::ref_images::LARGEST_FILE {
                            return Err(words::name_is_over_ref_images_mb(
                                &name,
                                &(crate::ref_images::LARGEST_FILE / (1024 * 1024)),
                            ));
                        }
                        crate::ref_images::read_picture(name.clone(), bytes)
                    });
                let _ = tx.send(ReadDone {
                    doc,
                    picture,
                    for_tool: true,
                    result,
                });
                let _ = wake.unbounded_send(());
            });
        if let Err(e) = spawned {
            if let Some(t) = self.ref_tool_mut() {
                t.reading = None;
                t.error = Some(words::the_picture_could_not_be_read(&e));
            }
        }
        Ok(())
    }

    /// The pictures a part's file kept, each read on a thread of its own;
    /// what it kept stays with the part meanwhile, so a save keeps it.
    pub(crate) fn ref_read_kept(&mut self, doc: DocId) {
        let Some(d) = self.doc(doc) else { return };
        let kept: Vec<(PictureId, String, Arc<String>)> = d
            .ref_pictures
            .iter()
            .filter(|(_, p)| p.pixels.is_none() && p.failed.is_none())
            .map(|(id, p)| (*id, p.file_name.clone(), p.text.clone()))
            .collect();
        for (picture, name, text) in kept {
            let tx = self.ref_reads.tx.clone();
            let wake = self.worker.waker();
            let _ = std::thread::Builder::new()
                .name("cad-ref-image".into())
                .spawn(move || {
                    let result = crate::ref_images::read_kept(name, &text);
                    let _ = tx.send(ReadDone {
                        doc,
                        picture,
                        for_tool: false,
                        result,
                    });
                    let _ = wake.unbounded_send(());
                });
        }
    }

    /// The pictures read: each put with its part, the tool's shown on its
    /// plane. Whether any came.
    pub(crate) fn take_ref_reads(&mut self) -> bool {
        let mut changed = false;
        while let Ok(done) = self.ref_reads.rx.try_recv() {
            changed = true;
            let (picture, for_tool) = (done.picture, done.for_tool);
            let Some(d) = self.doc_mut(done.doc) else {
                continue;
            };
            match done.result {
                Ok(read) => {
                    let size = read.size;
                    let name = read.file_name.clone();
                    let kept = d.ref_pictures.get(&picture).map(|p| p.file_name.clone());
                    d.ref_pictures.insert(
                        picture,
                        Picture {
                            file_name: kept.unwrap_or(read.file_name),
                            text: read.text,
                            pixels: Some(read.pixels),
                            failed: None,
                        },
                    );
                    if !for_tool {
                        continue;
                    }
                    let too_large =
                        d.ref_pictures_size(Some(picture)) > crate::ref_images::LARGEST_ALL * 4 / 3;
                    let room = d
                        .ref_image_tool
                        .as_ref()
                        .and_then(|t| t.plane.as_ref())
                        .and_then(|p| d.plane_of(p))
                        .map(|p| d.plane_rect(p))
                        .unwrap_or(cad_render::overlays::STANDARD_RECT);
                    let Some(t) = d.ref_image_tool.as_mut() else {
                        continue;
                    };
                    if t.reading.as_ref().map(|r| r.0) != Some(picture) {
                        continue;
                    }
                    t.reading = None;
                    if too_large {
                        t.error = Some(words::the_parts_pictures_would_come_to(
                            &(crate::ref_images::LARGEST_ALL / (1024 * 1024)),
                        ));
                        continue;
                    }
                    t.take_picture(picture, size, &name, room);
                }
                Err(e) => {
                    if for_tool {
                        if let Some(t) = d
                            .ref_image_tool
                            .as_mut()
                            .filter(|t| t.reading.as_ref().map(|r| r.0) == Some(picture))
                        {
                            t.reading = None;
                            t.error = Some(e);
                        }
                    } else if let Some(p) = d.ref_pictures.get_mut(&picture) {
                        p.failed = Some(e);
                    }
                }
            }
        }
        changed
    }

    /// The plane the image lies on: a plane clicked in the view or the tree
    /// while the tool runs. Without a picture yet, the file panel asks for
    /// one.
    fn ref_image_plane(&mut self, plane: ObjectName) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.plane_of(&plane).is_none() {
            return Err(words::there_is_no_plane_plane(&plane));
        }
        let Some(t) = d.ref_image_tool.as_mut() else {
            return Err(words::START_REFERENCE_IMAGE_FIRST.into());
        };
        t.plane = Some(plane);
        t.picking_plane = false;
        if t.error
            .as_ref()
            .is_some_and(|e| e.is(words::ITS_PLANE_IS_MISSING_CLICK_ANOTHER))
        {
            t.error = None;
        }
        let ask = t.picture.is_none() && t.reading.is_none();
        if ask {
            self.ref_image_choose()?;
        }
        Ok(())
    }

    /// A click while the tool runs (`selection.set`, from the view or the
    /// tree): a plane goes into its box while the box is ringed (the other
    /// planes cross the picture in the view, and a click there must not
    /// move it); nothing else is picked meanwhile.
    pub(crate) fn ref_image_pick(&mut self, args: &Value) -> Option<Result<(), cad_words::Text>> {
        let d = self.active()?;
        if !d.ref_image_tool.as_ref()?.picking_plane {
            return Some(Ok(()));
        }
        let plane = args
            .get("object")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .filter(|o| args.get("element").is_none() && d.plane_of(o).is_some());
        Some(match plane {
            Some(p) => self.ref_image_plane(p),
            None => Ok(()),
        })
    }

    /// A click on a value: typed in, on what it holds.
    fn ref_image_type(&mut self, field: Field) -> Result<(), cad_words::Text> {
        let units = self.units();
        if self.ref_image_read().is_err() {
            return Ok(());
        }
        let t = self
            .ref_tool_mut()
            .ok_or(cad_words::Text::from(words::START_REFERENCE_IMAGE_FIRST))?;
        t.field = field;
        t.entry = Some(crate::value_field::ValueField::open(
            t.value(field),
            None,
            field.kind(),
            units,
            &cad_core::units::NoScope,
        ));
        Ok(())
    }

    /// The value typed, read and made so; the field kept open with its
    /// error where it cannot be.
    fn ref_image_read(&mut self) -> Result<(), cad_words::Text> {
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let Some(t) = self.ref_tool_mut() else {
            return Ok(());
        };
        let Some(mut field) = t.entry.take() else {
            return Ok(());
        };
        let typed = field
            .read(&cad_core::units::Vars(&vars))
            .and_then(|v| t.set(t.field, v.value()));
        if let Err(e) = typed {
            field.error = Some(e);
            t.entry = Some(field);
            return Err(words::FIX_THE_VALUE_FIRST.into());
        }
        Ok(())
    }

    /// OK: a value typed goes in first, then the image is made, or changed,
    /// one step of the part's Undo.
    fn ref_image_accept(&mut self) -> Result<(), cad_words::Text> {
        // one only looked at closes
        if self.ref_image_tool().is_some_and(|t| t.viewing) {
            self.ref_image_drop();
            return Ok(());
        }
        self.ref_image_read()?;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(t) = d.ref_image_tool.as_ref() else {
            return Ok(());
        };
        if let Some(why) = t.ok_waits() {
            return Err(why.into());
        }
        let editing = t.editing;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        let id = match editing {
            Some(id) => id,
            None => d.new_image(),
        };
        let Some(image) = d.ref_image_tool.take().and_then(|t| t.image(id)) else {
            return Ok(());
        };
        d.ref_drag = None;
        d.gizmo = Default::default();
        let step = if editing.is_some() {
            words::EDIT_REFERENCE_IMAGE
        } else {
            words::REFERENCE_IMAGE
        };
        let made = self.change_ref_images(step, |images| images.put(image));
        // Show Me How's OK step done: no feature to wait for
        self.guide_closed(doc, cad_tools::REFERENCE_IMAGE.id, made.is_ok(), None);
        made
    }

    /// Cancel: a value being typed goes first; then the tool, nothing kept.
    fn ref_image_cancel(&mut self) -> Result<(), cad_words::Text> {
        let Some(t) = self.ref_tool_mut() else {
            return Ok(());
        };
        if t.entry.take().is_some() {
            return Ok(());
        }
        self.ref_image_drop();
        Ok(())
    }

    /// The tool closed with nothing kept: Cancel, or another tool started
    /// while it waited for its plane or picture. Show Me How's steps in it
    /// are to be done again.
    pub(crate) fn ref_image_drop(&mut self) {
        let Some(d) = self.active_mut() else { return };
        let doc = d.id;
        if d.ref_image_tool.take().is_none() {
            return;
        }
        d.ref_drag = None;
        d.gizmo = Default::default();
        self.guide_closed(doc, cad_tools::REFERENCE_IMAGE.id, false, None);
    }

    /// Hide or Show from an image's eye: what shows, as a body's Hide is.
    fn ref_image_toggle(&mut self, id: ImageId) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.ref_images.get(id).is_none() {
            return Err(words::NO_SUCH_REFERENCE_IMAGE.into());
        }
        let before = d.shown_now();
        let key = image_key(id);
        let show = d.hidden.contains(&key);
        if show {
            d.hidden.remove(&key);
        } else {
            d.hidden.insert(key);
        }
        self.keep_shown(before, if show { words::SHOW } else { words::HIDE });
        Ok(())
    }

    /// Delete from an image's menu: one step of the part's Undo.
    fn ref_image_delete(&mut self, id: ImageId) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.ref_images.get(id).is_none() {
            return Err(words::NO_SUCH_REFERENCE_IMAGE.into());
        }
        if d.ref_image_tool.is_some() {
            return Err(FINISH_FIRST.into());
        }
        self.change_ref_images(words::DELETE_REFERENCE_IMAGE, |images| {
            images.remove(id);
        })
    }

    /// A change to the part's reference images (`f`), one step of its Undo
    /// called `step`, the part changed: never in what Imbrex holds
    /// read-only.
    fn change_ref_images(
        &mut self,
        step: impl Into<StepName>,
        f: impl FnOnce(&mut RefImages),
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        if d.state.part.is_none() || d.state.assembly.is_some() {
            return Err(words::REFERENCE_IMAGES_ARE_A_PARTS_OPEN.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let before = d.ref_images.clone();
        f(&mut d.ref_images);
        let after = d.ref_images.clone();
        if after == before {
            return Ok(());
        }
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps.insert(
            number,
            crate::part_state::AppStep::RefImages(Box::new(before), Box::new(after)),
        );
        self.send_library_step(doc, step, number, vec![]);
        Ok(())
    }

    /// An image's menu, from its row in the Outliner.
    pub fn open_ref_image_menu(&mut self, id: ImageId, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let Some(image) = d.ref_images.get(id) else {
            return;
        };
        if d.ref_image_tool.is_some() || !matches!(d.mode, Mode::Model) {
            return;
        }
        use crate::menus::{MenuEntry, MenuItem};
        let args = json!({ "image": id });
        let hidden = d.ref_image_hidden(id);
        let lost = d.plane_of(&image.plane).is_none();
        let entries: Vec<MenuEntry> = vec![
            MenuItem::new(
                if lost {
                    words::RE_ATTACH.text()
                } else {
                    words::EDIT.text()
                },
                "reference-image",
                "ref_image.edit",
                args.clone(),
            )
            .no_keys()
            .into(),
            MenuItem::new(
                if hidden {
                    words::SHOW.text()
                } else {
                    words::HIDE.text()
                },
                if hidden { "eye" } else { "hide" },
                "ref_image.toggle_visible",
                args.clone(),
            )
            .no_keys()
            .into(),
            MenuEntry::Separator,
            MenuItem::new(words::DELETE.text(), "trash", "ref_image.delete", args)
                .no_keys()
                .into(),
        ];
        self.menu = Some(crate::menus::OpenMenu::new(at, entries));
    }

    /// Show Me How's Do This Step for Me on a step of the tool: the commands
    /// its clicks run. The plane named goes into its box,
    /// the picture is asked for (the user's own file), a value is typed as
    /// the user would type it, the switch set, OK clicked.
    pub(crate) fn ref_image_do_step(
        &mut self,
        aim: cad_script::show_me::Aim,
        refs: &[cad_core::ids::ElementRef],
    ) -> Result<(), cad_words::Text> {
        use cad_commands::CommandId;
        use cad_script::show_me::{Aim, Choice};
        match aim {
            Aim::Pick { input: "plane", .. } => {
                let r = refs
                    .first()
                    .ok_or(cad_words::Text::from(words::THIS_STEP_DOES_NOT_SAY_WHICH))?;
                self.execute(CommandId("ref_image.box"), Value::Null)?;
                self.execute(
                    CommandId("ref_image.plane"),
                    json!({ "plane": r.object.to_string() }),
                )
            }
            Aim::Pick { input: "image", .. } => {
                self.execute(CommandId("ref_image.choose"), Value::Null)
            }
            Aim::Value { param, to: Some(v) } => {
                let field = Field::from_word(param)
                    .ok_or(cad_words::Text::from(words::THE_TOOL_HAS_NO_SUCH_VALUE))?;
                self.execute(CommandId("ref_image.type"), json!({ "field": param }))?;
                let units = self.units();
                let t = self
                    .ref_tool_mut()
                    .ok_or(cad_words::Text::from(words::START_REFERENCE_IMAGE_FIRST))?;
                t.entry = Some(crate::value_field::ValueField::open(
                    v,
                    None,
                    field.kind(),
                    units,
                    &cad_core::units::NoScope,
                ));
                self.ref_image_read()
            }
            Aim::Option {
                option: "keep_aspect",
                to: Some(Choice::On(on)),
            } => {
                let now = self.ref_image_tool().map(|t| t.keep_aspect);
                match now {
                    Some(k) if k != on => self.execute(CommandId("ref_image.aspect"), Value::Null),
                    Some(_) => Ok(()),
                    None => Err(words::START_REFERENCE_IMAGE_FIRST.into()),
                }
            }
            Aim::Ok => self.execute(CommandId("ref_image.accept"), Value::Null),
            _ => Err(words::THIS_STEP_IS_DONE_BY_DOING.into()),
        }
    }

    /// The keys while the tool runs: a digit types the value last typed,
    /// the field takes what is typed, Tab goes on to the next value (with
    /// none open, to the plane's box and from it to X1), Enter is OK and
    /// Esc Cancel (the field's first). Other keys are the app's.
    pub(crate) fn ref_image_key(&mut self, key: &str, ch: Option<char>, cmd: bool) -> bool {
        let units = self.units();
        let Some(t) = self.ref_tool_mut() else {
            return false;
        };
        use crate::value_field::Keyed;
        // only looked at: Enter and Esc close it, and nothing is typed
        if t.viewing {
            return match key {
                "enter" => {
                    self.run("ref_image.accept", Value::Null);
                    true
                }
                "escape" => {
                    self.run("ref_image.cancel", Value::Null);
                    true
                }
                _ => false,
            };
        }
        if t.entry.is_none() {
            if let Some(c) = ch.filter(|_| !cmd)
                && crate::value_field::starts_value(c)
            {
                t.entry = Some(crate::value_field::ValueField::starting(
                    c,
                    t.field.kind(),
                    units,
                ));
                return true;
            }
            return match key {
                // Tab: clicks to the plane's box, and from it on to X1
                "tab" if !t.picking_plane => {
                    t.picking_plane = true;
                    true
                }
                "tab" => {
                    t.picking_plane = false;
                    let _ = self.ref_image_type(Field::Edge(model::Edge::X1));
                    true
                }
                "enter" => {
                    self.run("ref_image.accept", Value::Null);
                    true
                }
                "escape" => {
                    self.run("ref_image.cancel", Value::Null);
                    true
                }
                _ => false,
            };
        }
        match crate::value_field::field_key(&mut t.entry, key, ch) {
            Keyed::Enter => {
                self.run("ref_image.accept", Value::Null);
                true
            }
            Keyed::Tab => {
                let next = self.ref_image_tool().map(|t| t.field.next());
                if self.ref_image_read().is_ok()
                    && let Some(next) = next
                {
                    let _ = self.ref_image_type(next);
                }
                true
            }
            Keyed::Taken => true,
            Keyed::Not => !cmd,
        }
    }

    /// A click anywhere confirms the value typed, as Tab would.
    pub(crate) fn commit_ref_image_typing(&mut self) -> bool {
        if self.ref_image_tool().is_none_or(|t| t.entry.is_none()) {
            return false;
        }
        let _ = self.ref_image_read();
        true
    }

    /// A press on a corner of the image the tool shows: its drag begins,
    /// nothing changed yet. False where the press is on none.
    pub fn ref_corner_press(&mut self, px: f64, py: f64, w: f64, h: f64) -> bool {
        let Some(d) = self.active_mut() else {
            return false;
        };
        let Some(corner) = d.ref_corner_at(px, py, w, h) else {
            return false;
        };
        let Some(t) = d.ref_image_tool.as_ref() else {
            return false;
        };
        let fixed = model::corners(&t.rect)[(corner + 2) % 4];
        d.ref_drag = Some(CornerDrag { corner, fixed });
        true
    }

    /// The pointer moved with a corner held: the corner follows it over
    /// the plane, the opposite one held, the picture's proportions kept
    /// where Maintain aspect ratio says so.
    pub fn ref_corner_drag_to(&mut self, px: f64, py: f64, w: f64, h: f64) {
        let Some(d) = self.active() else { return };
        let (Some(g), Some(t)) = (d.ref_drag.clone(), d.ref_image_tool.as_ref()) else {
            return;
        };
        let Some([o, x, y, n]) = t.plane.as_ref().and_then(|p| d.ref_image_frame(p)) else {
            return;
        };
        let Some(hit) = d.camera.pick_plane(px, py, w, h, o, n) else {
            return;
        };
        let far = model::FARTHEST;
        let to = [(hit - o).dot(x), (hit - o).dot(y)].map(|v| v.clamp(-far, far));
        let min = 2.0 * plane_size::PLANE_HANDLE_PX * d.camera.units_per_pixel(h);
        let rect = model::dragged(g.fixed, to, min, t.keep_aspect.then(|| t.aspect()));
        self.run("ref_image.rect", json!({ "rect": rect }));
    }

    /// The tool's gizmo dragged `by` in the model from where it was taken,
    /// the image's edges then `from`: the image moves over its plane by as
    /// much, rounded to `step`, its size kept.
    pub(crate) fn ref_image_moved(&mut self, from: [f64; 4], by: DVec3, step: f64) {
        let Some(d) = self.active() else { return };
        let Some([_, x, y, _]) = d
            .ref_image_tool
            .as_ref()
            .and_then(|t| t.plane.as_ref())
            .and_then(|p| d.ref_image_frame(p))
        else {
            return;
        };
        let far = model::FARTHEST;
        let snap = cad_render::gizmo::snap;
        let du = snap(by.dot(x), step).clamp(-far - from[0], far - from[2]);
        let dv = snap(by.dot(y), step).clamp(-far - from[1], far - from[3]);
        let rect = [from[0] + du, from[1] + dv, from[2] + du, from[3] + dv];
        self.run("ref_image.rect", json!({ "rect": rect }));
    }

    /// The corner let go.
    pub fn ref_corner_release(&mut self) {
        if let Some(d) = self.active_mut() {
            d.ref_drag = None;
        }
    }

    /// What the part's file keeps of its reference images: the list and
    /// the pictures they show, or nothing (`null`, which takes the sections
    /// out of a file that had them).
    pub(crate) fn ref_image_sections(d: &OpenDocument) -> [(&'static str, Value); 2] {
        if d.ref_images.is_empty() {
            return [
                (IMAGES_SECTION, Value::Null),
                (PICTURES_SECTION, Value::Null),
            ];
        }
        let pictures: serde_json::Map<String, Value> = d
            .ref_images
            .pictures()
            .into_iter()
            .filter_map(|id| {
                let p = d.ref_pictures.get(&id)?;
                Some((
                    id.to_string(),
                    json!(KeptPicture {
                        name: p.file_name.clone(),
                        data: (*p.text).clone(),
                    }),
                ))
            })
            .collect();
        [
            (IMAGES_SECTION, json!(d.ref_images)),
            (PICTURES_SECTION, Value::Object(pictures)),
        ]
    }

    /// A part's reference images from its file's sections: the list, and
    /// each picture kept beside it, read afterwards (`ref_read_kept`).
    pub(crate) fn ref_images_from_file(d: &mut OpenDocument, sections: &BTreeMap<String, Value>) {
        d.ref_images = sections
            .get(IMAGES_SECTION)
            .and_then(|v| serde_json::from_value::<RefImages>(v.clone()).ok())
            .map(RefImages::tidy)
            .unwrap_or_default();
        let kept: BTreeMap<String, KeptPicture> = sections
            .get(PICTURES_SECTION)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        for (id, k) in kept {
            let Ok(id) = id.parse::<PictureId>() else {
                continue;
            };
            d.ref_pictures.insert(
                id,
                Picture {
                    file_name: k.name,
                    text: Arc::new(k.data),
                    pixels: None,
                    failed: None,
                },
            );
        }
    }
}

/// What an image's row says after its name: that its plane is missing,
/// where it is.
pub fn row_note(d: &OpenDocument, image: &RefImage) -> Option<&'static str> {
    d.plane_of(&image.plane)
        .is_none()
        .then_some(words::PLANE_MISSING.text())
}
