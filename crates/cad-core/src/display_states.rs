//! Display states: named sets of which bodies show and
//! the finish each has, saved with a part.
//!
//! A part keeps one flat list, never empty, starting with "Default". One
//! state is the default (★): thumbnails are drawn from it, and a new use of
//! the part in an assembly or a drawing shows it. A state holds a body's
//! finish only, never its material: the material stays the body's own.
//!
//! Which state shows, and what Hide and Show change on top of it, is the
//! app's and display-only. Update writes what
//! shows into the state, and Revert puts the state back. A change to the
//! list or to a state is a change to the part: a new state, Update, a
//! rename, a duplicate, a delete, the default moved, a finish set.
//!
//! Bodies are named by their lasting id (`Body::id`), so a state keeps
//! holding them as the features above change them. Other documents (an
//! assembly's component, a drawing's view) refer to a state by its
//! [`StateId`], which a rename keeps. Ids are never given twice, so a
//! reference to a deleted state never lands on a new one: it falls back to
//! the default ([`DisplayStates::resolve`]).
//!
//! An assembly keeps a list of the same kind, its states
//! naming components where a part's name bodies: `hidden` the components
//! hidden whole, `finishes` a finish set over a component's part's. Two
//! more are an assembly's alone: which of its part's states each component
//! shows (`shows`; none, the part's default), and what inside a component
//! is hidden beyond what that state hides (`inside`). What shows of a
//! component now is the engine's (`Component::visible`, `hidden`); the
//! app compares it with the state showing as a part's Hide and Show are
//! ([`DisplayState::component_changes`]). What the part's state hides is
//! the part's: the app applies it as it draws the component, so an edit of
//! the part's state shows in every assembly using it at once.

use crate::assembly::HiddenItem;
use crate::ids::ObjectName;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A state's lasting number within its model.
pub type StateId = u32;

/// The state every model starts with.
pub const DEFAULT_NAME: &str = "Default";

/// What a model's states refuse, worded for the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateError {
    NoName,
    Taken(String),
    DefaultStays,
    Missing,
}

impl StateError {
    /// Its words, in the language showing wherever they are drawn.
    pub fn text(&self) -> cad_words::Text {
        match self {
            StateError::NoName => {
                (cad_words::core::display_states::A_DISPLAY_STATE_NEEDS_A_NAME).into()
            }
            StateError::Taken(v0) => {
                cad_words::core::display_states::there_is_already_a_display_state(v0)
            }
            StateError::DefaultStays => {
                (cad_words::core::display_states::THE_DEFAULT_STAYS_MAKE_ANOTHER_THE).into()
            }
            StateError::Missing => (cad_words::core::display_states::NO_SUCH_DISPLAY_STATE).into(),
        }
    }
}

impl std::fmt::Display for StateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text().render())
    }
}

impl std::error::Error for StateError {}

/// One display state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DisplayState {
    pub id: StateId,
    pub name: String,
    /// The bodies hidden in it, by lasting id.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden: BTreeSet<ObjectName>,
    /// The finishes set in it, by body: `None` is Raw. A body without an
    /// entry shows its own finish (`Body::finish`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub finishes: BTreeMap<ObjectName, Option<String>>,
    /// The part's finish in it: what a body shows with no
    /// finish of its own here or as its own, Raw included (Raw takes off
    /// the finish at its level only). None: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_finish: Option<String>,
    /// Faces with a finish of their own in it, over their body's, each by its lasting id; Raw on a face is no entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<FaceFinish>,
    /// An assembly's: per component, finishes set on bodies of its part in
    /// this assembly, by the body's lasting id, over the
    /// component's; `None` is Raw, which takes off this level only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub body_finishes: BTreeMap<ObjectName, BTreeMap<ObjectName, Option<String>>>,
    /// An assembly's: per component, which of its part's states it shows;
    /// a component without one shows its part's default.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shows: BTreeMap<ObjectName, StateId>,
    /// An assembly's: per component, what inside it is hidden beyond what
    /// its part's state hides (a body, or a sub-assembly's component).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inside: BTreeMap<ObjectName, BTreeSet<HiddenItem>>,
}

