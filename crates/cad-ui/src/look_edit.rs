//! A material or finish changed, or made, on the Library's page: the one
//! place a new version of a material is made. What is typed and dragged
//! changes a copy, which the page and its preview show; Save puts it in
//! the library, the organisation's as its next revision, and Cancel drops
//! it. One at a time. GPUI-free: `look_edit_views` draws it.

use crate::app_state::AppState;
use crate::app_state::library::{LibraryKind, look_of_key};
use crate::pdm_view::Field;
use crate::text_field::TextField;
use cad_core::mass::Fill;
use cad_core::materials::{Entry, Library, LookKind, Shelf};
use cad_core::units::{Quantity, Units};
use cad_words::ui::look_edit as words;
use serde_json::{Value, json};

pub const NAME: &str = "look.name";
pub const DENSITY: &str = "look.density";
pub const COLOUR: &str = "look.color";

/// Whether the page's field `key` takes a number.
pub(crate) fn takes_number(key: &str) -> bool {
    key.starts_with("look.") && key != NAME && key != COLOUR
}

/// What is being changed.
#[derive(Clone, Debug)]
pub struct LookEdit {
    pub kind: LookKind,
    pub id: String,
    /// The library with it as it is now.
    pub lib: Library,
    /// Whose library it is saved to.
    pub to: Shelf,
    /// It is not in a library yet.
    pub new: bool,
    /// On its way to the organisation's.
    pub saving: bool,
    /// Why what was typed, or the save, was refused.
    pub why: Option<cad_words::Text>,
    /// The row it was made from, shown again on Cancel.
    from: Option<String>,
}

impl LookEdit {
    /// The key of its row.
    pub fn key(&self) -> String {
        format!("{}:{}", self.kind.arg(), self.id)
    }

    pub fn name(&self) -> &str {
        self.lib.name_of(self.kind, &self.id).unwrap_or_default()
    }

    pub fn changed(&self, app: &Library) -> bool {
        self.new || !self.lib.same_as(app, self.kind, &self.id)
    }

    fn fill(&self) -> Option<&Fill> {
        let m = self.lib.material(&self.id)?;
        m.fill.as_ref().filter(|_| self.kind == LookKind::Material)
    }

    /// Its text fields, as they are drawn.
    pub fn fields(&self) -> Vec<&'static str> {
        let mut out = vec![NAME];
        out.extend_from_slice(match self.fill() {
            Some(Fill::Printed(_)) => &[
                "look.walls",
                "look.line",
                "look.infill",
                "look.top",
                "look.bottom",
                "look.layer",
            ],
            Some(Fill::Share { .. }) => &["look.share"],
            None => &[],
        });
        if self.kind == LookKind::Material {
            out.push(DENSITY);
        }
        out.push(COLOUR);
        out
    }

    /// What the text field `key` opens on, a number as it is kept.
    fn text(&self, key: &str, units: Units) -> String {
        match key {
            NAME => self.name().to_owned(),
            COLOUR => (self.lib.look_of(self.kind, &self.id))
                .map(|l| l.color.hex())
                .unwrap_or_default(),
            DENSITY => (self.lib.material(&self.id))
                .map(|m| units.number(m.density, Quantity::Density).kept().to_owned())
                .unwrap_or_default(),
            _ => {
                let prop = key.strip_prefix("look.").unwrap_or_default();
                self.fill()
                    .and_then(|f| crate::part_state::fill_text(f, prop, units))
                    .unwrap_or_default()
            }
        }
    }
}

impl AppState {
    /// The one being changed, where `key` is its row.
    pub fn look_edit_of(&self, key: &str) -> Option<&LookEdit> {
        let e = self.library_view.edit.as_deref()?;
        (e.key() == key).then_some(e)
    }

    /// The library that has the row `key` as the page shows it.
    pub fn look_library_of(&self, key: &str) -> &Library {
        self.look_edit_of(key).map_or(&*self.library, |e| &e.lib)
    }

    /// Whether the user can save to the organisation's library.
    pub fn look_to_org(&self) -> bool {
        self.library_org().is_some() && self.pdm.org_admin()
    }

    /// The material or finish changed on the page and not saved, which quitting
    /// would lose.
    pub fn look_unsaved(&self) -> Option<&LookEdit> {
        let edit = self.library_view.edit.as_deref();
        edit.filter(|e| e.changed(&self.library))
    }

