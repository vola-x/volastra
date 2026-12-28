//! What a merge's rows say: each feature on its line in the common version
//! and in both branches, a conflict's settings one by one, in the user's
//! words. GPUI-free: `pdm_merge_view` draws it, and `app_script`'s merge
//! answers a program with the same.

use crate::app_state::AppState;
use crate::pdm_compare::Described;
use crate::pdm_diff::{self, FeatureDesc};
use crate::pdm_merge::{Merging, taken};
use cad_core::algo::Declared;
use cad_core::ids::ObjectName;
use cad_core::units::{Quantity, Units};
use cad_protocol::merge::{Change, Conflict, Follows, Row, Side, Unit, UnitIs, Values, What};
use cad_protocol::sketch::ConstraintKind;
use cad_words::Shown;
use cad_words::ui::pdm_merge as words;
use pdm_protocol::VersionId;
use std::collections::HashMap;

/// One setting two branches differ in: as it was, and as each has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// The conflict's setting it is part of (its place among
    /// `Conflict::units`): what is selected with it. 0 where it is resolved as
    /// one.
    pub unit: usize,
    /// Its place among the feature's settings, as its panel lists them.
    place: usize,
    /// Empty where the row's own name says it.
    pub label: String,
    pub base: String,
    pub ours: String,
    pub theirs: String,
    /// Which of the two changed it.
    pub by_ours: bool,
    pub by_theirs: bool,
}

impl Setting {
    pub fn of(&self, side: Side) -> &str {
        match side {
            Side::Ours => &self.ours,
            Side::Theirs => &self.theirs,
        }
    }

    pub fn by(&self, side: Side) -> bool {
        match side {
            Side::Ours => self.by_ours,
            Side::Theirs => self.by_theirs,
        }
    }

    /// As it was and as `side` has it: "10 → 16 mm". Just what it is where it
    /// was nothing that can be said.
    pub fn was_to_now(&self, side: Side) -> String {
        let now = self.of(side);
        if self.base.is_empty() {
            return now.to_owned();
        }
        let (was, now) = share_unit(&self.base, now);
        words::was_to_now(&now, &was).to_string()
    }

    /// Both branches', where neither is selected: "60 or 86 mm".
    pub fn either(&self) -> String {
        let (a, b) = share_unit(&self.ours, &self.theirs);
        words::one_or_other(&a, &b).to_string()
    }
}

/// Two values in one unit said with it once, after the second: "10", "16 mm".
fn share_unit<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    let split = |s: &'a str| {
        let (n, unit) = s.rsplit_once(' ')?;
        let number = cad_words::kept_number(n).parse::<f64>();
        number.is_ok().then_some((n, unit))
    };
    match (split(a), split(b)) {
        (Some((n, x)), Some((_, y))) if x == y => (n, b),
        _ => (a, b),
    }
}

/// The rows as the tree lists them: a sketch after the feature that took it
/// in, not before it as it was made, and only where it has something of its
/// own to say. What the same branch added with its feature has not.
pub fn in_tree_order(rows: &[Row]) -> Vec<&Row> {
    let mut at: HashMap<&ObjectName, usize> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if let What::Feature { name, .. } = &r.what {
            at.insert(name, i);
        }
    }
    let taken_by = |r: &Row| match &r.what {
        What::Feature {
            under: Some(under), ..
        } => at.get(under).copied(),
        _ => None,
    };
    let mut taken: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut out: Vec<&Row> = vec![];
    let mut next: Vec<usize> = vec![];
    for (i, r) in rows.iter().enumerate() {
        match taken_by(r) {
            Some(by) => taken.entry(by).or_default().push(i),
            None => next.push(i),
        }
    }
    next.reverse();
    while let Some(i) = next.pop() {
        let r = &rows[i];
        let with_its_feature = taken_by(r).is_some_and(|by| {
            let by = &rows[by];
            r.from.is_none()
                || (r.change == Some(Change::Added)
                    && by.change == Some(Change::Added)
                    && by.from == r.from)
        });
        if !with_its_feature || r.conflict.is_some() || r.fails.is_some() {
            out.push(r);
        }
        // removed as they are listed, so none is listed twice
        next.extend(taken.remove(&i).unwrap_or_default().into_iter().rev());
    }
    out
}