/// A face's finish in a display state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaceFinish {
    /// The face's lasting id, as `drawing.reference.resolve` takes it
    /// (`id:<hex>`): found again after every change to the part, both
    /// pieces of a face split in two keeping the finish.
    pub face: String,
    /// The body (lasting id) the face was on when given it: where the
    /// Outliner lists it, a lost one too.
    pub body: ObjectName,
    pub finish: String,
}

impl DisplayState {
    /// The finish `body` shows in this state: the one set here, else
    /// `own`, the body's.
    pub fn finish_of<'a>(&'a self, body: &ObjectName, own: Option<&'a str>) -> Option<&'a str> {
        let body = match self.finishes.get(body) {
            Some(set) => set.as_deref(),
            None => own,
        };
        // none at the body's level, Raw too: the part's
        body.or(self.part_finish.as_deref())
    }

    /// The finish part body `b` shows in this state, `bodies` the part's: as
    /// [`DisplayState::finish_of`], but a body made from another
    /// (`Body::from`: a piece taken off it, a copy, a Mirror image) shows what
    /// this state sets of that one until it sets its own, through pieces of
    /// copies of pieces: a red body cut in
    /// three stays red, a red wing mirrored is two red wings.
    pub fn finish_of_body<'a>(
        &'a self,
        b: &'a crate::document::Body,
        bodies: &'a [crate::document::Body],
    ) -> Option<&'a str> {
        self.finish_following(&b.id, b.finish.as_deref(), |id| {
            // its own first, without a search
            if id == &b.id {
                return b.from.as_ref();
            }
            bodies.iter().find(|x| &x.id == id)?.from.as_ref()
        })
    }

    /// The finish body `id` shows in this state, `own` its own, as
    /// [`DisplayState::finish_of_body`] does, `from` saying what each body
    /// was made from: for a part's bodies and an assembly's view of them
    /// alike.
    pub fn finish_following<'a>(
        &'a self,
        id: &'a ObjectName,
        own: Option<&'a str>,
        from: impl Fn(&ObjectName) -> Option<&'a ObjectName>,
    ) -> Option<&'a str> {
        // none at the body's level, Raw too: the part's
        self.body_finish_following(id, own, from)
            .or(self.part_finish.as_deref())
    }

    /// [`DisplayState::finish_following`] at the body's level alone: what
    /// it is given here or as its own (Raw: none), never the part's.
    pub fn body_finish_following<'a>(
        &'a self,
        id: &'a ObjectName,
        own: Option<&'a str>,
        from: impl Fn(&ObjectName) -> Option<&'a ObjectName>,
    ) -> Option<&'a str> {
        let mut at = id;
        let mut body = own;
        // a piece of a copy of a piece of ...: a few deep at most, never round
        for _ in 0..16 {
            if let Some(set) = self.finishes.get(at) {
                body = set.as_deref();
                break;
            }
            match from(at) {
                Some(next) if next != at => at = next,
                _ => break,
            }
        }
        body
    }

    /// An assembly's: the finish set here over all of component `c`. A
    /// pattern's copy (`seed`, what it is a copy of) has its seed's until
    /// given its own, as a part's copied body does
    /// ([`DisplayState::body_finish_following`]).
    pub fn finish_over(
        &self,
        c: &ObjectName,
        seed: Option<&ObjectName>,
    ) -> Option<&Option<String>> {
        self.finishes.get(c).or_else(|| self.finishes.get(seed?))
    }

    /// An assembly's: the finishes set here on bodies of component `c`'s
    /// part, a pattern's copy given no finish at all having its seed's.
    pub fn body_finishes_over(
        &self,
        c: &ObjectName,
        seed: Option<&ObjectName>,
    ) -> Option<&BTreeMap<ObjectName, Option<String>>> {
        let own = self.finishes.contains_key(c);
        let seed = seed.filter(|_| !own);
        self.body_finishes
            .get(c)
            .or_else(|| self.body_finishes.get(seed?))
    }

    /// The finish set on the face of lasting id `face` here, if any.
    pub fn face_finish(&self, face: &str) -> Option<&str> {
        self.faces
            .iter()
            .find(|f| f.face == face)
            .map(|f| f.finish.as_str())
    }

    /// How many of `bodies` show otherwise than here, given what is hidden
    /// now (`hidden_now`): the "1 change" of the state showing.
    pub fn changes<'a>(
        &self,
        hidden_now: &BTreeSet<ObjectName>,
        bodies: impl IntoIterator<Item = &'a ObjectName>,
    ) -> usize {
        bodies
            .into_iter()
            .filter(|b| self.hidden.contains(*b) != hidden_now.contains(*b))
            .count()
    }

    /// An assembly's: what component `c` shows in this state: whether it
    /// shows, and what inside it is hidden in this use (what its part's
    /// state hides is the part's, applied as the app draws it).
    pub fn component_shows(&self, c: &ObjectName) -> (bool, BTreeSet<HiddenItem>) {
        (
            !self.hidden.contains(c),
            self.inside.get(c).cloned().unwrap_or_default(),
        )
    }

    /// An assembly's: how many things of component `c` show otherwise than
    /// here, it showing now or not (`visible_now`) and `hidden_now` inside
    /// it: Hide and Show held on top of the state.
    pub fn component_changes(
        &self,
        c: &ObjectName,
        visible_now: bool,
        hidden_now: &[HiddenItem],
    ) -> usize {
        let (visible, inside) = self.component_shows(c);
        let now: BTreeSet<&HiddenItem> = hidden_now.iter().collect();
        usize::from(visible != visible_now)
            + inside.iter().filter(|i| !now.contains(i)).count()
            + now.iter().filter(|i| !inside.contains(*i)).count()
    }

    /// An assembly's Update of component `c`: what shows of it now goes in.
    pub fn update_component(
        &mut self,
        c: &ObjectName,
        visible_now: bool,
        hidden_now: &[HiddenItem],
    ) {
        if visible_now {
            self.hidden.remove(c);
        } else {
            self.hidden.insert(c.clone());
        }
        if hidden_now.is_empty() {
            self.inside.remove(c);
        } else {
            self.inside
                .insert(c.clone(), hidden_now.iter().cloned().collect());
        }
    }

    /// An assembly's: what this state holds of component `c` dropped (it
    /// was deleted), so a component made later of that name starts clean.
    pub fn forget_component(&mut self, c: &ObjectName) {
        self.hidden.remove(c);
        self.finishes.remove(c);
        self.shows.remove(c);
        self.inside.remove(c);
    }
}