    /// The commands of the Library's page that change an entry; `key`, the row
    /// they are of.
    pub(crate) fn look_edit_command(
        &mut self,
        id: &str,
        args: &Value,
        key: Option<String>,
    ) -> Result<(), cad_words::Text> {
        let text = |k: &str| args.get(k).and_then(Value::as_str);
        match id {
            // {"look": "material" | "finish", "like"?: the row copied}
            "library.new" => {
                let kind = text("look").and_then(LookKind::parse);
                let kind = kind.unwrap_or(LookKind::Material);
                let to = match self.look_to_org() {
                    true => Shelf::Organisation,
                    false => Shelf::Mine,
                };
                let mut lib = (*self.library).clone();
                let like = text("like").and_then(look_of_key).filter(|l| l.0 == kind);
                lib.add(kind, like.map(|l| l.1));
                let id = lib.ids(kind).pop().unwrap_or_default();
                self.look_edit_begin(kind, id, lib, to, true, key)?;
                // a name to replace
                let name = self.pdm.view.text(NAME).to_owned();
                self.pdm.view.field = Some(Field {
                    secret: false,
                    original: name.clone(),
                    buf: TextField::new(name, true),
                    key: NAME.to_owned(),
                });
                Ok(())
            }
            // {"key", "fill": "printed" | "share"}: a version of a material
            "library.version" => {
                let of = key.as_deref().and_then(look_of_key);
                let of = of.filter(|(k, _)| *k == LookKind::Material);
                let of = of.ok_or(words::SELECT_A_MATERIAL_FIRST)?.1.to_owned();
                let fill = match text("fill") {
                    Some("share") => Fill::Share { share: 0.1 },
                    _ => Fill::Printed(Default::default()),
                };
                let mut lib = (*self.library).clone();
                let id = (lib.add_version(&of, fill)).ok_or(words::SELECT_A_MATERIAL_FIRST)?;
                // beside its material, which goes nowhere with it
                let mine = self.library.shelf_of(LookKind::Material, &of) == Some(Shelf::Mine);
                let to = match self.look_to_org() && !mine {
                    true => Shelf::Organisation,
                    false => Shelf::Mine,
                };
                self.look_edit_begin(LookKind::Material, id, lib, to, true, key)
            }
            // {"key"}
            "library.open" => {
                let (kind, id) = (key.as_deref().and_then(look_of_key))
                    .map(|(k, id)| (k, id.to_owned()))
                    .ok_or(words::NOTHING_IS_BEING_EDITED)?;
                let to = (self.library.shelf_of(kind, &id))
                    .ok_or(words::A_BUILT_IN_ONE_IS_NOT_CHANGED)?;
                if to == Shelf::Organisation && !self.look_to_org() {
                    let why = cad_words::ui::look_library::ONLY_AN_ADMIN_SAVES_TO_THE;
                    return Err(why.into());
                }
                let lib = (*self.library).clone();
                self.look_edit_begin(kind, id, lib, to, false, key)
            }
            // {"prop", "value"}: `look.set`'s, "name", or "to": "mine" |
            // "organisation"
            "library.set" => {
                // what is typed counts first, as a click elsewhere has it
                self.pdm_commit_field();
                let prop = text("prop").unwrap_or_default().to_owned();
                let value = args.get("value").cloned().unwrap_or(Value::Null);
                let done = self.look_edit_set(&prop, &value);
                self.look_edit_said(done);
                Ok(())
            }
            "library.save" => {
                self.pdm_commit_field();
                let done = self.look_edit_save();
                self.look_edit_said(done);
                Ok(())
            }
            "library.cancel" => {
                self.pdm.view.field = None;
                if let Some(e) = self.library_view.edit.take()
                    && e.new
                    && let Some(from) = e.from
                {
                    self.library_view.picked.insert(LibraryKind::Material, from);
                }
                Ok(())
            }
            _ => Err(words::NOTHING_IS_BEING_EDITED.into()),
        }
    }

    fn look_edit_begin(
        &mut self,
        kind: LookKind,
        id: String,
        lib: Library,
        to: Shelf,
        new: bool,
        from: Option<String>,
    ) -> Result<(), cad_words::Text> {
        self.pdm_commit_field();
        // the one under way is not dropped for another
        if let Some(was) = &self.library_view.edit
            && (was.saving || was.changed(&self.library))
        {
            let (key, name) = (was.key(), was.name().to_owned());
            self.library_view.picked.insert(LibraryKind::Material, key);
            return Err(words::save_or_cancel_name_first(&name).into());
        }
        let e = LookEdit {
            kind,
            id,
            lib,
            to,
            new,
            saving: false,
            why: None,
            from,
        };
        self.library_view
            .picked
            .insert(LibraryKind::Material, e.key());
        self.library_view.edit = Some(Box::new(e));
        self.look_edit_texts();
        Ok(())
    }

