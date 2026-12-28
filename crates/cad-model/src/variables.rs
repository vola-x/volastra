//! The document's variables, and fields bound to them.
//!
//! A variable is a name for a value or an expression of others, in the app's
//! one language (`cad_core::expr`): never a spreadsheet, never FreeCAD's
//! expression engine (whose parser reads a literal over 39 characters as 0
//! and single letters as units, A.1). They are part of the document, so each
//! change is an undo step and they save with it. A field of an object
//! follows them through its [`crate::Bindings`]: when a variable changes,
//! every bound field is worked out again and set
//! ([`crate::Model::set_variable`]); one that has no value then, or that the
//! object cannot take, leaves the field as it was and fails the object,
//! saying why ([`crate::BoundFailure`]).

use crate::configurations::{self, Configurations};
use crate::history::Model;
use crate::object::{BoundCause, BoundFailure, Data, Object, ObjectId};
use cad_core::expr::{self, ExprError};
use cad_core::properties::Properties;
use cad_words::model::variables as words;
use cad_words::{IntoArg, Text};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// One variable: its name and its text as typed (`40`, `1/2in`,
/// `=width/2`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// Variables' values worked out so far, for many texts at once.
#[derive(Clone, Debug, Default)]
pub struct Memo(std::collections::HashMap<String, Result<f64, ExprError>>);

/// The document's variables in the order they were made, and the names
/// they had before a rename (a drawing closed through the rename still
/// says `{{old}}`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variables {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<Variable>,
    /// A former name -> the name it has now.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub renamed: BTreeMap<String, String>,
    /// The document's configurations: what each variable
    /// that varies is in each, and what each leaves out. With the
    /// variables, so one change keeps the two in step. `list`'s texts are
    /// those of the configuration showing.
    #[serde(default, skip_serializing_if = "Configurations::is_empty")]
    pub configurations: Configurations,
    /// The document's properties: metadata that drives
    /// nothing, each configuration's own values in its
    /// [`crate::Configuration::properties`]. With the variables, so one
    /// change keeps the texts naming a variable in step with it.
    #[serde(default, skip_serializing_if = "Properties::is_empty")]
    pub properties: Properties,
    /// Each solid body's part number and description:
    /// the part's rule and each body's own, each configuration's own text
    /// in its [`crate::Configuration::bodies`].
    #[serde(default, skip_serializing_if = "crate::BodyNumbers::is_empty")]
    pub bodies: crate::BodyNumbers,
}

impl Variables {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
            && self.renamed.is_empty()
            && self.configurations.is_empty()
            && self.properties.is_empty()
            && self.bodies.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&Variable> {
        self.list.iter().find(|v| v.name == name)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.get(name).map(|v| v.text.as_str())
    }

    /// What variable `name` comes to, following the others it names.
    pub fn value(&self, name: &str) -> Result<f64, ExprError> {
        let mut memo = Memo::default();
        self.work_out(&[name], &mut memo);
        memo.0
            .remove(name)
            .unwrap_or_else(|| Err(ExprError::Unknown(name.to_owned())))
    }

    /// What every variable comes to, each worked out once (one in a cycle
    /// is named in its error as `value` names it, by itself).
    pub fn values(&self) -> BTreeMap<String, Result<f64, ExprError>> {
        let mut memo = Memo::default();
        let names: Vec<&str> = self.list.iter().map(|v| v.name.as_str()).collect();
        self.work_out(&names, &mut memo);
        let mut out: BTreeMap<String, Result<f64, ExprError>> = memo.0.into_iter().collect();
        for (name, v) in out.iter_mut() {
            if matches!(v, Err(ExprError::Cycle(_))) {
                *v = self.value(name);
            }
        }
        out
    }

    /// What `text` comes to with these variables. A name that is a
    /// variable with no value says why it has none.
    pub fn evaluate(&self, text: &str) -> Result<f64, ExprError> {
        self.evaluate_in(text, &mut Memo::default())
    }

