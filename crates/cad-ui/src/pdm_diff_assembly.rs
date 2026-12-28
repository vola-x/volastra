//! What a version of an assembly holds, to compare with another: its
//! components, its component patterns and its mates as `pdm_diff` describes
//! a part's features, so one diff and one page serve both. What moves or
//! renumbers by itself is no change: where a mated component sits, a face's
//! number in a part that changed, a pattern's copies. No GPUI.

use crate::pdm_diff::{Description, FeatureDesc, Is, Setting, point_text, round_all};
use crate::pdm_merge_assembly::field_word;
use crate::pdm_merge_rows::on_off;
use cad_core::algo::Declared;
use cad_core::assembly::{
    Assembly, Component, ComponentPattern, Mate, MateAlign, MateKind, MateRef, MeshLevel,
    PatternHow, ROW,
};
use cad_core::ids::ObjectName;
use cad_core::units::{Quantity, Units};
use cad_protocol::merge::AssemblyField as F;
use cad_words::ui::pdm_diff as words;
use cad_words::ui::pdm_merge as merge_words;
use pdm_protocol::{ItemId, VersionId};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Which version of each item an assembly used, and what it is called
/// ("v3 · B"): its file cannot say, naming a part by where it lies here.
#[derive(Clone, Debug, Default)]
pub struct Used {
    /// The folder the items lie in on this computer.
    pub root: PathBuf,
    pub versions: HashMap<ItemId, (VersionId, String)>,
}

impl Used {
    /// The version of the part at `path`: what tells it from another, and its
    /// name. One kept in the assembly's own file has no version: what its file
    /// holds tells it.
    fn of(&self, path: &Path) -> Option<(Value, String)> {
        if cad_core::assembly::kept_inside(path) {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            std::fs::read(path).ok()?.hash(&mut h);
            let name = cad_words::ui::virtual_docs::VIRTUAL.text().to_owned();
            return Some((json!(["inside", h.finish()]), name));
        }
        let link = crate::pdm_docs::link_of(&self.root, path)?;
        let (v, name) = self.versions.get(&link.item)?;
        Some((json!(v), name.clone()))
    }
}

/// `a` described: its components in the tree's order, its patterns, its mates.
pub fn describe(a: &Assembly, units: Units, used: &Used) -> Description {
    let version_of: HashMap<&ObjectName, (Value, String)> = a
        .components
        .iter()
        .filter_map(|c| Some((&c.name, used.of(c.part.path.as_deref()?)?)))
        .collect();
    let d = Describing {
        a,
        units,
        version_of,
    };
    let mut features: Vec<FeatureDesc> = a
        .components
        .iter()
        // a pattern's copies are its Instances
        .filter(|c| c.pattern.is_none())
        .map(|c| d.component(c))
        .collect();
    features.extend(a.patterns.iter().map(|p| d.pattern(p)));
    features.extend(a.mates.iter().map(|m| d.mate(m)));
    Description {
        features,
        bodies: vec![],
        variables: crate::pdm_diff::variables(&a.variables, units),
    }
}

struct Describing<'a> {
    a: &'a Assembly,
    units: Units,
    version_of: HashMap<&'a ObjectName, (Value, String)>,
}

fn setting(field: F, value: String, raw: Value) -> Setting {
    Setting {
        key: json!(field).as_str().unwrap_or_default().to_owned(),
        label: field_word(field).text().to_owned(),
        value,
        raw,
        element: None,
    }
}

fn switch(field: F, on: bool) -> Setting {
    setting(field, on_off(on), json!(on))
}

