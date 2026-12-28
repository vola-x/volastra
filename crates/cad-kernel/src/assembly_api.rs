//! Typed wrappers for assemblies: inserting
//! components, mates, fixing, moving and solving.

use crate::client::KernelClient;
use crate::error::KernelError;
use cad_core::assembly::{Entity, Limits, MateAlign, MateKind, MateRef, Placement};
use cad_core::ids::{DocId, ObjectName};
use cad_protocol::assembly::{
    AssemblyResult, ENTITIES, EntitiesParams, EntitiesResult, FIX, FixParams, FlexibleParams,
    INSERT, InsertParams, MATE_CREATE, MATE_SUPPRESS, MATE_UPDATE, MOVE, MateCreateParams,
    MateUpdateParams, MoveParams, MovePhase, PartSource, Placed, Pull, RELINK, REPLACE,
    RelinkParams, ReplaceParams, SET_FLEXIBLE, SuppressParams, UPDATE,
};
use cad_protocol::assembly::{
    PART_CLOSED, PART_HELD, PART_RESULT, PartHeldParams, PartHeldResult, PartResultParams,
};
use cad_protocol::methods::doc;
use cad_protocol::methods::feature::{Expressions, PickRef, ToolCall};
use cad_protocol::methods::part as part_methods;
use cad_words::kernel::assembly_api as words;

/// A mate as a client asks for it: its kind, its two entities, which way
/// they point (none: as they point now, or as the mate edited had them), its
/// distance (mm) or angle (degrees), the distance taken the other way, and
/// the value as typed when it names variables. The wire carries it as its
/// tool's call (`cad_tools::MATE`, [`MateAsk::call`]; protocol 4).
#[derive(Clone, Debug, PartialEq)]
pub struct MateAsk {
    pub kind: MateKind,
    pub first: MateRef,
    pub second: MateRef,
    pub align: Option<MateAlign>,
    pub value: Option<f64>,
    pub flip: bool,
    /// How far a Distance or an Angle may go; `value` is then where to put it,
    /// none to leave it where it is.
    pub limits: Option<Limits>,
    /// Two origins, Coincident, their axes lined up too.
    pub align_axes: bool,
    pub expression: Option<String>,
}

impl MateAsk {
    /// A mate of `kind` between `first` and `second`, as they point now.
    pub fn new(kind: MateKind, first: MateRef, second: MateRef) -> Self {
        Self {
            kind,
            first,
            second,
            align: None,
            value: None,
            flip: false,
            limits: None,
            align_axes: false,
            expression: None,
        }
    }

    /// Its call, and the value as typed bound by its param's id.
    pub fn call(&self) -> (ToolCall, Expressions) {
        let pick = |r: &MateRef| {
            PickRef::of(
                r.component.clone(),
                r.pick_element().unwrap_or_default().as_str(),
            )
        };
        let tool = &cad_tools::MATE;
        let mut c = ToolCall::of(tool)
            .with_picks("entities", [pick(&self.first), pick(&self.second)])
            .with_choice("kind", kind_word(self.kind))
            .with_switch("flip", self.flip);
        if self.align_axes {
            c = c.with_switch("align_axes", true);
        }
        if let Some(a) = self.align {
            c = c.with_choice(
                "align",
                match a {
                    MateAlign::Aligned => "aligned",
                    MateAlign::AntiAligned => "anti_aligned",
                },
            );
        }
        let param = match self.kind {
            MateKind::Distance => Some("distance"),
            MateKind::Angle => Some("angle"),
            _ => None,
        };
        let mut bound = Expressions::new();
        if let (Some(id), Some(v)) = (param, self.value) {
            c = c.with_param(id, v);
            if let Some(text) = &self.expression {
                bound.insert(id.to_owned(), text.clone());
            }
        }
        if let (Some(id), Some(l)) = (param, &self.limits) {
            c = c.with_switch("limits", true);
            for (end, v, text) in [
                ("least", l.least, &l.least_expression),
                ("most", l.most, &l.most_expression),
            ] {
                let Some(v) = v else { continue };
                let id = format!("{id}_{end}");
                c = c.with_param(&id, v);
                if let Some(text) = text {
                    bound.insert(id, text.clone());
                }
            }
        }
        (c, bound)
    }