    /// The same, the variables worked out once for many texts (`memo`).
    pub fn evaluate_in(&self, text: &str, memo: &mut Memo) -> Result<f64, ExprError> {
        let e = expr::parse(text)?;
        let names = e.names();
        for n in &names {
            if self.get(n).is_none() {
                return Err(ExprError::Unknown(n.clone()));
            }
        }
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        self.work_out(&refs, memo);
        let mut values = BTreeMap::new();
        for n in names {
            let v = memo.0[&n].clone()?;
            values.insert(n, v);
        }
        e.eval(&|n| values.get(n).copied())
    }

    /// Works out `roots` and every variable they follow into `memo`, with a
    /// stack of its own: a chain thousands deep is a loop here, never a
    /// recursion per link that a damaged file could make overflow the
    /// thread's stack. As
    /// `cad_core::expr::eval_variable` says it: a variable that names
    /// one with no value has that one's error; one that comes back to
    /// itself is a cycle, named by the variable the work started from.
    fn work_out(&self, roots: &[&str], memo: &mut Memo) {
        let index: std::collections::HashMap<&str, &str> = self
            .list
            .iter()
            .map(|v| (v.name.as_str(), v.text.as_str()))
            .collect();
        struct Frame {
            name: String,
            expr: expr::Expr,
            deps: Vec<String>,
            next: usize,
        }
        for root in roots {
            if memo.0.contains_key(*root) {
                continue;
            }
            let mut stack: Vec<Frame> = vec![];
            let mut on: std::collections::HashSet<String> = Default::default();
            // the frame for `name`, or its value at once
            let open = |name: &str,
                        memo: &mut Memo,
                        stack: &mut Vec<Frame>,
                        on: &mut std::collections::HashSet<String>| {
                let Some(text) = index.get(name) else {
                    memo.0
                        .insert(name.to_owned(), Err(ExprError::Unknown(name.to_owned())));
                    return;
                };
                match expr::parse(text) {
                    Err(e) => {
                        memo.0.insert(name.to_owned(), Err(e));
                    }
                    Ok(e) => {
                        let deps = e.names();
                        on.insert(name.to_owned());
                        stack.push(Frame {
                            name: name.to_owned(),
                            expr: e,
                            deps,
                            next: 0,
                        });
                    }
                }
            };
            open(root, memo, &mut stack, &mut on);
            while let Some(top) = stack.last_mut() {
                if top.next < top.deps.len() {
                    let dep = top.deps[top.next].clone();
                    top.next += 1;
                    if memo.0.contains_key(&dep) {
                        continue;
                    }
                    if on.contains(&dep) {
                        // back to a variable being worked out: a cycle
                        let first = stack[0].name.clone();
                        memo.0.insert(dep, Err(ExprError::Cycle(first)));
                        continue;
                    }
                    open(&dep, memo, &mut stack, &mut on);
                    continue;
                }
                let top = stack.pop().expect("a frame on the stack");
                on.remove(&top.name);
                let mut values = BTreeMap::new();
                let mut failed = None;
                for d in &top.deps {
                    match &memo.0[d] {
                        Ok(v) => {
                            values.insert(d.clone(), *v);
                        }
                        Err(e) => {
                            failed.get_or_insert_with(|| e.clone());
                        }
                    }
                }
                let v = match failed {
                    Some(e) => Err(e),
                    None => top.expr.eval(&|n| values.get(n).copied()),
                };
                memo.0.insert(top.name, v);
            }
        }
    }

    /// The names `text` uses (none when it does not parse).
    pub fn names_in(text: &str) -> Vec<String> {
        expr::parse(text).map(|e| e.names()).unwrap_or_default()
    }

    /// Every variable `name` follows, directly or through others.
    pub fn follows(&self, name: &str) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut todo = vec![name.to_owned()];
        while let Some(n) = todo.pop() {
            for m in self.text(&n).map(Self::names_in).unwrap_or_default() {
                if !out.contains(&m) && m != name {
                    out.push(m.clone());
                    todo.push(m);
                }
            }
        }
        out
    }

    /// The names it had before, for each variable.
    pub fn former(&self, name: &str) -> Vec<String> {
        self.renamed
            .iter()
            .filter(|(_, now)| *now == name)
            .map(|(old, _)| old.clone())
            .collect()
    }
}

/// Why a variable change is refused, in the app's words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct VariableError(pub Text);