impl Describing<'_> {
    fn component(&self, c: &Component) -> FeatureDesc {
        let part = self.a.parts.get(&c.part.key());
        let mut settings = vec![setting(
            F::Part,
            c.part.label.clone(),
            json!(c.part.uid.as_ref().unwrap_or(&c.part.label)),
        )];
        if let Some((raw, name)) = self.version_of.get(&c.name) {
            settings.push(setting(F::Version, name.clone(), raw.clone()));
        }
        if let Some(b) = &c.body {
            settings.push(setting(F::Body, b.0.clone(), json!(b)));
        }
        if let Some(p) = part.filter(|p| !p.configurations.is_empty()) {
            let name = c
                .part
                .configuration
                .and_then(|id| p.configurations.iter().find(|x| x.id == id))
                .map_or_else(
                    || merge_words::THE_PARTS_DEFAULT.text().to_owned(),
                    |x| x.name.clone(),
                );
            settings.push(setting(F::Configuration, name, json!(c.part.configuration)));
        }
        settings.extend(self.arguments(c));
        settings.push(switch(F::Fixed, c.fixed));
        if c.sub.is_some() {
            settings.push(switch(F::Flexible, c.part.flexible.is_some()));
        }
        // where the mates put it is theirs, and moves as its part does
        let mated = |m: &&Mate| m.first.component == c.name || m.second.component == c.name;
        if c.fixed || !self.a.mates.iter().any(|m| mated(&m)) {
            let at = round_all(&c.placement.translation);
            let turn = c.placement.rotation.map(|x| (x * 1e6).round() / 1e6);
            settings.push(setting(
                F::Position,
                point_text(&at, Quantity::Length, self.units),
                json!([at, turn]),
            ));
        }
        if c.mesh != MeshLevel::Normal {
            let name = merge_words::FAST.text().to_owned();
            settings.push(setting(F::MeshQuality, name, json!(c.mesh)));
        }
        FeatureDesc {
            name: c.name.clone(),
            label: c.display_name(),
            kind: Is::Component {
                assembly: c.sub.is_some(),
                algorithmic: part.is_some_and(|p| p.algo.is_some()),
            },
            suppressed: c.suppressed || c.left_out,
            parent: None,
            settings,
            sketch: None,
        }
    }

    /// Each argument of an algorithmic part's use, as its popover lists them.
    fn arguments(&self, c: &Component) -> Vec<Setting> {
        let row = |name: &str, label: String, value: String, raw: &Value| Setting {
            key: format!("argument.{name}"),
            label,
            value,
            raw: raw.clone(),
            element: None,
        };
        match self
            .a
            .parts
            .get(&c.part.key())
            .and_then(|p| p.algo.as_ref())
        {
            Some(set) => set
                .declared
                .iter()
                .filter_map(|d| {
                    let v = set.values.get(&d.name)?;
                    let said = crate::app_algo_args::shown(d, v, self.units);
                    Some(row(&d.name, d.label.clone(), said, v))
                })
                .collect(),
            // its script not read: what this use sets
            None => c
                .part
                .arguments
                .iter()
                .map(|(name, v)| {
                    let said = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                    row(name, Declared::label_of(name), said, v)
                })
                .collect(),
        }
    }

    /// What a mate's side or a pattern's direction is, in words ("a face of
    /// Enclosure<1>").
    fn side(&self, field: F, r: &MateRef) -> Setting {
        let of = self
            .a
            .components
            .iter()
            .find(|c| c.name == r.component)
            .map(Component::display_name);
        let noun = crate::pdm_diff::element_noun(&r.element.0).map(|n| n.0);
        let one = r.datum.map(|d| d.shown_name()).or(noun.map(str::to_owned));
        let said = match (one, of) {
            (Some(one), Some(of)) => words::one_of_of(&of, &one).to_string(),
            (Some(one), None) => one,
            (None, Some(of)) => of,
            (None, None) => merge_words::THE_ASSEMBLYS_OWN.text().to_owned(),
        };
        let mut s = setting(field, said, json!([r.component, r.datum, noun]));
        s.element = self
            .version_of
            .get(&r.component)
            .map(|(v, _)| (json!([v, self.use_of(&r.component)]), r.element.0.clone()));
        s
    }

    /// Which of its part's shapes `component` is: its faces are numbered alike
    /// in two versions where this and the part's version are the same.
    fn use_of(&self, component: &ObjectName) -> Value {
        let c = self.a.components.iter().find(|c| &c.name == component);
        json!(c.map(|c| (&c.part.configuration, &c.part.arguments)))
    }

    fn pattern(&self, p: &ComponentPattern) -> FeatureDesc {
        let names: Vec<String> = p
            .seeds
            .iter()
            .filter_map(|s| self.a.components.iter().find(|c| &c.name == s))
            .map(Component::display_name)
            .collect();
        let mut settings = vec![
            setting(
                F::Components,
                names.join(cad_words::app::LIST_SEPARATOR.text()),
                json!(p.seeds),
            ),
            self.side(F::Direction, &p.along),
        ];
        let length = |x: f64| self.units.show(x, Quantity::Length);
        match p.how {
            PatternHow::Linear {
                spacing,
                count,
                rows,
            } => {
                settings.push(setting(
                    F::Spacing,
                    length(spacing).to_string(),
                    json!(spacing),
                ));
                settings.push(setting(F::Instances, count.to_string(), json!(count)));
                settings.push(switch(F::Flip, p.flip));
                if let Some(rows) = rows {
                    settings.extend(p.across.as_ref().map(|r| self.side(F::Direction2, r)));
                    settings.push(setting(
                        F::Rows,
                        format!("{} × {}", rows.count, length(rows.spacing)),
                        json!(rows),
                    ));
                    settings.push(switch(F::Flip2, p.flip_across));
                }
            }
            PatternHow::Circular {
                angle,
                count,
                equal,
            } => {
                let said = self.units.show(angle, Quantity::Angle);
                settings.push(setting(F::Angle, said.to_string(), json!(angle)));
                settings.push(setting(F::Instances, count.to_string(), json!(count)));
                settings.push(switch(F::EqualSpacing, equal));
                settings.push(switch(F::Flip, p.flip));
            }
        }
        if !p.skip.is_empty() {
            let mut skip = p.skip.clone();
            skip.sort_unstable();
            let said: Vec<String> = skip.iter().map(skipped).collect();
            settings.push(setting(
                F::Skipped,
                said.join(cad_words::app::LIST_SEPARATOR.text()),
                json!(skip),
            ));
        }
        FeatureDesc {
            name: p.name.clone(),
            label: p.label.clone(),
            kind: Is::Pattern {
                circular: matches!(p.how, PatternHow::Circular { .. }),
            },
            suppressed: false,
            parent: None,
            settings,
            sketch: None,
        }
    }

    fn mate(&self, m: &Mate) -> FeatureDesc {
        let align = match m.align {
            MateAlign::Aligned => merge_words::ALIGNED,
            MateAlign::AntiAligned => merge_words::ANTI_ALIGNED,
        };
        let mut settings = vec![
            setting(F::Mate, m.kind.shown().to_owned(), json!(m.kind)),
            self.side(F::First, &m.first),
            self.side(F::Second, &m.second),
            setting(F::Alignment, align.text().to_owned(), json!(m.align)),
        ];
        // with limits, the value is only where the component happens to be
        if let Some(l) = &m.limits {
            let field = match m.kind {
                MateKind::Angle => F::AngleLimits,
                _ => F::DistanceLimits,
            };
            let said = crate::assembly_edit::limits_text(m, self.units);
            settings.push(setting(
                field,
                said.map(|t| t.to_string()).unwrap_or_default(),
                json!([l.least, l.most]),
            ));
        } else if let Some(v) = m.value {
            let (field, q) = match m.kind {
                MateKind::Angle => (F::Angle, Quantity::Angle),
                _ => (F::Distance, Quantity::Length),
            };
            settings.push(setting(field, self.units.show(v, q).to_string(), json!(v)));
        }
        if m.flip {
            settings.push(switch(F::Flip, true));
        }
        if m.align_axes {
            settings.push(switch(F::AlignAxes, true));
        }
        // one of a suppressed component waits with it: that component's change
        let waits = self.a.components.iter().any(|c| {
            (c.suppressed || c.left_out)
                && [&m.first.component, &m.second.component].contains(&&c.name)
        });
        FeatureDesc {
            name: m.name.clone(),
            label: m.label.clone(),
            kind: Is::Mate(m.kind),
            suppressed: (m.suppressed || m.left_out) && !waits,
            parent: None,
            settings,
            sketch: None,
        }
    }
}