    /// What was refused, said beside the properties.
    fn look_edit_said(&mut self, done: Result<(), cad_words::Text>) {
        if let Some(e) = &mut self.library_view.edit {
            e.why = done.err();
        }
    }

    /// The text fields say what the entry has, but the one being typed in.
    fn look_edit_texts(&mut self) {
        let units = self.default_units();
        let Some(e) = &self.library_view.edit else {
            return;
        };
        let typed = self.pdm.view.field.as_ref().map(|f| f.key.clone());
        let says: Vec<(&str, String)> = (e.fields().into_iter())
            .filter(|k| typed.as_deref() != Some(k))
            .map(|k| (k, e.text(k, units)))
            .collect();
        let texts = &mut self.pdm.view.texts;
        texts.extend(says.into_iter().map(|(k, v)| (k.to_owned(), v)));
    }

    /// A text field of it left: `key`'s text taken, or put back where it
    /// cannot be.
    pub(crate) fn look_edit_typed(&mut self, key: &str) {
        let units = self.default_units();
        let typed = self.pdm.view.text(key).trim().to_owned();
        let Some(e) = &self.library_view.edit else {
            return;
        };
        if typed == e.text(key, units) {
            return;
        }
        let prop = key.strip_prefix("look.").unwrap_or(key).to_owned();
        let done = self.look_edit_set(&prop, &json!(typed));
        self.look_edit_texts();
        self.look_edit_said(done);
    }

    fn look_edit_set(&mut self, prop: &str, value: &Value) -> Result<(), cad_words::Text> {
        let (units, org) = (self.default_units(), self.look_to_org());
        let e = (self.library_view.edit.as_mut()).ok_or(words::NOTHING_IS_BEING_EDITED)?;
        if e.saving {
            return Err(words::SAVING.into());
        }
        match prop {
            "name" => {
                let to = value.as_str().unwrap_or_default().trim();
                if to.is_empty() {
                    return Err(words::TYPE_A_NAME.into());
                }
                // one the library has is refused as it is saved
                let mut entry =
                    (e.lib.entry(e.kind, &e.id)).ok_or(words::NOTHING_IS_BEING_EDITED)?;
                match &mut entry {
                    Entry::Material(m) => m.name = to.to_owned(),
                    Entry::Finish(f) => f.name = to.to_owned(),
                }
                e.lib.put(entry);
            }
            "to" if e.new => {
                e.to = match value.as_str() {
                    Some("organisation") if org => Shelf::Organisation,
                    _ => Shelf::Mine,
                }
            }
            _ => {
                let base = e.lib.base_of(&e.id).map(|m| m.name.clone());
                let (kind, id) = (e.kind, e.id.clone());
                let base = base.unwrap_or_default();
                crate::part_state::set_prop(&mut e.lib, kind, &id, &base, prop, value, units)?;
            }
        }
        self.look_edit_texts();
        Ok(())
    }

    fn look_edit_save(&mut self) -> Result<(), cad_words::Text> {
        let e = (self.library_view.edit.as_mut()).ok_or(words::NOTHING_IS_BEING_EDITED)?;
        if e.saving {
            return Ok(());
        }
        if !e.changed(&self.library) {
            self.library_view.edit = None;
            return Ok(());
        }
        let (kind, id, to) = (e.kind, e.id.clone(), e.to);
        let mut own = Library::default();
        own.take_copy(&e.lib, kind, &id);
        // over the one it was, at the revision it was changed from
        if !e.new
            && let Some(mut entry) = own.entry(kind, &id)
        {
            match &mut entry {
                Entry::Material(m) => m.from = Some(id.clone()),
                Entry::Finish(f) => f.from = Some(id.clone()),
            }
            own.put(entry);
        }
        e.saving = to == Shelf::Organisation;
        let done = self.save_looks(None, &own, kind, &id, to);
        match (&done, to) {
            (Ok(()), Shelf::Mine) => self.look_edit_saved(&id, true),
            (Ok(()), Shelf::Organisation) => {}
            (Err(_), _) => self.look_edit_saved(&id, false),
        }
        done
    }

    /// The entry `id` was saved, or could not be: what was changed stays then.
    pub(crate) fn look_edit_saved(&mut self, id: &str, done: bool) {
        let e = self.library_view.edit.as_mut().filter(|e| e.id == id);
        match (e, done) {
            (Some(_), true) => self.library_view.edit = None,
            (Some(e), false) => e.saving = false,
            (None, _) => {}
        }
        // Quit's Save All waited for it
        if self.files.quitting.as_ref().is_some_and(|q| q.saving) {
            if done {
                self.continue_quit();
            } else {
                self.files.quitting = None;
                self.library_show(LibraryKind::Material);
            }
        }
    }
}