/// The same in both branches: nothing to say of it but its name.
pub fn unchanged(r: &Row) -> bool {
    r.conflict.is_none()
        && r.fails.is_none()
        && r.change.is_none()
        && r.gone_in.is_none()
        && !r.dropped
        && !suppressed_by(r, Side::Ours)
        && !suppressed_by(r, Side::Theirs)
}

/// What the merge has of it is `side`'s: the one branch that changed it, or one
/// of the two where neither changed what the other did.
pub fn taken_from(r: &Row, side: Side) -> bool {
    let by = |u: &Unit| if side == Side::Ours { u.ours } else { u.theirs };
    r.from == Some(side)
        || suppressed_by(r, side)
        || (r.from.is_none() && r.change.is_some() && r.units.iter().any(by))
}

/// What each branch placed in a view of a drawing: both can be kept.
pub(crate) fn is_added(u: &Unit) -> bool {
    use cad_protocol::merge::DrawingField::Added;
    matches!(u.is, UnitIs::Drawing { field: Added, .. })
}

/// Both branches' are kept: nothing of the two to select.
pub(crate) fn both_added(c: &Conflict, s: &Setting) -> bool {
    let picks = match &c.answer {
        Some(cad_protocol::merge::Answer::Both(picks)) => picks,
        _ => return false,
    };
    (c.units.get(s.unit))
        .is_some_and(|u| u.ours && u.theirs && is_added(u) && !picks.contains_key(&u.key))
}

/// `side` suppressed the feature in the configuration showing, or put it back.
pub fn suppressed_by(r: &Row, side: Side) -> bool {
    r.suppressed.is_some_and(|s| s.of(side) != s.base)
}

