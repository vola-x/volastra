//! Save as Sketch Entity Template…: the curves selected (or clicked into its
//! Curves box), the point the template is placed by (its Origin box), and its
//! name, typed in the pane as the Text tool's words are, and where it is
//! kept: in the part, unless My templates is picked. OK asks the app to save
//! it (`ToolRequest::SaveTemplate`): this crate writes no files. The pane
//! stays open until the app says it is saved (it then ends the tool) or why
//! not (option `refused`), so a refusal shows where the user is looking, the
//! picks kept. The sketch is not changed, unless Replace the curves with it
//! is on: the app then puts a copy of the template in their place once it is
//! written.

use super::{
    Pane, PaneBox, PaneChoice, PaneSwitch, PaneText, SaveTo, SketchTool, ToolContext, ToolEvent,
    ToolOutput, ToolRequest,
};
use crate::items::SketchItem;
use cad_protocol::sketch::{GeoId, GeoRef, PointPos};
use cad_tools::Picks;
use cad_words::sketch::tools_save_template as words;

#[derive(Default)]
pub struct SaveTemplateTool {
    curves: Vec<GeoId>,
    origin: Option<GeoRef>,
    name: String,
    /// The box clicks go into: 0 Curves, 1 Origin.
    active: usize,
    refused: Option<cad_words::Msg>,
    /// Why the app could not write it (a file of that name there already).
    said: Option<cad_words::Text>,
    /// Asked written, the app not yet answered.
    saving: bool,
    /// Its curves replaced by a copy of it once written.
    replace: bool,
    to: SaveTo,
    /// What this version changes, typed for Imbrex.
    changed: String,
}

/// What a file's name cannot hold on any of the computers it runs on.
const NOT_IN_NAMES: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

impl SaveTemplateTool {
    pub fn new() -> Self {
        Self::default()
    }

    fn click(&mut self, taken: Option<SketchItem>) {
        self.refused = None;
        self.said = None;
        let Some(item) = taken else {
            self.refused = Some(match self.active {
                0 => words::CLICK_A_CURVE_OF_THE_SKETCH,
                _ => words::CLICK_THE_POINT_THE_TEMPLATE_IS,
            });
            return;
        };
        match (self.active, item) {
            (0, SketchItem::Edge { geo } | SketchItem::Point { geo, .. }) => {
                match self.curves.iter().position(|g| *g == geo) {
                    Some(i) => {
                        self.curves.remove(i);
                    }
                    None => self.curves.push(geo),
                }
            }
            (_, SketchItem::Point { geo, pos }) => {
                self.origin = Some(GeoRef { geo, pos });
                self.active = 0;
            }
            _ => {}
        }
    }

    fn output(&self) -> ToolOutput {
        ToolOutput {
            hint: match (self.refused, self.active, self.curves.is_empty()) {
                _ if self.saving => words::saving_name(self.name.trim()),
                _ if self.said.is_some() => self.said.clone().unwrap_or_default(),
                (Some(why), ..) => why.into(),
                (None, 0, true) => words::CLICK_THE_CURVES_IT_HOLDS.into(),
                (None, 0, false) => words::NAME_IT_THEN_OK.into(),
                _ => words::CLICK_THE_POINT_IT_WILL_BE.into(),
            },
            ..Default::default()
        }
    }

    fn finish(&mut self) -> ToolOutput {
        if self.saving {
            return self.output();
        }
        let name = self.name.trim().to_owned();
        let why = if self.curves.is_empty() {
            Some(words::CLICK_THE_CURVES_THE_TEMPLATE_HOLDS)
        } else if self.origin.is_none() {
            self.active = 1;
            Some(words::CLICK_THE_POINT_THE_TEMPLATE_IS)
        } else if name.is_empty() {
            Some(words::NAME_THE_TEMPLATE)
        } else if name.starts_with('.') || name.contains(NOT_IN_NAMES) {
            Some(words::NAME_IT_WITHOUT_AND_NOT_STARTING)
        } else {
            None
        };
        if let Some(why) = why {
            // said in the pane too, where the user is looking
            self.refused = Some(why);
            self.said = Some(why.into());
            return self.output();
        }
        self.saving = true;
        self.said = None;
        ToolOutput {
            hint: words::saving_name(&name),
            request: Some(ToolRequest::SaveTemplate {
                curves: self.curves.clone(),
                origin: self.origin.unwrap_or(GeoRef {
                    geo: GeoId::H_AXIS,
                    pos: PointPos::Start,
                }),
                name,
                to: self.to,
                changed: self.changed.trim().to_owned(),
                replace: self.replace,
            }),
            ..Default::default()
        }
    }
}