/// `text` checked as variable `name`'s with the others as they are:
/// it reads, names only variables, and does not use `name` itself.
pub(crate) fn check(vars: &Variables, name: &str, text: &str) -> Result<(), VariableError> {
    expr::parse(text).map_err(|e| VariableError(e.text()))?;
    let mut trial = vars.clone();
    match trial.list.iter_mut().find(|v| v.name == name) {
        Some(v) => v.text = text.to_owned(),
        None => trial.list.push(Variable {
            name: name.to_owned(),
            text: text.to_owned(),
            comment: String::new(),
        }),
    }
    match trial.value(name) {
        Ok(_) => Ok(()),
        Err(ExprError::Cycle(_)) => Err(VariableError(words::name_cannot_use_itself_even_through(
            name,
        ))),
        // a name that is not a variable; arithmetic that has no value
        // (a division by a variable that is 0) is the variable's value,
        // shown with its error, not refused
        Err(e @ ExprError::Unknown(_)) | Err(e @ ExprError::Syntax(_)) => {
            Err(VariableError(e.text()))
        }
        Err(_) => Ok(()),
    }
}

/// "This uses ratio, which does not have a value: Division by zero.": the one
/// sentence for a bound input whose expression has no value.
pub fn has_no_value(subject: impl IntoArg, text: &str, why: impl Into<Text>) -> Text {
    let why: Text = why.into();
    let body = text.trim();
    let body = body.strip_prefix('=').unwrap_or(body).trim();
    let shown = if expr::is_name(body) {
        body
    } else {
        text.trim()
    };
    // a full stop after why unless it has one, as its English reads
    let end = if why.english().trim_end().ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    let why = why.mapped(&|t| t.trim().to_owned());
    words::subject_follows_shown_which_has_no(end, shown, subject, why)
}

/// "a", "a and b", "a, b and c".
pub fn listed(names: &[String]) -> String {
    cad_words::and_list(names)
}

/// What a build said as a sentence of its own: a sentence of the catalogue as
/// it is written; one shown as it is with a capital and a full stop.
fn sentence_of(said: &Text) -> Text {
    match said.id() {
        Some(_) => said.clone(),
        None => Text::verbatim(sentence(&said.english())),
    }
}

/// `text` as a sentence of its own: a capital, a full stop.
fn sentence(text: &str) -> String {
    let t = text.trim();
    let mut c = t.chars();
    let mut out = match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    };
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// What a bound object says when it does not build at its variables'
/// values: what its build said, and the variables it follows: "width is not valid here",
/// "The 50 mm radius is not valid here. This value uses width.".
pub fn does_not_fit(exprs: &BTreeMap<String, String>, said: &Text) -> BoundFailure {
    failure(exprs, BoundCause::DoesNotFit { said: said.clone() })
}

/// The failure of a bound text that has no value.
pub fn no_value(text: &str, why: impl Into<Text>) -> BoundFailure {
    failure(
        &BTreeMap::new(),
        BoundCause::NoValue {
            text: text.to_owned(),
            why: why.into(),
        },
    )
}

/// A bound failure from what it comes from, its words in English: they are
/// kept in the file and hashed with the object, the same in any language; the app is sent [`BoundFailure::words`].
fn failure(exprs: &BTreeMap<String, String>, cause: BoundCause) -> BoundFailure {
    let (summary, message) = cause.words(exprs);
    BoundFailure {
        summary: summary.english(),
        message: message.english(),
        cause: Some(cause),
    }
}

impl BoundCause {
    /// Its card's words, the few and the sentence, drawn in whichever
    /// language shows. `exprs`: the object's, naming the variables.
    pub fn words(&self, exprs: &BTreeMap<String, String>) -> (Text, Text) {
        match self {
            BoundCause::DoesNotFit { said } => {
                let mut names: Vec<String> = vec![];
                for text in exprs.values() {
                    for n in Variables::names_in(text) {
                        if !names.contains(&n) {
                            names.push(n);
                        }
                    }
                }
                let who: Text = if names.is_empty() {
                    words::ITS_VARIABLES.into()
                } else {
                    cad_words::and_list_text(&names)
                };
                (
                    words::who_verb_not_fit(names.len(), who.clone()),
                    words::said_it_follows_who(sentence_of(said), who),
                )
            }
            BoundCause::NoValue { text, why } => (
                words::A_VARIABLE_IT_FOLLOWS_HAS_NO.into(),
                has_no_value(words::IT, text, why.clone()),
            ),
        }
    }
}