/// Body `b` of a component's part, as what inside it is hidden.
pub fn body_item(b: &ObjectName) -> HiddenItem {
    HiddenItem {
        path: vec![],
        body: Some(b.clone()),
    }
}

/// A model's display states.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisplayStates {
    /// In the order the list shows them.
    pub states: Vec<DisplayState>,
    pub default: StateId,
    /// The id the next state gets.
    pub next: StateId,
}

impl Default for DisplayStates {
    fn default() -> Self {
        DisplayStates::new(BTreeSet::new())
    }
}

impl DisplayStates {
    /// A model's list as it starts: Default alone, hiding `hidden` (what a
    /// file from before display states hid, so it opens as it was).
    pub fn new(hidden: BTreeSet<ObjectName>) -> Self {
        DisplayStates {
            states: vec![DisplayState {
                id: 1,
                name: DEFAULT_NAME.into(),
                hidden,
                ..Default::default()
            }],
            default: 1,
            next: 2,
        }
    }

    /// Makes a list read from a file whole: never empty, the default one of
    /// its states, `next` past every id, names given and each one once.
    pub fn tidy(mut self) -> Self {
        if self.states.is_empty() {
            return DisplayStates::new(BTreeSet::new());
        }
        let mut seen: Vec<String> = Vec::new();
        for s in &mut self.states {
            let mut name = s.name.trim().to_owned();
            if name.is_empty() {
                name = DEFAULT_NAME.into();
            }
            let base = name.clone();
            let mut n = 2;
            while seen.iter().any(|x| same(x, &name)) {
                name = format!("{base} {n}");
                n += 1;
            }
            seen.push(name.clone());
            s.name = name;
        }
        if self.state(self.default).is_none() {
            self.default = self.states[0].id;
        }
        let top = self.states.iter().map(|s| s.id).max().unwrap_or(0);
        self.next = self.next.max(top + 1);
        self
    }