/// An instance a pattern skips, as its number: in a grid, along the first
/// direction, then its row's.
fn skipped(index: &u32) -> String {
    let (along, row) = (index % ROW + 1, index / ROW + 1);
    match row {
        1 => along.to_string(),
        _ => format!("{along} × {row}"),
    }
}

/// Which settings are compared only where both versions say them: a component
/// mated since has no place of its own any more, which is the mate's to say.
pub(crate) fn in_both(key: &str) -> bool {
    json!(F::Position).as_str() == Some(key)
}

/// What the newer side says where it reads as the older did and is not: a
/// component turned where it was, a virtual part changed.
pub(crate) fn changed_alike(key: &str, value: &str) -> Option<String> {
    let is = |f: F| json!(f).as_str() == Some(key);
    if is(F::Position) {
        return Some(words::position_turned(&value).to_string());
    }
    is(F::Version).then(|| words::version_changed(&value).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::assembly::{InnerComponent, PartLink, Placement};
    use glam::DVec3;

    /// A sub-assembly made flexible is a change by its name; where its parts
    /// are is none, as for any part its mates place.
    #[test]
    fn a_flexible_sub_assembly_is_a_change_and_where_its_parts_are_is_not() {
        let with = |flexible: bool, at: f64| {
            let mut c = Component {
                name: "Case".into(),
                label: "Case".into(),
                instance: 1,
                fixed: true,
                ..Component::default()
            };
            c.part.flexible = flexible.then(|| "Case".into());
            c.sub = Some(vec![InnerComponent {
                name: "Lid".into(),
                label: "Lid".into(),
                instance: 1,
                part: PartLink::default(),
                placement: Placement::translated(DVec3::Z * at),
                bodies: 1,
                sub: None,
                own_bodies: vec![],
                visible: true,
                hidden: vec![],
                suppressed: false,
                seed: None,
            }]);
            let a = Assembly {
                components: vec![c],
                ..Assembly::default()
            };
            describe(&a, Units::default(), &Used::default())
        };
        let differ = |a: &Description, b: &Description| -> Vec<String> {
            let pairs = a.features[0].settings.iter().zip(&b.features[0].settings);
            pairs
                .filter(|(a, b)| a.raw != b.raw)
                .map(|(a, b)| format!("{}: {} to {}", a.label, a.value, b.value))
                .collect()
        };
        let rigid = with(false, 0.0);
        assert_eq!(differ(&rigid, &with(true, 5.0)), ["Flexible: Off to On"]);
        assert!(differ(&with(true, 0.0), &with(true, 5.0)).is_empty());
    }
}
