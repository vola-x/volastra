//! A drawing written as PDF, SVG or DXF for a script, and what is wrong
//! with it.

use super::app::{flag, may_write, path_arg};
use super::drawing::{choice_arg, drawing_of, listed, sheet_named};
use super::*;
use crate::drawing_edit::{DrawingEditor, DrawingId, ExportFormat, Node};
use cad_drawing::display::{Item, Owner};
use cad_drawing::geom::Bounds;
use cad_drawing::model::SheetId;

impl AppState {
    /// `drawing.export`, its views drawn: written off the UI thread, as
    /// Export's are.
    pub(super) fn script_drawing_export(
        &mut self,
        drawing: DrawingId,
        id: u64,
        args: &Value,
    ) -> Outcome {
        self.drawing_export(drawing, id, args)
            .map_err(|why| (why.english(), None))
    }

    fn drawing_export(
        &mut self,
        drawing: DrawingId,
        id: u64,
        args: &Value,
    ) -> Result<Value, super::Refusal> {
        use cad_drawing::export::{ExportOptions, TextMode};
        let path = path_arg(args)?.ok_or(super::Refusal::from(
            "path is the file to write: .pdf, .svg or .dxf",
        ))?;
        if self.pdm_owns(&path) {
            return Err(format!(
                "Unable to export to this folder. Reserved for {}.",
                cad_brand::PDM
            )
            .into());
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let format = match choice_arg(args, "format", &["pdf", "svg", "dxf"])?.unwrap_or(match ext
            .as_str()
        {
            "svg" => "svg",
            "dxf" => "dxf",
            _ => "pdf",
        }) {
            "svg" => ExportFormat::Svg,
            "dxf" => ExportFormat::Dxf,
            _ => ExportFormat::Pdf,
        };
        if ext != format.ext() {
            return Err(format!(
                "path ends .{} for {}",
                format.ext(),
                format.ext().to_uppercase()
            )
            .into());
        }
        let e = drawing_of(self, drawing).ok_or(super::Refusal::from("The drawing was closed"))?;
        let chosen: Option<Vec<SheetId>> = match args.get("sheets").filter(|v| !v.is_null()) {
            None => None,
            Some(Value::Array(list)) => Some(
                list.iter()
                    .map(|v| sheet_named(e, v, "sheets"))
                    .collect::<Result<_, _>>()?,
            ),
            Some(v) => Some(vec![sheet_named(e, v, "sheets")?]),
        };
        if e.exports_wait() {
            return Err(super::Refusal::from(
                "A view is still being drawn: export once its lines are exact",
            ));
        }
        let left_out = e.failed_view_names();
        let sheets: Vec<_> = e
            .layout()
            .sheets
            .iter()
            .filter(|s| chosen.as_ref().is_none_or(|c| c.contains(&s.sheet)))
            .cloned()
            .collect();
        if sheets.is_empty() {
            return Err(super::Refusal::from(
                "There is no sheet to export: a hidden sheet is not drawn (sheet.change hidden=false)",
            ));
        }
        let opts = ExportOptions {
            monochrome: flag(args, "monochrome") != Some(false),
            text: match flag(args, "outlines") {
                Some(true) => TextMode::Outlines,
                _ => TextMode::Embedded,
            },
            line_weights: flag(args, "weights") != Some(false),
        };
        let name = e.drawing.name.clone();
        let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| name.clone());
        if !dir.as_os_str().is_empty() && !dir.is_dir() {
            return Err(format!("There is no folder {}", dir.display()).into());
        }
        for f in crate::drawing_state::export_files(&sheets, format, &dir, &stem) {
            may_write(&f, args)?;
        }
        let names: Vec<String> = sheets.iter().map(|s| s.name.clone()).collect();
        let was = self.worker.script.replace(id);
        self.worker.submit_as(Task::Background, move |_| {
            let outcome =
                crate::drawing_state::write_export(&sheets, &opts, &name, format, &dir, &stem)
                    .map(|(files, _)| {
                        let mut o = json!({ "files": files, "sheets": names });
                        if !left_out.is_empty() {
                            o["left_out"] = json!(left_out);
                        }
                        o
                    })
                    .map_err(|why| (why.english(), None));
            KernelReply::Script { id, outcome }
        });
        self.worker.script = was;
        Ok(Value::Null)
    }
}