impl BoundFailure {
    /// Its words as the app draws them: made again from what it comes from,
    /// else as they were kept.
    pub fn words(&self, exprs: &BTreeMap<String, String>) -> (Text, Text) {
        match &self.cause {
            Some(c) => c.words(exprs),
            None => (
                Text::verbatim(self.summary.clone()),
                Text::verbatim(self.message.clone()),
            ),
        }
    }
}

/// What a variable change did to the objects bound to the variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed {
    /// Objects whose fields took new values.
    pub changed: Vec<ObjectId>,
    /// Objects that could not follow: their fields as they were, failing.
    pub failed: Vec<ObjectId>,
}

impl<D: Data> Model<D> {
    /// Makes or changes a variable (`text` none: keeps its text; `comment`
    /// none: keeps its comment), then every bound field follows. Refused,
    /// with what is wrong, for a name that is not one or is taken, a text
    /// that does not read, names what is not a variable, or uses the
    /// variable itself through others; what the value does to the
    /// document never refuses it.
    pub fn set_variable(
        &mut self,
        name: &str,
        text: Option<&str>,
        comment: Option<&str>,
    ) -> Result<Followed, VariableError> {
        let mut vars = self.doc.variables().clone();
        let exists = vars.get(name).is_some();
        if !exists {
            if let Some(problem) = expr::name_problem(name) {
                return Err(VariableError(problem));
            }
            if let Some(taken) = vars.properties.takes(name) {
                return Err(VariableError(taken));
            }
            if text.is_none() {
                return Err(VariableError(words::name_needs_a_value(name)));
            }
        }
        let text = match text {
            Some(t) => t.trim().to_owned(),
            None => vars.text(name).unwrap_or_default().to_owned(),
        };
        check(&vars, name, &text)?;
        // one that varies: this is its text in the configuration showing
        if vars.configurations.varies(name) {
            let showing = vars.configurations.showing;
            if let Some(c) = vars
                .configurations
                .list
                .iter_mut()
                .find(|c| c.id == showing)
            {
                Arc::make_mut(c)
                    .values
                    .insert(name.to_owned(), text.clone());
            }
        }
        match vars.list.iter_mut().find(|v| v.name == name) {
            Some(v) => {
                v.text = text;
                if let Some(c) = comment {
                    v.comment = c.to_owned();
                }
            }
            None => {
                vars.list.push(Variable {
                    name: name.to_owned(),
                    text,
                    comment: comment.unwrap_or_default().to_owned(),
                });
                // a name another had before is this one's now
                vars.renamed.remove(name);
            }
        }
        // one that is the same in every configuration changes them all:
        // each object following it is worked out from where it is now
        let everywhere = !vars.configurations.varies(name);
        self.set_variables(vars);
        Ok(self.follow(everywhere))
    }

    /// Renames a variable; every use follows (other variables, bound
    /// fields), and the old name is kept as a former one.
    pub fn rename_variable(&mut self, from: &str, to: &str) -> Result<(), VariableError> {
        let mut vars = self.doc.variables().clone();
        if vars.get(from).is_none() {
            return Err(VariableError(words::no_variable_is_called_from(from)));
        }
        let to = to.trim();
        if from == to {
            return Ok(());
        }
        if let Some(problem) = expr::name_problem(to) {
            return Err(VariableError(problem));
        }
        if vars.get(to).is_some() {
            return Err(VariableError(words::to_is_taken_by_another_variable(to)));
        }
        if let Some(taken) = vars.properties.takes(to) {
            return Err(VariableError(taken));
        }
        for v in &mut vars.list {
            if v.name == from {
                v.name = to.to_owned();
            }
            v.text = expr::rename(&v.text, from, to);
        }
        let mut was: BTreeMap<String, String> = vars
            .renamed
            .iter()
            .map(|(k, v)| (k.clone(), if v == from { to.to_owned() } else { v.clone() }))
            .collect();
        was.insert(from.to_owned(), to.to_owned());
        was.remove(to);
        vars.renamed = was;
        configurations::rename_in(&mut vars.configurations, from, to);
        crate::properties::rename_variable(&mut vars, from, to);
        self.set_variables(vars);
        let bound: Vec<ObjectId> = self
            .doc
            .objects()
            .filter(|o| o.bindings.exprs.values().any(|t| expr::uses(t, from)))
            .map(|o| o.id)
            .collect();
        for id in bound {
            let _ = self.set(id, |o| {
                for t in o.bindings.exprs.values_mut() {
                    *t = expr::rename(t, from, to);
                }
                // its own copies of the texts (a sketch's dimensions)
                o.data.rename_variable(from, to);
                // and the card that names the variable says the new name
                if let Some(f) = &o.bindings.failure {
                    let again = match &f.cause {
                        Some(BoundCause::DoesNotFit { said }) => {
                            Some(does_not_fit(&o.bindings.exprs, said))
                        }
                        Some(BoundCause::NoValue { text, why }) => {
                            Some(no_value(&expr::rename(text, from, to), why.clone()))
                        }
                        None => None,
                    };
                    if let Some(f) = again {
                        o.bindings.failure = Some(f);
                    }
                }
            });
        }
        Ok(())
    }

