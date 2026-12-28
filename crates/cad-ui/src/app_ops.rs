//! Starting the modelling tools (`feature_ops`), and what
//! clicks, keys and options do while one runs. A child module of
//! `app_state` (declared there), so it uses the feature session's own
//! plumbing (`flush_feature`, `tool_part`, `feature_toggle_region`) as
//! Extrude and Loft do: one session, one preview path, one Enter and Esc.

use super::*;
use crate::feature_ops::{self, OpKind};
use cad_words::ui::app_ops as words;
use feature_edit::Target;

impl AppState {
    /// The modelling tools' commands, and the picks and options of one
    /// running; `None` for anything else (it then goes on to the rest).
    pub(super) fn ops_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "feature.revolve" => return Some(self.start_revolve(Operation::Auto, false)),
            "feature.cut_revolve" => return Some(self.start_revolve(Operation::Cut, false)),
            "feature.surface_revolve" => return Some(self.start_revolve(Operation::Auto, true)),
            "feature.shell" => return Some(self.start_shell()),
            "feature.hole" => return Some(self.start_hole()),
            "feature.linear_pattern" => return Some(self.start_pattern(OpKind::LinearPattern)),
            "feature.circular_pattern" => return Some(self.start_pattern(OpKind::CircularPattern)),
            "feature.mirror" => return Some(self.start_pattern(OpKind::Mirror)),
            "feature.sweep" => return Some(self.start_sweep(Operation::Auto, false)),
            "feature.cut_sweep" => return Some(self.start_sweep(Operation::Cut, false)),
            "feature.surface_sweep" => return Some(self.start_sweep(Operation::Auto, true)),
            "feature.draft" => return Some(self.start_draft()),
            "feature.combine" => return Some(self.start_body_op(OpKind::Combine)),
            "feature.cut_bodies" => return Some(self.start_cut()),
            "feature.move_bodies" => return Some(self.start_body_op(OpKind::MoveBodies)),
            // {"faces": true}: Freestyle Scale's start, on the
            // faces selected in either mode
            "feature.scale" => {
                return Some(match args.get("faces").and_then(Value::as_bool) {
                    Some(true) => self.start_body_op_on(OpKind::Scale, true),
                    _ => self.start_body_op(OpKind::Scale),
                });
            }
            "feature.axis" => return Some(self.start_refgeom(OpKind::Axis)),
            "feature.point" => return Some(self.start_refgeom(OpKind::Point)),
            "feature.projected_curve" => return Some(self.start_projected()),
            "feature.bridge_curve" => return Some(self.start_bridge()),
            "feature.base_flange" => return Some(self.start_base_flange()),
            "feature.edge_flange" => return Some(self.start_edge_flange()),
            "feature.hem" => return Some(self.start_hem()),
            "feature.normal_cut" => {
                return Some(self.start_sheet_sketch(
                    OpKind::NormalCut,
                    &cad_tools::NORMAL_CUT,
                    0.0,
                ));
            }
            "feature.tab" => {
                return Some(self.start_sheet_sketch(OpKind::Tab, &cad_tools::TAB, 0.0));
            }
            "feature.sketched_bend" => {
                return Some(self.start_sheet_sketch(
                    OpKind::SketchedBend,
                    &cad_tools::SKETCHED_BEND,
                    90.0,
                ));
            }
            "feature.jog" => {
                return Some(self.start_sheet_sketch(OpKind::Jog, &cad_tools::JOG, 10.0));
            }
            "feature.closed_corner" => {
                return Some(self.start_corner_tool(
                    OpKind::ClosedCorner,
                    &cad_tools::CLOSED_CORNER,
                    1.0,
                ));
            }
            "feature.break_corner" => {
                return Some(self.start_corner_tool(
                    OpKind::BreakCorner,
                    &cad_tools::BREAK_CORNER,
                    5.0,
                ));
            }
            "feature.corner_relief" => {
                return Some(self.start_corner_tool(
                    OpKind::CornerRelief,
                    &cad_tools::CORNER_RELIEF,
                    0.0,
                ));
            }
            "feature.bend_notch" => {
                return Some(self.start_corner_tool(
                    OpKind::BendNotch,
                    &cad_tools::BEND_NOTCH,
                    0.0,
                ));
            }
            "feature.thicken" => return Some(self.start_surface(OpKind::Thicken)),
            "feature.offset_surface" => return Some(self.start_surface(OpKind::OffsetSurface)),
            "feature.delete_face" => return Some(self.start_surface(OpKind::DeleteFace)),
            "feature.extend_surface" => return Some(self.start_surface(OpKind::ExtendSurface)),
            "feature.repair_surface" => return Some(self.start_surface(OpKind::RepairSurface)),
            "feature.split_surface" => return Some(self.start_surface(OpKind::SplitSurface)),
            _ => {}
        }
        let running = self
            .active()
            .and_then(|d| d.feature_tool.as_ref())
            .is_some_and(|t| t.op.is_some());
        if !running {
            return None;
        }
        // a tool on its contract takes clicks and Outliner rows by it
        // (`contract_pick`), never by its op's own
        let on_contract = self
            .active()
            .and_then(|d| d.feature_tool.as_ref())
            .is_some_and(|t| t.contract.is_some());
        match id {
            "selection.set" | "selection.body" if on_contract => None,
            // an op off its contract (none is now) takes no click
            "selection.set" | "selection.body" => Some(Ok(())),
            // the op's own options; the rest (surface) as every tool's
            "feature.option" => {
                if let Err(e) = self.op_option(args) {
                    return Some(Err(e.into()));
                }
                None
            }
            _ => None,
        }
    }

    /// Revolve, on its contract: what is selected
    /// fills its inputs in order (a sketch, regions of one or a flat face
    /// the profile; a line, an edge, a round face or an axis the axis);
    /// a sketch's one centreline is its axis unasked
    /// (`tool_bind::place`); with nothing, waiting for both.
    fn start_revolve(
        &mut self,
        operation: Operation,
        surface: bool,
    ) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        let picks = super::selected_picks(d);
        let mut tool = FeatureTool::start_op(
            OpKind::Revolve,
            part,
            Target::Pending,
            360.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.final_result = show_final;
        let operation = super::free_start(d, &picks, &mut tool, operation);
        if operation != Operation::Auto {
            tool.force(operation);
        }
        if surface {
            tool.set_surface(true);
        }
        let o = crate::tool_bind::options_of(&tool);
        let (on, each) =
            crate::tool_model::OnContract::filled_past_datums(&cad_tools::REVOLVE, &o, &picks);
        if each
            .iter()
            .any(|f| matches!(f, cad_tools::Fill::Refused(_) | cad_tools::Fill::NoRoom))
        {
            return Err(words::REVOLVE_TAKES_A_SKETCH_OR_FLAT.into());
        }
        if let Some((_, status)) = on
            .statuses(&o)
            .into_iter()
            .find(|(id, s)| *id == "profile" && s.rule.is_some())
        {
            return Err(status.message.unwrap_or_default());
        }
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Sweep, on its contract: the first selected
    /// sketch, its regions or a flat face the profile, the next sketch
    /// (or the selected edges and curves) the path (Profile,
    /// then Path); curves and edges selected alone all the profile, the path
    /// picked once it runs; with nothing, waiting for both.
    /// A sketch that closes nothing is a solid's path, whichever was selected
    /// first: there is nothing in it to sweep.
    fn start_sweep(&mut self, operation: Operation, surface: bool) -> Result<(), cad_words::Text> {
        use cad_tools::{Element, Picks};
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        // a construction curve is neither profile nor path
        if crate::app_state::selects_reference(d) {
            return Err(crate::app_state::REFERENCE_ONLY.into());
        }
        let picks = super::selected_picks(d);
        let mut tool = FeatureTool::start_op(
            OpKind::Sweep,
            part,
            Target::Pending,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.final_result = show_final;
        if operation != Operation::Auto {
            tool.force(operation);
        }
        if surface {
            tool.set_surface(true);
        }
        let o = crate::tool_bind::options_of(&tool);
        let mut on = crate::tool_model::OnContract::new(&cad_tools::SWEEP, &o);
        let solid = !surface && !tool.surface && tool.thin.is_none();
        for p in picks {
            let open = solid
                && p.element == Element::Sketch
                && d.regions.get(&p.at.object).is_some_and(|r| r.is_empty())
                && (d.sketches.get(&p.at.object)).is_some_and(|s| !s.0.geometry.is_empty());
            // curves selected are the profile's chains, all of them: its path
            // is picked once it runs; a sketch, a region or
            // a face selected first is the profile, and what follows the path
            let held = on.inputs.of("profile");
            let more_curves = matches!(p.element, Element::Edge(_))
                && !held.is_empty()
                && held.iter().all(|h| matches!(h.element, Element::Edge(_)));
            let profile = p.element == Element::Region
                || more_curves
                || (held.is_empty() && Picks::PROFILE_CURVES.check(&p.element).is_ok());
            let into = if profile && !open {
                "profile"
            } else if Picks::PATH.check(&p.element).is_ok() {
                "path"
            } else {
                return Err(words::SWEEP_TAKES_A_SKETCH_ITS_REGIONS.into());
            };
            on.toggle(&o, into, p);
        }
        on.active = cad_tools::SWEEP.first_wanting(&o, &on.inputs);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Projected Curve, on its contract: the sketches selected (a curve, a region or a point of
    /// one standing for it, as a click on it does), else waiting for two
    /// to be clicked.
    /// Base Flange, on its contract: a sketch or regions of
    /// one selected its profile; nothing selected, it waits for one.
    fn start_base_flange(&mut self) -> Result<(), cad_words::Text> {
        use cad_tools::Picks;
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if crate::app_state::selects_reference(d) {
            return Err(crate::app_state::REFERENCE_ONLY.into());
        }
        let picks: Vec<cad_tools::Pick> = super::selected_picks(d)
            .into_iter()
            .filter(|p| Picks::PROFILE.check(&p.element).is_ok())
            .collect();
        let mut tool = FeatureTool::start_op(
            OpKind::BaseFlange,
            part,
            Target::Pending,
            2.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, _) = crate::tool_model::OnContract::filled(&cad_tools::BASE_FLANGE, &o, &picks);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// A corner tool: the edges selected, or waiting for them.
    fn start_corner_tool(
        &mut self,
        kind: OpKind,
        contract: &'static cad_tools::Tool,
        value: f64,
    ) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if !d.has_sheet() {
            return Err(words::MAKE_A_SHEET_METAL_BODY_FIRST.into());
        }
        let picks = super::selected_picks(d);
        let mut tool = FeatureTool::start_op(kind, part, Target::Op, value, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, _) = crate::tool_model::OnContract::filled(contract, &o, &picks);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// A sheet metal tool made from a sketch (Normal Cut, Tab, Sketched Bend, Jog): the
    /// sketch selected, or waiting for one.
    fn start_sheet_sketch(
        &mut self,
        kind: OpKind,
        contract: &'static cad_tools::Tool,
        value: f64,
    ) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if !d.has_sheet() {
            return Err(words::MAKE_A_SHEET_METAL_BODY_FIRST.into());
        }
        let picks: Vec<cad_tools::Pick> = super::selected_picks(d)
            .into_iter()
            .filter(|p| contract.inputs[0].set.check(&p.element).is_ok())
            .collect();
        let mut tool =
            FeatureTool::start_op(kind, part, Target::Pending, value, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, _) = crate::tool_model::OnContract::filled(contract, &o, &picks);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Edge Flange: the edges selected, or waiting for them.
    fn start_edge_flange(&mut self) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if !d.has_sheet() {
            return Err(words::MAKE_A_SHEET_METAL_BODY_FIRST.into());
        }
        let picks = super::selected_picks(d);
        let mut tool = FeatureTool::start_op(
            OpKind::EdgeFlange,
            part,
            Target::Op,
            25.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, _) = crate::tool_model::OnContract::filled(&cad_tools::EDGE_FLANGE, &o, &picks);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Hem: what is selected first its edges.
    fn start_hem(&mut self) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if !d.has_sheet() {
            return Err(words::MAKE_A_SHEET_METAL_BODY_FIRST.into());
        }
        let picks = super::selected_picks(d);
        let mut tool =
            FeatureTool::start_op(OpKind::Hem, part, Target::Op, 10.0, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, _) = crate::tool_model::OnContract::filled(&cad_tools::HEM, &o, &picks);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Bridge Curve: what is selected first its ends, in the
    /// order picked; nothing selected, it waits for them.
    fn start_bridge(&mut self) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if crate::app_state::selects_reference(d) {
            return Err(crate::app_state::REFERENCE_ONLY.into());
        }
        let picks: Vec<cad_tools::Pick> = super::selected_picks(d);
        let mut tool = FeatureTool::start_op(
            OpKind::BridgeCurve,
            part,
            Target::Op,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, _) = crate::tool_model::OnContract::filled(&cad_tools::BRIDGE_CURVE, &o, &picks);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    fn start_projected(&mut self) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if crate::app_state::selects_reference(d) {
            return Err(crate::app_state::REFERENCE_ONLY.into());
        }
        let mut picks: Vec<cad_tools::Pick> = vec![];
        for p in super::selected_picks(d) {
            let p = match (&p.owner, p.element) {
                (Some(sketch), cad_tools::Element::Curve { .. })
                | (Some(sketch), cad_tools::Element::Region)
                | (Some(sketch), cad_tools::Element::SketchPoint { .. }) => {
                    cad_tools::Pick::whole(cad_tools::Element::Sketch, sketch.clone())
                }
                _ => p,
            };
            if !picks.iter().any(|q| q.at == p.at) {
                picks.push(p);
            }
        }
        let mut tool = FeatureTool::start_op(
            OpKind::ProjectedCurve,
            part,
            Target::Op,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, each) = crate::tool_model::OnContract::filled_past_datums(
            &cad_tools::PROJECTED_CURVE,
            &o,
            &picks,
        );
        if each
            .iter()
            .any(|f| matches!(f, cad_tools::Fill::Refused(_) | cad_tools::Fill::NoRoom))
        {
            return Err(words::PROJECTED_CURVE_TAKES_TWO_SKETCHES.into());
        }
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Reference Axis or Point, on its contract: placed
    /// by what is selected, the first of it choosing how (`Opt::inferred`),
    /// else waiting for it to be clicked.
    fn start_refgeom(&mut self, kind: OpKind) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        let picks = super::selected_picks(d);
        let mut tool = FeatureTool::start_op(kind, part, Target::Op, 0.0, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        tool.op = Some(feature_ops::Op::RefGeom(
            crate::feature_refgeom::RefGeom::new(kind),
        ));
        let Some(contract) = crate::tool_bind::contract_of(tool.kind) else {
            return Err(words::AXIS_AND_POINT_ARE_ON_THEIR.into());
        };
        tool.contract = Some(crate::tool_model::OnContract::new(
            contract,
            &crate::tool_bind::options_of(&tool),
        ));
        if let Some((opt, choice, _)) = picks.first().and_then(|p| contract.infer(&p.element)) {
            crate::tool_bind::infer(&mut tool, opt, choice);
        }
        let o = crate::tool_bind::options_of(&tool);
        let (on, each) = crate::tool_model::OnContract::filled(contract, &o, &picks);
        if each
            .iter()
            .any(|f| matches!(f, cad_tools::Fill::Refused(_)))
        {
            return Err(words::title_takes_edges_and_lines_planes(contract.title));
        }
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Combine, Move/Copy Bodies: of the selected bodies (faces of them,
    /// or their Outliner rows), a selected edge Move/Copy's axis; with
    /// nothing, waiting for them.
    ///
    /// The tool's own command, from the bar, a menu or the palette. In
    /// Features mode a face selected stands for its body, as it always
    /// has for Move/Copy Bodies and Scale; in Freeform it is
    /// moved on its body, as the Plasticity preset's keys move it in either mode
    /// (`start_body_op_on`, .40).
    pub(super) fn start_body_op(&mut self, kind: OpKind) -> Result<(), cad_words::Text> {
        let faces = self.active().is_some_and(OpenDocument::is_free);
        self.start_body_op_on(kind, faces)
    }

    /// [`AppState::start_body_op`], `faces` saying whether faces and edges
    /// selected that are not their body whole start Move/Copy or Scale on
    /// them (its Faces switch on), or stand for their bodies.
    pub(super) fn start_body_op_on(
        &mut self,
        kind: OpKind,
        faces: bool,
    ) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.bodies().is_empty() {
            return Err(words::THERE_ARE_NO_BODIES_YET.into());
        }
        // on its contract: the selected bodies fill its
        // boxes in order (a combine's main body, then the bodies it
        // combines with; the bodies a move moves), a body selected whole
        // in once
        let picks = super::selected_picks(d);
        // faces and edges selected move on their body
        let on_faces =
            faces && matches!(kind, OpKind::MoveBodies | OpKind::Scale) && d.faces_to_move();
        // a scale's factor starts at its contract's (twice), never none
        let value = if kind == OpKind::Scale { 2.0 } else { 0.0 };
        let mut tool = FeatureTool::start_op(kind, part, Target::Op, value, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        let mut op = crate::feature_bodyops::BodyOp::new(kind);
        op.on_faces = on_faces;
        tool.op = Some(feature_ops::Op::Bodies(op));
        let o = crate::tool_bind::options_of(&tool);
        let contract = crate::tool_bind::contract_of(tool.kind)
            .ok_or(cad_words::Text::from(words::NOT_ON_ITS_CONTRACT))?;
        let (on, _) = crate::tool_model::OnContract::filled(contract, &o, &picks);
        tool.contract = Some(on);
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Cut: what is selected says how it starts. A
    /// sketch or a plane cuts the bodies selected with it; one surface
    /// alone cuts the solids selected with it; two or more surfaces cut
    /// each other (mutual); bodies alone wait for what cuts them; nothing
    /// waits for both. A body is selected by a face of it or its row.
    fn start_cut(&mut self) -> Result<(), cad_words::Text> {
        use crate::feature_cut::Cut;
        use cad_core::document::BodyKind;
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.bodies().is_empty() {
            return Err(words::THERE_ARE_NO_BODIES_TO_CUT.into());
        }
        if crate::app_state::selects_reference(d) {
            return Err(crate::app_state::REFERENCE_ONLY.into());
        }
        let by_object = |object: &ObjectName| pfeature::ElementRef {
            object: object.clone(),
            element: ElementName(String::new()),
        };
        let mut tools = vec![];
        let mut bodies: Vec<(ObjectName, BodyKind)> = vec![];
        for item in &d.selection.items {
            let e = item.element.as_ref().map(|e| e.as_str()).unwrap_or("");
            // one curve of a 3D sketch (the Curves') cuts as itself, swept
            // along the view; a sketch's curve on a plane
            // takes its sketch whole, as before
            let in_space = d
                .sketches
                .get(&item.object)
                .is_some_and(|(s, _)| s.space.is_some());
            if in_space && e.starts_with("Geo") {
                tools.push(pfeature::ElementRef {
                    object: item.object.clone(),
                    element: ElementName(e.to_owned()),
                });
                continue;
            }
            // a 3D sketch's point or relation is nothing that cuts: never the
            // whole of it (the Curves' every curve)
            if in_space && !e.is_empty() {
                continue;
            }
            if d.is_sketch(&item.object) || (e.is_empty() && d.plane_of(&item.object).is_some()) {
                tools.push(by_object(&item.object));
                continue;
            }
            let state = match &item.element {
                Some(e) if e.as_str().starts_with("Face") => d.body_of_face(&item.object, e),
                Some(_) => None,
                None => Some(&item.object),
            };
            let body = state.and_then(|n| d.bodies().iter().find(|b| &b.name == n || &b.id == n));
            // by id, as the kernel names them back
            if let Some(b) = body
                && !bodies.iter().any(|(n, _)| n == &b.id)
            {
                bodies.push((b.id.clone(), b.kind));
            }
        }
        let surfaces: Vec<ObjectName> = bodies
            .iter()
            .filter(|(_, k)| *k == BodyKind::Surface)
            .map(|(n, _)| n.clone())
            .collect();
        let names = |bodies: &[(ObjectName, BodyKind)]| -> Vec<ObjectName> {
            bodies.iter().map(|(n, _)| n.clone()).collect()
        };
        let cut = match (tools.first(), surfaces.as_slice()) {
            (Some(t), _) => Cut::standard(Some(t.clone()), names(&bodies)),
            (None, [one]) => {
                let rest: Vec<_> = bodies.iter().filter(|(n, _)| n != one).cloned().collect();
                Cut::standard(Some(by_object(one)), names(&rest))
            }
            (None, [_, _, ..]) => Cut::mutual(names(&bodies)),
            (None, []) => Cut::standard(None, names(&bodies)),
        };
        // the way the view looks now: what a curve that cuts is swept along
        let cut = Cut {
            view: Some((-d.camera.direction()).to_array()),
            ..cut
        };
        let mut tool =
            FeatureTool::start_op(OpKind::Cut, part, Target::Op, 0.0, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        tool.op = Some(feature_ops::Op::Cut(cut));
        // on its contract: its inputs as the selection
        // filled them here, clicks into the first still wanting
        crate::tool_bind::put_on(d, &mut tool);
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Draft, on its contract: what is selected fills
    /// its inputs in order (a plane or a flat face the neutral plane, the
    /// faces to draft), at 1°; with nothing, waiting for
    /// the neutral plane, then the faces.
    fn start_draft(&mut self) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if !d.has_solid() {
            return Err(words::THERE_IS_NO_SOLID_TO_DRAFT.into());
        }
        let picks = super::selected_picks(d);
        let mut tool =
            FeatureTool::start_op(OpKind::Draft, part, Target::Op, 1.0, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, _) = crate::tool_model::OnContract::filled(&cad_tools::DRAFT, &o, &picks);
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// The surface tools after Cut, from what is
    /// selected: Thicken the surfaces of the faces or rows selected,
    /// Offset Surface and Delete Face the faces, Extend Surface the edges
    /// (a face: its open edges), Split Surface a sketch and faces; with
    /// nothing, waiting for them. Thicken 2 mm on Side 1, a new body;
    /// offsets 5 mm out; extensions 10 mm.
    fn start_surface(&mut self, kind: OpKind) -> Result<(), cad_words::Text> {
        self.start_surface_at(kind, None)
    }

    /// [`Self::start_surface`] at `value` where given, else the tool's own
    /// (Duplicate's faces are an Offset Surface at 0).
    pub(super) fn start_surface_at(
        &mut self,
        kind: OpKind,
        value: Option<f64>,
    ) -> Result<(), cad_words::Text> {
        use crate::feature_surface::SurfaceOp;
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.bodies().is_empty() {
            return Err(words::THERE_ARE_NO_BODIES_YET.into());
        }
        let mut op = SurfaceOp::new(kind);
        let mut clicks = vec![];
        let mut refused = None;
        for item in &d.selection.items {
            match surface_click(d, None, kind, &item.object, item.element.as_ref()) {
                Some(Ok(c)) => clicks.push(c),
                Some(Err(e)) => refused = refused.or(Some(e)),
                None => {}
            }
        }
        // a solid alone selected for Thicken: refused; with surfaces,
        // left out, saying so
        if let (true, Some(e)) = (clicks.is_empty(), &refused) {
            return Err(e.clone());
        }
        // a body selected is all its faces: in once
        crate::feature_surface::start_with(&mut op, clicks);
        let value = value.unwrap_or(match kind {
            OpKind::Thicken => 2.0,
            OpKind::OffsetSurface => 5.0,
            OpKind::ExtendSurface => 10.0,
            _ => 0.0,
        });
        let mut tool = FeatureTool::start_op(kind, part, Target::Op, value, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        tool.op = Some(feature_ops::Op::Surface(op));
        // on its contract: its input as the selection
        // filled it here
        crate::tool_bind::put_on(d, &mut tool);
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        if let Some(e) = refused {
            self.say(words::e_left_out(e), false);
        }
        Ok(())
    }

    /// Shell, on its contract: the selected faces
    /// opened, walls 2 mm inside; with none, waiting for them.
    fn start_shell(&mut self) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.state.part.as_ref().is_none_or(|p| p.bodies.is_empty()) {
            return Err(words::THERE_IS_NO_SOLID_TO_SHELL.into());
        }
        let picks = super::selected_picks(d);
        let mut tool =
            FeatureTool::start_op(OpKind::Shell, part, Target::Op, 2.0, DVec3::ZERO, DVec3::Z);
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (on, each) = crate::tool_model::OnContract::filled(&cad_tools::SHELL, &o, &picks);
        if each.iter().any(|f| !matches!(f, cad_tools::Fill::Into(_))) {
            return Err(words::SHELL_OPENS_FACES_SELECT_ONLY_FACES.into());
        }
        tool.contract = Some(on);
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Hole Wizard: at the selected sketch's points, or on the selected
    /// flat face (holes then clicked on it); with nothing, waiting for a
    /// face or a sketch. Through all, M6, a clearance hole.
    fn start_hole(&mut self) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.state.part.as_ref().is_none_or(|p| p.bodies.is_empty()) {
            return Err(words::THERE_IS_NO_SOLID_TO_PUT.into());
        }
        // on its contract: a sketch selected is its
        // points; a flat face selected, a hole at its centre, more clicked
        let mut picks = super::selected_picks(d);
        for p in &mut picks {
            if let Some([centre, _]) = p.plane
                && matches!(p.element, cad_tools::Element::Face(_))
                && let Some(place) = crate::tool_bind::place_on(p, DVec3::from_array(centre))
            {
                *p = place;
            }
        }
        let mut tool =
            FeatureTool::start_op(OpKind::Hole, part, Target::Op, 10.0, DVec3::ZERO, -DVec3::Z);
        tool.final_result = show_final;
        let o = crate::tool_bind::options_of(&tool);
        let (mut on, each) = crate::tool_model::OnContract::filled(&cad_tools::HOLE, &o, &picks);
        // what it cannot take of the selection (a plane, a feature's row) is
        // not for it: it opens with what it can, waiting if that is nothing,
        // where it refused in the status bar alone and seemed to do nothing
        if each.iter().any(|f| !matches!(f, cad_tools::Fill::Into(_))) {
            let kept: Vec<cad_tools::Pick> = picks
                .into_iter()
                .zip(&each)
                .filter(|(_, f)| matches!(f, cad_tools::Fill::Into(_)))
                .map(|(p, _)| p)
                .collect();
            on = crate::tool_model::OnContract::filled(&cad_tools::HOLE, &o, &kept).0;
        }
        tool.contract = Some(on);
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Linear Pattern, Circular Pattern, Mirror: of the selected features or
    /// bodies (their rows, or faces of them), with the selected edge, line,
    /// axis or plane as the direction, axis or mirror plane; with nothing,
    /// waiting for them. A pattern copies features to start with, Mirror
    /// bodies, unless a feature's row is selected
    /// in the tree; Freeform has bodies and no features, the one
    /// selected taken into its box.
    fn start_pattern(&mut self, kind: OpKind) -> Result<(), cad_words::Text> {
        let (part, _) = self.tool_part()?;
        let show_final = self.show_final;
        let Some(d) = self.active() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        if d.state.part.as_ref().is_none_or(|p| p.bodies.is_empty()) {
            return Err(words::THERE_IS_NOTHING_TO_COPY_YET.into());
        }
        // on its contract: what is selected fills its
        // inputs in order (a face its feature or body; a plane, an edge or
        // a line its plane, direction or axis); what none takes is left
        // out, as before
        let picks = super::selected_picks(d);
        let value = match kind {
            OpKind::CircularPattern => 4.0,
            OpKind::LinearPattern => 10.0,
            _ => 0.0,
        };
        let mut tool = FeatureTool::start_op(kind, part, Target::Op, value, DVec3::ZERO, DVec3::X);
        tool.final_result = show_final;
        let contract = crate::tool_bind::contract_of(tool.kind)
            .ok_or(cad_words::Text::from(words::NOT_ON_ITS_CONTRACT))?;
        let free = d.is_free();
        let bodies = free || (kind == OpKind::Mirror && !selects_a_feature(d));
        // what is selected, as the Features box or the Bodies box takes it
        let fill = |tool: &mut FeatureTool, bodies: bool| {
            let mut pattern = crate::feature_patterns::Pattern::new(kind);
            pattern.copies.bodies = bodies;
            tool.op = Some(feature_ops::Op::Pattern(pattern));
            let o = crate::tool_bind::options_of(tool);
            let empty = crate::tool_model::OnContract::new(contract, &o);
            let picks: Vec<cad_tools::Pick> = picks
                .iter()
                .cloned()
                .map(|p| crate::tool_bind::row_as_feature(d, &empty, &o, p))
                .collect();
            crate::tool_model::OnContract::filled(contract, &o, &picks).0
        };
        // and in the box not shown too, as it takes it, so switching
        // between Features and Bodies keeps what was selected
        let other = (!free).then(|| fill(&mut tool, !bodies));
        let mut on = fill(&mut tool, bodies);
        if let Some(other) = other {
            let id = if bodies { "features" } else { "bodies" };
            on.inputs.set(id, other.inputs.of(id).to_vec());
        }
        tool.contract = Some(on);
        let Some(d) = self.active_mut() else {
            return Err(words::OPEN_A_PART_FIRST.into());
        };
        d.feature_tool = Some(tool);
        d.why = None;
        d.hover = None;
        d.hover_element = None;
        self.contract_edited();
        Ok(())
    }

    /// Where the cursor's ray meets the model's faces, mm: the point a
    /// click on a face means (a hole's place).
    pub fn pick_point(&self, px: f64, py: f64, w: f64, h: f64) -> Option<DVec3> {
        let d = self.active()?;
        let hit = cad_render::raypick::pick_face(&d.scene, &d.camera, px, py, w, h)?;
        let (o, dir) = d.camera.ray(px, py, w, h);
        Some(o + dir * hit.depth)
    }

    /// The face the cursor's ray meets first, by the object showing it and
    /// its name there: the face beside an edge a click on the edge means, for
    /// a loop round it.
    pub fn face_under(
        &self,
        px: f64,
        py: f64,
        w: f64,
        h: f64,
    ) -> Option<(ObjectName, ElementName)> {
        let d = self.active()?;
        let hit = cad_render::raypick::pick_face(&d.scene, &d.camera, px, py, w, h)?;
        let object = d.scene.name_for(hit.id.slot)?.clone();
        Some((object, hit.id.element_name()?))
    }

    /// `feature.option` for a modelling tool: `end` (`one_way`,
    /// `mid_plane`, `two_directions`).
    fn op_option(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let t = self
            .active_mut()
            .and_then(|d| d.feature_tool.as_mut())
            .ok_or(cad_words::Text::from(words::START_A_FEATURE_TOOL_FIRST))?;
        // (a revolve's: a hole's End is its contract's, `tool_bind::option`)
        if let Some(end) = args.get("end").and_then(Value::as_str)
            && t.op.as_ref().and_then(feature_ops::Op::revolve).is_some()
        {
            let end = match end {
                "one_way" => feature_ops::TurnEnd::OneWay,
                "mid_plane" => feature_ops::TurnEnd::MidPlane,
                "two_directions" => feature_ops::TurnEnd::TwoWays,
                _ => return Err(words::END_IS_ONE_WAY_MID_PLANE.into()),
            };
            let now =
                t.op.as_ref()
                    .and_then(feature_ops::Op::revolve)
                    .map(|r| r.end);
            // a segment clicked: that one, whatever it was (a key toggles)
            if now != Some(end) {
                feature_ops::set_turn_end(t, end);
            }
        }
        // Axis, Point: how it is placed, chosen (no longer the first
        // pick's)
        if let Some(g) = t.op.as_mut().and_then(feature_ops::Op::refgeom_mut) {
            let mut changed = false;
            let axis = args
                .get("axis_method")
                .map(|m| serde_json::from_value(m.clone()))
                .transpose()
                .map_err(|_| words::AXIS_METHOD_IS_LINE_TWO_PLANES)?;
            let point = args
                .get("point_method")
                .map(|m| serde_json::from_value(m.clone()))
                .transpose()
                .map_err(|_| words::POINT_METHOD_IS_VERTEX_ARC_CENTRE)?;
            if axis.is_some() || point.is_some() {
                crate::feature_refgeom::set_method(g, axis, point);
                changed = true;
            }
            if changed {
                t.error = None;
                t.rebuild();
            }
        }
        // a surface tool: Thicken's side and result,
        // Delete Face's option and Tangent, Extend Surface's extension; an
        // input's ×; Reverse
        let side = match args.get("side") {
            Some(v) => Some(
                serde_json::from_value::<crate::tool_words::ThickenSide>(v.clone())
                    .map_err(|_| words::SIDE_IS_SIDE1_SIDE2_OR_BOTH)?,
            ),
            None => None,
        };
        if let Some(s) = t.op.as_mut().and_then(feature_ops::Op::surface_mut) {
            use crate::tool_words::ThickenSide;
            let mut changed = false;
            if let Some(side) = side {
                s.both = side == ThickenSide::Both;
                t.value = match side {
                    ThickenSide::Side2 => -t.value.abs(),
                    _ => t.value.abs(),
                };
                changed = true;
            }
            if let Some(v) = args.get("result") {
                s.result = serde_json::from_value(v.clone())
                    .map_err(|_| words::RESULT_IS_NEW_BODY_ADD_OR)?;
                changed = true;
            }
            // Thicken's Merge result: off, each
            // surface a new body
            if let Some(on) = args.get("merge").and_then(Value::as_bool)
                && s.kind == OpKind::Thicken
                && s.result != crate::tool_words::ThickenResult::Cut
            {
                s.result = if on {
                    crate::tool_words::ThickenResult::Add
                } else {
                    crate::tool_words::ThickenResult::NewBody
                };
                changed = true;
            }
            if let Some(v) = args.get("delete_option") {
                s.option = serde_json::from_value(v.clone())
                    .map_err(|_| words::DELETE_OPTION_IS_DELETE_PATCH_OR)?;
                changed = true;
            }
            if let Some(on) = args.get("tangent").and_then(Value::as_bool) {
                s.tangent = on;
                changed = true;
            }
            if let Some(v) = args.get("extension") {
                s.extension = serde_json::from_value(v.clone())
                    .map_err(|_| words::EXTENSION_IS_SAME_SURFACE_OR_LINEAR)?;
                changed = true;
            }
            if args.get("reverse").and_then(Value::as_bool) == Some(true) {
                t.value = -t.value;
                changed = true;
            }
            if changed {
                t.error = None;
                t.rebuild();
            }
        }
        // a sweep: how the profile twists
        if let Some(s) = t.op.as_mut().and_then(feature_ops::Op::sweep_mut) {
            let mut changed = false;
            if let Some(twist) = args.get("twist") {
                let twist: crate::tool_words::SweepTwist = serde_json::from_value(twist.clone())
                    .map_err(|_| words::TWIST_IS_NONE_OR_NATURAL)?;
                changed = s.twist != twist;
                s.twist = twist;
            }
            if changed {
                t.error = None;
                t.rebuild();
            }
        }
        Ok(())
    }
}

/// Whether the view shows the running tool's result, so an element
/// clicked is named on the feature (the kernel finds it on the part
/// before it); not while it shows the part before it with what it adds
/// see-through over it (`preview_shape`), whose names are the part's,
/// nor the part before the feature alone (`show_unbuilt`: waiting, or
/// its build failed), whose names are too.
pub(crate) fn shows_result(d: &OpenDocument) -> bool {
    d.tool_shown && !d.unbuilt_shown && d.scene.source(&ObjectName::from(PREVIEW_OBJECT)).is_none()
}

/// Whether `feature` made body `body` (a state of it the view shows), or
/// a face of it: a pattern's or a mirror's copy, or the body a copy merged
/// into (the kernel says which feature made each face, and a copy's
/// faces are the copy's maker's).
pub(super) fn made_by(d: &OpenDocument, body: &ObjectName, feature: &ObjectName) -> bool {
    d.face_bodies
        .iter()
        .any(|(key, b)| b == body && d.face_makers.get(key) == Some(feature))
}

/// Whether the selection holds a feature's row from the tree: Mirror then
/// starts copying features, as a feature was picked. Not a reference
/// plane's, axis's or point's, which Mirror takes as its plane. A row is
/// never taken for the body it is in: a body shows by the feature that
/// last changed it, so the last one's row would have been, and an
/// earlier one's no body at all.
fn selects_a_feature(d: &OpenDocument) -> bool {
    use cad_core::document::FeatureKind;
    let Some(part) = d.state.part.as_ref() else {
        return false;
    };
    d.selection.items.iter().any(|i| {
        i.element.is_none()
            && part.features.iter().any(|f| {
                f.name == i.object
                    && !matches!(
                        f.kind,
                        FeatureKind::Plane | FeatureKind::Axis | FeatureKind::Point
                    )
            })
    })
}

/// A body's lasting id (what the kernel names it by), from any name it
/// shows by; the name itself when it is no body at the bar.
pub(crate) fn body_id(d: &OpenDocument, name: &ObjectName) -> ObjectName {
    d.bodies()
        .iter()
        .find(|b| (&b.name == name || &b.id == name) && !b.id.as_str().is_empty())
        .map(|b| b.id.clone())
        .unwrap_or_else(|| name.clone())
}

/// What a click (or a selected item) gives a surface tool: Thicken a
/// surface body (a face of it, its row), refusing a solid's; the others a
/// face, Extend Surface an edge too. Named on the tool's preview while
/// the view shows its result, as the kernel then finds them; nothing on
/// what it adds see-through (`preview_shape`: an offset, a new body),
/// which is no element of the part.
fn surface_click(
    d: &OpenDocument,
    t: Option<&FeatureTool>,
    kind: OpKind,
    object: &ObjectName,
    element: Option<&ElementName>,
) -> Option<Result<crate::feature_surface::Click, cad_words::Text>> {
    use crate::feature_surface::Click;
    use cad_core::document::BodyKind;
    if object.as_str() == PREVIEW_OBJECT {
        return None;
    }
    let e = element.map(|e| e.as_str()).unwrap_or("");
    // Split Surface's sketch: its row, or a curve of it
    if kind == OpKind::SplitSurface && d.is_sketch(object) {
        return Some(Ok(Click::Sketch(object.clone())));
    }
    if kind == OpKind::Thicken {
        let state = match element {
            Some(e) if e.as_str().starts_with("Face") => d.body_of_face(object, e)?,
            Some(_) => return None,
            None => object,
        };
        let Some(body) = d
            .bodies()
            .iter()
            .find(|b| &b.name == state || &b.id == state)
        else {
            // edited, a surface it takes is used up after it: known by
            // what the kernel said its faces say, to take it out
            let taken = t?.placed.iter().find(|r| r.body.as_ref() == Some(state))?;
            return Some(Ok(Click::Body {
                id: taken.element.object.clone(),
                shown: state.clone(),
            }));
        };
        if body.kind == BodyKind::Solid {
            // a solid it made, on its own preview: nothing to take
            if t.is_some_and(|t| t.feature.is_some()) && shows_result(d) {
                return None;
            }
            return Some(Err(words::label_is_a_solid_thicken_takes(&body.label)));
        }
        return Some(Ok(Click::Body {
            id: body_id(d, &body.name),
            shown: body.name.clone(),
        }));
    }
    let named = |e: &str| pfeature::ElementRef {
        object: match t.and_then(|t| t.feature.as_ref()) {
            Some(f) if shows_result(d) => f.clone(),
            _ => object.clone(),
        },
        element: ElementName(e.to_owned()),
    };
    if e.starts_with("Face") {
        return Some(Ok(Click::Face(named(e))));
    }
    if e.starts_with("Edge") && matches!(kind, OpKind::ExtendSurface | OpKind::RepairSurface) {
        return Some(Ok(Click::Edge(named(e))));
    }
    None
}

/// The sketch's centerline when it has exactly one (its one construction
/// line): a revolve turns about it unasked.
pub(crate) fn centerline(
    d: &OpenDocument,
    sketch: &ObjectName,
) -> Option<(pfeature::ElementRef, Option<[DVec3; 2]>)> {
    let (state, _) = d.sketches.get(sketch)?;
    let mut lines = state.geometry.iter().filter(|g| {
        g.construction && matches!(g.geometry, cad_protocol::sketch::Geometry::Line { .. })
    });
    let one = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let r = pfeature::ElementRef {
        object: sketch.clone(),
        element: ElementName(format!("Geo{}", one.id.0)),
    };
    let line = d.curve_ends(&r);
    Some((r, line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::document::{Body, BodyKind};
    use cad_core::ids::ElementKind;
    use cad_core::selection::SelectionItem;
    use cad_protocol::methods::feature::CutPiece;
    use cad_protocol::methods::shape::{BodyElements, FaceRange};
    use std::time::Instant;

    fn run(s: &mut AppState, id: &str, args: Value) {
        let spec = s.commands.get(id).unwrap_or_else(|| panic!("{id}")).id;
        if let Err(e) = s.execute_at(spec, args, Instant::now()) {
            eprintln!("{id}: {e}");
        }
    }

    /// The app on the mock kernel, its part a big generated one shown:
    /// `bodies` solid bodies of `faces` faces each, body Bk's along x =
    /// 20 k.
    fn big_part(bodies: u32, faces: u32) -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        // the tool as with FreeCAD; the mock refuses its builds
        s.kernel_solids = true;
        let mut shape = cad_protocol::attachments::TessellatedShape::default();
        for b in 0..bodies {
            for f in 0..faces {
                let base = shape.positions.len() as u32;
                let (x, y) = ((b * 20) as f32, f as f32 * 0.01);
                shape.positions.extend_from_slice(&[
                    [x, y, 0.0],
                    [x + 10.0, y, 0.0],
                    [x, y + 0.01, 1.0],
                ]);
                shape.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 3]);
                shape.indices.extend_from_slice(&[base, base + 1, base + 2]);
                shape.result.faces.push(FaceRange {
                    element: ElementName::new(ElementKind::Face, b * faces + f + 1),
                    start: base,
                    count: 3,
                    made_by: None,
                    opens: None,
                    body: Some(format!("B{b}").as_str().into()),
                    kind: None,
                });
            }
            shape.result.bodies.push(BodyElements {
                body: Some(format!("B{b}").as_str().into()),
                faces,
                edges: 0,
                vertices: 0,
            });
        }
        shape.result.bbox = [[0.0, 0.0, 0.0], [(bodies * 20) as f64, 10.0, 1.0]];
        let d = s.active_mut().unwrap();
        let part = d.state.part.as_mut().unwrap();
        let name = part.name.clone();
        part.bodies = (0..bodies)
            .map(|b| Body {
                role: Default::default(),
                name: format!("B{b}").as_str().into(),
                id: format!("B{b}").as_str().into(),
                label: format!("Body {b}"),
                kind: BodyKind::Solid,
                visible: true,
                material: None,
                finish: None,
                mass: None,
                sheet: None,
                from: None,
                made: None,
            })
            .collect();
        d.show_shape(&name, &shape);
        s
    }

    /// Hole Wizard with a plane selected, which it cannot take, opens
    /// waiting for a face: it refused in the
    /// status bar alone and seemed to do nothing.
    #[test]
    fn hole_wizard_with_a_plane_selected_opens_waiting() {
        let mut s = big_part(1, 2);
        run(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": "XY_Plane" }),
        );
        run(&mut s, "feature.hole", Value::Null);
        let d = s.active().unwrap();
        let on = d
            .feature_tool
            .as_ref()
            .and_then(|t| t.contract.clone())
            .expect("Hole open");
        assert!(on.inputs.of("positions").is_empty());
    }

    /// Mirror on its contract: Bodies chosen, a face of
    /// a body clicked is the body, Tab, a plane clicked is its plane.
    #[test]
    fn a_mirror_of_bodies_takes_a_body_by_a_face_then_its_plane() {
        let mut s = big_part(2, 2);
        let part = s
            .active()
            .unwrap()
            .state
            .part
            .as_ref()
            .unwrap()
            .name
            .clone();
        run(&mut s, "feature.mirror", Value::Null);
        run(
            &mut s,
            "feature.option",
            serde_json::json!({ "of": "bodies" }),
        );
        run(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": part.to_string(), "element": "Face1" }),
        );
        let on = |s: &AppState| {
            s.active()
                .and_then(|d| d.feature_tool.as_ref())
                .and_then(|t| t.contract.clone())
                .unwrap()
        };
        let bodies: Vec<String> = on(&s)
            .inputs
            .of("bodies")
            .iter()
            .map(|p| p.at.object.to_string())
            .collect();
        assert_eq!(bodies, ["B0"]);
        run(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": "XZ_Plane" }),
        );
        assert_eq!(on(&s).inputs.of("plane").len(), 1);
    }

    /// Editing a mirror of bodies, the view shows what it
    /// made until it rebuilds (its copy, or the body a copy merged into);
    /// a click on that, or its row, adds nothing to mirror and says why.
    /// The body it mirrors still toggles out.
    #[test]
    fn a_mirror_being_edited_takes_nothing_it_made() {
        let mut s = big_part(2, 2);
        let d = s.active_mut().unwrap();
        let part = d.state.part.as_ref().unwrap().name.clone();
        let face = |n| ElementName::new(ElementKind::Face, n);
        // B1 is what Mirror made: its faces are the mirror's
        for n in [3, 4] {
            d.face_makers
                .insert((part.clone(), face(n)), ObjectName::from("Mirror"));
        }
        let mut p = crate::feature_patterns::Pattern::new(OpKind::Mirror);
        p.copies.bodies = true;
        p.copies.body_names = vec![ObjectName::from("B0")];
        let mut tool = FeatureTool::start_op(
            OpKind::Mirror,
            part.clone(),
            Target::Op,
            0.0,
            DVec3::ZERO,
            DVec3::X,
        );
        tool.feature = Some(ObjectName::from("Mirror"));
        tool.op = Some(feature_ops::Op::Pattern(p));
        // on its contract, as an edit opens it
        crate::tool_bind::put_on(s.active().unwrap(), &mut tool);
        s.active_mut().unwrap().feature_tool = Some(tool);
        run(
            &mut s,
            "selection.body",
            serde_json::json!({ "body": "B1" }),
        );
        let names = |s: &AppState| {
            s.active()
                .and_then(|d| d.feature_tool.as_ref())
                .and_then(|t| t.op.as_ref())
                .and_then(feature_ops::Op::pattern)
                .map(|p| p.copies.body_names.clone())
                .unwrap()
        };
        assert_eq!(names(&s), vec![ObjectName::from("B0")]);
        assert_eq!(
            s.status_text().as_ref().map(|(m, _)| m.as_str()),
            Some("That was made by this mirror. Select a body that existed before it.")
        );
        run(
            &mut s,
            "selection.body",
            serde_json::json!({ "body": "B0" }),
        );
        assert!(names(&s).is_empty(), "the body it mirrors toggles out");
    }

    /// H on a body selected in the Outliner hides it
    /// as its eye does, leaving the selection; H on it hidden and
    /// selected again shows it.
    #[test]
    fn h_hides_and_shows_a_selected_body() {
        let mut s = big_part(2, 3);
        let go = |s: &mut AppState, id: &str, args: Value| {
            let spec = s.commands.get(id).unwrap().id;
            s.execute_at(spec, args, Instant::now())
        };
        go(
            &mut s,
            "selection.body",
            serde_json::json!({ "body": "B0" }),
        )
        .unwrap();
        assert!(!s.active().unwrap().selection.items.is_empty());
        go(&mut s, "selection.hide", Value::Null).unwrap();
        let d = s.active().unwrap();
        let key = crate::part_state::body_key(&"B0".into());
        assert!(d.hidden.contains(&key), "hidden");
        // left selected, so H again shows it
        assert!(!d.selection.items.is_empty(), "left picked");
        assert!(
            !d.hidden
                .contains(&crate::part_state::body_key(&"B1".into()))
        );
        go(&mut s, "selection.hide", Value::Null).unwrap();
        assert!(!s.active().unwrap().hidden.contains(&key), "shown again");
        // nothing that hides selected: the words say to select something
        go(&mut s, "selection.clear", Value::Null).unwrap();
        let err = go(&mut s, "selection.hide", Value::Null).unwrap_err();
        assert!(err.contains("Select something to hide"), "{err}");
    }

    /// H on a face picked in the view hides its body, as
    /// its right-click menu's Hide Body does, and is a step of the part's
    /// Undo: Undo shows it again, Redo hides it.
    #[test]
    fn h_on_a_picked_face_hides_its_body_and_undoes() {
        let mut s = big_part(2, 3);
        let go = |s: &mut AppState, id: &str, args: Value| {
            let spec = s.commands.get(id).unwrap().id;
            s.execute_at(spec, args, Instant::now())
        };
        let part = s
            .active()
            .unwrap()
            .state
            .part
            .as_ref()
            .unwrap()
            .name
            .clone();
        go(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": part.to_string(), "element": "Face2" }),
        )
        .unwrap();
        go(&mut s, "selection.hide", Value::Null).unwrap();
        let key = crate::part_state::body_key(&"B0".into());
        let d = s.active().unwrap();
        assert!(d.hidden.contains(&key), "its body hidden");
        assert!(
            !d.selection.items.is_empty(),
            "left picked, for H to show it"
        );
        s.settle();
        let undo = s.active().unwrap().state.undo.clone();
        assert_eq!(undo.first().map(String::as_str), Some("Hide"), "{undo:?}");
        go(&mut s, "edit.undo", Value::Null).unwrap();
        s.settle();
        assert!(!s.active().unwrap().hidden.contains(&key), "Undo shows it");
        go(&mut s, "edit.redo", Value::Null).unwrap();
        s.settle();
        assert!(s.active().unwrap().hidden.contains(&key), "Redo hides it");
    }

    /// The surface tools on a big generated part answer
    /// within the budget: Thicken started with every face of 60 bodies of
    /// 1000 faces selected (it takes their bodies), the others with every
    /// face of the last body (a detailed body's faces); then a face of it
    /// clicked out again.
    #[test]
    fn the_surface_tools_on_a_big_part_answer_at_once() {
        let (bodies, faces) = (60u32, 1_000u32);
        let mut s = big_part(bodies, faces);
        let d = s.active_mut().unwrap();
        // surfaces, for Thicken to take
        for b in &mut d.state.part.as_mut().unwrap().bodies {
            b.kind = BodyKind::Surface;
        }
        let part = d.state.part.as_ref().unwrap().name.clone();
        for (id, from, count) in [
            ("feature.thicken", 0, bodies as usize),
            (
                "feature.offset_surface",
                (bodies - 1) * faces,
                faces as usize,
            ),
            ("feature.delete_face", (bodies - 1) * faces, faces as usize),
            (
                "feature.extend_surface",
                (bodies - 1) * faces,
                faces as usize,
            ),
            (
                "feature.split_surface",
                (bodies - 1) * faces,
                faces as usize,
            ),
        ] {
            s.active_mut().unwrap().selection.items = (from..bodies * faces)
                .map(|f| SelectionItem {
                    object: part.clone(),
                    element: Some(ElementName::new(ElementKind::Face, f + 1)),
                })
                .collect();
            run(&mut s, id, Value::Null);
            assert!(
                s.perf.worst(id) <= Some(crate::perf::TEST_BUDGET),
                "{id}: {:?}",
                s.perf.slow
            );
            let op = |s: &AppState| {
                s.active()
                    .and_then(|d| d.feature_tool.as_ref())
                    .and_then(|t| t.op.as_ref())
                    .and_then(feature_ops::Op::surface)
                    .cloned()
                    .expect("it runs")
            };
            assert_eq!(op(&s).count(), count, "{id}");
            // the last body's first face clicked: out again
            let face = ElementName::new(ElementKind::Face, (bodies - 1) * faces + 1);
            run(
                &mut s,
                "selection.set",
                serde_json::json!({ "object": part.to_string(), "element": face.to_string() }),
            );
            assert!(
                s.perf.worst("selection.set") <= Some(crate::perf::TEST_BUDGET),
                "{id}: {:?}",
                s.perf.slow
            );
            assert_eq!(op(&s).count(), count - 1, "{id}");
            run(&mut s, "feature.cancel", Value::Null);
        }
    }

    /// Thicken started with a solid's face and a
    /// surface's takes the surface and says what it left out; a solid's
    /// row is refused as a click on it is; a click on what an offset adds
    /// see-through is no face of the part.
    #[test]
    fn thicken_takes_surfaces_only_and_nothing_picks_the_preview() {
        let mut s = big_part(3, 2);
        let d = s.active_mut().unwrap();
        d.state.part.as_mut().unwrap().bodies[1].kind = BodyKind::Surface;
        let part = d.state.part.as_ref().unwrap().name.clone();
        let face = |n: u32| SelectionItem {
            object: part.clone(),
            element: Some(ElementName::new(ElementKind::Face, n)),
        };
        d.selection.items = vec![face(1), face(3)];
        run(&mut s, "feature.thicken", Value::Null);
        let tool = |s: &AppState| s.active().unwrap().feature_tool.clone().expect("it runs");
        let bodies = |s: &AppState| {
            tool(s)
                .op
                .as_ref()
                .and_then(feature_ops::Op::surface)
                .unwrap()
                .bodies
                .clone()
        };
        assert_eq!(bodies(&s), vec![ObjectName::from("B1")]);
        assert_eq!(
            s.status_text().as_ref().map(|(m, _)| m.as_str()),
            Some("Body 0 is a solid. Select surfaces to thicken. Not included.")
        );
        run(
            &mut s,
            "selection.body",
            serde_json::json!({ "body": "B2" }),
        );
        assert_eq!(bodies(&s), vec![ObjectName::from("B1")], "a solid's row");
        assert_eq!(
            tool(&s).error.as_ref().map(|e| e.english()).as_deref(),
            Some("Body 2 is a solid. Select surfaces to thicken.")
        );
        run(
            &mut s,
            "selection.body",
            serde_json::json!({ "body": "B1" }),
        );
        assert!(bodies(&s).is_empty(), "out again by its row");
        run(&mut s, "feature.cancel", Value::Null);
        s.active_mut().unwrap().selection.items = vec![face(3)];
        run(&mut s, "feature.offset_surface", Value::Null);
        run(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": PREVIEW_OBJECT, "element": "Face1" }),
        );
        let faces = tool(&s)
            .op
            .as_ref()
            .and_then(feature_ops::Op::surface)
            .unwrap()
            .faces
            .clone();
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].object, part);
    }

    /// Which bodies' rows are selected is worked out once per render,
    /// not a walk of every face for each body: the
    /// Outliner's rows and Mass Properties' bodies, every face of 290
    /// bodies selected, well inside a frame; one face fewer, its body's
    /// row is not selected.
    #[test]
    fn selected_body_rows_on_a_big_part_take_no_time() {
        let (bodies, faces) = (290u32, 10u32);
        let mut s = big_part(bodies, faces);
        let d = s.active_mut().unwrap();
        let part = d.state.part.as_ref().unwrap().name.clone();
        d.selection.items = (0..bodies * faces)
            .map(|f| SelectionItem {
                object: part.clone(),
                element: Some(ElementName::new(ElementKind::Face, f + 1)),
            })
            .collect();
        let started = Instant::now();
        let rounds = 10;
        for _ in 0..rounds {
            let rows = crate::feature_tree::outliner_rows(&s);
            assert_eq!(rows.iter().filter(|r| r.selected).count(), bodies as usize);
            let d = s.active().unwrap();
            assert_eq!(d.selected_body_rows().len(), bodies as usize);
        }
        let each = started.elapsed() / rounds;
        assert!(each.as_millis() < 4, "{each:?} a render");
        s.active_mut().unwrap().selection.items.pop();
        let d = s.active().unwrap();
        let rows = d.selected_body_rows();
        assert_eq!(rows.len(), bodies as usize - 1);
        assert!(
            rows.iter()
                .all(|b| b.name.as_str() != format!("B{}", bodies - 1))
        );
    }

    /// Cut on a big generated part answers within the
    /// budget: started with every face of 60 bodies of 1000 faces
    /// selected (their rows), its tool clicked, then a piece clicked
    /// while the kernel's last answer lists a piece of each.
    #[test]
    fn cut_on_a_big_part_answers_at_once() {
        let (bodies, faces) = (60u32, 1_000u32);
        let mut s = big_part(bodies, faces);
        let part = s
            .active()
            .unwrap()
            .state
            .part
            .as_ref()
            .unwrap()
            .name
            .clone();
        s.active_mut().unwrap().selection.items = (0..bodies * faces)
            .map(|f| SelectionItem {
                object: part.clone(),
                element: Some(ElementName::new(ElementKind::Face, f + 1)),
            })
            .collect();
        run(&mut s, "feature.cut_bodies", Value::Null);
        assert!(
            s.perf.worst("feature.cut_bodies") <= Some(crate::perf::TEST_BUDGET),
            "{:?}",
            s.perf.slow
        );
        let cut = |s: &mut AppState| -> crate::feature_cut::Cut {
            s.active()
                .and_then(|d| d.feature_tool.as_ref())
                .and_then(|t| t.op.as_ref())
                .and_then(feature_ops::Op::cut)
                .cloned()
                .expect("Cut runs")
        };
        // clicks go where its contract says
        let active = |s: &AppState| {
            s.active()
                .and_then(|d| d.feature_tool.as_ref())
                .and_then(|t| t.contract.as_ref())
                .and_then(|on| on.active)
        };
        let c = cut(&mut s);
        assert_eq!(
            (c.bodies.len(), active(&s)),
            (bodies as usize, Some("tool"))
        );
        run(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": "XZ_Plane" }),
        );
        assert_eq!(active(&s), Some("pieces"));
        // the kernel's answer, as a build would give it: each body a piece
        if let Some(c) = s
            .active_mut()
            .and_then(|d| d.feature_tool.as_mut())
            .and_then(|t| t.op.as_mut())
            .and_then(feature_ops::Op::cut_mut)
        {
            c.pieces = (0..bodies)
                .map(|b| CutPiece {
                    object: Some(format!("B{b}").as_str().into()),
                    body: Some(format!("B{b}").as_str().into()),
                    points: vec![],
                })
                .collect();
        }
        let face = ElementName::new(ElementKind::Face, (bodies - 1) * faces + 1);
        run(
            &mut s,
            "selection.set",
            serde_json::json!({ "object": part.to_string(), "element": face.to_string(), "at": [1180.0, 0.0, 0.0] }),
        );
        assert!(
            s.perf.worst("selection.set") <= Some(crate::perf::TEST_BUDGET),
            "{:?}",
            s.perf.slow
        );
        assert_eq!(cut(&mut s).delete, vec![[1180.0, 0.0, 0.0]]);
    }
}
