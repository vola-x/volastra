//! Configurations: the document is the configuration
//! showing; a change to another changes no object; variables and objects
//! left out follow the one shown; an undo takes a show back whole.

mod common;

use cad_model::{ConfigurationId, DEFAULT_NAME, Data, Followed, Model, ObjectId};
use common::Toy;
use std::sync::Arc;

fn model() -> (Model<Toy>, ObjectId, ObjectId) {
    let mut m: Model<Toy> = Model::new();
    m.set_variable("w", Some("10"), None).unwrap();
    m.set_variable("h", Some("=w*2"), None).unwrap();
    let a = m.add("A", "A", Toy::Value(0), None);
    let b = m.add("B", "B", Toy::Value(0), None);
    m.bind(a, "value", Some("=w")).unwrap();
    m.bind(b, "value", Some("=h")).unwrap();
    (m, a, b)
}

fn value(m: &Model<Toy>, id: ObjectId) -> f64 {
    m.doc.get(id).unwrap().data.number("value").unwrap()
}

#[test]
fn the_first_made_names_the_one_there_was_and_shows_the_copy() {
    let (mut m, a, _) = model();
    assert!(m.configurations().is_empty());
    let wide = m.add_configuration(" Wide ").unwrap();
    let all = m.configurations();
    assert_eq!(all.list.len(), 2);
    assert_eq!(all.list[0].name, DEFAULT_NAME);
    assert_eq!(all.default, all.list[0].id);
    assert_eq!(all.showing, wide);
    assert_eq!(all.get(wide).unwrap().name, "Wide");
    assert_eq!(value(&m, a), 10.0, "a copy: nothing changed");
    assert!(m.add_configuration("wide").is_err(), "the name is taken");
    assert!(m.add_configuration("  ").is_err(), "it needs a name");
}

/// A second made for something to vary in: the one there was still shows, what
/// is suppressed is so in both, and with several there is nothing to make.
#[test]
fn a_second_is_made_without_being_shown() {
    let (mut m, _, _) = model();
    let a = m.add("Step", "Step", Toy::Value(0), Some(0));
    m.set(a, |x| x.suppressed = true).unwrap();
    let made = m.second_configuration().unwrap().unwrap();
    let all = m.configurations();
    assert_eq!(all.list.len(), 2);
    assert_ne!(all.showing, made);
    assert_eq!(all.default, all.showing);
    assert_eq!(all.get(made).unwrap().name, "Configuration 2");
    assert!(all.list.iter().all(|c| c.left_out.contains(&a)));
    assert!(m.doc.get(a).unwrap().left_out);
    assert_eq!(m.second_configuration().unwrap(), None);
    // the number is taken: the next
    let first = m.configurations().showing;
    m.show_configuration(made).unwrap();
    m.set_default_configuration(made).unwrap();
    m.delete_configuration(first).unwrap();
    let next = m.second_configuration().unwrap().unwrap();
    assert_eq!(
        m.configurations().get(next).unwrap().name,
        "Configuration 3"
    );
}

#[test]
fn a_value_in_the_one_showing_is_followed_and_in_another_changes_no_object() {
    let (mut m, a, b) = model();
    let wide = m.add_configuration("Wide").unwrap();
    let default = m.configurations().default;
    let f = m.set_configuration_value(wide, "w", "30").unwrap();
    assert!(m.configurations().varies("w"));
    assert_eq!(f.changed, vec![a, b]);
    assert_eq!((value(&m, a), value(&m, b)), (30.0, 60.0));
    assert_eq!(m.configurations().get(default).unwrap().values["w"], "10");

    let version = m.doc.get(a).cloned();
    let f = m.set_configuration_value(default, "w", "12").unwrap();
    assert_eq!(f, Followed::default());
    assert!(Arc::ptr_eq(&version.unwrap(), m.doc.get(a).unwrap()));

    m.show_configuration(default).unwrap();
    assert_eq!((value(&m, a), value(&m, b)), (12.0, 24.0));
    assert_eq!(m.doc.variables().text("w"), Some("12"));
    m.show_configuration(wide).unwrap();
    assert_eq!((value(&m, a), value(&m, b)), (30.0, 60.0));
}

#[test]
fn a_text_is_refused_as_a_variables_is_in_that_configuration() {
    let (mut m, _, _) = model();
    let wide = m.add_configuration("Wide").unwrap();
    assert!(m.set_configuration_value(wide, "w", "=h").is_err());
    assert!(m.set_configuration_value(wide, "w", "=nothing").is_err());
    assert!(m.set_configuration_value(wide, "none", "1").is_err());
    assert!(!m.configurations().varies("none"));
}