    /// Deletes a variable; refused while anything uses it, naming them.
    pub fn delete_variable(&mut self, name: &str) -> Result<(), VariableError> {
        let mut vars = self.doc.variables().clone();
        if vars.get(name).is_none() {
            return Err(VariableError(words::no_variable_is_called_name(name)));
        }
        // a property's text names it (the model's, or a configuration's
        // own): said first, where it is
        if let Some((user, there)) = crate::properties::using(&vars, name) {
            return Err(VariableError(match there {
                None => words::name_is_used_by_user_change(name, &user),
                Some(c) => words::name_is_used_by_user_in(&c, name, &user),
            }));
        }
        let users = self.variable_users().remove(name).unwrap_or_default();
        if !users.is_empty() {
            return Err(VariableError(words::name_is_used_by_users_change(
                name,
                listed(&users),
            )));
        }
        if let Some((user, there)) = configurations::used_in(&vars.configurations, name) {
            return Err(VariableError(words::name_is_used_by_user_in_2(
                name, &there, &user,
            )));
        }
        vars.list.retain(|v| v.name != name);
        vars.renamed.retain(|_, now| now != name);
        configurations::forget(&mut vars.configurations, name);
        self.set_variables(vars);
        Ok(())
    }

    /// Binds `id`'s field at `path` to `text` (none: unbinds it, keeping
    /// its value), and sets the field to what it comes to.
    pub fn bind(
        &mut self,
        id: ObjectId,
        path: &str,
        text: Option<&str>,
    ) -> Result<(), VariableError> {
        let o = self
            .doc
            .get(id)
            .cloned()
            .ok_or_else(|| VariableError(words::THAT_IS_NO_LONGER_IN_THE.into()))?;
        let mut data = o.data.clone();
        let mut bindings = o.bindings.clone();
        match text {
            None => {
                bindings.exprs.remove(path);
            }
            Some(t) => {
                let vars = self.doc.variables();
                for n in Variables::names_in(t) {
                    if vars.get(&n).is_none() {
                        return Err(VariableError(words::no_variable_is_called_n(&n)));
                    }
                }
                let v = vars.evaluate(t).map_err(|e| VariableError(e.text()))?;
                data.set_number(path, v).map_err(VariableError)?;
                bindings.exprs.insert(path.to_owned(), t.trim().to_owned());
            }
        }
        if bindings.exprs.is_empty() {
            bindings.failure = None;
        }
        self.set(id, |x| {
            x.data = data;
            x.bindings = bindings;
        })
        .map_err(|e| VariableError(e.text()))
    }

    /// Works out every bound field again with the variables as they are
    /// and sets it: an object one of whose texts has no value, or that
    /// cannot take a value, keeps its fields and fails, saying why.
    pub fn follow_variables(&mut self) -> Followed {
        self.follow(false)
    }