    /// The mate a call asks for (`call`, read back: the mock's), or why
    /// not.
    pub fn of_call(call: &ToolCall, bound: &Expressions) -> Result<Self, String> {
        let tool = &cad_tools::MATE;
        if call.tool != tool.id {
            return Err(words::tool_is_not_a_mates_call(&call.tool).to_string());
        }
        let entity = |p: &PickRef| {
            let element = p.element.as_str();
            MateRef::from_pick(&p.object, (!element.is_empty()).then_some(element))
        };
        let [first, second] = match call.input("entities") {
            [a, b] => [entity(a), entity(b)],
            _ => return Err(words::PICK_TWO_ENTITIES_TO_MATE.text().into()),
        };
        let kind = MateKind::ALL
            .into_iter()
            .find(|k| Some(kind_word(*k)) == call.chosen(tool, "kind"))
            .unwrap_or(MateKind::Coincident);
        let param = match kind {
            MateKind::Distance => Some("distance"),
            MateKind::Angle => Some("angle"),
            _ => None,
        };
        Ok(Self {
            kind,
            first,
            second,
            align: match call.choice("align") {
                Some("aligned") => Some(MateAlign::Aligned),
                Some("anti_aligned") => Some(MateAlign::AntiAligned),
                _ => None,
            },
            value: param.and_then(|id| call.param(id)),
            flip: call.is_on(tool, "flip"),
            limits: param.filter(|_| call.is_on(tool, "limits")).map(|id| {
                let (least, most) = (format!("{id}_least"), format!("{id}_most"));
                Limits {
                    least: call.param(&least),
                    most: call.param(&most),
                    least_expression: bound.get(&least).cloned(),
                    most_expression: bound.get(&most).cloned(),
                    about: None,
                }
            }),
            align_axes: kind == MateKind::Coincident && call.is_on(tool, "align_axes"),
            expression: param.and_then(|id| bound.get(id).cloned()),
        })
    }
}

/// A mate's kind as its choice's id.
pub fn kind_word(k: MateKind) -> &'static str {
    match k {
        MateKind::Coincident => "coincident",
        MateKind::Parallel => "parallel",
        MateKind::Perpendicular => "perpendicular",
        MateKind::Tangent => "tangent",
        MateKind::Concentric => "concentric",
        MateKind::Lock => "lock",
        MateKind::Distance => "distance",
        MateKind::Angle => "angle",
    }
}

impl KernelClient {
    /// A part's result carried from its own engine to the assembly's,
    /// as `part.result` gave it: only the bodies the
    /// assembly lacks come with bytes. A request naming a document goes to
    /// that document's engine, on a routed client as on any.
    pub async fn forward_part_result(
        &self,
        part: DocId,
        assembly: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
    ) -> Result<(), KernelError> {
        self.forward_part_result_of(part, assembly, path, uid, None)
            .await
    }

