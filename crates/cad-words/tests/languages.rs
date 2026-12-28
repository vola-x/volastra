//! The app shown in German, French and Italian: a message, a
//! count's plural and a command's title come in the language showing, the
//! grammar of each is its own, and a computer's language chooses among them.

use cad_words::{
    Language, Shown, app, command_title, in_language, kept_number, lowered, lowered_first,
    titled_commands, ui,
};

const TRANSLATED: [Language; 3] = [Language::De, Language::Fr, Language::It];

#[test]
fn a_message_shows_in_each_language() {
    let save = |l| in_language(l, || command_title("file.save").unwrap());
    assert_eq!(save(Language::EnGb), "Save");
    assert_eq!(save(Language::De), "Speichern");
    assert_eq!(save(Language::Fr), "Enregistrer");
    assert_eq!(save(Language::It), "Salva");
    // what is asked for in English stays English whatever shows
    for l in TRANSLATED {
        in_language(l, || {
            assert_eq!(app::NOT_BUILT_YET.english(), "Not supported yet")
        });
    }
}

#[test]
fn a_count_chooses_each_languages_own_plural() {
    let said = |l, n: usize| in_language(l, || app::n_components(n).to_string());
    for l in TRANSLATED {
        let (none, one, two) = (said(l, 0), said(l, 1), said(l, 2));
        let word = |s: &str| {
            s.split_once(' ')
                .expect("a number and its word")
                .1
                .to_owned()
        };
        assert_ne!(word(&one), word(&two), "{l:?}");
        // French says none as it says one
        let like = if l == Language::Fr { &one } else { &two };
        assert_eq!(word(&none), word(like), "{l:?}");
    }
}

/// German's nouns keep their capitals inside a sentence, in a message's own
/// `LOWER` and in what code puts together.
#[test]
fn a_word_is_lowered_only_where_its_language_does() {
    in_language(Language::De, || {
        assert_eq!(lowered("Skizze"), "Skizze");
        assert_eq!(lowered_first("Skizze bearbeiten"), "Skizze bearbeiten");
    });
    in_language(Language::Fr, || {
        assert_eq!(lowered("Esquisse"), "esquisse");
        assert_eq!(lowered_first("Esquisse de Plate"), "esquisse de Plate");
    });
}

/// A setting is one language or the computer's: the first of those it prefers
/// that the app has, whatever its country, and English where it has none.
#[test]
fn a_computers_languages_choose_one() {
    assert_eq!(Language::preferred(["de-AT", "en-GB"]), Language::De);
    assert_eq!(Language::preferred(["fr_CA.UTF-8"]), Language::Fr);
    assert_eq!(Language::preferred(["nl-NL", "it-CH"]), Language::It);
    assert_eq!(Language::preferred(["en-US", "de-DE"]), Language::EnGb);
    assert_eq!(Language::preferred(["ja-JP"]), Language::EnGb);
    assert_eq!(Language::preferred(Vec::<String>::new()), Language::EnGb);
    // the test languages are never a computer's nor on the list
    assert!(Language::SPOKEN.iter().all(|l| !l.is_test()));
}

/// Two commands that read alike in English may; two that do not must not in a
/// translation, or the palette lists one title for both. Undo and Cancel are one
/// word in French and Italian, in every program.
#[test]
fn commands_told_apart_in_english_are_in_every_language() {
    let mut alike = vec![];
    for l in TRANSLATED {
        let mut seen = std::collections::BTreeMap::new();
        for id in titled_commands() {
            let english = in_language(Language::EnGb, || command_title(id).unwrap());
            let title = in_language(l, || command_title(id).unwrap());
            if let Some((other, was)) = seen.insert(title, (id, english))
                && was != english
                && ![was, english].contains(&"Undo")
            {
                alike.push(format!("{l:?} {title}: {other} ({was}), {id} ({english})"));
            }
        }
    }
    assert!(alike.is_empty(), "{}", alike.join("\n"));
}

/// The names a message is given stay as they are, wherever it puts them.
#[test]
fn a_name_stays_as_it_is() {
    for l in TRANSLATED {
        let said = in_language(l, || {
            ui::in_context_view::editing_part_in_assembly("Gear Case", "Plate").to_string()
        });
        assert!(
            said.contains("Plate") && said.contains("Gear Case"),
            "{said}"
        );
    }
}