impl SketchTool for SaveTemplateTool {
    fn id(&self) -> &'static str {
        "sketch.save_template"
    }

    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput {
        match event {
            ToolEvent::Click(_) => self.click(ctx.taken),
            ToolEvent::Confirm | ToolEvent::Finish => return self.finish(),
            ToolEvent::Cancel => {
                return ToolOutput {
                    done: true,
                    ..Default::default()
                };
            }
            ToolEvent::Move(_) | ToolEvent::SetField { .. } => {}
        }
        self.output()
    }

    /// Its pane is open: Enter is OK, Esc Cancel.
    fn busy(&self) -> bool {
        true
    }

    /// The sketch's own curves and points for Curves, not a text's or a
    /// template's (it goes whole, once exploded); for Origin, a point of
    /// those curves, which it is then held by, or the sketch's origin.
    fn admits(&self, item: SketchItem, ctx: &ToolContext<'_>) -> bool {
        let Some(geo) = item.geo() else { return false };
        match (self.active, item) {
            (0, _) => geo.0 >= 0 && ctx.model.entity_of(geo).is_none(),
            (_, SketchItem::Point { geo, pos }) => {
                self.curves.contains(&geo) || (geo == GeoId::H_AXIS && pos == PointPos::Start)
            }
            _ => false,
        }
    }

    fn takes_selection(&self) -> bool {
        true
    }

    /// What is selected is what it holds; its origin is clicked next.
    fn begin_with(&mut self, selection: &[SketchItem]) {
        for item in selection {
            if let SketchItem::Edge { geo } = *item
                && geo.0 >= 0
                && !self.curves.contains(&geo)
            {
                self.curves.push(geo);
            }
        }
        if !self.curves.is_empty() {
            self.active = 1;
        }
    }

    /// The app could not write it: said in the pane, the picks kept.
    fn app_refused(&mut self, why: cad_words::Text) -> bool {
        self.refused = None;
        self.saving = false;
        self.said = Some(why);
        true
    }

    /// `box` (`curves`, `origin`) where clicks go, `remove` (`curves:<i>`,
    /// `origin`), `words` its name as typed, `to` where it is kept
    /// ([`SaveTo::id`]), `changed` what
    /// this version changes, `replace` (`on`, `off`).
    fn option(&mut self, name: &str, value: &str) -> bool {
        self.refused = None;
        // what was said goes with any change
        self.said = None;
        match name {
            "box" => self.active = usize::from(value == "origin"),
            "remove" => match value.split_once(':') {
                Some(("curves", i)) => match i.parse::<usize>() {
                    Ok(i) if i < self.curves.len() => {
                        self.curves.remove(i);
                    }
                    _ => return false,
                },
                _ if value.starts_with("origin") => {
                    self.origin = None;
                    self.active = 1;
                }
                _ => return false,
            },
            "words" => self.name = value.to_owned(),
            "changed" => self.changed = value.to_owned(),
            "to" => match SaveTo::of(value) {
                Some(to) => self.to = to,
                None => return false,
            },
            "replace" => self.replace = value == "on",
            _ => return false,
        }
        true
    }

    fn pane(&self) -> Option<Pane> {
        let origin = self.origin.map(|r| SketchItem::Point {
            geo: r.geo,
            pos: r.pos,
        });
        let name = self.name.trim();
        Some(Pane {
            title: words::SAVE_AS_TEMPLATE.text(),
            icon: "sketch-entity",
            editing: false,
            boxes: vec![
                PaneBox {
                    id: "curves",
                    title: words::CURVES,
                    items: self
                        .curves
                        .iter()
                        .map(|geo| SketchItem::Edge { geo: *geo })
                        .collect(),
                    picks: Picks::ENTITIES,
                    active: self.active == 0,
                    waiting: words::CLICK_THE_CURVES_IT_HOLDS.text(),
                    fallback: None,
                },
                PaneBox {
                    id: "origin",
                    title: words::ORIGIN,
                    items: origin.into_iter().collect(),
                    picks: Picks::POINT,
                    active: self.active == 1,
                    waiting: words::CLICK_THE_POINT_IT_IS_PLACED.text(),
                    fallback: None,
                },
            ],
            switches: vec![PaneSwitch {
                id: "replace",
                label: words::REPLACE_THE_CURVES_WITH_IT.text(),
                on: self.replace,
            }],
            text: Some(PaneText {
                id: "words",
                label: words::NAME.text(),
                value: self.name.clone(),
                waiting: words::NAME_IT.text(),
                why_not: None,
            }),
            changed: (self.to == SaveTo::Imbrex).then(|| PaneText {
                id: "changed",
                label: words::WHAT_CHANGED.text(),
                value: self.changed.clone(),
                waiting: words::WHAT_IS_NEW_IN_IT.text(),
                why_not: None,
            }),
            // the app draws the places it has, with their icons
            choices: vec![PaneChoice {
                id: "to",
                label: words::SAVE_TO.text(),
                value: self.to.id().into(),
                why_not: None,
            }],
            warning: self.said.clone(),
            list: None,
            groups: vec![],
            click: None,
            tab: None,
            note: match self.to {
                SaveTo::Part => Some(words::SAVED_WITH_THIS_PART.into()),
                SaveTo::Folder => (!name.is_empty()).then(|| {
                    words::name_cad_brand_in_your_templates(cad_brand::ENTITY_TEMPLATE_EXT, name)
                }),
                // which version it will be, the app says
                SaveTo::Imbrex => None,
            },
        })
    }

    fn fields_idle(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's refusal (a file of that name in the folder already) is
    /// said in the pane and ends the save, the picks kept, so OK asks again.
    #[test]
    fn the_apps_refusal_shows_in_the_pane_and_ends_the_save() {
        let mut t = SaveTemplateTool::new();
        t.curves = vec![GeoId(0)];
        t.origin = Some(GeoRef {
            geo: GeoId(0),
            pos: PointPos::Start,
        });
        t.name = "Bracket".into();
        assert!(t.finish().request.is_some());
        let why = cad_words::ui::app_state::file_is_in_your_templates_folder("Bracket.x");
        assert!(t.app_refused(why.clone()));
        assert!(!t.saving);
        assert_eq!(t.pane().and_then(|p| p.warning), Some(why.clone()));
        assert_eq!(t.output().hint, why);
        assert_eq!(t.curves, vec![GeoId(0)]);
        assert!(t.finish().request.is_some());
    }
}
