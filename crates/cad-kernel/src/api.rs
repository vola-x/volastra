//! Typed wrappers over [`KernelClient::call`]. One method per protocol method
//! that the UI uses; keep them thin and keep the names aligned with
//! `cad_protocol::methods`.

use crate::client::KernelClient;
use crate::error::KernelError;
use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::{
    configuration, doc, drawing, feature, kernel, object, part, property, shape, sketch, variable,
};
use cad_words::kernel::api as words;
use serde_json::json;
use std::path::{Path, PathBuf};

/// A reply that is a part's bodies meshed (`configuration.mesh`,
/// `merge.look`).
fn meshed(
    reply: crate::client::Reply,
) -> Result<(TessellatedShape, Vec<configuration::MeshBody>), KernelError> {
    let mut result: configuration::MeshResult = reply.parse()?;
    if result.mesh.attachments.is_empty() {
        result.mesh.attachments = reply.attachment_metas.clone();
    }
    let shape = TessellatedShape::decode(result.mesh, &reply.attachments)?;
    Ok((shape, result.bodies))
}

impl KernelClient {
    pub async fn hello(&self) -> Result<kernel::HelloResult, KernelError> {
        self.call_typed(kernel::HELLO, json!({})).await
    }

    pub async fn shutdown(&self) -> Result<(), KernelError> {
        self.call(kernel::SHUTDOWN, json!({})).await.map(|_| ())
    }

