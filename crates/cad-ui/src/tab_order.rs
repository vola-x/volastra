//! Which field Tab goes to next, in every pane, page and dialog whose
//! fields are typed in place: the next one as they are drawn, Shift-Tab the
//! one before, going round at the ends, as a drawing's panels do
//! (`DrawingEditor::tab_order`).
//!
//! What holds the fields (a part's panes, Settings, a dialog) keeps a
//! [`TabOrder`]. Its views fill it as they are built: [`TabOrder::begin`]
//! where a form starts, then [`TabOrder::add`] for each field, typed in or
//! not, with the command that opens it. So a field added to a form is in
//! Tab's order without a list to keep beside it. It is filled as the view
//! is built and not as it is painted, since a dock's panel drawn again from
//! what gpui kept is not painted anew.
//!
//! A form is what Tab stays in: a panel, a page, a dialog. A name typed in
//! a list's row (a rename) and a search are no form's: Tab only keeps them.

use serde_json::Value;
use std::cell::RefCell;

/// The command that opens a field for typing, with its arguments.
pub type Opens = (&'static str, Value);

#[derive(Debug, Clone, PartialEq)]
struct Stop<T> {
    form: &'static str,
    field: T,
    opens: Opens,
}

/// The fields drawn, in the order drawn, by the form each is in.
#[derive(Debug, Clone, PartialEq)]
pub struct TabOrder<T>(RefCell<Vec<Stop<T>>>);

// by hand: a derive would ask `T` for a default it does not need
impl<T> Default for TabOrder<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<T: PartialEq> TabOrder<T> {
    /// `form` is being drawn anew: its fields as last drawn go.
    pub fn begin(&self, form: &'static str) {
        self.0.borrow_mut().retain(|s| s.form != form);
    }

    /// The next field of `form`, which `cmd` with `args` opens. One that
    /// cannot be typed in now is left out.
    pub fn add(&self, form: &'static str, field: T, cmd: &'static str, args: Value) {
        self.0.borrow_mut().push(Stop {
            form,
            field,
            opens: (cmd, args),
        });
    }

    /// What opens the field after `field` in its form (`back`: the one
    /// before), going round at the ends; none where it is alone, or in no
    /// form.
    pub fn next(&self, field: &T, back: bool) -> Option<Opens> {
        let stops = self.0.borrow();
        let form = stops.iter().find(|s| s.field == *field)?.form;
        let same: Vec<&Stop<T>> = stops.iter().filter(|s| s.form == form).collect();
        let at = same.iter().position(|s| s.field == *field)?;
        let n = same.len();
        let to = if back { at + n - 1 } else { at + 1 } % n;
        (to != at).then(|| same[to].opens.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn opened(o: &TabOrder<&'static str>, from: &'static str, back: bool) -> Option<String> {
        o.next(&from, back)
            .map(|(_, args)| args["key"].as_str().unwrap().to_owned())
    }

    fn drawn(o: &TabOrder<&'static str>, form: &'static str, fields: &[&'static str]) {
        o.begin(form);
        for f in fields {
            o.add(form, *f, "edit", json!({ "key": f }));
        }
    }

    #[test]
    fn tab_goes_through_a_form_and_round() {
        let o = TabOrder::default();
        drawn(&o, "you", &["name", "email", "password"]);
        assert_eq!(opened(&o, "name", false).as_deref(), Some("email"));
        assert_eq!(opened(&o, "password", false).as_deref(), Some("name"));
        assert_eq!(opened(&o, "name", true).as_deref(), Some("password"));
        assert_eq!(opened(&o, "password", true).as_deref(), Some("email"));
    }

    #[test]
    fn tab_stays_in_its_form_and_follows_what_is_drawn_now() {
        let o = TabOrder::default();
        drawn(&o, "a", &["a1", "a2"]);
        drawn(&o, "b", &["b1", "b2"]);
        assert_eq!(opened(&o, "a2", false).as_deref(), Some("a1"));
        // drawn again with a field more and one gone
        drawn(&o, "a", &["a2", "a3"]);
        assert_eq!(opened(&o, "a2", false).as_deref(), Some("a3"));
        assert_eq!(opened(&o, "a1", false), None);
        assert_eq!(opened(&o, "b1", false).as_deref(), Some("b2"));
    }

    #[test]
    fn a_field_alone_or_in_no_form_goes_nowhere() {
        let o = TabOrder::default();
        drawn(&o, "a", &["only"]);
        assert_eq!(opened(&o, "only", false), None);
        assert_eq!(opened(&o, "a rename", false), None);
    }
}