/// `drawing.check`: what is wrong with a drawing, each with where it is.
pub(super) fn check(e: &DrawingEditor, _args: &Value) -> Result<Value, String> {
    let d = &e.drawing;
    let mut out: Vec<Value> = vec![];
    let mut say = |kind: &str, says: String, at: Value| {
        let mut o = json!({ "kind": kind, "says": says });
        if let Value::Object(m) = at {
            for (k, v) in m {
                o[k] = v;
            }
        }
        out.push(o);
    };
    for (_, label) in e.closed_models() {
        say(
            "model_closed",
            format!(
                "{label} is not open: its views do not change until it is (doc.open, or model.locate)"
            ),
            json!({}),
        );
    }
    for v in &d.views {
        let sheet = d.sheet(v.sheet).map(|s| s.name.clone());
        if let Some(why) = super::drawing_read::view_wrong(e, v) {
            say(
                "view",
                format!("{}: {why}", v.name),
                json!({ "view": v.name, "sheet": sheet }),
            );
        }
    }
    for a in e.lost() {
        say(
            "lost",
            format!(
                "{} has lost what it was on: annotation.get says what it was, annotation.attach puts it back",
                e.row_label(Node::Ann(a))
            ),
            json!({ "annotation": a.0 }),
        );
    }
    for (owner, why) in &e.layout().problems {
        let at = match owner {
            Owner::Annotation(a) => json!({ "annotation": a.0 }),
            Owner::Format(s) => json!({ "sheet": d.sheet(*s).map(|x| x.name.clone()) }),
            o => match o.view() {
                Some(v) => json!({ "view": d.view(v).map(|x| x.name.clone()) }),
                None => json!({}),
            },
        };
        say("text", why.clone(), at);
    }
    // on each sheet: what goes off it or over its title block, and what
    // lies on top of what
    for sd in &e.layout().sheets {
        let sheet = d.sheet(sd.sheet);
        let Some(sheet) = sheet else { continue };
        let paper = Bounds::new([0.0, 0.0], sheet.size());
        let format = d.sheet_format(sheet.id);
        let block = format
            .as_ref()
            .map(|f| f.title_block)
            .filter(|b| !b.is_empty());
        let room = format.as_ref().map(|f| f.room()).unwrap_or(paper);
        let views: Vec<(String, Bounds)> = d
            .views_on(sheet.id)
            .filter_map(|v| Some((v.name.clone(), e.layout().views.get(&v.id)?.bounds)))
            .collect();
        for (name, b) in &views {
            if !inside(&paper, b) {
                say(
                    "off_sheet",
                    format!("{name} goes off {}", sheet.name),
                    json!({ "view": name, "sheet": sheet.name }),
                );
            } else if !inside(&room, b) {
                say(
                    "outside_border",
                    format!("{name} goes over {}'s border or title block", sheet.name),
                    json!({ "view": name, "sheet": sheet.name }),
                );
            }
        }
        for (i, (a, ba)) in views.iter().enumerate() {
            for (b, bb) in &views[i + 1..] {
                if overlap(ba, bb) {
                    say(
                        "overlap",
                        format!("{a} and {b} lie over each other"),
                        json!({ "views": [a, b], "sheet": sheet.name }),
                    );
                }
            }
        }
        // annotations' text: off the sheet, over the title block, over
        // another's text
        let mut texts: std::collections::BTreeMap<u32, Bounds> = Default::default();
        for item in &sd.items {
            if let (Owner::Annotation(a), Item::Text(t)) = (item.owner(), item) {
                let b = texts.entry(a.0).or_insert(Bounds::EMPTY);
                *b = b.union(&t.bounds());
            }
        }
        let texts: Vec<(u32, Bounds)> = texts.into_iter().collect();
        for (a, b) in &texts {
            let label = e.row_label(Node::Ann(cad_drawing::model::AnnId(*a)));
            if !inside(&paper, b) {
                say(
                    "off_sheet",
                    format!("{label} goes off {}", sheet.name),
                    json!({ "annotation": a }),
                );
            } else if block.is_some_and(|t| overlap(&t, b)) {
                say(
                    "outside_border",
                    format!("{label} is over {}'s title block", sheet.name),
                    json!({ "annotation": a }),
                );
            }
        }
        for (i, (a, ba)) in texts.iter().enumerate() {
            for (b, bb) in &texts[i + 1..] {
                if overlap(ba, bb) {
                    let la = e.row_label(Node::Ann(cad_drawing::model::AnnId(*a)));
                    let lb = e.row_label(Node::Ann(cad_drawing::model::AnnId(*b)));
                    say(
                        "overlap",
                        format!("{la} and {lb}: their text lies over each other"),
                        json!({ "annotations": [a, b] }),
                    );
                }
            }
        }
        // title block cells that say nothing
        if let Some(f) = &format {
            let empty: Vec<String> = f
                .fields
                .iter()
                .filter(|x| {
                    let set = sheet
                        .fields
                        .get(&x.name)
                        .is_some_and(|v| !v.trim().is_empty());
                    !set && x.default.trim().is_empty()
                })
                .map(|x| x.name.clone())
                .collect();
            if !empty.is_empty() {
                say(
                    "empty_fields",
                    format!(
                        "{}'s title block leaves {} empty: sheet.change fields={{…}} fills them",
                        sheet.name,
                        listed(empty.clone())
                    ),
                    json!({ "sheet": sheet.name, "fields": empty }),
                );
            }
        }
    }
    Ok(json!({ "ok": out.iter().all(|p| p["kind"] == "empty_fields"), "problems": out }))
}

fn inside(outer: &Bounds, b: &Bounds) -> bool {
    b.min[0] >= outer.min[0] - 0.01
        && b.min[1] >= outer.min[1] - 0.01
        && b.max[0] <= outer.max[0] + 0.01
        && b.max[1] <= outer.max[1] + 0.01
}

/// More than touching.
fn overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min[0] < b.max[0] - 0.1
        && b.min[0] < a.max[0] - 0.1
        && a.min[1] < b.max[1] - 0.1
        && b.min[1] < a.max[1] - 0.1
}