/// A line of the list, in all three columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Listed<'a> {
    Row(&'a Row),
    /// Over an assembly's mates.
    Mates,
    /// Over what the configuration showing has of its own, by its name.
    In(&'a str),
    /// Over what else is no feature: variables, configurations, bodies.
    OtherChanges,
    /// Something the merged branch changed that the merge leaves out, as the
    /// file names it.
    NotMerged(&'a str),
}

/// The list as it shows.
pub fn listed(m: &Merging) -> Vec<Listed<'_>> {
    let mut out = vec![];
    // an assembly's mates under its components, as its tree has them
    let (mates, rest): (Vec<&Row>, Vec<&Row>) = (m.listed_here())
        .into_iter()
        .partition(|r| crate::pdm_merge_assembly::is_mate(r));
    let shows = |r: &&Row| !m.folded || !unchanged(r);
    out.extend(rest.into_iter().filter(shows).map(Listed::Row));
    let mut mates = mates.into_iter().filter(shows).peekable();
    if mates.peek().is_some() {
        out.push(Listed::Mates);
        out.extend(mates.map(Listed::Row));
    }
    if let Some(c) = m.configuration()
        && m.own().next().is_some()
    {
        out.push(Listed::In(&c.name));
        out.extend(m.own().map(Listed::Row));
    }
    if m.shared().next().is_some() || !m.not_merged.is_empty() {
        out.push(Listed::OtherChanges);
        out.extend(m.shared().map(Listed::Row));
        out.extend(m.not_merged.iter().map(|s| Listed::NotMerged(s)));
    }
    out
}

/// What a line of [`Listed::NotMerged`] is called, and its picture.
pub fn not_merged_said(name: &str) -> (cad_words::Msg, &'static str) {
    match name {
        "display_states" => (words::DISPLAY_STATES, "dock-states"),
        "groups" => (words::GROUPS, "group"),
        "folders" => (words::FOLDERS, "folder"),
        "section_views" => (words::SAVED_SECTIONS, "section-view"),
        "exploded_views" => (cad_words::ui::docks::EXPLODED_VIEWS, "exploded-view"),
        _ => (words::REFERENCE_IMAGES, "reference-image"),
    }
}

/// What a branch did to a feature where that is no setting's value.
pub fn did(r: &Row, c: Change) -> cad_words::Msg {
    match c {
        Change::Deleted => words::DELETED,
        Change::Used if matches!(r.what, What::Feature { .. }) => words::USED_BY_WHAT_IT_ADDED,
        Change::Used if matches!(r.what, What::Sheet { .. } | What::View { .. }) => {
            words::USED_BY_A_VIEW_IT_ADDED
        }
        Change::Used => words::USED_BY_A_MATE,
        Change::Moved => words::MOVED,
        Change::Added => words::NEW,
        Change::Changed => words::CHANGED,
    }
}

pub fn change_of(c: &Conflict, side: Side) -> Change {
    match side {
        Side::Ours => c.ours,
        Side::Theirs => c.theirs,
    }
}

impl AppState {
    /// A feature of a version, as Compare reads it.
    fn merge_described(&self, version: VersionId, name: &ObjectName) -> Option<&FeatureDesc> {
        match self.pdm.compared.versions.get(&version)? {
            Described::Read(d) => d.features.iter().find(|f| f.name == *name),
            _ => None,
        }
    }

    /// The feature row `r` is about in the common version and in each branch.
    fn merge_three(&self, m: &Merging, r: &Row) -> [Option<&FeatureDesc>; 3] {
        let What::Feature {
            name,
            in_base,
            in_theirs,
            ..
        } = &r.what
        else {
            return [None; 3];
        };
        [
            self.merge_described(m.base.0, in_base.as_ref().unwrap_or(name)),
            self.merge_described(m.ours.version, name),
            self.merge_described(m.theirs.version, in_theirs.as_ref().unwrap_or(name)),
        ]
    }

    /// The settings a conflict is about, each branch's beside the other's.
    /// None where it is about the feature as a whole (deleted, moved).
    pub(crate) fn merge_settings(&self, m: &Merging, r: &Row) -> Vec<Setting> {
        let Some(c) = &r.conflict else { return vec![] };
        if let Some(v) = &c.values {
            let said = |v: &Option<String>| self.merge_value(&r.what, v.as_deref());
            return vec![Setting {
                unit: 0,
                place: 0,
                label: self.merge_field(r),
                base: v.base.as_ref().map(|_| said(&v.base)).unwrap_or_default(),
                ours: said(&v.ours),
                theirs: said(&v.theirs),
                by_ours: true,
                by_theirs: true,
            }];
        }
        self.merge_units(m, r, &c.units)
    }

    /// What `list`, settings of `r`'s feature, are in each of the three.
    fn merge_units(&self, m: &Merging, r: &Row, list: &[Unit]) -> Vec<Setting> {
        let units = self.units_of_item(m.item);
        let three = self.merge_three(m, r);
        let changed = |on: bool| {
            if on {
                words::CHANGED
            } else {
                words::NOT_CHANGED
            }
            .text()
            .to_owned()
        };
        let mut out: Vec<Setting> = vec![];
        for (unit, u) in list.iter().enumerate() {
            let whole = |label: cad_words::Msg| Setting {
                unit,
                place: if matches!(u.is, UnitIs::Label | UnitIs::Suppressed) {
                    0
                } else {
                    usize::MAX
                },
                label: label.text().into(),
                base: String::new(),
                ours: changed(u.ours),
                theirs: changed(u.theirs),
                by_ours: u.ours,
                by_theirs: u.theirs,
            };
            match &u.is {
                UnitIs::Settings(keys) => {
                    let of_unit = |k: &str| {
                        keys.iter().any(|x| {
                            k == x
                                || k.strip_prefix(x.as_str())
                                    .is_some_and(|r| r.starts_with('.'))
                        })
                    };
                    let lines = match three {
                        [Some(b), Some(o), Some(t)] => {
                            settings_of([b, o, t], &r.follows, unit, of_unit)
                        }
                        _ => vec![],
                    };
                    if lines.is_empty() {
                        out.push(whole(words::SETTINGS));
                    } else {
                        out.extend(lines);
                    }
                }
                UnitIs::Label => {
                    let said = |d: Option<&FeatureDesc>| d.map(|d| d.label.clone());
                    out.push(Setting {
                        base: said(three[0]).unwrap_or_default(),
                        ours: said(three[1]).unwrap_or_default(),
                        theirs: said(three[2]).unwrap_or_default(),
                        ..whole(words::NAME)
                    });
                }
                UnitIs::Suppressed => {
                    let said = |d: Option<&FeatureDesc>| on_off(d.is_some_and(|d| d.suppressed));
                    out.push(Setting {
                        base: said(three[0]),
                        ours: said(three[1]),
                        theirs: said(three[2]),
                        ..whole(words::SUPPRESSED)
                    });
                }
                UnitIs::Dimension { kind, name, values } => {
                    let said = |v: &Option<String>| dimension_text(*kind, v.as_deref(), units);
                    out.push(Setting {
                        label: name.clone().unwrap_or_else(|| dimension_word(*kind)),
                        base: said(&values.base),
                        ours: said(&values.ours),
                        theirs: said(&values.theirs),
                        ..whole(words::DISTANCE)
                    });
                }
                UnitIs::Assembly { field, values } => {
                    use cad_protocol::merge::AssemblyField as F;
                    let said =
                        |v: &Option<String>| self.merge_assembly_value(*field, v.as_deref(), units);
                    let word = whole(crate::pdm_merge_assembly::field_word(*field));
                    let [base, ours, theirs] = [&values.base, &values.ours, &values.theirs];
                    // where it is, and another face of one component, are
                    // nothing to read: that it changed is
                    let same = |side: &Option<String>, by: bool| by && said(side) == said(base);
                    // a virtual part's versions are the assembly's, with no
                    // number of their own
                    let inside = *field == F::Version
                        && [base, ours, theirs]
                            .into_iter()
                            .flatten()
                            .all(|p| cad_core::assembly::kept_inside(std::path::Path::new(p)));
                    if inside {
                        out.push(whole(words::PART));
                    } else if *field == F::Position || same(ours, u.ours) || same(theirs, u.theirs)
                    {
                        out.push(word);
                    } else {
                        out.push(Setting {
                            base: said(base),
                            ours: said(ours),
                            theirs: said(theirs),
                            ..word
                        });
                    }
                }
                UnitIs::Argument {
                    name,
                    declared,
                    values,
                } => {
                    let said = |v: &Option<String>| {
                        let d = declared.as_ref();
                        crate::pdm_merge_assembly::argument_said(d, v.as_deref(), units)
                    };
                    let label = declared.as_ref().map(|d| d.label.clone());
                    out.push(Setting {
                        label: label.unwrap_or_else(|| Declared::label_of(name)),
                        base: said(&values.base),
                        ours: said(&values.ours),
                        theirs: said(&values.theirs),
                        ..whole(words::SETTINGS)
                    });
                }
                UnitIs::Drawing {
                    field,
                    name,
                    values,
                } => {
                    let as_named = (*field, name.as_deref());
                    let (label, said) = self.merge_drawing_setting(m, u, as_named, values);
                    let word = Setting {
                        label,
                        ..whole(words::SETTINGS)
                    };
                    // that it changed is all there is to read
                    let same = |[base, ours, theirs]: &[String; 3]| {
                        (u.ours && ours == base) || (u.theirs && theirs == base)
                    };
                    out.push(match said.filter(|s| !same(s)) {
                        Some([base, ours, theirs]) => Setting {
                            base,
                            ours,
                            theirs,
                            ..word
                        },
                        None => word,
                    });
                }
                UnitIs::Curves => out.push(whole(words::CURVES_AND_RELATIONS)),
                UnitIs::Moved => out.push(whole(words::CURVE_POSITIONS)),
                UnitIs::Placement => out.push(whole(words::SKETCH_PLANE)),
            }
        }
        out.sort_by_key(|s| s.place);
        out
    }

    /// What `side` changed of a feature the other left alone or deleted.
    pub(crate) fn merge_changed(&self, m: &Merging, r: &Row, side: Side) -> Vec<Setting> {
        let mut out = self.merge_changed_itself(m, r, side);
        if let Some(s) = r.suppressed.filter(|_| suppressed_by(r, side)) {
            let now = on_off(s.of(side));
            out.push(Setting {
                unit: 0,
                place: 0,
                label: words::SUPPRESSED.text().into(),
                base: on_off(s.base),
                ours: now.clone(),
                theirs: now,
                by_ours: side == Side::Ours,
                by_theirs: side == Side::Theirs,
            });
        }
        out
    }

    /// What both branches changed of it, no conflict: a setting of both once,
    /// what each added together.
    pub(crate) fn merge_changed_by_both(&self, m: &Merging, r: &Row) -> Vec<Setting> {
        let mut out = self.merge_changed(m, r, Side::Ours);
        for s in self.merge_changed(m, r, Side::Theirs) {
            let same = |x: &&mut Setting| x.unit == s.unit && x.label == s.label;
            match out.iter_mut().find(same) {
                Some(x) if r.units.get(s.unit).is_some_and(is_added) => {
                    x.ours = cad_words::and_list(&[&x.ours, &s.theirs]);
                }
                Some(_) => {}
                None => out.push(s),
            }
        }
        out
    }

    /// [`Self::merge_changed`] but for its being suppressed.
    fn merge_changed_itself(&self, m: &Merging, r: &Row, side: Side) -> Vec<Setting> {
        // one branch's alone: the other changed nothing of it
        if r.conflict.is_none() && !taken_from(r, side) {
            return vec![];
        }
        if !r.units.is_empty() {
            let mut out = self.merge_units(m, r, &r.units);
            out.retain(|s| s.by(side));
            // what the other did to the same setting is the other's to say
            for s in &mut out {
                (s.by_ours, s.by_theirs) = (side == Side::Ours, side == Side::Theirs);
            }
            return out;
        }
        let of_side = |label: String, was: Option<String>, now: Option<String>| {
            let none = || words::NONE.text().to_owned();
            let (base, now) = (was.unwrap_or_else(none), now.unwrap_or_else(none));
            Setting {
                unit: 0,
                place: 0,
                label,
                ours: now.clone(),
                theirs: now,
                base,
                by_ours: side == Side::Ours,
                by_theirs: side == Side::Theirs,
            }
        };
        if let Some(v) = &r.values {
            let now = if side == Side::Ours {
                &v.ours
            } else {
                &v.theirs
            };
            let said = |v: &Option<String>| self.merge_value(&r.what, v.as_deref());
            // what differs may be in what its text leaves out
            return (said(&v.base) != said(now))
                .then(|| of_side(self.merge_field(r), Some(said(&v.base)), Some(said(now))))
                .into_iter()
                .collect();
        }
        let [base, ours, theirs] = self.merge_three(m, r);
        let now = if side == Side::Ours { ours } else { theirs };
        let (Some(a), Some(b)) = (base, now) else {
            return vec![];
        };
        let mut out = vec![];
        if a.label != b.label {
            out.push(of_side(
                words::NAME.text().into(),
                Some(a.label.clone()),
                Some(b.label.clone()),
            ));
        }
        if a.suppressed != b.suppressed {
            out.push(of_side(
                words::SUPPRESSED.text().into(),
                Some(on_off(a.suppressed)),
                Some(on_off(b.suppressed)),
            ));
        }
        out.extend(
            settings_of([a, b, b], &[], 0, |_| true)
                .into_iter()
                .map(|s| of_side(s.label, Some(s.base), Some(s.ours))),
        );
        if let Some(sk) = pdm_diff::pair(a, b, None).sketch {
            out.extend(
                sk.dimensions
                    .iter()
                    .filter(|d| d.differs)
                    .map(|d| of_side(d.label.clone(), d.before.clone(), d.after.clone())),
            );
            let (added, removed) = sk.curve_counts();
            if out.is_empty()
                && (added + removed > 0 || sk.relations.iter().any(|r| r.before != r.after))
            {
                out.push(Setting {
                    base: String::new(),
                    ..of_side(
                        words::CURVES_AND_RELATIONS.text().into(),
                        None,
                        Some(words::CHANGED.text().into()),
                    )
                });
            }
        }
        out
    }

    /// What the merged column says of a conflict's setting: as the branch
    /// selected has it, else both.
    pub(crate) fn merge_now(c: &Conflict, s: &Setting) -> String {
        match taken(c).get(s.unit).copied().flatten() {
            Some(side) => s.of(side).to_owned(),
            None if both_added(c, s) => cad_words::and_list(&[&s.ours, &s.theirs]),
            None => s.either(),
        }
    }

    /// What a value a row is about is called; nothing where the row's name
    /// says it.
    fn merge_field(&self, r: &Row) -> String {
        let field = match &r.what {
            What::Configuration { field, .. } | What::Body { field } => field.as_str(),
            _ => "",
        };
        match field {
            "name" | "label" => words::NAME,
            "suppressed" => words::SUPPRESSED,
            "material" => words::MATERIAL,
            "finish" => words::FINISH,
            "mass" => words::MASS,
            "part_number" => words::PART_NUMBER,
            "description" => words::DESCRIPTION,
            "role" => words::ROLE,
            "use" => words::CONFIGURATION,
            _ => return String::new(),
        }
        .text()
        .into()
    }

    /// A value as the user reads it: a material by its name.
    fn merge_value(&self, what: &What, v: Option<&str>) -> String {
        use cad_core::materials::LookKind;
        let field = match what {
            What::Configuration { field, .. } | What::Body { field } => field.as_str(),
            _ => "",
        };
        let Some(v) = v.filter(|v| !v.is_empty()) else {
            return if field == "use" {
                words::THE_PARTS_DEFAULT
            } else {
                words::NONE
            }
            .text()
            .into();
        };
        let kind = match field {
            "material" => LookKind::Material,
            "finish" => LookKind::Finish,
            _ if matches!(what, What::Variable) || field == "value" => return bare(v),
            _ => return v.to_owned(),
        };
        let lib = self
            .active()
            .map_or_else(|| (*self.library).clone(), |d| d.library().into_owned());
        lib.name_of(kind, v).unwrap_or(v).to_owned()
    }

    /// What a branch, or the common version, calls a row.
    pub(crate) fn merge_label_in(&self, r: &Row, which: crate::pdm_merge::Which) -> String {
        use crate::pdm_merge::Which;
        if let Some(l) = crate::pdm_merge_script::lines_in(&r.what, which) {
            return crate::pdm_merge_script::lines_said(l);
        }
        let own = r.called.as_ref().and_then(|v| match which {
            Which::Base => v.base.clone(),
            Which::Side(Side::Ours) => v.ours.clone(),
            Which::Side(Side::Theirs) => v.theirs.clone(),
        });
        own.unwrap_or_else(|| self.merge_label(r))
    }

    /// What a row is called.
    pub(crate) fn merge_label(&self, r: &Row) -> String {
        let assembly = self.merging().is_some_and(|m| m.assembly);
        let other = |name: &str| match name {
            "default_configuration" => words::DEFAULT_CONFIGURATION,
            "property_template" => words::PROPERTY_TEMPLATE,
            "sheet.bends" => words::BEND_RULE,
            "sheet.limits" => words::SHEET_LIMITS,
            _ if assembly => words::ASSEMBLY_SETTING,
            _ => words::PART_SETTING,
        };
        match &r.what {
            What::Order => words::TIMELINE_ORDER.text().into(),
            What::DrawingSettings => words::DRAWING_PROPERTIES.text().into(),
            What::DrawingRevisions => words::REVISIONS.text().into(),
            What::Other { name } if r.label.is_empty() => other(name).text().into(),
            What::Body { .. } if r.label.is_empty() => if assembly {
                words::THE_ASSEMBLY
            } else {
                words::THE_PART
            }
            .text()
            .into(),
            What::Lines { ours, .. } => crate::pdm_merge_script::lines_said(ours),
            What::Component { instance, .. } => format!("{}<{instance}>", r.label),
            _ => r.label.clone(),
        }
    }
}

/// Each setting `wanted` that either branch has other than the common version,
/// in the order the panel shows them.
fn settings_of(
    [base, ours, theirs]: [&FeatureDesc; 3],
    follows: &[Follows],
    unit: usize,
    wanted: impl Fn(&str) -> bool,
) -> Vec<Setting> {
    // one that follows a variable is its expression: the number beside it is
    // what that came to in the configuration its file was saved in
    let typed = |of: fn(&Values) -> &Option<String>, k: &str| {
        follows
            .iter()
            .find(|f| f.setting == k)
            .and_then(|f| of(&f.values).clone())
    };
    type Of<'a> = (&'a FeatureDesc, fn(&Values) -> &Option<String>);
    let (base, ours, theirs): (Of, Of, Of) = (
        (base, |v| &v.base),
        (ours, |v| &v.ours),
        (theirs, |v| &v.theirs),
    );
    // the one that has the most says their order: a setting hidden while its
    // switch is off is in its place there
    let mut all = [ours.0, theirs.0, base.0];
    all.sort_by_key(|d| std::cmp::Reverse(d.settings.len()));
    let mut keys: Vec<(&str, &str)> = vec![];
    for s in all.into_iter().flat_map(|d| &d.settings) {
        if !keys.iter().any(|(k, _)| *k == s.key) {
            keys.push((&s.key, &s.label));
        }
    }
    let raw = |(d, of): Of, k: &str| {
        if let Some(text) = typed(of, k) {
            return Some(serde_json::Value::String(text));
        }
        // a switch not saved is off
        let v = d
            .settings
            .iter()
            .find(|s| s.key == k)
            .map(|s| s.raw.clone());
        v.filter(|v| *v != false)
    };
    let switch = |k: &str| {
        [base.0, ours.0, theirs.0]
            .into_iter()
            .any(|d| d.settings.iter().any(|s| s.key == k && s.raw.is_boolean()))
    };
    let said = |(d, of): Of, k: &str| {
        typed(of, k).map(|e| bare(&e)).unwrap_or_else(|| {
            match d.settings.iter().find(|s| s.key == k) {
                Some(s) => s.value.clone(),
                None if switch(k) => on_off(false),
                None => words::NONE.text().to_owned(),
            }
        })
    };
    keys.into_iter()
        .enumerate()
        .filter(|(_, (k, _))| wanted(k))
        .filter_map(|(place, (k, label))| {
            let was = raw(base, k);
            let (by_ours, by_theirs) = (raw(ours, k) != was, raw(theirs, k) != was);
            (by_ours || by_theirs).then(|| Setting {
                unit,
                place: place + 1,
                label: label.to_owned(),
                base: said(base, k),
                ours: said(ours, k),
                theirs: said(theirs, k),
                by_ours,
                by_theirs,
            })
        })
        .collect()
}

/// An expression as the app writes one: without what it was typed after.
pub(crate) fn bare(expression: &str) -> String {
    let e = expression.trim();
    Shown::new(e.strip_prefix('=').unwrap_or(e).trim_start()).to_string()
}

pub(crate) fn on_off(on: bool) -> String {
    if on { words::ON } else { words::OFF }.text().into()
}

fn dimension_word(kind: ConstraintKind) -> String {
    match kind {
        ConstraintKind::Radius => words::RADIUS,
        ConstraintKind::Diameter => words::DIAMETER,
        ConstraintKind::Angle => words::ANGLE,
        _ => words::DISTANCE,
    }
    .text()
    .into()
}

/// A dimension's value as set: a number in the user's units, an expression
/// as typed.
fn dimension_text(kind: ConstraintKind, v: Option<&str>, units: Units) -> String {
    let Some(v) = v else {
        return words::NONE.text().into();
    };
    let q = match kind {
        ConstraintKind::Angle => Quantity::Angle,
        _ => Quantity::Length,
    };
    match v.parse::<f64>() {
        Ok(x) => units.show(x, q).to_string(),
        Err(_) => bare(v),
    }
}
