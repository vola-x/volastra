//! What each action does and answers (`cad_script::actions`).

use super::change::{self, Ctx, Done, Refused, need};
use super::*;
use super::{assembly, model};
use cad_kernel::KernelClient;

impl AppState {
    /// Does `action` for the request `id`, in the document showing apart.
    pub(super) fn script_do(
        &mut self,
        id: u64,
        action: &str,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        if let Some(did) = self.script_drawing_do(id, action, args) {
            return did;
        }
        if let Some(did) = self.script_algo_do(action, args) {
            return did;
        }
        if let Some(did) = self.script_merge_do(action, args) {
            return did;
        }
        if change::steps(action, args).is_some() {
            let shows = actions::find(action).is_some_and(|a| a.shows);
            let command = if shows { "model.show" } else { "model.change" };
            self.script_run(command, json!({ "do": action, "args": args }))?;
            return Ok(Did::Asked);
        }
        match action {
            "app.info" => Ok(Did::Done(json!({
                "app": cad_brand::APP,
                "version": cad_brand::VERSION,
                "api": cad_script::API,
                "engine": self.kernel_label.english(),
                "process": std::process::id(),
            }))),
            "guide.show" => self.script_guide_show(id, args),
            "doc.list" => Ok(Did::Done(self.script_documents())),
            "doc.tree" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("No part or assembly shows"))?;
                Ok(Did::Done(self.script_tree(d)))
            }
            "element.list" => {
                let mut find = args.clone();
                let component = find
                    .as_object_mut()
                    .and_then(|o| o.remove("component"))
                    .and_then(|v| v.as_str().map(str::to_owned));
                // none given: all of them
                let find = match find {
                    Value::Null => Default::default(),
                    find => cad_script::elements::Find::read(&find)?,
                };
                let part = self.active().is_some_and(|d| d.state.part.is_some());
                if !part && component.is_none() {
                    return Err(super::Refusal::from(
                        "In an assembly, component says whose elements",
                    ));
                }
                self.script_read(id, move |k, ctx| {
                    Box::pin(async move {
                        // a curve's own elements, named on it
                        let curve = find.body.as_deref().and_then(|b| ctx.curve(b));
                        let found = match (component, &curve) {
                            (Some(c), _) if !part => {
                                let name = ctx.component(&c)?.name.clone();
                                ctx.find_in(k, &name, &find).await?
                            }
                            (_, Some(c)) => ctx.find_curve(k, c, &find).await?,
                            _ => ctx.find(k, &find).await?,
                        };
                        let part = ctx.tree.part.is_some();
                        Ok(Value::Array(
                            found
                                .iter()
                                .map(|f| {
                                    let mut v =
                                        cad_script::elements::describe(f, &|n| ctx.called(n));
                                    // a component's names for them are its
                                    // part's, which are not this document's
                                    if let Some(o) = v.as_object_mut().filter(|_| !part) {
                                        o.remove("body");
                                        o.remove("made_by");
                                    }
                                    if let (Some(c), Some(o)) = (&curve, v.as_object_mut()) {
                                        model::on_curve(o, &ctx.called(c));
                                    }
                                    v
                                })
                                .collect(),
                        ))
                    })
                })
            }
            "sketch.get" => {
                let args = args.clone();
                self.script_read(id, move |k, ctx| {
                    Box::pin(async move { change::sketch_get(k, ctx, &args).await })
                })
            }
            "feature.get" => {
                let args = args.clone();
                self.script_read(id, move |k, ctx| {
                    Box::pin(async move { model::feature_get(k, ctx, &args).await })
                })
            }
            "configuration.table" => self.script_read(id, move |k, ctx| {
                Box::pin(async move { model::configuration_table(k, ctx).await })
            }),
            "measure" => {
                let args = args.clone();
                self.script_read(id, move |k, ctx| {
                    Box::pin(async move { model::measure(k, ctx, &args).await })
                })
            }
            "interference" => {
                let args = args.clone();
                self.script_read(id, move |k, ctx| {
                    Box::pin(async move { model::interference(k, ctx, &args).await })
                })
            }
            "part.mass" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("No part or assembly shows"))?;
                // each body's material as it names it (an id, or a name from
                // before ids)
                let lib = d.library();
                let materials: std::collections::BTreeMap<_, _> = d
                    .bodies()
                    .iter()
                    .filter_map(|b| {
                        let r = b.material.as_deref()?;
                        Some((r.to_owned(), lib.material(r)?.clone()))
                    })
                    .collect();
                let params = self.mass_params(d.id);
                self.script_read(id, move |k, ctx| {
                    Box::pin(async move { model::mass(k, params, ctx, &materials).await })
                })
            }
            "part.performance" => {
                let d = self
                    .active()
                    .ok_or(super::Refusal::from("No part or assembly shows"))?;
                let meshes: Vec<(String, u64)> = crate::evaluate::mesh_rows(d)
                    .into_iter()
                    .map(|m| (m.label, m.triangles))
                    .collect();
                self.script_read(id, move |k, ctx| {
                    Box::pin(async move { model::performance(k, ctx, &meshes).await })
                })
            }
            "edit.undo" | "edit.redo" => {
                let undone = {
                    let d = self
                        .active()
                        .ok_or(super::Refusal::from("No part or assembly shows"))?;
                    let steps = if action == "edit.undo" {
                        &d.state.undo
                    } else {
                        &d.state.redo
                    };
                    steps
                        .first()
                        .cloned()
                        .ok_or(super::Refusal::from("There is nothing to undo or redo"))?
                };
                self.script_run(action, Value::Null)?;
                Ok(Did::Done(json!({ "step": undone })))
            }
            _ => self.script_app(id, action, args),
        }
    }

    /// A document as a script's job works on it.
    fn script_ctx(&self, d: &OpenDocument) -> Ctx {
        let mut ctx = Ctx::new(d.id, d.state.clone(), self.view_mesh());
        ctx.looks = d.library().into_owned();
        if d.state.assembly.is_some() {
            ctx.open = self
                .documents
                .iter()
                .map(|o| assembly::OpenPart {
                    doc: o.id,
                    label: o.state.label.clone(),
                    path: o.state.path.clone(),
                    uid: o.state.uid.clone(),
                    editing: Self::editing(o),
                    part: o.state.part.is_some(),
                })
                .collect();
            ctx.landing = self.landing_place();
            ctx.publishes = self.publishes(d.id);
        }
        ctx
    }

    /// What uses each of a part's configurations: the components of the
    /// assemblies open here that link its file with it, and in the PDM its
    /// where-used.
    fn configuration_users(&self, d: &OpenDocument) -> Vec<change::ConfigurationUsers> {
        let link = self.pdm.docs.links.get(&d.id);
        model::configurations(&d.state)
            .iter()
            .map(|c| change::ConfigurationUsers {
                id: c.id,
                open: self
                    .documents
                    .iter()
                    .filter_map(|o| Some((o, o.state.assembly.as_ref()?)))
                    .flat_map(|(o, a)| {
                        a.components
                            .iter()
                            .filter(|x| {
                                x.part.configuration == Some(c.id)
                                    && x.part.path.is_some()
                                    && x.part.path == d.state.path
                            })
                            .map(|x| format!("{}'s {}", o.state.label, assembly::called(x)))
                    })
                    .collect(),
                pdm: link
                    .map(|l| crate::pdm_refs::users_of_configuration(self, l.item, c.id.0))
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// `model.change {"do", "args"}`: what a script changes in the document
    /// showing, as one step of its Undo (`change`); `model.show`, the same of
    /// what changes only what shows.
    pub(crate) fn model_change(&mut self, args: &Value) -> Result<(), super::Refusal> {
        let action = need(args, "do")?.to_owned();
        let args = args.get("args").cloned().unwrap_or(Value::Null);
        let (mut step, doing) =
            change::steps(&action, &args).ok_or_else(|| format!("{action} is no change"))?;
        let d = self
            .active()
            .ok_or(super::Refusal::from("Open a part or an assembly first"))?;
        // in Freeform what is drawn goes into the Curves: named as it is
        if action == "sketch.make" && d.is_free() {
            step = "Draw Curves".into();
        }
        let doc = d.id;
        let in_assembly = d.state.assembly.is_some();
        // a configuration's materials, named, kept as their ids
        let mut args = args;
        if let Some(o) = args.get_mut("materials").and_then(Value::as_object_mut) {
            for m in o.values_mut() {
                if let Some(n) = m.as_str() {
                    let id = d
                        .look_typed(cad_core::materials::LookKind::Material, n)
                        .map_err(|e| super::Refusal::from(e.to_string()))?;
                    *m = Value::String(id);
                }
            }
        }
        let mut ctx = self.script_ctx(d);
        // what uses its configurations, asked of a delete alone: it reads
        // every open assembly's components
        if action == "configuration.delete" && d.state.part.is_some() {
            ctx.users = self.configuration_users(d);
        }
        // an assembly's answer brings the meshes of what came into it
        let have = in_assembly.then(|| self.fresh_meshes(doc));
        let mesh = self.view_mesh();
        // its parts open in tabs are asked anew for what it now uses
        let follow = in_assembly
            && (matches!(
                action.as_str(),
                "configuration.show"
                    | "configuration.make"
                    | "configuration.change"
                    | "configuration.delete"
                    | "component.configuration"
                    | "component.arguments"
            ) || action == "component.insert"
                && (args.get("configuration").is_some() || args.get("arguments").is_some()));
        let script = self.worker.script;
        self.worker.submit_as(Task::named(doing), move |k| {
            let done: Result<(Value, DocumentState), (Refused, Option<DocumentState>)> =
                block(async {
                    let whole = change::own_step(&action);
                    if !whole
                        && let Err(e) = k
                            .transaction_begin(doc, cad_words::StepName::plain(step.clone()))
                            .await
                    {
                        return Err((e.into(), None));
                    }
                    let ran = match change::run(k, &ctx, &action, &args).await {
                        Ok(v) if whole => Ok(v),
                        Ok(v) => match k.transaction_commit(doc).await {
                            Ok(()) => Ok(v),
                            Err(e) => Err(e.into()),
                        },
                        Err(e) => Err(e),
                    };
                    match ran {
                        Ok(mut v) => match k.doc_tree(doc).await {
                            Ok(tree) => {
                                change::free_answer(&ctx.tree, &tree, &mut v);
                                Ok((v, tree))
                            }
                            Err(e) => Err((e.into(), None)),
                        },
                        Err(e) => {
                            if !whole {
                                let _ = k.transaction_abort(doc).await;
                            }
                            Err((e, k.doc_tree(doc).await.ok()))
                        }
                    }
                });
            // what the window shows of the document after it
            let shown = |tree: DocumentState| match &have {
                None => KernelReply::Tree { doc, tree },
                Some(have) => {
                    let meshes =
                        block(crate::assembly_state::meshes_for(k, mesh, doc, &tree, have));
                    KernelReply::Assembly {
                        doc,
                        reply: crate::assembly_state::AssemblyReply::Changed {
                            made: ctx.new_in(&tree),
                            tree: Box::new(tree),
                            meshes,
                        },
                    }
                }
            };
            // a harness's model.change, no request waiting: the Terminal's
            // English, the step's name as the engine keeps it
            let failed = |why: String| KernelReply::Failed {
                doc: Some(doc),
                what: cad_words::Text::verbatim(step.clone()),
                message: cad_words::Text::verbatim(why),
                leave_sketch: false,
            };
            match (done, script) {
                (Ok((v, tree)), Some(id)) => KernelReply::Many(vec![
                    shown(tree),
                    KernelReply::Script { id, outcome: Ok(v) },
                ]),
                (Ok((_, tree)), None) => shown(tree),
                (Err((e, tree)), script) => {
                    let said = match script {
                        Some(id) => KernelReply::Script {
                            id,
                            outcome: Err((e.why, e.detail)),
                        },
                        None => failed(e.why),
                    };
                    KernelReply::Many(tree.map(shown).into_iter().chain([said]).collect())
                }
            }
        });
        if follow {
            self.take_open_parts(doc);
        }
        Ok(())
    }

    /// Reads something of the document showing from the engine, nobody
    /// waiting on it.
    pub(super) fn script_read(
        &mut self,
        id: u64,
        read: impl for<'a> FnOnce(
            &'a KernelClient,
            &'a Ctx,
        )
            -> std::pin::Pin<Box<dyn Future<Output = Done<Value>> + Send + 'a>>
        + Send
        + 'static,
    ) -> Result<Did, super::Refusal> {
        let d = self
            .active()
            .ok_or(super::Refusal::from("No part or assembly shows"))?;
        let ctx = self.script_ctx(d);
        self.worker.submit_as(Task::Background, move |k| {
            let outcome = block(read(k, &ctx)).map_err(|e| (e.why, e.detail));
            KernelReply::Script { id, outcome }
        });
        Ok(Did::Asked)
    }

    fn script_documents(&self) -> Value {
        Value::Array(
            self.documents
                .iter()
                .map(|d| super::app::document_said(self, d))
                .chain(self.script_drawings())
                .collect(),
        )
    }

    /// A document, as a script reads it: what there is, by name.
    fn script_tree(&self, d: &OpenDocument) -> Value {
        use cad_core::document::ObjectStatus;
        let mut out = json!({
            "doc": d.id.0,
            "name": d.state.label,
            "path": d.state.path,
            "undo": d.state.undo.iter().take(20).collect::<Vec<_>>(),
        });
        out["variables"] = model::variables_said(&d.state);
        out["configurations"] = Value::Array(
            model::configurations(&d.state)
                .iter()
                .map(model::configuration_said)
                .collect(),
        );
        out["properties"] = Value::Array(
            model::properties(&d.state)
                .iter()
                .map(model::property_said)
                .collect(),
        );
        model::assembly_said(&d.state, &mut out);
        // an algorithmic part: its script makes what follows
        if let Some(algo) = &d.state.algo {
            out["algorithmic"] = super::algo::tree_said(d, algo);
        }
        if let Some(p) = &d.state.part {
            let sketches = |f: &cad_core::document::Feature| -> Vec<String> {
                f.children
                    .iter()
                    .filter_map(|c| d.state.objects.get(c))
                    .map(|o| o.label.clone())
                    .collect()
            };
            out["features"] = Value::Array(
                p.features
                    .iter()
                    .map(|f| {
                        let mut o = json!({ "name": f.label, "kind": kind_said(f) });
                        let uses = sketches(f);
                        if !uses.is_empty() {
                            o["sketches"] = json!(uses);
                        }
                        match &f.status {
                            ObjectStatus::Error { message, .. } => o["failing"] = json!(message),
                            ObjectStatus::Suppressed { .. } => o["suppressed"] = json!(true),
                            _ => {}
                        }
                        o
                    })
                    .collect(),
            );
            out["bar"] = json!(
                p.tip
                    .as_ref()
                    .and_then(|t| { p.features.iter().find(|f| &f.name == t).map(|f| &f.label) })
            );
            out["bodies"] = super::app::bodies_said(d);
            out["planes"] = json!(p.planes.iter().map(|x| &x.kept_label).collect::<Vec<_>>());
            let free = p.mode == cad_core::document::PartMode::Free;
            out["mode"] = json!(if free { "free" } else { "features" });
            if let Some(interface) = interface_said(d) {
                out["interface"] = interface;
            }
            // Freeform: the Curves, every curve by the name sketch.change and
            // the pick boxes take (`Curves:Geo3`)
            if let Some(c) = &p.free_curves {
                let label = d
                    .state
                    .objects
                    .get(c)
                    .map_or(c.as_str(), |o| o.label.as_str());
                let mut curves = json!({ "name": label });
                if let Some((state, _)) = d.sketches.get(c) {
                    let listed: Vec<Value> = cad_script::sketch::curves_listed(state)
                        .into_iter()
                        .map(|(geo, kind)| {
                            let key = crate::part_state::curve_key(c, cad_sketch::GeoId(geo));
                            let mut o = json!({ "curve": format!("Geo{geo}"), "kind": kind });
                            if d.hidden.contains(&key) {
                                o["shows"] = json!(false);
                            }
                            o
                        })
                        .collect();
                    curves["curves"] = json!(listed);
                }
                out["curves"] = curves;
            }
        }
        out
    }
}

/// What kind of feature one is, in a word.
fn kind_said(f: &cad_core::document::Feature) -> Value {
    match serde_json::to_value(&f.kind) {
        Ok(Value::Object(mut o)) => o.remove("kind").unwrap_or(Value::Null),
        Ok(v) => v,
        Err(_) => Value::Null,
    }
}

/// What a part offers other parts, the copies it has of theirs, and, while it
/// is edited in an assembly, what they offer it: `item` is what
/// `interface.use` takes, `refused` why it cannot be. None where there is none
/// of it.
fn interface_said(d: &OpenDocument) -> Option<Value> {
    use crate::app_state::interface as i;
    let label = |n: &cad_core::ids::ObjectName| {
        d.state
            .objects
            .get(n)
            .map_or_else(|| n.to_string(), |o| o.label.clone())
    };
    let offers: Vec<String> = i::offers(d).iter().map(|n| i::label_of(d, n)).collect();
    let uses: Vec<Value> = i::uses(d)
        .iter()
        .map(|u| json!({ "name": label(&u.object), "of": u.from.item.label, "from": u.from.source.label }))
        .collect();
    let offered: Vec<Value> = i::offered(d)
        .iter()
        .map(|o| {
            json!({
                "item": o.key,
                "name": o.row.label,
                "from": o.component,
                "used": o.used.as_ref().map(label),
                "refused": o.refused().map(|why| why.english()),
            })
        })
        .collect();
    (!(offers.is_empty() && uses.is_empty() && offered.is_empty()))
        .then(|| json!({ "offers": offers, "uses": uses, "offered": offered }))
}