    /// [`Model::follow_variables`]. In a document with configurations an
    /// object's fields are worked out from its [`Object::base`], never
    /// from where the configuration showing before left them, so each
    /// configuration comes to the same whatever was showing (a sketch is
    /// solved from where it starts). `everywhere`: what changed is the same
    /// in every configuration (a variable that does not vary), so the
    /// fields go on from where they are and that is the new base.
    pub(crate) fn follow(&mut self, everywhere: bool) -> Followed {
        let mut out = Followed::default();
        let bound: Vec<Arc<Object<D>>> = self
            .doc
            .objects()
            .filter(|o| !o.bindings.exprs.is_empty())
            .cloned()
            .collect();
        let many = self.doc.variables().configurations.many();
        // the variables worked out once for every bound field
        let mut memo = Memo::default();
        let was = std::mem::replace(&mut self.deriving, true);
        for o in bound {
            let vars = self.doc.variables();
            let mut values = Vec::with_capacity(o.bindings.exprs.len());
            let mut failure = None;
            for (path, text) in &o.bindings.exprs {
                match vars.evaluate_in(text, &mut memo) {
                    Ok(v) => values.push((path, v)),
                    Err(e) => {
                        failure = Some(no_value(text, e.text()));
                        break;
                    }
                }
            }
            let mut data = o.data.clone();
            if failure.is_none() {
                // at its values already: as it is
                let there = values
                    .iter()
                    .all(|(path, v)| o.data.number(path).is_some_and(|n| n == *v));
                if !there {
                    if let (false, true, Some(base)) = (everywhere, many, &o.base) {
                        data = (**base).clone();
                    }
                    for (path, v) in &values {
                        if let Err(why) = data.set_number(path, *v) {
                            failure = Some(does_not_fit(&o.bindings.exprs, &why));
                            break;
                        }
                    }
                }
            }
            let id = o.id;
            match failure {
                Some(f) => {
                    if o.bindings.failure.as_ref() != Some(&f) {
                        let _ = self.set(id, |x| x.bindings.failure = Some(f));
                    }
                    out.failed.push(id);
                }
                None => {
                    if data != o.data || o.bindings.failure.is_some() {
                        let rebase = many && (everywhere || o.base.is_none());
                        let _ = self.set(id, |x| {
                            if rebase {
                                x.base = Some(Arc::new(data.clone()));
                            }
                            x.data = data;
                            x.bindings.failure = None;
                        });
                        out.changed.push(id);
                    }
                }
            }
        }
        self.deriving = was;
        out
    }

    /// An object bound to the variables that does not build at their new
    /// values: its fields as `before` had them, failing, saying why and
    /// naming the variables (the protocol's rule: the change is taken, the
    /// object fails until a later value or an undo mends it).
    pub fn bound_failed(&mut self, id: ObjectId, before: &D, said: &Text) {
        let Some(o) = self.doc.get(id).cloned() else {
            return;
        };
        let f = does_not_fit(&o.bindings.exprs, said);
        let before = before.clone();
        // not the user's change: what it is worked out from stays
        let was = std::mem::replace(&mut self.deriving, true);
        let _ = self.set(id, |x| {
            x.data = before;
            x.bindings.failure = Some(f);
        });
        self.deriving = was;
    }

    /// Every object bound to variables takes its fields as they are as
    /// what its configurations are worked out from, where it has none yet
    /// (`all`: every one, anew): as a second configuration is made, and for
    /// a document from before [`Object::base`] as it is opened. Nothing in
    /// a document with one configuration.
    pub fn adopt_bases(&mut self, all: bool) {
        if !self.doc.variables().configurations.many() {
            return;
        }
        let bound: Vec<ObjectId> = self
            .doc
            .objects()
            .filter(|o| !o.bindings.exprs.is_empty() && (all || o.base.is_none()))
            .map(|o| o.id)
            .collect();
        let was = std::mem::replace(&mut self.deriving, true);
        for id in bound {
            let _ = self.set(id, |x| x.base = Some(Arc::new(x.data.clone())));
        }
        self.deriving = was;
    }