    /// [`Self::forward_part_result`], and first the configurations of the
    /// part that the assembly's configuration `of` uses:
    /// the part's engine builds each that is out of date as it is asked
    /// for, so the assembly's configuration stands built. What Rebuild All
    /// Configurations runs for a part open in an engine of its own.
    pub async fn forward_part_result_of(
        &self,
        part: DocId,
        assembly: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
        of: Option<cad_core::ids::ConfigurationId>,
    ) -> Result<(), KernelError> {
        let first: PartHeldResult = self
            .call_typed(
                PART_HELD,
                PartHeldParams {
                    doc: assembly,
                    path: path.clone(),
                    uid: uid.clone(),
                    configuration: None,
                    of: None,
                },
            )
            .await?;
        // each configuration of the part the assembly uses:
        // its default where it names none, or holds none of it yet
        let mut uses = first.uses.clone();
        if !uses.contains(&None) {
            uses.insert(0, None);
        }
        // those another of the assembly's configurations uses come first:
        // built as they are asked for, so what follows says they are
        if of.is_some() {
            let there: PartHeldResult = self
                .call_typed(
                    PART_HELD,
                    PartHeldParams {
                        doc: assembly,
                        path: path.clone(),
                        uid: uid.clone(),
                        configuration: None,
                        of,
                    },
                )
                .await?;
            let mut first_of_all: Vec<_> = there
                .uses
                .into_iter()
                .filter(|u| !uses.contains(u))
                .collect();
            first_of_all.append(&mut uses);
            uses = first_of_all;
        }
        // each set of an algorithmic part's arguments the assembly uses,
        // besides its defaults, which the configuration asked first is; a part of no arguments takes none of this
        // the configuration, the arguments and the outputs asked of each set
        type Ask = (
            Option<cad_core::ids::ConfigurationId>,
            std::collections::BTreeMap<String, serde_json::Value>,
            Option<Vec<String>>,
        );
        let mut asks: Vec<Ask> = uses
            .into_iter()
            .map(|c| (c, Default::default(), None))
            .collect();
        asks.extend(
            first
                .sets
                .iter()
                .map(|s| (None, s.arguments.clone(), Some(s.versions.clone()))),
        );
        for (configuration, arguments, held) in asks {
            let have = match (configuration, held) {
                (_, Some(versions)) => versions,
                (None, None) => first.versions.clone(),
                (Some(_), None) => {
                    let held: PartHeldResult = self
                        .call_typed(
                            PART_HELD,
                            PartHeldParams {
                                doc: assembly,
                                path: path.clone(),
                                uid: uid.clone(),
                                configuration,
                                of: None,
                            },
                        )
                        .await?;
                    held.versions
                }
            };
            let reply = self
                .call(
                    part_methods::RESULT,
                    part_methods::ResultParams {
                        doc: part,
                        have,
                        flats: false,
                        configuration,
                        arguments: Some(arguments),
                        joints: first.flexible,
                    },
                )
                .await;
            // a set the script fails for (the engine's refusal says its
            // line): the assembly builds it from the file, or says why, and
            // the other sets still go
            let set_failed = |e: &KernelError| {
                e.rpc()
                    .and_then(|r| r.data.as_ref())
                    .is_some_and(|d| d.get("message").is_some() && d.get("line").is_some())
            };
            let reply = match reply {
                Ok(r) => r,
                Err(e) if set_failed(&e) => continue,
                Err(e) => return Err(e),
            };
            let result: part_methods::PartResult = reply.parse()?;
            let bytes: Vec<&[u8]> = reply.attachments.iter().map(Vec::as_slice).collect();
            self.call_with_attachments(
                PART_RESULT,
                PartResultParams {
                    doc: assembly,
                    result,
                },
                reply.attachment_metas.clone(),
                &bytes,
            )
            .await?;
        }
        Ok(())
    }

    /// `assembly.set_arguments`: the set of its algorithmic part's arguments
    /// each component uses, one undo step.
    pub async fn assembly_set_arguments(
        &self,
        params: cad_protocol::assembly::SetArgumentsParams,
    ) -> Result<cad_core::document::DocumentState, KernelError> {
        self.call_typed(cad_protocol::assembly::SET_ARGUMENTS, params)
            .await
    }

    /// The part's own tab closed: the assembly's next update takes its file.
    pub async fn assembly_part_closed(
        &self,
        doc: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
    ) -> Result<(), KernelError> {
        self.call(
            PART_CLOSED,
            PartHeldParams {
                doc,
                path,
                uid,
                configuration: None,
                of: None,
            },
        )
        .await?;
        Ok(())
    }

    /// Where documents whose files moved are now, by uid, for the next
    /// update of the assembly `doc` and every other in its engine.
    pub async fn assembly_found_parts(
        &self,
        doc: DocId,
        found: std::collections::BTreeMap<String, std::path::PathBuf>,
    ) -> Result<(), KernelError> {
        self.call(
            cad_protocol::assembly::FOUND_PARTS,
            cad_protocol::assembly::FoundPartsParams { doc, found },
        )
        .await?;
        Ok(())
    }

    /// A new assembly document, empty.
    pub async fn doc_new_assembly(&self, label: &str) -> Result<doc::DocInfo, KernelError> {
        self.call_typed(
            doc::NEW,
            doc::NewParams {
                label: label.to_owned(),
                part: false,
                assembly: true,
                template: false,
                algorithmic: false,
                script: None,
                content: None,
            },
        )
        .await
    }