    pub fn state(&self, id: StateId) -> Option<&DisplayState> {
        self.states.iter().find(|s| s.id == id)
    }

    fn state_mut(&mut self, id: StateId) -> Result<&mut DisplayState, StateError> {
        self.states
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(StateError::Missing)
    }

    /// The default state.
    pub fn default_state(&self) -> &DisplayState {
        self.resolve(self.default)
    }

    /// The state `id` is, or the default where it is gone (a reference
    /// kept elsewhere to a state since deleted).
    pub fn resolve(&self, id: StateId) -> &DisplayState {
        self.state(id)
            .or_else(|| self.state(self.default))
            .unwrap_or(&self.states[0])
    }

    pub fn is_default(&self, id: StateId) -> bool {
        self.default == id
    }

    /// Whether `name` is free for state `except` (or any, with `None`):
    /// names are one each, whatever their case.
    pub fn name_free(&self, name: &str, except: Option<StateId>) -> bool {
        !self
            .states
            .iter()
            .any(|s| Some(s.id) != except && same(&s.name, name))
    }

    /// The name a new state gets: Display State and the next number.
    pub fn next_name(&self) -> String {
        let mut n = self.states.len() + 1;
        loop {
            let name = format!("Display State{n}");
            if self.name_free(&name, None) {
                return name;
            }
            n += 1;
        }
    }

    /// `base` where it is free, else with the first number after it that is.
    fn free_name(&self, base: &str) -> String {
        if self.name_free(base, None) {
            return base.to_owned();
        }
        let mut n = 2;
        loop {
            let name = format!("{base} {n}");
            if self.name_free(&name, None) {
                return name;
            }
            n += 1;
        }
    }

    /// A new state, last in the list, holding what shows: `hidden` and the
    /// finishes set in the state it was made from.
    pub fn add(
        &mut self,
        name: &str,
        hidden: BTreeSet<ObjectName>,
        finishes: BTreeMap<ObjectName, Option<String>>,
    ) -> StateId {
        self.add_like(
            name,
            DisplayState {
                hidden,
                finishes,
                ..Default::default()
            },
        )
    }

    /// A new state, last in the list, holding what `like` does (its id and
    /// name aside): an assembly's New, its components' too.
    pub fn add_like(&mut self, name: &str, like: DisplayState) -> StateId {
        let id = self.next;
        self.next += 1;
        let name = self.free_name(name.trim());
        self.states.push(DisplayState { id, name, ..like });
        id
    }

    /// A copy of `id` straight after it, named after it.
    pub fn duplicate(&mut self, id: StateId) -> Result<StateId, StateError> {
        let from = self.state(id).ok_or(StateError::Missing)?.clone();
        let at = self.states.iter().position(|s| s.id == id).unwrap_or(0) + 1;
        let copy = self.next;
        self.next += 1;
        let name = self.free_name(&from.name);
        self.states.insert(
            at,
            DisplayState {
                id: copy,
                name,
                ..from
            },
        );
        Ok(copy)
    }