#[test]
fn left_out_is_the_configurations_and_shows_with_it() {
    let (mut m, a, b) = model();
    assert!(m.leave_out(ConfigurationId(1), &[a], true).is_err());
    let wide = m.add_configuration("Wide").unwrap();
    let default = m.configurations().default;
    assert_eq!(m.leave_out(default, &[b], true).unwrap(), vec![]);
    assert!(!m.doc.get(b).unwrap().left_out);
    assert_eq!(m.leave_out(wide, &[a], true).unwrap(), vec![a]);
    assert!(m.doc.get(a).unwrap().left_out);
    let f = m.show_configuration(default).unwrap();
    assert_eq!(f.changed, vec![a, b]);
    assert!(!m.doc.get(a).unwrap().left_out);
    assert!(m.doc.get(b).unwrap().left_out);
}

#[test]
fn a_variable_renamed_or_deleted_is_so_in_every_configuration() {
    let (mut m, _, _) = model();
    let wide = m.add_configuration("Wide").unwrap();
    let default = m.configurations().default;
    m.set_variable("k", Some("1"), None).unwrap();
    m.set_configuration_value(default, "k", "=w+1").unwrap();
    m.rename_variable("w", "width").unwrap();
    assert_eq!(
        m.configurations().get(default).unwrap().values["k"],
        "=width+1"
    );
    // used by k in a configuration that is not showing
    m.set_variable("spare", Some("5"), None).unwrap();
    m.set_configuration_value(default, "k", "=spare").unwrap();
    let e = m.delete_variable("spare").unwrap_err();
    assert!(e.0.contains("Default"), "{}", e.0);
    m.set_configuration_value(default, "k", "2").unwrap();
    m.delete_variable("spare").unwrap();
    m.set_configuration_value(wide, "width", "40").unwrap();
    m.vary_variable("k", false).unwrap();
    m.delete_variable("k").unwrap();
    assert!(
        m.configurations()
            .list
            .iter()
            .all(|c| !c.values.contains_key("k"))
    );
}

#[test]
fn deleting_down_to_one_ends_the_varying() {
    let (mut m, a, b) = model();
    let wide = m.add_configuration("Wide").unwrap();
    let default = m.configurations().default;
    m.set_configuration_value(wide, "w", "30").unwrap();
    m.leave_out(default, &[b], true).unwrap();
    assert!(
        m.delete_configuration(default).is_err(),
        "the default stays"
    );
    let f = m.delete_configuration(wide).unwrap();
    assert!(f.changed.contains(&a));
    let all = m.configurations();
    assert_eq!(all.list.len(), 1);
    assert!(!all.varies("w"));
    assert_eq!(value(&m, a), 10.0);
    let b = m.doc.get(b).unwrap();
    assert!(b.suppressed && !b.left_out);
}

#[test]
fn a_material_varies_in_every_configuration_or_none() {
    let (mut m, a, _) = model();
    assert!(m.vary_material(a, Some("Steel"), true).is_err(), "one only");
    let wide = m.add_configuration("Wide").unwrap();
    let default = m.configurations().default;
    assert!(
        !m.set_configuration_material(default, a, Some("Brass"), Some("Steel"))
            .unwrap()
    );
    assert!(m.configurations().material_varies(a));
    let of = |m: &Model<Toy>, id| m.configurations().get(id).unwrap().materials[&a].clone();
    assert_eq!(of(&m, default).as_deref(), Some("Brass"));
    assert_eq!(of(&m, wide).as_deref(), Some("Steel"), "what it had");
    assert!(
        m.set_configuration_material(wide, a, None, Some("Steel"))
            .unwrap()
    );
    assert_eq!(of(&m, wide), None, "no material is one too");
    m.vary_material(a, None, false).unwrap();
    assert!(!m.configurations().material_varies(a));
}

#[test]
fn an_undo_takes_a_show_back_whole() {
    let (mut m, a, _) = model();
    m.begin("Add").unwrap();
    let wide = m.add_configuration("Wide").unwrap();
    m.set_configuration_value(wide, "w", "30").unwrap();
    m.commit().unwrap();
    let default = m.configurations().default;
    m.begin("Show").unwrap();
    m.show_configuration(default).unwrap();
    m.commit().unwrap();
    assert_eq!(value(&m, a), 10.0);
    m.undo().unwrap();
    assert_eq!(value(&m, a), 30.0);
    assert_eq!(m.configurations().showing, wide);
}