/// A message with no translation is English round what it is given, which
/// stays in the language showing; one with no words of its own is put together
/// as each language does.
#[test]
fn what_a_message_is_given_stays_in_the_language_showing() {
    let undo = |l| in_language(l, || command_title("edit.undo").unwrap());
    for l in TRANSLATED {
        let said = in_language(l, || {
            cad_words::kernel::mock::name_could_not_be_read(cad_words::command_text("edit.undo"))
                .to_string()
        });
        assert!(said.contains(undo(l)), "{l:?}: {said}");
    }
    let said = |l| {
        in_language(l, || {
            ui::feature_edit::name_wanted("Extrude1", ui::shell::UNDO).to_string()
        })
    };
    assert_eq!(said(Language::De), "Extrude1: Rückgängig");
    assert_eq!(said(Language::Fr), "Extrude1\u{a0}: annuler");
}

/// A decimal comma is drawn and typed, never kept: a part saved
/// in German has the numbers it would have in English.
#[test]
fn a_decimal_comma_is_only_ever_shown() {
    let value = Shown::new("=max(width, 2.5) + 1.25mm");
    for l in TRANSLATED {
        in_language(l, || {
            assert_eq!(value.to_string(), "=max(width; 2,5) + 1,25mm");
            assert_eq!(value.kept(), "=max(width, 2.5) + 1.25mm");
            // typed as it is shown, it is kept as it was
            assert_eq!(kept_number(&value.to_string()), value.kept());
            // a point typed is a point
            assert_eq!(kept_number("1.5"), "1.5");
            // a message has it, a number too; asked for in English it has not
            let said = app::clauses(Shown::new("1.5 mm"), 0.25);
            assert_eq!(said.to_string(), "1,5 mm · 0,25");
            assert_eq!(said.english(), "1.5 mm · 0.25");
            let point = Shown::list([Shown::new("1"), Shown::new("2.5"), Shown::new("3 mm")]);
            assert_eq!(point.to_string(), "1; 2,5; 3 mm");
            assert_eq!(point.kept(), "1, 2.5, 3 mm");
            // a text that only reads as a number stays as written
            assert_eq!(app::clauses("0.4", "1.10").to_string(), "0.4 · 1.10");
        });
    }
    in_language(Language::EnGb, || {
        assert_eq!(value.to_string(), value.kept());
        assert_eq!(kept_number("max(1, 2)"), "max(1, 2)");
        assert_eq!(
            app::clauses(Shown::new("1.5 mm"), 0.25).to_string(),
            "1.5 mm · 0.25"
        );
    });
}

/// A message that words none, or exactly one more, its own way is given a
/// count, and takes those words for it in every language: a mark on the number
/// made every one of them "and 0 more".
#[test]
fn a_count_of_none_or_one_takes_its_own_words() {
    use cad_words::ui::pdm_release::first_needs_a_part_number as needed;
    for l in [Language::EnGb, Language::De, Language::Fr, Language::It] {
        in_language(l, || {
            for more in 0..4_usize {
                let said = needed("Clamp", more, "Bolt").to_string();
                assert!(said.contains("Clamp"), "{l:?}: {said}");
                assert_eq!(said.contains("Bolt"), more == 1, "{l:?}: {said}");
                let digit = said.contains(char::from(b'0' + more as u8));
                assert_eq!(digit, more > 1, "{l:?}: {said}");
            }
            // a count given as text is one too, and a value with no decimals
            let one = needed("Clamp", "1", "Bolt").to_string();
            assert_eq!(needed("Clamp", Shown::new("1"), "Bolt").to_string(), one);
            assert!(one.contains("Bolt"), "{l:?}: {one}");
        });
    }
}

/// A step's name is the same in every language where it is sent, kept and
/// compared, and drawn in the one showing.
#[test]
fn a_step_is_named_alike_in_every_language() {
    use cad_words::{Language, StepName, in_language, shown_step};
    let edit = |l| {
        in_language(l, || {
            StepName::from(cad_words::ui::app_state::edit_label("Wing"))
        })
    };
    let english = edit(Language::EnGb);
    for l in [Language::De, Language::Fr, Language::It] {
        let name = edit(l);
        assert_eq!(name, english);
        assert_eq!(serde_json::to_string(&name).unwrap(), "\"Edit Wing\"");
        let shown = in_language(l, || shown_step(name.as_str()));
        assert_ne!(shown, "Edit Wing", "{l:?}");
        assert!(shown.contains("Wing"), "{l:?}: {shown}");
        // one this session did not name is said as it is kept
        assert_eq!(
            in_language(l, || shown_step("Update Copy1")),
            "Update Copy1"
        );
    }
}