    pub fn rename(&mut self, id: StateId, name: &str) -> Result<(), StateError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StateError::NoName);
        }
        if !self.name_free(name, Some(id)) {
            return Err(StateError::Taken(name.to_owned()));
        }
        self.state_mut(id)?.name = name.to_owned();
        Ok(())
    }

    /// Deletes `id`, never the default (and so never the last): the state
    /// to show in its place, the one before it, else after.
    pub fn delete(&mut self, id: StateId) -> Result<StateId, StateError> {
        if self.is_default(id) {
            return Err(StateError::DefaultStays);
        }
        let at = self
            .states
            .iter()
            .position(|s| s.id == id)
            .ok_or(StateError::Missing)?;
        self.states.remove(at);
        Ok(self.states[at.saturating_sub(1).min(self.states.len() - 1)].id)
    }

    pub fn set_default(&mut self, id: StateId) -> Result<(), StateError> {
        self.state(id).ok_or(StateError::Missing)?;
        self.default = id;
        Ok(())
    }

    /// Update: what is hidden now goes into `id`. `bodies` are the part's,
    /// so what the state holds of bodies not in it now (made later in the
    /// timeline, rolled back, deleted) stays as it was.
    pub fn update<'a>(
        &mut self,
        id: StateId,
        hidden_now: &BTreeSet<ObjectName>,
        bodies: impl IntoIterator<Item = &'a ObjectName>,
    ) -> Result<(), StateError> {
        let s = self.state_mut(id)?;
        for b in bodies {
            if hidden_now.contains(b) {
                s.hidden.insert(b.clone());
            } else {
                s.hidden.remove(b);
            }
        }
        Ok(())
    }

    /// Sets `finish` (`None`, Raw) on `bodies` in state `id`.
    pub fn set_finish(
        &mut self,
        id: StateId,
        bodies: &[ObjectName],
        finish: Option<&str>,
    ) -> Result<(), StateError> {
        let s = self.state_mut(id)?;
        for b in bodies {
            s.finishes.insert(b.clone(), finish.map(str::to_owned));
        }
        Ok(())
    }

    /// Sets the part's finish in state `id` (`None`: none).
    pub fn set_part_finish(&mut self, id: StateId, finish: Option<&str>) -> Result<(), StateError> {
        self.state_mut(id)?.part_finish = finish.map(str::to_owned);
        Ok(())
    }

    /// Sets `finish` on faces in state `id`, each (lasting id, body); `None`
    /// (Raw) takes theirs off.
    pub fn set_face_finish(
        &mut self,
        id: StateId,
        faces: &[(String, ObjectName)],
        finish: Option<&str>,
    ) -> Result<(), StateError> {
        let s = self.state_mut(id)?;
        for (face, body) in faces {
            s.faces.retain(|f| &f.face != face);
            if let Some(finish) = finish {
                s.faces.push(FaceFinish {
                    face: face.clone(),
                    body: body.clone(),
                    finish: finish.to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Sets `finish` (`None`: Raw) on bodies of `component`'s part in state
    /// `id`, an assembly's.
    pub fn set_body_finish_in(
        &mut self,
        id: StateId,
        component: &ObjectName,
        bodies: &[ObjectName],
        finish: Option<&str>,
    ) -> Result<(), StateError> {
        let s = self.state_mut(id)?;
        let set = s.body_finishes.entry(component.clone()).or_default();
        for b in bodies {
            set.insert(b.clone(), finish.map(str::to_owned));
        }
        Ok(())
    }

    /// Whether any state sets finish `name`: it is in use, as a body's own
    /// finish is.
    pub fn uses_finish(&self, name: &str) -> bool {
        self.finishes_set().any(|f| f == name)
    }

    /// Every finish any state sets, at any level, repeats and all.
    pub fn finishes_set(&self) -> impl Iterator<Item = &str> {
        self.states.iter().flat_map(|s| {
            s.finishes
                .values()
                .flatten()
                .map(String::as_str)
                .chain(s.part_finish.as_deref())
                .chain(s.faces.iter().map(|f| f.finish.as_str()))
                .chain(
                    s.body_finishes
                        .values()
                        .flat_map(|m| m.values().flatten().map(String::as_str)),
                )
        })
    }

    /// A finish renamed in the part's own (`to`), or deleted (`None`: the
    /// bodies are Raw): every state setting it follows.
    pub fn rename_finish(&mut self, from: &str, to: Option<&str>) {
        for s in &mut self.states {
            for f in s.finishes.values_mut() {
                if f.as_deref() == Some(from) {
                    *f = to.map(str::to_owned);
                }
            }
            if s.part_finish.as_deref() == Some(from) {
                s.part_finish = to.map(str::to_owned);
            }
            for f in s.body_finishes.values_mut().flat_map(|m| m.values_mut()) {
                if f.as_deref() == Some(from) {
                    *f = to.map(str::to_owned);
                }
            }
            match to {
                Some(to) => s
                    .faces
                    .iter_mut()
                    .filter(|f| f.finish == from)
                    .for_each(|f| f.finish = to.to_owned()),
                None => s.faces.retain(|f| f.finish != from),
            }
        }
    }
}

/// Names compared as a user reads them: case aside.
fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> ObjectName {
        ObjectName::new(s)
    }

    fn set(xs: &[&str]) -> BTreeSet<ObjectName> {
        xs.iter().map(|x| n(x)).collect()
    }

    /// A piece shows what a state sets of the body it was taken off, and a
    /// copy what it sets of its original, through each other, until the
    /// state sets the piece's or the copy's own; with nothing set, its own.
    #[test]
    fn a_piece_and_a_copy_show_the_finish_set_of_what_they_came_from() {
        let body = |id: &str, from: Option<&str>| crate::document::Body {
            role: Default::default(),
            material: None,
            finish: Some("Own".into()),
            mass: None,
            name: id.into(),
            id: id.into(),
            label: id.into(),
            kind: crate::document::BodyKind::Surface,
            visible: true,
            sheet: None,
            from: from.map(n),
            made: None,
        };
        let bodies = vec![
            body("Wing", None),
            body("Image", Some("Wing")),
            body("Tip", Some("Image")),
            body("Copy", Some("Tip")),
            body("Gone", Some("Deleted")),
        ];
        let mut state = DisplayState {
            id: 1,
            name: "Default".into(),
            hidden: BTreeSet::new(),
            finishes: BTreeMap::from([(n("Wing"), Some("Red".into()))]),
            shows: BTreeMap::new(),
            inside: BTreeMap::new(),
            ..Default::default()
        };
        let shown =
            |s: &DisplayState, k: usize| s.finish_of_body(&bodies[k], &bodies).map(str::to_owned);
        for (k, body) in bodies.iter().enumerate().take(4) {
            assert_eq!(shown(&state, k).as_deref(), Some("Red"), "{}", body.id);
        }
        assert_eq!(
            shown(&state, 4).as_deref(),
            Some("Own"),
            "an original not here"
        );
        // set of the image itself: it and what came of it show that
        state.finishes.insert(n("Image"), Some("Blue".into()));
        assert_eq!(shown(&state, 0).as_deref(), Some("Red"));
        for (k, body) in bodies.iter().enumerate().take(4).skip(1) {
            assert_eq!(shown(&state, k).as_deref(), Some("Blue"), "{}", body.id);
        }
    }

    #[test]
    fn a_model_starts_with_default_alone_and_it_is_the_default() {
        let s = DisplayStates::default();
        assert_eq!(s.states.len(), 1);
        assert_eq!(s.default_state().name, "Default");
        assert!(s.is_default(s.states[0].id));
        let old = DisplayStates::new(set(&["Lid"]));
        assert!(old.default_state().hidden.contains(&n("Lid")));
    }

    #[test]
    fn new_states_are_named_by_number_and_never_twice() {
        let mut s = DisplayStates::default();
        assert_eq!(s.next_name(), "Display State2");
        let a = s.add(&s.next_name(), BTreeSet::new(), BTreeMap::new());
        assert_eq!(s.state(a).unwrap().name, "Display State2");
        s.rename(a, "Display State3").unwrap();
        assert_eq!(s.next_name(), "Display State4");
        let b = s.add("default", BTreeSet::new(), BTreeMap::new());
        assert_eq!(s.state(b).unwrap().name, "default 2");
    }

    #[test]
    fn a_rename_needs_a_name_of_its_own() {
        let mut s = DisplayStates::default();
        let a = s.add("Lid off", BTreeSet::new(), BTreeMap::new());
        assert_eq!(s.rename(a, "  "), Err(StateError::NoName));
        assert_eq!(
            s.rename(a, "DEFAULT"),
            Err(StateError::Taken("DEFAULT".into()))
        );
        s.rename(a, " Lid open ").unwrap();
        assert_eq!(s.state(a).unwrap().name, "Lid open");
        // its own name again, in another case
        s.rename(a, "lid open").unwrap();
    }

    #[test]
    fn the_default_cannot_be_deleted_and_a_delete_says_what_shows_instead() {
        let mut s = DisplayStates::default();
        let first = s.default;
        let a = s.add("A", BTreeSet::new(), BTreeMap::new());
        let b = s.add("B", BTreeSet::new(), BTreeMap::new());
        assert_eq!(s.delete(first), Err(StateError::DefaultStays));
        assert_eq!(s.delete(b), Ok(a));
        s.set_default(a).unwrap();
        assert_eq!(s.delete(first), Ok(a));
        assert_eq!(s.states.len(), 1);
        assert_eq!(s.delete(a), Err(StateError::DefaultStays));
    }

    #[test]
    fn a_deleted_state_is_never_given_again_and_a_reference_to_it_finds_the_default() {
        let mut s = DisplayStates::default();
        let a = s.add("A", BTreeSet::new(), BTreeMap::new());
        s.delete(a).unwrap();
        let b = s.add("B", BTreeSet::new(), BTreeMap::new());
        assert_ne!(a, b);
        assert_eq!(s.resolve(a).name, "Default");
        assert_eq!(s.resolve(b).name, "B");
    }

    #[test]
    fn a_duplicate_comes_after_its_state_with_what_it_holds() {
        let mut s = DisplayStates::default();
        let a = s.add("Lid off", set(&["Lid"]), BTreeMap::new());
        s.add("Internals", BTreeSet::new(), BTreeMap::new());
        let c = s.duplicate(a).unwrap();
        let names: Vec<&str> = s.states.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Default", "Lid off", "Lid off 2", "Internals"]);
        assert_eq!(s.state(c).unwrap().hidden, set(&["Lid"]));
    }

    #[test]
    fn the_changes_of_the_state_showing_count_only_the_part_s_bodies() {
        let mut s = DisplayStates::default();
        let a = s.add("Lid off", set(&["Lid", "Gone"]), BTreeMap::new());
        let bodies = [n("Base"), n("Lid"), n("Knob")];
        let now = set(&["Knob"]);
        assert_eq!(s.state(a).unwrap().changes(&now, &bodies), 2);
        s.update(a, &now, &bodies).unwrap();
        let st = s.state(a).unwrap();
        assert_eq!(st.changes(&now, &bodies), 0);
        // a body not in the part now keeps what the state had for it
        assert!(st.hidden.contains(&n("Gone")));
    }

    #[test]
    fn a_finish_set_in_a_state_shows_over_the_body_s_own_and_renames_follow() {
        let mut s = DisplayStates::default();
        let a = s.add("Black", BTreeSet::new(), BTreeMap::new());
        s.set_finish(a, &[n("Base")], Some("Anodised Black"))
            .unwrap();
        s.set_finish(a, &[n("Lid")], None).unwrap();
        let st = s.state(a).unwrap();
        assert_eq!(
            st.finish_of(&n("Base"), Some("Raw Paint")),
            Some("Anodised Black")
        );
        assert_eq!(st.finish_of(&n("Lid"), Some("Raw Paint")), None);
        assert_eq!(
            st.finish_of(&n("Knob"), Some("Gloss Red")),
            Some("Gloss Red")
        );
        assert!(s.uses_finish("Anodised Black"));
        s.rename_finish("Anodised Black", Some("Hard Black"));
        assert!(s.uses_finish("Hard Black") && !s.uses_finish("Anodised Black"));
        s.rename_finish("Hard Black", None);
        assert_eq!(
            s.state(a).unwrap().finish_of(&n("Base"), Some("Raw Paint")),
            None
        );
    }

    #[test]
    fn a_list_read_from_a_file_is_made_whole() {
        let read = DisplayStates {
            states: vec![
                DisplayState {
                    id: 4,
                    name: "Default".into(),
                    hidden: BTreeSet::new(),
                    ..Default::default()
                },
                DisplayState {
                    id: 9,
                    name: "default".into(),
                    hidden: BTreeSet::new(),
                    ..Default::default()
                },
            ],
            default: 7,
            next: 1,
        }
        .tidy();
        assert_eq!(read.default, 4);
        assert_eq!(read.next, 10);
        assert_eq!(read.states[1].name, "default 2");
        let none = DisplayStates {
            states: vec![],
            default: 1,
            next: 1,
        }
        .tidy();
        assert_eq!(none.states.len(), 1);
    }

    #[test]
    fn it_reads_back_what_it_writes() {
        let mut s = DisplayStates::default();
        let a = s.add("Lid off", set(&["Lid"]), BTreeMap::new());
        s.set_finish(a, &[n("Base")], None).unwrap();
        let text = serde_json::to_string(&s).unwrap();
        let back: DisplayStates = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
    }

    fn item(path: &[&str], body: Option<&str>) -> HiddenItem {
        HiddenItem {
            path: path.iter().map(|p| n(p)).collect(),
            body: body.map(n),
        }
    }

    #[test]
    fn an_assembly_state_shows_a_component_as_it_says() {
        let c = n("Enclosure001");
        let mut s = DisplayState::default();
        s.inside
            .insert(c.clone(), [item(&[], Some("Board"))].into());
        let (visible, inside) = s.component_shows(&c);
        assert!(visible);
        assert_eq!(inside, [item(&[], Some("Board"))].into());
        s.hidden.insert(c.clone());
        assert!(!s.component_shows(&c).0);
        assert_eq!(s.component_shows(&n("Other")), (true, BTreeSet::new()));
    }

    #[test]
    fn hide_and_show_held_in_an_assembly_count_each_thing_changed() {
        let c = n("Enclosure001");
        let mut s = DisplayState::default();
        s.inside.insert(c.clone(), [item(&[], Some("Lid"))].into());
        assert_eq!(s.component_changes(&c, true, &[item(&[], Some("Lid"))]), 0);
        // hidden whole, Lid shown, Board hidden: three
        let now = [item(&[], Some("Board"))];
        assert_eq!(s.component_changes(&c, false, &now), 3);
    }

    #[test]
    fn update_keeps_what_shows_of_a_component_now() {
        let c = n("Enclosure001");
        let mut s = DisplayState::default();
        let now = [item(&[], Some("Board")), item(&["Sub"], None)];
        s.update_component(&c, false, &now);
        assert!(s.hidden.contains(&c));
        assert_eq!(s.inside[&c], now.iter().cloned().collect());
        assert_eq!(s.component_changes(&c, false, &now), 0);
        // shown again with nothing hidden in it: no entry left
        s.update_component(&c, true, &[]);
        assert!(!s.hidden.contains(&c) && !s.inside.contains_key(&c));
    }

    #[test]
    fn an_assembly_state_reads_back_as_written() {
        let c = n("Bracket001");
        let mut s = DisplayStates::default();
        let id = s.add_like(
            "Service",
            DisplayState {
                hidden: set(&["Bracket002"]),
                finishes: [(c.clone(), Some("Powder Coat Blue".to_owned()))].into(),
                shows: [(n("Enclosure001"), 2)].into(),
                inside: [(n("Enclosure001"), [item(&[], Some("Board"))].into())].into(),
                ..Default::default()
            },
        );
        let text = serde_json::to_string(&s).unwrap();
        let back: DisplayStates = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.state(id).unwrap().shows[&n("Enclosure001")], 2);
        // a part's says none of an assembly's
        assert!(
            !serde_json::to_string(&DisplayStates::default())
                .unwrap()
                .contains("shows")
        );
    }
}