    /// What uses each variable, as the user knows them: other variables by
    /// name, objects by label.
    pub fn variable_users(&self) -> BTreeMap<String, Vec<String>> {
        let vars = self.doc.variables();
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for v in &vars.list {
            for n in Variables::names_in(&v.text) {
                if n != v.name {
                    out.entry(n).or_default().push(v.name.clone());
                }
            }
        }
        // a property's text naming it, the model's or a configuration's
        // own, by the property's name
        for p in vars.properties.list() {
            if p.kind != cad_core::properties::Kind::Text {
                continue;
            }
            let own = vars
                .configurations
                .list
                .iter()
                .filter_map(|c| c.properties.get(&p.key));
            for text in std::iter::once(&p.value).chain(own) {
                for n in cad_core::text_vars::names_in(text) {
                    let users = out.entry(n).or_default();
                    if !users.contains(&p.name) {
                        users.push(p.name.clone());
                    }
                }
            }
        }
        for o in self.doc.objects() {
            for text in o.bindings.exprs.values() {
                for n in Variables::names_in(text) {
                    let users = out.entry(n).or_default();
                    if !users.contains(&o.label) {
                        users.push(o.label.clone());
                    }
                }
            }
        }
        out
    }

    /// The variables as the protocol lists them (`Part.variables`).
    pub fn variable_listing(&self) -> Vec<cad_core::document::Variable> {
        let vars = self.doc.variables();
        let users = self.variable_users();
        let values = vars.values();
        vars.list
            .iter()
            .map(|v| {
                let (value, error) = match values.get(&v.name).cloned().unwrap_or(Ok(0.0)) {
                    Ok(x) => (x, None),
                    Err(e) => (0.0, Some(e.text())),
                };
                cad_core::document::Variable {
                    name: v.name.clone(),
                    expression: v.text.clone(),
                    value,
                    comment: v.comment.clone(),
                    error,
                    used_by: users.get(&v.name).cloned().unwrap_or_default(),
                    former: vars.former(&v.name),
                    varies: vars.configurations.varies(&v.name),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &[(&str, &str)]) -> Variables {
        Variables {
            list: list
                .iter()
                .map(|(n, t)| Variable {
                    name: (*n).into(),
                    text: (*t).into(),
                    comment: String::new(),
                })
                .collect(),
            renamed: BTreeMap::new(),
            configurations: Default::default(),
            properties: Default::default(),
            bodies: Default::default(),
        }
    }

    #[test]
    fn values_follow_names_and_say_why_they_have_none() {
        let v = vars(&[("w", "40"), ("h", "=w/2"), ("n", "0"), ("r", "=h/n")]);
        assert_eq!(v.value("h").unwrap(), 20.0);
        assert_eq!(v.evaluate("=w + h").unwrap(), 60.0);
        assert_eq!(
            v.evaluate("=r*2").unwrap_err(),
            ExprError::Math(cad_words::Text::verbatim("Division by zero"))
        );
        assert!(matches!(v.evaluate("=q"), Err(ExprError::Unknown(_))));
        assert_eq!(v.follows("r"), ["h", "n", "w"]);
        // a literal of 60 digits is its value, never 0 (FreeCAD's
        // Expression.cpp:3543-3560 read one over 39 characters as 0)
        let long = format!("{}.5", "1".repeat(60));
        let v = vars(&[("big", &long)]);
        assert!((v.value("big").unwrap() - long.parse::<f64>().unwrap()).abs() < 1.0);
    }

    #[test]
    fn checks_refuse_cycles_and_unknown_names_but_not_arithmetic() {
        let v = vars(&[("a", "=b"), ("b", "1")]);
        assert!(
            check(&v, "b", "=a + 1")
                .unwrap_err()
                .0
                .contains("cannot use itself")
        );
        assert!(
            check(&v, "c", "=zz")
                .unwrap_err()
                .0
                .contains("No variable is called zz")
        );
        assert!(
            check(&v, "c", "=1/(b-1)").is_ok(),
            "no value, but not refused"
        );
        assert!(check(&v, "c", "1 +").is_err());
    }

    #[test]
    fn the_sentence_for_no_value() {
        assert_eq!(
            has_no_value(
                "This",
                "=ratio",
                cad_words::Text::verbatim("Division by zero")
            )
            .english(),
            "This uses ratio, which does not have a value: Division by zero."
        );
        assert_eq!(
            has_no_value(
                "This",
                "=10/n",
                cad_words::Text::verbatim("Division by zero.")
            )
            .english(),
            "This uses =10/n, which does not have a value: Division by zero."
        );
    }
}