    /// A new document; `part` gives it one body, ready to sketch on.
    pub async fn doc_new(&self, label: &str, part: bool) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::NEW,
            doc::NewParams {
                label: label.to_owned(),
                part,
                assembly: false,
                template: false,
                algorithmic: false,
                script: None,
                content: None,
            },
        )
        .await
    }

    /// A new sketch entity template: one sketch on the
    /// top plane, empty.
    /// `content`: what it starts with, else an empty sketch.
    pub async fn doc_new_template(
        &self,
        label: &str,
        content: Option<cad_protocol::sketch::TemplateCopy>,
    ) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::NEW,
            doc::NewParams {
                label: label.to_owned(),
                template: true,
                content: content.map(Box::new),
                ..Default::default()
            },
        )
        .await
    }

    /// Opens an undo step called `name`, English in every language
    /// ([`cad_words::StepName`]).
    pub async fn transaction_begin(
        &self,
        id: DocId,
        name: impl Into<cad_words::StepName>,
    ) -> Result<(), KernelError> {
        self.call(
            doc::TRANSACTION_BEGIN,
            doc::TransactionParams {
                doc: id,
                name: name.into(),
            },
        )
        .await
        .map(|_| ())
    }

    pub async fn transaction_commit(&self, id: DocId) -> Result<(), KernelError> {
        self.call(doc::TRANSACTION_COMMIT, doc::DocParams { doc: id })
            .await
            .map(|_| ())
    }

    pub async fn transaction_abort(&self, id: DocId) -> Result<(), KernelError> {
        self.call(doc::TRANSACTION_ABORT, doc::DocParams { doc: id })
            .await
            .map(|_| ())
    }

    /// The open transaction's part as the branch merged into it comes to
    /// (`cad_protocol::merge`).
    pub async fn merge_set(
        &self,
        params: cad_protocol::merge::SetParams,
    ) -> Result<cad_protocol::merge::SetResult, KernelError> {
        self.call_typed(cad_protocol::merge::SET, params).await
    }

    /// `merge.look`: a version's file as the part it is, meshed.
    pub async fn merge_look(
        &self,
        params: cad_protocol::merge::LookParams,
    ) -> Result<
        (
            TessellatedShape,
            Vec<configuration::MeshBody>,
            std::collections::BTreeMap<ObjectName, u32>,
        ),
        KernelError,
    > {
        let reply = self.call(cad_protocol::merge::LOOK, &params).await?;
        let lines = reply.result.get("lines").cloned();
        let lines = lines.and_then(|v| serde_json::from_value(v).ok());
        let (shape, bodies) = meshed(reply)?;
        Ok((shape, bodies, lines.unwrap_or_default()))
    }

    pub async fn object_delete(
        &self,
        id: DocId,
        object: &ObjectName,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(
            object::DELETE,
            object::ObjectParams {
                doc: id,
                object: object.clone(),
            },
        )
        .await
    }

    pub async fn doc_open(&self, path: &Path) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::OPEN,
            doc::OpenParams {
                path: path.to_owned(),
                recovered: None,
                rebuild_later: false,
                inside: None,
            },
        )
        .await
    }

    /// Opens a part answering once its file is read, before what it must
    /// rebuild is built: `rebuild` in the answer says what;
    /// [`KernelClient::doc_rebuild`] builds it.
    pub async fn doc_open_later(&self, path: &Path) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::OPEN,
            doc::OpenParams {
                path: path.to_owned(),
                recovered: None,
                rebuild_later: true,
                inside: None,
            },
        )
        .await
    }

    /// Builds what a part opened with its rebuild later must build,
    /// `doc.progress` events saying how far.
    pub async fn doc_rebuild(&self, doc: DocId) -> Result<DocumentState, KernelError> {
        self.call_typed(doc::REBUILD, doc::DocParams { doc }).await
    }

    /// Opens an autosave as the document it is a copy of.
    pub async fn doc_open_recovered(
        &self,
        path: &Path,
        recovered: doc::Recovered,
    ) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::OPEN,
            doc::OpenParams {
                path: path.to_owned(),
                recovered: Some(recovered),
                rebuild_later: false,
                inside: None,
            },
        )
        .await
    }

    /// Opens a document again after its engine or the app stopped: from its
    /// file, or from its autosave (`recovered`); an assembly's own parts are
    /// where they were (`inside`, `Assembly::inside`).
    pub async fn doc_open_again(
        &self,
        path: &Path,
        recovered: Option<doc::Recovered>,
        inside: Option<PathBuf>,
    ) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::OPEN,
            doc::OpenParams {
                path: path.to_owned(),
                recovered,
                rebuild_later: false,
                inside,
            },
        )
        .await
    }

    /// A part made from a STEP file: a new part named after
    /// the file with an Import of it (Import1), as File > Open makes it,
    /// built without reporting; the document.
    pub async fn import_part(&self, path: &Path) -> Result<doc::DocInfo, KernelError> {
        let label = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Imported".into());
        let info = self.doc_new(&label, true).await?;
        self.feature_create(feature::CreateParams {
            doc: info.id,
            call: feature::ToolCall::of(&cad_tools::IMPORT)
                .with_text("file", &path.to_string_lossy())
                .with_switch("hidden", true),
            label: None,
            scope: feature::Scope::All,
            expressions: Default::default(),
            progress: None,
        })
        .await?;
        Ok(info)
    }

    /// Stops a long request in flight (`kernel.stop`), without waiting.
    pub fn kernel_stop(&self) {
        self.send(kernel::STOP, json!({}));
    }

    pub async fn doc_list(&self) -> Result<Vec<doc::DocInfo>, KernelError> {
        self.call_typed(doc::LIST, json!({})).await
    }

    /// Names the document (and its part) `name`, its file's name aside:
    /// never an undo step (the PDM's title).
    pub async fn doc_rename(&self, id: DocId, name: &str) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::RENAME,
            doc::RenameParams {
                doc: id,
                name: name.to_owned(),
            },
        )
        .await
    }

    /// The document is `path` from now on, nothing written, its name kept
    /// (`doc.set_file`).
    pub async fn doc_set_file(
        &self,
        id: DocId,
        path: &std::path::Path,
    ) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::SET_FILE,
            doc::SetFileParams {
                doc: id,
                path: path.to_owned(),
            },
        )
        .await
    }

    pub async fn doc_close(&self, id: DocId) -> Result<(), KernelError> {
        self.call(doc::CLOSE, doc::DocParams { doc: id })
            .await
            .map(|_| ())
    }

    pub async fn doc_save(
        &self,
        id: DocId,
        path: Option<&Path>,
    ) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::SAVE,
            doc::SaveParams {
                doc: id,
                path: path.map(Path::to_owned),
                ..Default::default()
            },
        )
        .await
    }

    /// Save, Save As or a copy, with the app's data and the view state
    /// (`doc::SaveParams`).
    pub async fn doc_save_with(
        &self,
        params: doc::SaveParams,
    ) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(doc::SAVE, params).await
    }

    /// The app's data in the document's file, by section.
    pub async fn doc_data(&self, id: DocId) -> Result<doc::DataResult, KernelError> {
        self.call_typed(doc::DATA, doc::DocParams { doc: id }).await
    }

    pub async fn doc_tree(&self, id: DocId) -> Result<DocumentState, KernelError> {
        self.call_typed(doc::TREE, doc::DocParams { doc: id }).await
    }

    pub async fn doc_recompute(&self, id: DocId) -> Result<doc::RecomputeResult, KernelError> {
        self.call_typed(doc::RECOMPUTE, doc::DocParams { doc: id })
            .await
    }

    pub async fn doc_undo(&self, id: DocId) -> Result<DocumentState, KernelError> {
        self.call_typed(doc::UNDO, doc::DocParams { doc: id }).await
    }

    pub async fn doc_redo(&self, id: DocId) -> Result<DocumentState, KernelError> {
        self.call_typed(doc::REDO, doc::DocParams { doc: id }).await
    }

    pub async fn object_properties(
        &self,
        id: DocId,
        object: &ObjectName,
    ) -> Result<object::PropertiesResult, KernelError> {
        self.call_typed(
            object::PROPERTIES,
            object::ObjectParams {
                doc: id,
                object: object.clone(),
            },
        )
        .await
    }

    pub async fn object_set_visible(
        &self,
        id: DocId,
        object: &ObjectName,
        visible: bool,
    ) -> Result<(), KernelError> {
        self.call(
            object::SET_VISIBLE,
            object::SetVisibleParams {
                doc: id,
                object: object.clone(),
                visible,
            },
        )
        .await
        .map(|_| ())
    }

    /// Renames an object the user sees (a feature, a sketch).
    pub async fn object_set_label(
        &self,
        id: DocId,
        object: &ObjectName,
        label: &str,
    ) -> Result<(), KernelError> {
        self.call(
            object::SET_LABEL,
            object::SetLabelParams {
                doc: id,
                object: object.clone(),
                label: label.to_owned(),
            },
        )
        .await
        .map(|_| ())
    }

    /// What the part's sheet metal bodies come to flat (capability
    /// `sheet_metal`): looking at it changes nothing of the part.
    pub async fn part_flat(&self, doc: DocId) -> Result<part::FlatResult, KernelError> {
        self.call_typed(part::FLAT, part::FlatParams { doc }).await
    }

    /// `part.collapse`: every feature folded into the Base, one undo step
    /// (capability `part.free`).
    pub async fn part_collapse(&self, doc: DocId) -> Result<DocumentState, KernelError> {
        self.call_typed(part::COLLAPSE, part::CollapseParams { doc, shown: None })
            .await
    }

    /// `part.set_mode`: the part to Free mode or back to Features mode, one
    /// undo step; with `collapse`, its features folded in first,
    /// in the same step (Convert to Freeform…), the curves of `shown` kept
    /// (none: of what the engine shows).
    pub async fn part_set_mode(
        &self,
        doc: DocId,
        mode: cad_core::document::PartMode,
        collapse: bool,
        shown: Option<Vec<ObjectName>>,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(
            part::SET_MODE,
            part::SetModeParams {
                doc,
                mode,
                collapse,
                shown,
            },
        )
        .await
    }

    /// `part.remake`: Free mode's Edit of a body a tool made, inside the
    /// transaction the app opened: the feature to edit.
    pub async fn part_remake(
        &self,
        doc: DocId,
        body: ObjectName,
    ) -> Result<part::RemakeResult, KernelError> {
        self.call_typed(part::REMAKE, part::RemakeParams { doc, body })
            .await
    }

    /// The part's bodies as STEP, STL or 3MF (capability `export`).
    pub async fn part_export(
        &self,
        params: part::ExportParams,
    ) -> Result<part::ExportResult, KernelError> {
        self.call_typed(part::EXPORT, params).await
    }

    /// Every bend of each sheet body at the bar.
    pub async fn part_sheet_checks(
        &self,
        doc: DocId,
    ) -> Result<part::SheetChecksResult, KernelError> {
        self.call_typed(part::SHEET_CHECKS, part::SheetChecksParams { doc })
            .await
    }

    pub async fn part_set_sheet_limits(
        &self,
        params: part::SetSheetLimitsParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(part::SET_SHEET_LIMITS, params).await
    }

    pub async fn part_bends(&self, doc: DocId) -> Result<part::BendsResult, KernelError> {
        self.call_typed(part::BENDS, part::BendsParams { doc })
            .await
    }

    pub async fn part_set_bend(
        &self,
        params: part::SetBendParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(part::SET_BEND, params).await
    }

    pub async fn part_set_sheet_rule(
        &self,
        params: part::SetSheetRuleParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(part::SET_SHEET_RULE, params).await
    }

    pub async fn part_set_bodies(
        &self,
        params: part::SetBodiesParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(part::SET_BODIES, params).await
    }

    pub async fn part_library_step(
        &self,
        params: part::LibraryStepParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(part::LIBRARY_STEP, params).await
    }

    /// Features and sketches deleted together, one undo step; asked, a
    /// delete that breaks anything is taken back and says what.
    pub async fn part_delete_features(
        &self,
        params: part::DeleteFeaturesParams,
    ) -> Result<part::DeleteFeaturesResult, KernelError> {
        self.call_typed(part::DELETE_FEATURES, params).await
    }

    /// `variable.set`: makes or changes a part variable.
    pub async fn variable_set(
        &self,
        params: variable::SetParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(variable::SET, params).await
    }

    /// `variable.rename`: the variable and every use of it.
    pub async fn variable_rename(
        &self,
        params: variable::RenameParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(variable::RENAME, params).await
    }

    /// `variable.delete`: refused while anything uses it.
    pub async fn variable_delete(
        &self,
        params: variable::DeleteParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(variable::DELETE, params).await
    }

    /// `configuration.add`: a copy of the one showing, shown.
    pub async fn configuration_add(
        &self,
        params: configuration::AddParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::ADD, params).await
    }

    /// `configuration.rename`.
    pub async fn configuration_rename(
        &self,
        params: configuration::RenameParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::RENAME, params).await
    }

    /// `configuration.delete`: the default never.
    pub async fn configuration_delete(
        &self,
        params: configuration::IdParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::DELETE, params).await
    }

    /// `configuration.set_default`: the one a new use shows.
    pub async fn configuration_set_default(
        &self,
        params: configuration::IdParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SET_DEFAULT, params).await
    }

    /// `configuration.set_display_only`.
    pub async fn configuration_set_display_only(
        &self,
        params: configuration::DisplayOnlyParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SET_DISPLAY_ONLY, params)
            .await
    }

    /// `configuration.move`: its place in the list.
    pub async fn configuration_move(
        &self,
        params: configuration::MoveParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::MOVE, params).await
    }

    /// `configuration.show`: the document becomes it; what differs is built.
    pub async fn configuration_show(
        &self,
        params: configuration::IdParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SHOW, params).await
    }

    /// `configuration.vary_material`: a body's material per configuration, or once.
    pub async fn configuration_vary_material(
        &self,
        params: configuration::VaryMaterialParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::VARY_MATERIAL, params).await
    }

    /// `configuration.set_material`: a body's material in one configuration.
    pub async fn configuration_set_material(
        &self,
        params: configuration::SetMaterialParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SET_MATERIAL, params).await
    }

    /// `configuration.set_use`: which configuration of its part each
    /// component uses, in one of the assembly's configurations.
    pub async fn configuration_set_use(
        &self,
        params: configuration::SetUseParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SET_USE, params).await
    }

    /// `configuration.set_property`: a property of one configuration.
    pub async fn configuration_set_property(
        &self,
        params: configuration::SetPropertyParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SET_PROPERTY, params).await
    }

    /// `property.add`: a property of the model's own.
    pub async fn property_add(
        &self,
        params: property::AddParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::ADD, params).await
    }

    /// `property.rename`: its key follows its name.
    pub async fn property_rename(
        &self,
        params: property::RenameParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::RENAME, params).await
    }

    /// `property.delete`, with every configuration's value of it.
    pub async fn property_delete(
        &self,
        params: property::KeyParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::DELETE, params).await
    }

    /// `property.move`: its place in its group.
    pub async fn property_move(
        &self,
        params: property::MoveParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::MOVE, params).await
    }

    /// `property.set`: the model's value.
    pub async fn property_set(
        &self,
        params: property::SetParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::SET, params).await
    }

    /// `property.set_required`.
    pub async fn property_set_required(
        &self,
        params: property::SetRequiredParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::SET_REQUIRED, params).await
    }

    /// `property.set_kind`.
    pub async fn property_set_kind(
        &self,
        params: property::SetKindParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::SET_KIND, params).await
    }

    /// `property.use_template`: the model uses its copy.
    pub async fn property_use_template(
        &self,
        params: property::UseTemplateParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::USE_TEMPLATE, params).await
    }

    pub async fn property_remove_template(
        &self,
        params: property::DocParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::REMOVE_TEMPLATE, params).await
    }

    /// `property.set_body_rule`: the part's rule for its bodies' part
    /// numbers or descriptions.
    pub async fn property_set_body_rule(
        &self,
        params: property::SetBodyRuleParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::SET_BODY_RULE, params).await
    }

    /// `property.set_body_role`: what bodies are.
    pub async fn property_set_body_role(
        &self,
        params: property::SetBodyRoleParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(property::SET_BODY_ROLE, params).await
    }

    /// `interface.offer`: a part's sketches and planes offered to other
    /// parts, or no longer.
    pub async fn interface_offer(
        &self,
        params: cad_protocol::interface::OfferParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(cad_protocol::interface::OFFER, params)
            .await
    }

    /// `interface.use`: other parts' items copied into a part, or copies
    /// of them brought up to date.
    pub async fn interface_use(
        &self,
        params: cad_protocol::interface::UseParams,
    ) -> Result<cad_protocol::interface::UseResult, KernelError> {
        self.call_typed(cad_protocol::interface::USE, params).await
    }

    /// `interface.apply`: a sketch's step that refers to items the part has
    /// no copy of yet, the copies made with it.
    pub async fn interface_apply(
        &self,
        params: cad_protocol::interface::ApplyParams,
    ) -> Result<cad_protocol::interface::ApplyResult, KernelError> {
        self.call_typed(cad_protocol::interface::APPLY, params)
            .await
    }

    /// `interface.break`: a copy made the part's own.
    pub async fn interface_break(
        &self,
        params: cad_protocol::interface::BreakParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(cad_protocol::interface::BREAK, params)
            .await
    }

    /// `interface.offered`: what a part offers in each configuration.
    pub async fn interface_offered(
        &self,
        params: cad_protocol::interface::OfferedParams,
    ) -> Result<cad_protocol::interface::OfferedResult, KernelError> {
        self.call_typed(cad_protocol::interface::OFFERED, params)
            .await
    }

    /// `assembly.interface`: what items of an assembly's parts are.
    pub async fn interface_read(
        &self,
        params: cad_protocol::interface::ReadParams,
    ) -> Result<cad_protocol::interface::ReadResult, KernelError> {
        self.call_typed(cad_protocol::interface::READ, params).await
    }

    /// `configuration.set_body`: a body's own rule, or one configuration's
    /// text for it.
    pub async fn configuration_set_body(
        &self,
        params: configuration::SetBodyParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SET_BODY, params).await
    }

    /// `configuration.build`: one not showing built in a copy, its status kept.
    pub async fn configuration_build(
        &self,
        params: configuration::IdParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::BUILD, params).await
    }

    /// `configuration.bake`: one configuration's geometry written to a
    /// file of its own; the features that fail there when it does not build.
    pub async fn configuration_bake(
        &self,
        params: configuration::BakeParams,
    ) -> Result<configuration::BakeResult, KernelError> {
        self.call_typed(configuration::BAKE, params).await
    }

    /// `configuration.mesh`: the part's bodies as one configuration, meshed
    /// whole (each face's body its lasting id), and each body's material
    /// there and own finish.
    pub async fn configuration_mesh(
        &self,
        params: configuration::MeshParams,
    ) -> Result<(TessellatedShape, Vec<configuration::MeshBody>), KernelError> {
        meshed(self.call(configuration::MESH, &params).await?)
    }

    /// `configuration.vary`: a variable takes a text per configuration, or one again.
    pub async fn configuration_vary(
        &self,
        params: configuration::VaryParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::VARY, params).await
    }

    /// `configuration.set_value`: what a variable is in one configuration.
    pub async fn configuration_set_value(
        &self,
        params: configuration::SetValueParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::SET_VALUE, params).await
    }

    /// `configuration.leave_out`: features left out of one, or put back.
    pub async fn configuration_leave_out(
        &self,
        params: configuration::LeaveOutParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(configuration::LEAVE_OUT, params).await
    }

    /// `configuration.table`: what varies, in each configuration asked for.
    pub async fn configuration_table(
        &self,
        params: configuration::TableParams,
    ) -> Result<configuration::Table, KernelError> {
        self.call_typed(configuration::TABLE, params).await
    }

    /// The shape's mesh. The engine is told which meshes this client
    /// has and sends only the others, a body each; one
    /// it names that is no longer kept is asked for again.
    pub async fn shape_tessellate(
        &self,
        mut params: shape::TessellateParams,
    ) -> Result<TessellatedShape, KernelError> {
        params.have = Some(self.meshes().keys());
        for _ in 0..2 {
            let reply = self.call(shape::TESSELLATE, &params).await?;
            let mut result: shape::TessellateResult = reply.parse()?;
            if result.attachments.is_empty() {
                result.attachments = reply.attachment_metas.clone();
            }
            if result.pieces.is_empty() {
                return Ok(TessellatedShape::decode(result, &reply.attachments)?);
            }
            let assembled = self.meshes().assemble(result, &reply.attachments)?;
            match assembled {
                Ok(shape) => return Ok(shape),
                Err(missing) => {
                    log::debug!("mesh piece {} no longer kept: asked again", missing.0);
                    params.have = Some(vec![]);
                }
            }
        }
        Err(KernelError::Pieces(
            words::A_MESH_ASKED_FOR_AGAIN_CAME.text().into(),
        ))
    }

    pub async fn shape_measure(
        &self,
        params: shape::MeasureParams,
    ) -> Result<shape::MeasureResult, KernelError> {
        self.call(shape::MEASURE, params).await?.parse()
    }

    /// The run of edges one stands for (`shape.edge_run`).
    pub async fn shape_edge_run(
        &self,
        params: shape::EdgeRunParams,
    ) -> Result<shape::EdgeRunResult, KernelError> {
        self.call(shape::EDGE_RUN, params).await?.parse()
    }

    /// What a selection gesture takes of the model (`shape.related`).
    pub async fn shape_related(
        &self,
        params: shape::RelatedParams,
    ) -> Result<shape::RelatedResult, KernelError> {
        self.call(shape::RELATED, params).await?.parse()
    }

    /// Where references are, as a tool takes them, building nothing.
    pub async fn shape_locate(
        &self,
        params: shape::LocateParams,
    ) -> Result<shape::LocateResult, KernelError> {
        self.call(shape::LOCATE, params).await?.parse()
    }

    pub async fn sketch_create(
        &self,
        params: sketch::CreateParams,
    ) -> Result<sketch::CreateResult, KernelError> {
        self.call_typed(sketch::CREATE, params).await
    }

    /// Edit Sketch Plane: the sketch on another plane or flat face.
    pub async fn sketch_set_support(
        &self,
        params: sketch::SetSupportParams,
    ) -> Result<sketch::GetResult, KernelError> {
        self.call_typed(sketch::SET_SUPPORT, params).await
    }

    /// The model under a sketch, projected into it (snapping, Project
    /// Geometry).
    pub async fn sketch_underlay(
        &self,
        params: sketch::UnderlayParams,
    ) -> Result<sketch::UnderlayResult, KernelError> {
        self.call_typed(sketch::UNDERLAY, params).await
    }

    pub async fn sketch_get(
        &self,
        id: DocId,
        sketch_name: &ObjectName,
    ) -> Result<sketch::GetResult, KernelError> {
        self.call_typed(
            sketch::GET,
            sketch::SketchParams {
                doc: id,
                sketch: sketch_name.clone(),
            },
        )
        .await
    }

    /// Every sketch of the document by key, the states of those whose key
    /// is not in `have`.
    pub async fn sketch_states(
        &self,
        id: DocId,
        have: Vec<String>,
    ) -> Result<sketch::StatesResult, KernelError> {
        self.call_typed(sketch::STATES, sketch::StatesParams { doc: id, have })
            .await
    }

    pub async fn sketch_apply(
        &self,
        params: sketch::ApplyParams,
    ) -> Result<sketch::ApplyResult, KernelError> {
        self.call_typed(sketch::APPLY, params).await
    }

    pub async fn sketch_move_point(
        &self,
        params: sketch::MovePointParams,
    ) -> Result<sketch::SketchState, KernelError> {
        self.call_typed(sketch::MOVE_POINT, params).await
    }

    /// Solves a sketch the app holds (a drawing's), with `ops` applied or
    /// a drag; nothing is kept in the engine (capability
    /// `sketch.detached_solve`).
    pub async fn sketch_solve_state(
        &self,
        params: sketch::SolveStateParams,
    ) -> Result<sketch::ApplyResult, KernelError> {
        self.call_typed(sketch::SOLVE_STATE, params).await
    }

    /// A sketch entity template file read, for a copy to be put down.
    pub async fn sketch_read_template(
        &self,
        path: &std::path::Path,
    ) -> Result<cad_protocol::sketch::TemplateCopy, KernelError> {
        self.call_typed(
            sketch::READ_TEMPLATE,
            sketch::ReadTemplateParams {
                path: path.to_owned(),
            },
        )
        .await
    }

    /// Save as Sketch Entity Template….
    pub async fn sketch_save_template(
        &self,
        params: sketch::SaveTemplateParams,
    ) -> Result<sketch::SaveTemplateResult, KernelError> {
        self.call_typed(sketch::SAVE_TEMPLATE, params).await
    }

    /// A template the part keeps, for a copy to be put down.
    pub async fn sketch_part_template(
        &self,
        doc: DocId,
        uid: String,
    ) -> Result<cad_protocol::sketch::TemplateCopy, KernelError> {
        self.call_typed(
            sketch::PART_TEMPLATE,
            sketch::PartTemplateParams { doc, uid },
        )
        .await
    }

    /// A file's or Imbrex's template kept in the part as one of its own.
    pub async fn sketch_keep_template(
        &self,
        doc: DocId,
        copy: cad_protocol::sketch::TemplateCopy,
    ) -> Result<cad_protocol::sketch::TemplateCopy, KernelError> {
        self.call_typed(
            sketch::KEEP_TEMPLATE,
            sketch::KeepTemplateParams { doc, copy },
        )
        .await
    }

    pub async fn sketch_rename_template(
        &self,
        params: sketch::RenameTemplateParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(sketch::RENAME_TEMPLATE, params).await
    }

    pub async fn sketch_delete_template(
        &self,
        doc: DocId,
        uid: String,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(
            sketch::DELETE_TEMPLATE,
            sketch::PartTemplateParams { doc, uid },
        )
        .await
    }

    /// Every copy in the part of a template made `copy`'s save or version.
    pub async fn sketch_update_copies(
        &self,
        doc: DocId,
        copy: cad_protocol::sketch::TemplateCopy,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(
            sketch::UPDATE_COPIES,
            sketch::KeepTemplateParams { doc, copy },
        )
        .await
    }

    /// What a template's document holds now.
    pub async fn sketch_held_template(
        &self,
        doc: DocId,
    ) -> Result<cad_protocol::sketch::TemplateCopy, KernelError> {
        self.call_typed(sketch::HELD_TEMPLATE, doc::DocParams { doc })
            .await
    }

    /// The part's template and every copy of it changed.
    pub async fn sketch_take_template(
        &self,
        params: sketch::TakeTemplateParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(sketch::TAKE_TEMPLATE, params).await
    }

    /// One of the part's written as a file.
    pub async fn sketch_write_template(
        &self,
        params: sketch::WriteTemplateParams,
    ) -> Result<(), KernelError> {
        self.call_typed(sketch::WRITE_TEMPLATE, params).await
    }

    pub async fn sketch_solve(
        &self,
        id: DocId,
        sketch_name: &ObjectName,
    ) -> Result<sketch::SolveReport, KernelError> {
        self.call_typed(
            sketch::SOLVE,
            sketch::SketchParams {
                doc: id,
                sketch: sketch_name.clone(),
            },
        )
        .await
    }

    /// A feature from its tool's call. Inside an
    /// open transaction this starts a feature session (see
    /// `feature::CREATE`).
    pub async fn feature_create(
        &self,
        params: feature::CreateParams,
    ) -> Result<feature::FeatureResult, KernelError> {
        self.call_typed(feature::CREATE, params).await
    }

    /// A feature built again from its tool's call.
    pub async fn feature_update(
        &self,
        params: feature::UpdateParams,
    ) -> Result<feature::FeatureResult, KernelError> {
        self.call_typed(feature::UPDATE, params).await
    }

    pub async fn feature_get(
        &self,
        params: feature::GetParams,
    ) -> Result<feature::GetResult, KernelError> {
        self.call_typed(feature::GET, params).await
    }

    pub async fn feature_set_tip(
        &self,
        params: feature::SetTipParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(feature::SET_TIP, params).await
    }

    /// A feature moved in the timeline, one undo step; refused with why.
    pub async fn feature_move(
        &self,
        params: feature::MoveParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(feature::MOVE, params).await
    }

    /// Features left out of the build or put back, one undo step.
    pub async fn feature_suppress(
        &self,
        params: feature::SuppressParams,
    ) -> Result<DocumentState, KernelError> {
        self.call_typed(feature::SUPPRESS, params).await
    }

    /// A hidden-line view of an object, optionally sectioned (capability
    /// `drawing.exact_projection`).
    pub async fn drawing_project(
        &self,
        params: drawing::ProjectParams,
    ) -> Result<drawing::ProjectResult, KernelError> {
        self.call_typed(drawing::PROJECT, params).await
    }

    /// Remembers model elements for a drawing; the ids are opaque.
    pub async fn drawing_reference_add(
        &self,
        params: drawing::ReferenceAddParams,
    ) -> Result<drawing::ReferenceAddResult, KernelError> {
        self.call_typed(drawing::REFERENCE_ADD, params).await
    }

    /// Each element's lasting id, or none where the part has none for it
    /// now: references `drawing_reference_resolve` finds
    /// again after a change. Writes nothing.
    pub async fn part_element_ids(
        &self,
        doc: DocId,
        object: ObjectName,
        elements: Vec<ElementName>,
    ) -> Result<Vec<Option<String>>, KernelError> {
        let r: part::ElementIdsResult = self
            .call_typed(
                part::ELEMENT_IDS,
                part::ElementIdsParams {
                    doc,
                    object,
                    elements,
                },
            )
            .await?;
        Ok(r.ids)
    }

    pub async fn drawing_reference_resolve(
        &self,
        id: DocId,
        refs: Vec<String>,
    ) -> Result<drawing::ResolveResult, KernelError> {
        self.drawing_reference_resolve_on(id, refs, None).await
    }

    /// [`Self::drawing_reference_resolve`] of an assembly `id` as one of its
    /// configurations, as the views its references are on are drawn (its
    /// references through components); none: as it shows.
    pub async fn drawing_reference_resolve_as(
        &self,
        id: DocId,
        refs: Vec<String>,
        configuration: Option<cad_core::ids::ConfigurationId>,
    ) -> Result<drawing::ResolveResult, KernelError> {
        self.call_typed(
            drawing::REFERENCE_RESOLVE,
            drawing::ReferencesParams {
                doc: id,
                refs,
                part: None,
                configuration,
                pieces: false,
            },
        )
        .await
    }

    /// [`Self::drawing_reference_resolve`] of a part `id`, a drawing's
    /// document, holds (`drawing.published`), or none: `id` is the part's.
    /// [`Self::drawing_reference_resolve`] giving every piece descended
    /// from each id, the one keeping it too (a face's finish on both pieces
    /// of a face split).
    pub async fn drawing_reference_pieces(
        &self,
        id: DocId,
        refs: Vec<String>,
    ) -> Result<drawing::ResolveResult, KernelError> {
        self.call_typed(
            drawing::REFERENCE_RESOLVE,
            drawing::ReferencesParams {
                doc: id,
                refs,
                part: None,
                configuration: None,
                pieces: true,
            },
        )
        .await
    }

    pub async fn drawing_reference_resolve_on(
        &self,
        id: DocId,
        refs: Vec<String>,
        part: Option<drawing::HeldPart>,
    ) -> Result<drawing::ResolveResult, KernelError> {
        self.call_typed(
            drawing::REFERENCE_RESOLVE,
            drawing::ReferencesParams {
                doc: id,
                refs,
                part,
                configuration: None,
                pieces: false,
            },
        )
        .await
    }

    pub async fn drawing_reference_rebind(
        &self,
        params: drawing::RebindParams,
    ) -> Result<(), KernelError> {
        self.call(drawing::REFERENCE_REBIND, params)
            .await
            .map(|_| ())
    }

    pub async fn drawing_reference_remove(
        &self,
        id: DocId,
        refs: Vec<String>,
    ) -> Result<(), KernelError> {
        self.drawing_reference_remove_on(id, refs, None).await
    }

    /// [`Self::drawing_reference_remove`] of a part `id`, a drawing's
    /// document, holds, or none: `id` is the part's.
    pub async fn drawing_reference_remove_on(
        &self,
        id: DocId,
        refs: Vec<String>,
        part: Option<drawing::HeldPart>,
    ) -> Result<(), KernelError> {
        self.call(
            drawing::REFERENCE_REMOVE,
            drawing::ReferencesParams {
                doc: id,
                refs,
                part,
                configuration: None,
                pieces: false,
            },
        )
        .await
        .map(|_| ())
    }

    /// A part's result sent from its engine to a drawing's document,
    /// only the bodies it lacks with their bytes (as an assembly's,
    /// `forward_part_result`): the drawing projects it in its own engine.
    pub async fn forward_part_to_drawing(
        &self,
        part: DocId,
        drawing: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
        configuration: Option<cad_core::ids::ConfigurationId>,
    ) -> Result<(), KernelError> {
        use cad_protocol::assembly::{PartHeldParams, PartHeldResult, PartResultParams};
        let held: PartHeldResult = self
            .call_typed(
                drawing::PART_HELD,
                PartHeldParams {
                    doc: drawing,
                    path,
                    uid,
                    configuration,
                    of: None,
                },
            )
            .await?;
        // as the configuration the view shows; none: the
        // part's default, whichever it shows
        let reply = self
            .call(
                part::RESULT,
                part::ResultParams {
                    doc: part,
                    have: held.versions,
                    // a drawing may lay its sheet metal flat
                    flats: true,
                    configuration,
                    arguments: None,
                    joints: false,
                },
            )
            .await?;
        let result: part::PartResult = reply.parse()?;
        let bytes: Vec<&[u8]> = reply.attachments.iter().map(Vec::as_slice).collect();
        self.call_with_attachments(
            drawing::PART_RESULT,
            PartResultParams {
                doc: drawing,
                result,
            },
            reply.attachment_metas.clone(),
            &bytes,
        )
        .await
        .map(|_| ())
    }

    /// A part whose tab closed, held by a drawing's document from its file
    /// (`drawing.part_closed`): read again only when the document does not
    /// hold it (made again after its engine restarted), so a projection or
    /// a reference after the close costs one ask.
    pub async fn hold_closed_part_in_drawing(
        &self,
        drawing: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
        configuration: Option<cad_core::ids::ConfigurationId>,
    ) -> Result<(), KernelError> {
        use cad_protocol::assembly::{PartHeldParams, PartHeldResult};
        let held: PartHeldResult = self
            .call_typed(
                drawing::PART_HELD,
                PartHeldParams {
                    doc: drawing,
                    path: path.clone(),
                    uid: uid.clone(),
                    configuration,
                    of: None,
                },
            )
            .await?;
        if held.versions.is_empty() {
            self.call(
                drawing::PART_CLOSED,
                PartHeldParams {
                    doc: drawing,
                    path,
                    uid,
                    configuration,
                    of: None,
                },
            )
            .await?;
        }
        Ok(())
    }

    /// The sheet metal bodies of a part whose tab closed, as a drawing's
    /// document holds it (read from its file first where it does not yet):
    /// what Flat Pattern lists while the tab is closed.
    pub async fn drawing_held_sheets(
        &self,
        drawing: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
        configuration: Option<cad_core::ids::ConfigurationId>,
    ) -> Result<Vec<cad_protocol::assembly::HeldSheet>, KernelError> {
        use cad_protocol::assembly::{PartHeldParams, PartHeldResult};
        self.hold_closed_part_in_drawing(drawing, path.clone(), uid.clone(), configuration)
            .await?;
        let held: PartHeldResult = self
            .call_typed(
                drawing::PART_HELD,
                PartHeldParams {
                    doc: drawing,
                    path,
                    uid,
                    configuration,
                    of: None,
                },
            )
            .await?;
        Ok(held.sheets)
    }

    /// A drawing's document told its part's tab closed (or was never
    /// open): it reads the part from its file.
    pub async fn drawing_part_closed(
        &self,
        drawing: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
    ) -> Result<(), KernelError> {
        self.call(
            drawing::PART_CLOSED,
            cad_protocol::assembly::PartHeldParams {
                doc: drawing,
                path,
                uid,
                configuration: None,
                of: None,
            },
        )
        .await
        .map(|_| ())
    }
}
