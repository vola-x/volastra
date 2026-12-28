//! The agent's Show Me How actions (`cad_script::
//! show_me`): `guide.show` read and its picks resolved as `feature.make`'s
//! are, in turn with the document's other requests; the rest answered as
//! they are heard, so a `guide.wait` held for the user holds nothing else
//! of the document up.

use super::*;
use crate::show_me::Guide;
use cad_core::ids::{ElementName, ElementRef};
use cad_protocol::methods::feature::PickRef;
use cad_script::show_me::{self, Aim};

impl AppState {
    /// `guide.begin`, `guide.state`, `guide.wait` and `guide.end`, answered
    /// now or held; whether what shows changed.
    pub(super) fn script_guide_heard(&mut self, heard: socket::Heard) -> bool {
        let socket::Heard { request, answer } = heard;
        let id = request.id;
        let refuse = |why: String| {
            let _ = answer.send(Answer::refused(id, why));
        };
        let Some(action) = actions::find(&request.action) else {
            refuse(format!("There is no action called {}", request.action));
            return false;
        };
        if let Some(name) = request.args.as_object().and_then(|o| {
            o.keys()
                .find(|k| !action.args.iter().any(|a| a.name == k.as_str()))
        }) {
            refuse(format!("{} does not take {name}", action.id));
            return false;
        }
        let doc = match self.script_document(&request) {
            Ok(doc) => doc,
            Err(why) => {
                refuse(why);
                return false;
            }
        };
        match request.action.as_str() {
            "guide.begin" => {
                if self.doc(doc).is_none_or(|d| d.state.part.is_none()) {
                    refuse("A guide shows in a part: open one".into());
                    return false;
                }
                let view = self.guide_of(doc).map(|g| g.view).unwrap_or_default();
                self.show_me.told.retain(|(d, _)| *d != doc);
                let mut g = Guide::planning(doc);
                g.view = view;
                self.show_me.guide = Some(g);
                self.guide_answer_waits(Instant::now());
                let _ = answer.send(Answer::done(id, json!({ "state": "planning" })));
                true
            }
            "guide.state" => {
                let said = self
                    .guide_of(doc)
                    .map_or_else(|| json!({ "state": "none" }), show_me_app::guide_said);
                let _ = answer.send(Answer::done(id, said));
                false
            }
            "guide.wait" => {
                let seconds = match request.args.get("seconds") {
                    None | Some(Value::Null) => show_me::WAIT as f64,
                    Some(v) => match v.as_f64() {
                        Some(s) if s > 0.0 => s.min(show_me::MOST_WAIT as f64),
                        _ => {
                            refuse("seconds is a number above 0".into());
                            return false;
                        }
                    },
                };
                self.guide_wait(doc, id, seconds, answer);
                false
            }
            "guide.end" => {
                let shows = self.guide_of(doc).is_some();
                if shows {
                    self.guide_end(false);
                }
                let _ = answer.send(Answer::done(id, json!({ "ended": shows })));
                shows
            }
            other => {
                refuse(format!("There is no action called {other}"));
                false
            }
        }
    }

    /// `guide.show`: the plan checked, each step's picks found on the part,
    /// then shown.
    pub(super) fn script_guide_show(
        &mut self,
        id: u64,
        args: &Value,
    ) -> Result<Did, super::Refusal> {
        let d = self
            .active()
            .ok_or(super::Refusal::from("There is no part open"))?;
        if d.state.part.is_none() {
            return Err(super::Refusal::from("A guide shows in a part: open one"));
        }
        let doc = d.id;
        let commands = &self.commands;
        let plan = show_me::read(args, &|c| commands.get(c).map(|s| s.id.0))?;
        for (i, s) in plan.steps.iter().enumerate() {
            if let Aim::Outline { on, .. } = &s.aim
                && show_me_app::outline_plane(d, on).is_none()
            {
                return Err(format!(
                    "Step {}: there is no plane called {on}: an outline goes on a plane by its name (doc.tree lists them)",
                    i + 1
                ).into());
            }
        }
        // the steps' picks, by step
        let wanted: Vec<(usize, &'static cad_tools::Input, Value)> = plan
            .steps
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match &s.aim {
                Aim::Pick {
                    input,
                    elements: Some(v),
                    ..
                } => {
                    let input = s.tool?.inputs.iter().find(|x| x.id == *input)?;
                    Some((i, input, v.clone()))
                }
                _ => None,
            })
            .collect();
        let n = plan.steps.len();
        self.script_read(id, move |k, ctx| {
            Box::pin(async move {
                let mut out = vec![Value::Array(vec![]); n];
                for (i, input, v) in &wanted {
                    let picks =
                        ctx.guide_picks(k, input, v)
                            .await
                            .map_err(|e| change::Refused {
                                why: format!("Step {}: {}", i + 1, e.why),
                                ..e
                            })?;
                    out[*i] = serde_json::to_value(picks).unwrap_or_default();
                }
                Ok(Value::Array(out))
            })
        })?;
        Ok(Did::AskedThen(Box::new(move |s, found| {
            let refs = found
                .as_array()
                .map(|steps| {
                    steps
                        .iter()
                        .map(|v| {
                            serde_json::from_value::<Vec<PickRef>>(v.clone())
                                .unwrap_or_default()
                                .into_iter()
                                .map(|p| ElementRef {
                                    object: p.object,
                                    element: ElementName(p.element.0),
                                })
                                .collect()
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(s.guide_show(doc, plan, refs))
        })))
    }
}