    pub async fn assembly_insert(
        &self,
        doc: DocId,
        source: PartSource,
        placement: Option<Placement>,
    ) -> Result<AssemblyResult, KernelError> {
        self.assembly_insert_hiding(doc, source, placement, None)
            .await
    }

    /// [`Self::assembly_insert`] of a part open in a tab: `hidden`, the bodies
    /// hidden there now, start hidden in the component.
    pub async fn assembly_insert_hiding(
        &self,
        doc: DocId,
        source: PartSource,
        placement: Option<Placement>,
        hidden: Option<Vec<ObjectName>>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            INSERT,
            InsertParams {
                doc,
                source,
                placement,
                hidden,
                bodies: vec![],
            },
        )
        .await
    }

    /// Split parts: each of `bodies` of the part a
    /// component of its own, placed as it sits in the part, in one step.
    pub async fn assembly_insert_bodies(
        &self,
        doc: DocId,
        source: PartSource,
        placement: Option<Placement>,
        bodies: Vec<ObjectName>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            INSERT,
            InsertParams {
                doc,
                source,
                placement,
                hidden: None,
                bodies,
            },
        )
        .await
    }

    /// Split Part…: `component` replaced by one for each
    /// of `bodies`, each where it sat; `copies` names them.
    pub async fn assembly_split(
        &self,
        doc: DocId,
        component: ObjectName,
        bodies: Vec<ObjectName>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::SPLIT,
            cad_protocol::assembly::SplitParams {
                doc,
                component,
                bodies,
            },
        )
        .await
    }

    /// What Split Part… would do to `component`: its part's solid bodies and
    /// the body each of its mates is on.
    pub async fn assembly_split_plan(
        &self,
        doc: DocId,
        component: ObjectName,
    ) -> Result<cad_protocol::assembly::SplitPlan, KernelError> {
        self.call_typed(
            cad_protocol::assembly::SPLIT_PLAN,
            cad_protocol::assembly::SplitPlanParams { doc, component },
        )
        .await
    }

    /// Make Sub-assembly; `made` names it.
    pub async fn assembly_make_sub(
        &self,
        p: cad_protocol::assembly::MakeSubParams,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(cad_protocol::assembly::MAKE_SUB, p).await
    }

    /// New Part in the assembly; `made` names it.
    pub async fn assembly_new_inside(
        &self,
        p: cad_protocol::assembly::NewInsideParams,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(cad_protocol::assembly::NEW_INSIDE, p).await
    }

    /// Save to Its Own File.
    pub async fn assembly_save_out(
        &self,
        p: cad_protocol::assembly::SaveOutParams,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(cad_protocol::assembly::SAVE_OUT, p).await
    }

    /// Make Virtual.
    pub async fn assembly_take_in(
        &self,
        p: cad_protocol::assembly::TakeInParams,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(cad_protocol::assembly::TAKE_IN, p).await
    }

    /// One kept in the assembly's file called something else.
    pub async fn assembly_rename_inside(
        &self,
        p: cad_protocol::assembly::RenameInsideParams,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(cad_protocol::assembly::RENAME_INSIDE, p)
            .await
    }

    /// What Make Sub-assembly would do.
    pub async fn assembly_make_sub_plan(
        &self,
        p: cad_protocol::assembly::MakeSubParams,
    ) -> Result<cad_protocol::assembly::MakeSubPlan, KernelError> {
        self.call_typed(cad_protocol::assembly::MAKE_SUB_PLAN, p)
            .await
    }

    /// Dissolve Sub-assembly; `copies` names what was in it.
    pub async fn assembly_dissolve_sub(
        &self,
        doc: DocId,
        component: ObjectName,
        library_step: Option<u64>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::DISSOLVE_SUB,
            cad_protocol::assembly::DissolveSubParams {
                doc,
                component,
                library_step,
            },
        )
        .await
    }

    /// What Dissolve Sub-assembly would do.
    pub async fn assembly_dissolve_sub_plan(
        &self,
        doc: DocId,
        component: ObjectName,
    ) -> Result<cad_protocol::assembly::DissolvePlan, KernelError> {
        self.call_typed(
            cad_protocol::assembly::DISSOLVE_SUB_PLAN,
            cad_protocol::assembly::DissolveSubParams {
                doc,
                component,
                library_step: None,
            },
        )
        .await
    }

    /// Copies of `components`, one each, floating and unmated, each at its
    /// place in `placements` or else where its original is:
    /// `copies` names them in order.
    pub async fn assembly_copy(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        placements: Vec<Placement>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::COPY,
            cad_protocol::assembly::CopyParams {
                doc,
                components,
                placements,
            },
        )
        .await
    }

    /// Hides or shows whole components, one undo step.
    pub async fn assembly_set_visible(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        visible: bool,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::SET_VISIBLE,
            cad_protocol::assembly::SetVisibleParams {
                doc,
                components,
                visible,
            },
        )
        .await
    }

    /// Makes a component pattern, or changes one.
    pub async fn assembly_pattern(
        &self,
        params: cad_protocol::assembly::PatternParams,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(cad_protocol::assembly::PATTERN, params)
            .await
    }

    /// Components put just after another, or first.
    pub async fn assembly_reorder(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        after: Option<ObjectName>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::REORDER,
            cad_protocol::assembly::ReorderParams {
                doc,
                components,
                after,
                mates: vec![],
            },
        )
        .await
    }

    /// Mates put after another, or first.
    pub async fn mate_reorder(
        &self,
        doc: DocId,
        mates: Vec<ObjectName>,
        after: Option<ObjectName>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::REORDER,
            cad_protocol::assembly::ReorderParams {
                doc,
                components: vec![],
                after,
                mates,
            },
        )
        .await
    }

    /// How finely components are drawn.
    pub async fn assembly_set_mesh(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        level: cad_core::assembly::MeshLevel,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::SET_MESH,
            cad_protocol::assembly::SetMeshParams {
                doc,
                components,
                level,
            },
        )
        .await
    }

    /// Hides or shows something inside a component, in this assembly alone.
    pub async fn assembly_set_hidden(
        &self,
        doc: DocId,
        component: ObjectName,
        item: cad_core::assembly::HiddenItem,
        hidden: bool,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::SET_HIDDEN,
            cad_protocol::assembly::SetHiddenParams {
                doc,
                component,
                item,
                hidden,
            },
        )
        .await
    }

    /// Points `components` at another part, keeping where and how they
    /// are mated.
    pub async fn assembly_replace(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        source: PartSource,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            REPLACE,
            ReplaceParams {
                doc,
                components,
                source,
            },
        )
        .await
    }

    /// Files used inside the sub-assemblies kept in the assembly's own file
    /// read where they are now, each `(was, is)`.
    pub async fn assembly_relink(
        &self,
        doc: DocId,
        files: Vec<(std::path::PathBuf, std::path::PathBuf)>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(RELINK, RelinkParams { doc, files }).await
    }

    // the protocol's move, each of its params apart, as its callers have them
    #[allow(clippy::too_many_arguments)]
    pub async fn assembly_move(
        &self,
        doc: DocId,
        component: &ObjectName,
        placement: Placement,
        phase: Option<MovePhase>,
        pull: Option<Pull>,
        rotate: bool,
        others: Vec<Placed>,
    ) -> Result<AssemblyResult, KernelError> {
        self.assembly_move_within(
            doc,
            component,
            vec![],
            placement,
            phase,
            pull,
            rotate,
            others,
        )
        .await
    }

    /// [`Self::assembly_move`] of what is `within` a flexible sub-assembly.
    #[allow(clippy::too_many_arguments)]
    pub async fn assembly_move_within(
        &self,
        doc: DocId,
        component: &ObjectName,
        within: Vec<ObjectName>,
        placement: Placement,
        phase: Option<MovePhase>,
        pull: Option<Pull>,
        rotate: bool,
        others: Vec<Placed>,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            MOVE,
            MoveParams {
                doc,
                component: component.clone(),
                within,
                placement,
                phase,
                pull,
                rotate,
                others,
            },
        )
        .await
    }

    pub async fn assembly_fix(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        fixed: bool,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            FIX,
            FixParams {
                doc,
                components,
                fixed,
            },
        )
        .await
    }

    /// Uses of sub-assemblies made flexible, or rigid again.
    pub async fn assembly_set_flexible(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        flexible: bool,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            SET_FLEXIBLE,
            FlexibleParams {
                doc,
                components,
                flexible,
            },
        )
        .await
    }

    pub async fn mate_create(
        &self,
        doc: DocId,
        mate: &MateAsk,
    ) -> Result<AssemblyResult, KernelError> {
        let (call, expressions) = mate.call();
        self.call_typed(
            MATE_CREATE,
            MateCreateParams {
                doc,
                call,
                expressions,
            },
        )
        .await
    }

    pub async fn mate_update(
        &self,
        doc: DocId,
        name: &ObjectName,
        mate: &MateAsk,
    ) -> Result<AssemblyResult, KernelError> {
        let (call, expressions) = mate.call();
        self.call_typed(
            MATE_UPDATE,
            MateUpdateParams {
                doc,
                mate: name.clone(),
                call,
                expressions,
            },
        )
        .await
    }

    pub async fn mate_suppress(
        &self,
        doc: DocId,
        mates: Vec<ObjectName>,
        suppressed: bool,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            MATE_SUPPRESS,
            SuppressParams {
                doc,
                mates,
                suppressed,
            },
        )
        .await
    }

    /// Suppresses components or brings them back.
    pub async fn component_suppress(
        &self,
        doc: DocId,
        components: Vec<ObjectName>,
        suppressed: bool,
    ) -> Result<AssemblyResult, KernelError> {
        self.call_typed(
            cad_protocol::assembly::COMPONENT_SUPPRESS,
            cad_protocol::assembly::ComponentSuppressParams {
                doc,
                components,
                suppressed,
            },
        )
        .await
    }

    /// Brings the assembly up to date with its parts and solves.
    pub async fn assembly_update(&self, doc: DocId) -> Result<AssemblyResult, KernelError> {
        self.call_typed(UPDATE, doc::DocParams { doc }).await
    }

    pub async fn assembly_entities(
        &self,
        doc: DocId,
        refs: Vec<MateRef>,
    ) -> Result<Vec<Option<Entity>>, KernelError> {
        Ok(self.assembly_entities_within(doc, refs).await?.entities)
    }

    /// [`Self::assembly_entities`], with which of them are on something that
    /// moves inside a flexible sub-assembly.
    pub async fn assembly_entities_within(
        &self,
        doc: DocId,
        refs: Vec<MateRef>,
    ) -> Result<EntitiesResult, KernelError> {
        self.call_typed(ENTITIES, EntitiesParams { doc, refs })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::assembly::Datum;

    /// A mate's call reads back as it was asked: its kind, its entities (a
    /// datum by its token), its alignment, value, flip and expression; one
    /// left undecided stays so.
    #[test]
    fn a_mates_call_reads_back_as_asked() {
        let asked = MateAsk {
            kind: MateKind::Distance,
            first: MateRef::new("Plate", "Face6"),
            second: MateRef::datum("Block", Datum::TopPlane),
            align: Some(MateAlign::Aligned),
            value: Some(4.5),
            flip: true,
            limits: None,
            align_axes: false,
            expression: Some("=gap*2".into()),
        };
        let (call, bound) = asked.call();
        assert_eq!(call.tool, cad_tools::MATE.id);
        assert_eq!(call.input("entities")[1].element.as_str(), "@top_plane");
        assert_eq!(call.param("distance"), Some(4.5));
        assert_eq!(bound["distance"], "=gap*2");
        assert_eq!(MateAsk::of_call(&call, &bound).unwrap(), asked);
        // with limits, one end open and the other following a variable
        let limited = MateAsk {
            value: None,
            expression: None,
            limits: Some(Limits {
                most: Some(30.0),
                most_expression: Some("=gap".into()),
                ..Default::default()
            }),
            ..asked
        };
        let (call, bound) = limited.call();
        assert_eq!(call.param("distance_least"), None);
        assert_eq!(call.param("distance_most"), Some(30.0));
        assert_eq!(bound["distance_most"], "=gap");
        assert_eq!(MateAsk::of_call(&call, &bound).unwrap(), limited);
        let now = MateAsk::new(
            MateKind::Lock,
            MateRef::new("Plate", ""),
            MateRef::new("Block", ""),
        );
        let (call, bound) = now.call();
        assert_eq!(call.choice("align"), None);
        assert!(call.params.is_empty() && bound.is_empty());
        assert_eq!(MateAsk::of_call(&call, &bound).unwrap(), now);
    }
}
