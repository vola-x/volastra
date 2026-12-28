//! Every text a user reads, by id, in the user's language.
//!
//! The catalogue is Fluent, Mozilla's message format: one file for each source
//! file whose text it has, `locales/en-GB/<crate>/<file>.ftl` (`ui/sketch-docks.ftl`
//! for `cad-ui`'s `sketch_docks.rs`), each message an id and its English,
//! with a comment saying where it shows. Fluent has plurals and named arguments by language, so a
//! sentence is always written whole, never put together from pieces. No other
//! crate names Fluent: replacing it changes this crate alone.
//!
//! Code asks for a message by what `build.rs` writes from the catalogue: a
//! constant ([`Msg`]) for one without arguments, `app::NOT_BUILT_YET`, and a
//! function returning a [`Text`] for one with them, `app::not_available(title)`;
//! a file's are in a module of its crate's, `ui::sketch_docks`. An id or an
//! argument the catalogue does not have does not compile.
//! Command titles are asked for by the command's id ([`command_title`]).
//!
//! `make check` refuses text typed where a user reads it
//! (`scripts/words-typed.py`); one that stays English goes in
//! `scripts/words-typed.tsv` with the reason. A standard plane, an axis or the
//! origin is drawn by `shown_label` and kept by `kept_label`.
//!
//! A message becomes a sentence in the language showing when it is drawn
//! ([`Msg::text`], [`Text::render`], `Display`), so a language change
//! ([`set_language`]) needs no restart: the app redraws every window and each
//! view asks again. Store a [`Msg`] or a [`Text`] for later, never the sentence
//! it made. Words that are not the catalogue's (a name, a path, the system's
//! error, a server's sentence not sent by id yet) become a [`Text`] only by
//! [`Text::verbatim`], with a comment saying whose words they are: a `String`
//! or a typed sentence does not compile where a [`Text`] is kept. Log lines, the Terminal's answers and anything saved stay English
//! whatever shows ([`Msg::english`], [`Text::english`], and [`in_english`] round
//! whatever formats them: the app's logger formats every line inside it).
//!
//! The language changes only what is drawn, never what is kept, sent, compared
//! or looked up. Two types hold to it: a value is a [`Shown`],
//! drawn with the language's decimal comma and kept with a point, and a step
//! of a document's Undo a [`StepName`], English until [`shown_step`] draws it.
//!
//! Grammar is the catalogue's too. A plural is chosen by a count, a list is
//! put together by [`and_list_text`] or [`or_list_text`], and two texts are
//! joined by a composer in `app.ftl` (`app::clauses`, `app::what_and_why`);
//! where English needs to know more than the words (which noun a sentence
//! is about), the code passes an id the message selects on (the message's
//! choice). Code never types "a" or "an", " or ", a list's separator or a
//! colon between two texts, and never lowers a text to put it inside another:
//! the message does, `{ LOWER($name) }` (`LOWER_FIRST` for a sentence put
//! after another, `UPPER_FIRST` for a reason that starts a sentence, `NO_STOP`
//! for a reason with a sentence after it), where its language does.
//!
//! English is what the app is written in; German, French and Italian are
//! translations of it (`locales/de`, `fr`, `it`, the same files and ids). A message a translation has not yet, or has with other
//! arguments than the English, shows in English, so new and changed text needs
//! nothing of a translation. `scripts/words-translate.py` lists what is new or
//! has changed and takes the translations in.
//! Debug builds and the harness switch to two test languages made from the English: [`Language::Accented`]
//! (every letter accented, about a third longer, in brackets: any English left
//! on screen was missed, and a box too narrow for a longer language shows) and
//! [`Language::Ids`] (each message's id: point at a screenshot, find the line).
//!
//! The products' names are terms the catalogue writes as `{ -app }`, `{ -apps }`,
//! `{ -pdm }` and `{ -link }`, supplied from `cad-brand` as it loads; a
//! name typed in a file does not compile.

// `make words-check` only: a Text or a Msg passed by reference refused (NotWords)
#![cfg_attr(words_check, feature(auto_traits, negative_impls))]
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::types::FluentNumber;
use fluent_bundle::{FluentArgs, FluentError, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/messages.rs"));
}
pub use generated::*;
use generated::{DE, FR, IT, PLAIN, SOURCES};

/// Names in a sentence as the language lists them: "Plate", "Plate and
/// Pin", "Plate, Pin and Bolt". Every list of names a text shows is made
/// here, so no file joins them with words of its own.
pub fn and_list<S: AsRef<str>>(names: &[S]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [first @ .., last] => {
            let first: Vec<&str> = first.iter().map(AsRef::as_ref).collect();
            app::list_and(first.join(app::LIST_SEPARATOR.text()), last.as_ref()).to_string()
        }
    }
}

/// [`and_list`] as a text, drawn in whichever language shows when it is
/// drawn: what a process sends to another that draws it (the engine's
/// sentences).
pub fn and_list_text<S: AsRef<str>>(names: &[S]) -> Text {
    match names {
        [] => Text::verbatim(""),
        [one] => Text::verbatim(one.as_ref().to_owned()),
        [first @ .., last] => app::list_and(listed_text(first), last.as_ref()),
    }
}

/// [`or_list`] as a text, as [`and_list_text`].
pub fn or_list_text<S: AsRef<str>>(names: &[S]) -> Text {
    match names {
        [] => Text::verbatim(""),
        [one] => Text::verbatim(one.as_ref().to_owned()),
        [first @ .., last] => app::list_or(listed_text(first), last.as_ref()),
    }
}

/// [`and_list_text`] of texts that are sentences or words of the catalogue
/// themselves ("12 curves", "3 points"): each drawn in the language showing.
pub fn and_list_of(items: &[Text]) -> Text {
    match items {
        [] => Text::verbatim(""),
        [one] => one.clone(),
        [first @ .., last] => {
            let mut items = first.iter().cloned();
            let head = items.next().unwrap_or_default();
            let listed = items.fold(head, app::list_next);
            app::list_and(listed, last.clone())
        }
    }
}

/// Texts one after another with the language's separator between them and
/// no "and": "Width 20 and 30, Depth 5 and 8", each drawn in the language
/// showing.
pub fn listed_of(items: &[Text]) -> Text {
    let mut items = items.iter().cloned();
    let head = items.next().unwrap_or_default();
    items.fold(head, app::list_next)
}

/// A text already drawn, put inside a sentence or after a comma by code: in
/// lower case, but in German, whose nouns keep their capitals. A message lowers
/// its own arguments (`LOWER`): this is for what no message puts together.
pub fn lowered(text: &str) -> String {
    match showing() {
        Language::De => text.to_owned(),
        _ => text.to_lowercase(),
    }
}

/// [`lowered`], the first letter alone: a sentence after a colon, whose names
/// keep their capitals.
pub fn lowered_first(text: &str) -> String {
    let mut letters = text.chars();
    match (showing(), letters.next()) {
        (Language::De, _) | (_, None) => text.to_owned(),
        (_, Some(first)) => first.to_lowercase().chain(letters).collect(),
    }
}

/// A sentence sent with no id, which no other language can show: written to
/// the file `CAD_WORDS_AUDIT` names, a line each (`where<TAB>text`), when
/// it is set. What is left to move into the catalogue; a
/// name or a number (no space) is not written.
#[doc(hidden)]
pub fn audit(at: &str, text: &str) {
    static FILE: OnceLock<Option<std::sync::Mutex<std::fs::File>>> = OnceLock::new();
    let file = FILE.get_or_init(|| {
        let path = std::env::var_os("CAD_WORDS_AUDIT")?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        Some(std::sync::Mutex::new(file))
    });
    let Some(file) = file else { return };
    if !text.trim().contains(' ') {
        return;
    }
    use std::io::Write;
    if let Ok(mut f) = file.lock() {
        let _ = writeln!(f, "{at}\t{}", text.replace('\n', " "));
    }
}

/// Names one after another with the language's separator between them.
fn listed_text<S: AsRef<str>>(names: &[S]) -> Text {
    let mut names = names.iter();
    let first = names.next().map_or("", |n| n.as_ref());
    names.fold(Text::verbatim(first.to_owned()), |before, next| {
        app::list_next(before, next.as_ref())
    })
}

/// Names in a sentence, three at most and the rest counted: "Plate",
/// "Plate and Pin", "Plate, Pin and Bolt", "Plate, Pin, Bolt and 2 more"
/// (Imbrex's lists of items), drawn in the language showing.
pub fn few_names_text<S: AsRef<str>>(names: &[S]) -> Text {
    const SHOWN: usize = 3;
    if names.len() <= SHOWN {
        return and_list_text(names);
    }
    app::names_and_more(names.len() - SHOWN, listed_text(&names[..SHOWN]))
}

/// Names in a sentence as a choice among them: "Plate", "Plate or Pin",
/// "Plate, Pin or Bolt".
pub fn or_list<S: AsRef<str>>(names: &[S]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [first @ .., last] => {
            let first: Vec<&str> = first.iter().map(AsRef::as_ref).collect();
            app::list_or(first.join(app::LIST_SEPARATOR.text()), last.as_ref()).to_string()
        }
    }
}

/// A language the catalogue can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    /// British English, the catalogue as written.
    EnGb,
    De,
    Fr,
    It,
    /// A test language: the English with every letter accented, its vowels
    /// doubled (about a third longer) and each text in brackets.
    Accented,
    /// A test language: each message's id in place of its text.
    Ids,
}

impl Language {
    pub const ALL: [Language; 6] = [
        Language::EnGb,
        Language::De,
        Language::Fr,
        Language::It,
        Language::Accented,
        Language::Ids,
    ];

    /// The ones a user chooses among: all but the test languages.
    pub const SPOKEN: [Language; 4] = [Language::EnGb, Language::De, Language::Fr, Language::It];

    /// Its code: a language tag, the test languages' made up.
    pub fn code(self) -> &'static str {
        match self {
            Language::EnGb => "en-GB",
            Language::De => "de",
            Language::Fr => "fr",
            Language::It => "it",
            Language::Accented => "en-XA",
            Language::Ids => "en-XI",
        }
    }

    /// The language a code or a test language's name means.
    pub fn from_code(code: &str) -> Option<Language> {
        match code {
            "accented" => Some(Language::Accented),
            "ids" => Some(Language::Ids),
            _ => Language::ALL
                .into_iter()
                .find(|l| l.code().eq_ignore_ascii_case(code)),
        }
    }

    /// Its name in itself, as a list of languages shows it whatever
    /// language shows: who cannot read this one finds their own.
    pub fn name(self) -> &'static str {
        match self {
            Language::EnGb => "English",
            Language::De => "Deutsch",
            Language::Fr => "Français",
            Language::It => "Italiano",
            Language::Accented => "Accented",
            Language::Ids => "Ids",
        }
    }

    /// The language to show for the languages a system prefers, best first
    /// (`de-AT`, `fr_CA.UTF-8`): the first the app has, whatever the country.
    /// English where it has none of them.
    pub fn preferred<S: AsRef<str>>(tags: impl IntoIterator<Item = S>) -> Language {
        tags.into_iter()
            .find_map(|tag| {
                let tag = tag.as_ref();
                let end = tag.find(['-', '_', '.', '@']).unwrap_or(tag.len());
                Language::SPOKEN
                    .into_iter()
                    .find(|l| l.code()[..2].eq_ignore_ascii_case(&tag[..end]))
            })
            .unwrap_or(Language::EnGb)
    }

    /// Whether it is one of the test languages, which only debug builds and
    /// the harness show.
    pub fn is_test(self) -> bool {
        matches!(self, Language::Accented | Language::Ids)
    }

    /// Its place in [`Language::ALL`].
    fn index(self) -> usize {
        self as usize
    }

    /// Its files, by name, over the English's.
    fn translation(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Language::De => DE,
            Language::Fr => FR,
            Language::It => IT,
            Language::EnGb | Language::Accented | Language::Ids => SOURCES,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static LOADED: [OnceLock<Catalogue>; Language::ALL.len()] =
    [const { OnceLock::new() }; Language::ALL.len()];

/// The language showing: British English until [`set_language`] says another.
pub fn language() -> Language {
    let at = usize::from(CURRENT.load(Ordering::Relaxed));
    Language::ALL.get(at).copied().unwrap_or(Language::EnGb)
}

/// Shows another language from the next text asked for. The app redraws
/// every window after it, so every view asks again.
pub fn set_language(language: Language) {
    CURRENT.store(language.index() as u8, Ordering::Relaxed);
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Whether this computer is set to Switzerland or Liechtenstein
/// ([`set_region`]).
static SWISS: AtomicBool = AtomicBool::new(false);

/// The region the system is set to (`de-CH`, `it_CH.UTF-8`), told once as the
/// app starts: German and Italian are written with a decimal comma but in
/// Switzerland and Liechtenstein, where they have a point.
pub fn set_region(locale: &str) {
    let tag = locale.split(['.', '@']).next().unwrap_or_default();
    let swiss = tag
        .split(['-', '_'])
        .skip(1)
        .any(|p| p.eq_ignore_ascii_case("CH") || p.eq_ignore_ascii_case("LI"));
    SWISS.store(swiss, Ordering::Relaxed);
}

impl Language {
    /// Whether it writes one and a half `1,5`.
    pub fn decimal_comma(self) -> bool {
        match self {
            Language::De | Language::It => !SWISS.load(Ordering::Relaxed),
            Language::Fr => true,
            Language::EnGb | Language::Accented | Language::Ids => false,
        }
    }

    /// `kept`, a number or an expression as the app keeps it, as this
    /// language writes it. One character for one, so a caret or a span in one
    /// is the same in the other.
    fn number(self, kept: &str) -> Cow<'_, str> {
        if self.decimal_comma() && kept.contains(['.', ',']) {
            Cow::Owned(swapped(kept, &[('.', ','), (',', ';')]))
        } else {
            Cow::Borrowed(kept)
        }
    }
}

fn swapped(s: &str, pairs: &[(char, char)]) -> String {
    s.chars()
        .map(|c| pairs.iter().find(|(from, _)| *from == c).map_or(c, |p| p.1))
        .collect()
}

/// Whether numbers are shown and typed with a comma now.
pub fn decimal_comma() -> bool {
    showing().decimal_comma()
}

/// What is typed or pasted in a field that takes a number, as the app keeps
/// it: a point for a decimal comma, a comma for the `;` that then parts a
/// function's arguments (`max(1,5; 2)` is `max(1.5, 2)`). A point typed stays
/// one. Unchanged where the language writes a point.
pub fn kept_number(typed: &str) -> Cow<'_, str> {
    if decimal_comma() && typed.contains([',', ';']) {
        Cow::Owned(swapped(typed, &[(',', '.'), (';', ',')]))
    } else {
        Cow::Borrowed(typed)
    }
}

/// A number or an expression to be read by a person: `1.5 mm`, `=max(a, 2.5)`.
///
/// The app keeps, sends, saves and reads back numbers with a point whatever
/// language it is shown in, so a part saved in one opens the same in another. This holds the text so and writes the language's decimal
/// mark only as it is drawn: `Display` in the language showing, an argument of
/// a message in that message's, so what is logged or answered in English keeps
/// its point. Pass it to a message by value.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Shown(String);

impl Shown {
    /// `kept`: a number or an expression as the app keeps it.
    pub fn new(kept: impl Into<String>) -> Shown {
        Shown(kept.into())
    }

    /// Several values one after another, a point's: `1, 2.5, 3 mm`, which a
    /// language with a decimal comma parts with `;` (`1; 2,5; 3 mm`).
    pub fn list(values: impl IntoIterator<Item = Shown>) -> Shown {
        let kept: Vec<String> = values.into_iter().map(|v| v.0).collect();
        Shown(kept.join(", "))
    }

    /// As the app keeps it.
    pub fn kept(&self) -> &str {
        &self.0
    }
}

/// Compared as kept, whatever language shows.
impl PartialEq<str> for Shown {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for Shown {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&showing().number(&self.0))
    }
}

/// A number that changes with every [`set_language`]: code that stores a
/// sentence made from a message compares it to know the sentence is stale.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

thread_local! {
    /// The language [`in_language`] shows on this thread while it runs.
    static HERE: Cell<Option<Language>> = const { Cell::new(None) };
}

/// Runs `f` with every message it formats in English whatever shows: a log
/// line, the Terminal's answer, a file. Nested calls are fine.
pub fn in_english<R>(f: impl FnOnce() -> R) -> R {
    in_language(Language::EnGb, f)
}

/// Runs `f` with every message it formats on this thread in `language`,
/// whatever shows elsewhere: what a test runs another language in without
/// changing what the tests beside it read. Nested calls are fine.
pub fn in_language<R>(language: Language, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Language>);
    impl Drop for Restore {
        fn drop(&mut self) {
            HERE.with(|e| e.set(self.0));
        }
    }
    let _restore = Restore(HERE.with(|e| e.replace(Some(language))));
    f()
}

/// The English of the message `id` with its arguments as given: for a
/// program checking that a sentence moved into the catalogue reads as the code
/// wrote it. Not for the app, which asks by constant or function.
#[doc(hidden)]
pub fn english_of(id: &str, args: &[(&str, &str)]) -> Option<String> {
    let c = catalogue(Language::EnGb);
    c.bundle.get_message(id)?;
    let args: Vec<(Cow<'static, str>, Arg)> = args
        .iter()
        .map(|(n, v)| {
            (
                Cow::Owned((*n).to_owned()),
                Arg::Str(Cow::Owned((*v).to_owned())),
            )
        })
        .collect();
    Some(c.format(id, &args).into_owned())
}

/// A command's title in the language showing, by its id (`file.new`); `None`
/// where the catalogue has none.
pub fn command_title(command: &str) -> Option<&'static str> {
    current().titles().get(command).copied()
}

/// A command's title by its id as a [`Text`]: drawn in the language showing
/// whenever it is drawn, so it can be kept (a failure naming the command).
pub fn command_text(command: impl Into<Cow<'static, str>>) -> Text {
    Text(Repr::Title(command.into()))
}

/// A command's title in English whatever shows.
pub fn command_title_english(command: &str) -> Option<&'static str> {
    catalogue(Language::EnGb).titles().get(command).copied()
}

/// The other words a command is found by in the palette, in the language
/// showing: its title's `.keywords`, separated by commas in the catalogue.
/// None where it has none.
pub fn command_keywords(command: &str) -> &'static [&'static str] {
    current().keywords().get(command).map_or(&[], Vec::as_slice)
}

/// A command's keywords in English whatever shows: the palette finds a
/// command by its English words in every language, and the Terminal reads
/// them.
pub fn command_keywords_english(command: &str) -> &'static [&'static str] {
    catalogue(Language::EnGb)
        .keywords()
        .get(command)
        .map_or(&[], Vec::as_slice)
}

/// The ids of every command the catalogue has a title for.
pub fn titled_commands() -> impl Iterator<Item = &'static str> {
    catalogue(Language::EnGb)
        .titles()
        .keys()
        .map(String::as_str)
}

/// A message without arguments: a constant `build.rs` writes for each. It is
/// its place in the catalogue's list of them, so its text is found at once
/// however often a view asks, and its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Msg {
    index: u32,
    id: &'static str,
}

/// [`Msg::typed`]'s index: no message's.
const TYPED: u32 = u32::MAX;

impl Msg {
    pub(crate) const fn new(index: u32, id: &'static str) -> Msg {
        Msg { index, id }
    }

    /// A text the same in every language: a name the user gave (a sketch
    /// template's variable, where a field's label is a message) or a test's
    /// fixture (a contract broken on purpose); never the app's own words.
    pub const fn typed(text: &'static str) -> Msg {
        Msg {
            index: TYPED,
            id: text,
        }
    }

    /// Its id in the catalogue; a typed text's, the text.
    pub fn id(self) -> &'static str {
        self.id
    }

    /// Its text in the language showing.
    pub fn text(self) -> &'static str {
        current().plain(self)
    }

    /// Its text in English whatever shows: for a log line, the Terminal or a file.
    pub fn english(self) -> &'static str {
        catalogue(Language::EnGb).plain(self)
    }

    /// Whether it says nothing ([`app::EMPTY`]): an optional text not given.
    pub fn is_empty(self) -> bool {
        self.english().is_empty()
    }

    /// Whether `text` is this message in any language shown this session:
    /// for a sentence kept where the message is not, such as an undo step's
    /// name in the engine's history, told apart by it after a language change.
    pub fn made(self, text: &str) -> bool {
        LOADED
            .iter()
            .filter_map(OnceLock::get)
            .any(|c| c.plain(self) == text)
    }
}

/// The name of a step of a document's Undo, as it is sent to the engine, kept
/// and compared: English whatever shows, so a document says the same of itself
/// in every language. Made from a message, never from the text
/// one shows, which the compiler refuses; [`shown_step`] draws it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct StepName(String);

/// The steps named in this session, by their English: what [`shown_step`] draws.
static STEPS: Mutex<BTreeMap<String, Text>> = Mutex::new(BTreeMap::new());
/// How many of them are kept.
const STEPS_KEPT: usize = 4096;

impl StepName {
    /// A name no message says: the engine's own, a script's, a test's.
    pub fn plain(name: impl Into<String>) -> Self {
        StepName(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The step in a sentence, which says it in the language showing.
    pub fn said(&self) -> Text {
        steps()
            .get(&self.0)
            .cloned()
            .unwrap_or_else(|| Text::verbatim(self.0.clone()))
    }
}

/// [`STEPS`], held.
fn steps() -> std::sync::MutexGuard<'static, BTreeMap<String, Text>> {
    // nothing is left half done by a panic while it is held
    STEPS.lock().unwrap_or_else(|e| e.into_inner())
}

impl PartialEq<str> for StepName {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for StepName {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl From<StepName> for String {
    fn from(name: StepName) -> Self {
        name.0
    }
}

impl From<Text> for StepName {
    fn from(said: Text) -> Self {
        let name = said.english();
        let mut steps = steps();
        if steps.len() < STEPS_KEPT || steps.contains_key(&name) {
            steps.insert(name.clone(), said);
        }
        StepName(name)
    }
}

impl From<Msg> for StepName {
    fn from(said: Msg) -> Self {
        Text::from(said).into()
    }
}

/// The step called `name` as the language showing says it: one this session
/// named, else as it is kept (the engine's own, one of another session).
pub fn shown_step(name: &str) -> String {
    steps()
        .get(name)
        .map_or_else(|| name.to_owned(), |t| t.render().into_owned())
}

/// Nothing said: [`app::EMPTY`].
impl Default for Msg {
    fn default() -> Self {
        app::EMPTY
    }
}

impl PartialEq<str> for Msg {
    fn eq(&self, other: &str) -> bool {
        self.text() == other
    }
}

impl PartialEq<&str> for Msg {
    fn eq(&self, other: &&str) -> bool {
        self.text() == *other
    }
}

impl PartialEq<Msg> for str {
    fn eq(&self, other: &Msg) -> bool {
        self == other.text()
    }
}

impl PartialEq<Msg> for &str {
    fn eq(&self, other: &Msg) -> bool {
        *self == other.text()
    }
}

impl PartialEq<Msg> for String {
    fn eq(&self, other: &Msg) -> bool {
        self.as_str() == other.text()
    }
}

/// Whether a text is that message: by its English, as two texts are compared.
impl PartialEq<Msg> for Text {
    fn eq(&self, other: &Msg) -> bool {
        self.english() == other.english()
    }
}

impl fmt::Display for Msg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

/// A message with its arguments, or a text shown as it is: what is kept to be
/// drawn later, so it draws in whichever language shows then.
#[derive(Clone, Debug)]
pub struct Text(Repr);

/// Two texts are equal when they read the same in English: a sentence from
/// the catalogue and the same sentence shown as it is are one.
impl PartialEq for Text {
    fn eq(&self, other: &Text) -> bool {
        self.english() == other.english()
    }
}

impl Eq for Text {}

/// No words: an optional text not given.
impl Default for Text {
    fn default() -> Text {
        Text::verbatim("")
    }
}

#[derive(Clone, Debug)]
enum Repr {
    Plain(Msg),
    With {
        id: Cow<'static, str>,
        args: Vec<(Cow<'static, str>, Arg)>,
    },
    Verbatim(Cow<'static, str>),
    /// A command's title by its id (`edit.undo`): the catalogue's in the
    /// language showing as it is drawn, its id where there is none.
    Title(Cow<'static, str>),
}

impl Text {
    pub(crate) fn with(id: &'static str, args: Vec<(&'static str, Arg)>) -> Text {
        Text(Repr::With {
            id: Cow::Borrowed(id),
            args: args
                .into_iter()
                .map(|(n, a)| (Cow::Borrowed(n), a))
                .collect(),
        })
    }

    /// A text shown as it is in every language: a name, a number, a file's
    /// path, or a sentence that is not in the catalogue yet (the engine's).
    pub fn verbatim(text: impl Into<Cow<'static, str>>) -> Text {
        Text(Repr::Verbatim(text.into()))
    }

    /// Whether its English has `pattern` in it, whatever language shows: for
    /// tests, which read what a message says, and a check on a text that may
    /// have come with no id. Code that acts on a message asks by its
    /// [`id`](Text::id) where it can ([`Text::is`]): a reworded message keeps
    /// its id.
    pub fn contains(&self, pattern: &str) -> bool {
        self.english().contains(pattern)
    }

    /// Whether it says nothing (in English: no language fills an empty text).
    pub fn is_empty(&self) -> bool {
        self.english().is_empty()
    }

    /// The text with `f` applied to each piece of it that is not the
    /// catalogue's: a text shown as it is, and each argument given as text,
    /// at every depth. How a process puts names into a sentence it made with
    /// marks in their place (the engine's `{body:3}`, a body's label) and
    /// leaves the sentence the catalogue's.
    pub fn mapped(&self, f: &dyn Fn(&str) -> String) -> Text {
        match &self.0 {
            Repr::Verbatim(t) => Text::verbatim(f(t)),
            Repr::Plain(_) | Repr::Title(_) => self.clone(),
            Repr::With { id, args } => Text(Repr::With {
                id: id.clone(),
                args: args
                    .iter()
                    .map(|(n, a)| {
                        let a = match a {
                            Arg::Str(s) => Arg::Str(Cow::Owned(f(s))),
                            Arg::Num(x) => Arg::Num(*x),
                            Arg::Shown(s) => Arg::Shown(s.clone()),
                            Arg::Text(t) => Arg::Text(Box::new(t.mapped(f))),
                        };
                        (n.clone(), a)
                    })
                    .collect(),
            }),
        }
    }

    /// Whether its English starts with `pattern`, as [`Text::contains`].
    pub fn starts_with(&self, pattern: &str) -> bool {
        self.english().starts_with(pattern)
    }

    /// Whether its English ends with `pattern`, as [`Text::contains`].
    pub fn ends_with(&self, pattern: &str) -> bool {
        self.english().ends_with(pattern)
    }

    /// Whether it is message `m`: by its id, or a text shown as it is that
    /// reads as `m`'s English (what an engine sent before sentences had ids).
    pub fn is(&self, m: Msg) -> bool {
        match &self.0 {
            Repr::Verbatim(s) => s == m.english(),
            Repr::Title(_) => false,
            _ => self.id() == Some(m.id),
        }
    }

    /// Its id in the catalogue; `None` for a text shown as it is.
    pub fn id(&self) -> Option<&str> {
        match &self.0 {
            Repr::Plain(m) => Some(m.id),
            Repr::With { id, .. } => Some(id),
            Repr::Verbatim(_) | Repr::Title(_) => None,
        }
    }

    /// The sentence in the language showing.
    pub fn render(&self) -> Cow<'static, str> {
        self.render_in(current())
    }

    /// The sentence in English whatever shows: for a log line, the Terminal
    /// or a file.
    pub fn english(&self) -> String {
        self.render_in(catalogue(Language::EnGb)).into_owned()
    }

    fn render_in(&self, c: &'static Catalogue) -> Cow<'static, str> {
        match &self.0 {
            Repr::Plain(m) => Cow::Borrowed(c.plain(*m)),
            Repr::With { id, args } => c.format(id, args),
            Repr::Verbatim(s) => s.clone(),
            Repr::Title(id) => match c.titles().get(id.as_ref()) {
                Some(t) => Cow::Borrowed(*t),
                None => id.clone(),
            },
        }
    }
}

impl From<Msg> for Text {
    fn from(m: Msg) -> Text {
        Text(Repr::Plain(m))
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render())
    }
}

/// By its English, whatever language shows, as [`Text::contains`].
impl PartialEq<str> for Text {
    fn eq(&self, other: &str) -> bool {
        self.english() == other
    }
}

impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        self.english() == *other
    }
}

impl PartialEq<String> for Text {
    fn eq(&self, other: &String) -> bool {
        self.english() == other.as_str()
    }
}

/// A message's argument: text, a number (which a plural chooses by), or
/// another message, drawn in the same language.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Str(Cow<'static, str>),
    Num(f64),
    /// A value written out, as the app keeps it ([`Shown`]).
    Shown(String),
    Text(Box<Text>),
}

/// What a message's argument can be made from. Anything shown by reference
/// (`&name`, `&path.display()`, `&count`) is its text as Rust displays it, so a
/// sentence moved into the catalogue reads as it did; a number by value is a
/// number, which a plural chooses by; a [`Msg`] or a [`Text`] by value is drawn
/// in the same language as the sentence round it.
pub trait IntoArg {
    /// The argument.
    fn into_arg(self) -> Arg;
}

/// What an argument passed by reference may be: anything shown with `Display`
/// but a [`Text`], a [`Msg`] or a [`Shown`], which pass by value so they nest
/// and follow the language. Every type is one in a normal build, as stable Rust cannot leave
/// them out of a blanket impl; `make words-check` makes it the auto trait
/// in `words_check.rs`, which none of them is.
#[cfg(not(words_check))]
pub trait NotWords {}
#[cfg(not(words_check))]
impl<T: ?Sized> NotWords for T {}
// a file of its own: an auto trait's syntax is refused on stable even where a
// cfg leaves it out, and a module file not loaded is never read
#[cfg(words_check)]
mod words_check;
#[cfg(words_check)]
pub use words_check::NotWords;

impl<T: fmt::Display + NotWords + ?Sized> IntoArg for &T {
    fn into_arg(self) -> Arg {
        let said = self.to_string();
        // a Text or a Msg passed by reference is drawn now, in the language
        // showing, and never again: pass it by value to nest it. Only `make
        // words-check` refuses it at compile time, so the audit says it here.
        let name = std::any::type_name::<T>();
        let by_value = [
            std::any::type_name::<Text>(),
            std::any::type_name::<Msg>(),
            std::any::type_name::<Shown>(),
        ];
        if by_value.contains(&name) {
            audit("frozen", &format!("{name}: {said}"));
        }
        Arg::Str(Cow::Owned(said))
    }
}

impl IntoArg for String {
    fn into_arg(self) -> Arg {
        Arg::Str(Cow::Owned(self))
    }
}

impl IntoArg for Cow<'static, str> {
    fn into_arg(self) -> Arg {
        Arg::Str(self)
    }
}

impl IntoArg for Msg {
    fn into_arg(self) -> Arg {
        Arg::Text(Box::new(self.into()))
    }
}

impl IntoArg for Text {
    fn into_arg(self) -> Arg {
        Arg::Text(Box::new(self))
    }
}

impl IntoArg for Arg {
    fn into_arg(self) -> Arg {
        self
    }
}

/// A number by its digits, so it reads as Rust displays it: an `f32`'s 0.1 is
/// 0.1, not 0.10000000149011612, and a whole number longer than an `f64` holds
/// keeps its digits, as text.
fn number_arg(said: String) -> Arg {
    match said.parse::<f64>() {
        Ok(n) if n.to_string() == said => Arg::Num(n),
        _ => Arg::Str(Cow::Owned(said)),
    }
}

macro_rules! number_args {
    ($($t:ty),*) => {$(
        impl IntoArg for $t {
            fn into_arg(self) -> Arg {
                number_arg(self.to_string())
            }
        }
    )*};
}
number_args!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize, f32, f64);

impl IntoArg for Shown {
    fn into_arg(self) -> Arg {
        Arg::Shown(self.0)
    }
}

/// A number that is a value, which [`comma`] writes with its language's
/// decimal mark. Grouping, which the app never does, marks it: a text that
/// reads as a number (a version, 0.4) is one for its plural alone, and stays
/// as written. A whole number has no decimal mark to write and goes unmarked:
/// Fluent holds the marks of two numbers to each other too, so a count that
/// carried one was no longer the `[0]` or `[1]` a message chooses by.
fn a_value(mut n: FluentNumber) -> FluentValue<'static> {
    if n.as_string().contains('.') {
        n.options.use_grouping = false;
    }
    FluentValue::Number(n)
}

/// A value in a message, with its language's decimal mark; anything else as
/// it is.
fn comma(value: &FluentValue, language: Language) -> Option<String> {
    match value {
        FluentValue::Number(n) if !n.options.use_grouping => {
            Some(language.number(&n.as_string()).into_owned())
        }
        _ => None,
    }
}

/// One language's catalogue, loaded the first time it is asked for. It stays
/// in memory for the session (a few hundred KB), so the `&'static str` a
/// message without arguments gives is still valid after a language change.
struct Catalogue {
    language: Language,
    bundle: FluentBundle<FluentResource>,
    /// Every message without arguments, in `PLAIN`'s order ([`Msg`]'s index).
    plain: OnceLock<Vec<&'static str>>,
    titles: OnceLock<HashMap<String, &'static str>>,
    /// Every command's keywords, by its id (`Catalogue::keywords`).
    keywords: OnceLock<HashMap<String, Vec<&'static str>>>,
}

fn catalogue(language: Language) -> &'static Catalogue {
    LOADED[language.index()].get_or_init(|| Catalogue::load(language))
}

/// The language of what this thread draws now ([`in_language`]'s, else the
/// one showing).
fn showing() -> Language {
    HERE.with(Cell::get).unwrap_or_else(language)
}

fn current() -> &'static Catalogue {
    catalogue(showing())
}

impl Catalogue {
    fn load(language: Language) -> Catalogue {
        let id: LanguageIdentifier = language
            .code()
            .parse()
            .expect("every language's code is a language tag");
        let mut bundle = FluentBundle::new_concurrent(vec![id]);
        // Fluent puts invisible direction marks round every argument unless
        // told not to: every sentence with an argument would differ from the
        // one the code wrote by two characters. A language
        // written right to left will want them back.
        bundle.set_use_isolating(false);
        match language {
            Language::De => bundle.set_formatter(Some(|v, _| comma(v, Language::De))),
            Language::Fr => bundle.set_formatter(Some(|v, _| comma(v, Language::Fr))),
            Language::It => bundle.set_formatter(Some(|v, _| comma(v, Language::It))),
            Language::EnGb | Language::Accented | Language::Ids => {}
        }
        if language == Language::Accented {
            bundle.set_transform(Some(accented));
        }
        // A message lowers a word it puts inside its sentence ("Search
        // { LOWER($plural) }"): English's choice, which a language that keeps
        // the capital (German's nouns) leaves out. Code never lowers a text
        // it passes to a message.
        bundle
            .add_function("LOWER", |positional, _| match positional.first() {
                Some(FluentValue::String(s)) => FluentValue::from(s.to_lowercase()),
                Some(v) => v.clone(),
                None => FluentValue::None,
            })
            .expect("LOWER is the catalogue's first function");
        // A sentence put after another lowers its first letter alone, so a
        // name inside it ("click Body1") keeps its capital.
        bundle
            .add_function("LOWER_FIRST", |positional, _| match positional.first() {
                Some(FluentValue::String(s)) => {
                    let mut c = s.chars();
                    FluentValue::from(match c.next() {
                        Some(f) => f.to_lowercase().chain(c).collect::<String>(),
                        None => String::new(),
                    })
                }
                Some(v) => v.clone(),
                None => FluentValue::None,
            })
            .expect("LOWER_FIRST is a function of its own");
        bundle
            .add_function("UPPER_FIRST", |positional, _| match positional.first() {
                Some(FluentValue::String(s)) => {
                    let mut c = s.chars();
                    FluentValue::from(match c.next() {
                        Some(f) => f.to_uppercase().chain(c).collect::<String>(),
                        None => String::new(),
                    })
                }
                Some(v) => v.clone(),
                None => FluentValue::None,
            })
            .expect("UPPER_FIRST is a function of its own");
        // A reason put before a sentence of its own drops its full stop
        // ("…changed: { NO_STOP($why) }. Commit again"), so a reason that
        // ends in one is not said with two.
        bundle
            .add_function("NO_STOP", |positional, _| match positional.first() {
                Some(FluentValue::String(s)) => {
                    FluentValue::from(s.trim_end_matches('.').to_owned())
                }
                Some(v) => v.clone(),
                None => FluentValue::None,
            })
            .expect("NO_STOP is a function of its own");
        // the system's file browser, as its system names it ("Show in Finder")
        let files_app = if cfg!(target_os = "macos") {
            "Finder"
        } else if cfg!(windows) {
            "Explorer"
        } else {
            "Files"
        };
        let names = format!(
            "-app = {}\n-apps = {}\n-pdm = {}\n-link = {}\n-files-app = {files_app}\n",
            cad_brand::APP,
            cad_brand::APPS,
            cad_brand::PDM,
            cad_brand::LINK
        );
        let names = FluentResource::try_new(names).expect("the products' names are text");
        bundle
            .add_resource(names)
            .expect("the products' names are the only terms of theirs");
        for (file, source) in language.translation() {
            // build.rs read each file and refused one that does not parse or
            // repeats an id, so neither fails here
            let resource = FluentResource::try_new((*source).to_owned())
                .unwrap_or_else(|(_, e)| panic!("{file}.ftl does not parse: {e:?}"));
            bundle
                .add_resource(resource)
                .unwrap_or_else(|e| panic!("{file}.ftl: {e:?}"));
        }
        Catalogue {
            language,
            bundle,
            plain: OnceLock::new(),
            titles: OnceLock::new(),
            keywords: OnceLock::new(),
        }
    }

    /// The English, for a message this translation has not yet.
    fn english(&self) -> Option<&'static Catalogue> {
        (self.language != Language::EnGb).then(|| catalogue(Language::EnGb))
    }

    /// The text of a message without arguments.
    fn plain(&'static self, m: Msg) -> &'static str {
        if m.index == TYPED {
            return m.id;
        }
        self.plain_at(m.index as usize)
    }

    /// The text of the message at `index` in `PLAIN`: all of them are made
    /// the first time one is asked for.
    fn plain_at(&'static self, index: usize) -> &'static str {
        let all = self
            .plain
            .get_or_init(|| PLAIN.iter().map(|id| self.format_plain(id)).collect());
        all.get(index).copied().unwrap_or("")
    }

    /// Every command's keywords, made the first time one is asked for. Not
    /// decorated as the test language's sentences are: a bracket is not a
    /// letter anyone types.
    fn keywords(&'static self) -> &'static HashMap<String, Vec<&'static str>> {
        self.keywords.get_or_init(|| {
            PLAIN
                .iter()
                .filter_map(|id| {
                    let command = id.strip_prefix("cmd-")?;
                    let pattern = self
                        .bundle
                        .get_message(id)?
                        .get_attribute("keywords")?
                        .value();
                    let mut errors = Vec::new();
                    let text = self.bundle.format_pattern(pattern, None, &mut errors);
                    report(id, &errors);
                    let words = text
                        .split(',')
                        .map(str::trim)
                        .filter(|w| !w.is_empty())
                        .map(|w| &*Box::leak(w.to_owned().into_boxed_str()))
                        .collect();
                    Some((command.replace('-', "."), words))
                })
                .collect()
        })
    }

    fn titles(&'static self) -> &'static HashMap<String, &'static str> {
        self.titles.get_or_init(|| {
            PLAIN
                .iter()
                .enumerate()
                .filter_map(|(i, id)| {
                    id.strip_prefix("cmd-")
                        .map(|c| (c.replace('-', "."), self.plain_at(i)))
                })
                .collect()
        })
    }

    fn format_plain(&'static self, id: &'static str) -> &'static str {
        // nothing is nothing in every language, the test ones too
        if id == app::EMPTY.id() {
            return "";
        }
        if self.language == Language::Ids {
            return id;
        }
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            return match self.english() {
                Some(english) => english.format_plain(id),
                None => id,
            };
        };
        let mut errors = Vec::new();
        let text = self.bundle.format_pattern(pattern, None, &mut errors);
        report(id, &errors);
        match self.decorate(text) {
            Cow::Borrowed(s) => s,
            Cow::Owned(s) => Box::leak(s.into_boxed_str()),
        }
    }

    fn format(&'static self, id: &str, args: &[(Cow<'static, str>, Arg)]) -> Cow<'static, str> {
        self.format_round(id, args, self)
    }

    /// [`Catalogue::format`], the texts among its arguments drawn by `inner`:
    /// a message this translation has not is said in English round what it
    /// was given, which stays in the language showing.
    fn format_round(
        &'static self,
        id: &str,
        args: &[(Cow<'static, str>, Arg)],
        inner: &'static Catalogue,
    ) -> Cow<'static, str> {
        if self.language == Language::Ids {
            return Cow::Owned(id.to_owned());
        }
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            return match self.english() {
                Some(english) => english.format_round(id, args, inner),
                None => Cow::Owned(id.to_owned()),
            };
        };
        let mut fluent = FluentArgs::new();
        for (name, arg) in args {
            let value: FluentValue = match arg {
                Arg::Str(s) => value_of(s),
                Arg::Num(n) => a_value(FluentNumber::from(*n)),
                Arg::Shown(s) => match value_of(s) {
                    FluentValue::Number(n) => a_value(n),
                    _ => FluentValue::from(self.language.number(s).into_owned()),
                },
                Arg::Text(t) => FluentValue::from(t.render_in(inner).into_owned()),
            };
            fluent.set(name.as_ref(), value);
        }
        let mut errors = Vec::new();
        let text = self
            .bundle
            .format_pattern(pattern, Some(&fluent), &mut errors);
        report(id, &errors);
        Cow::Owned(self.decorate(one_stop(text)).into_owned())
    }

    /// A test language's mark round each text: brackets, so text cut off at
    /// a box's edge shows.
    fn decorate(&self, text: Cow<'static, str>) -> Cow<'static, str> {
        if self.language == Language::Accented {
            Cow::Owned(format!("[{text}]"))
        } else {
            text
        }
    }
}

/// A text put into another brings its own full stop, or none ("{ $why }. Try
/// again."): at the end of a sentence, one that follows a full stop, a "!" or
/// a "?" is dropped.
fn one_stop(text: Cow<'_, str>) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    let spare = |i: usize| {
        bytes[i] == b'.'
            && i >= 1
            && matches!(bytes[i - 1], b'.' | b'!' | b'?')
            && (i == 1 || !matches!(bytes[i - 2], b'.' | b' ' | b'/'))
            && matches!(bytes.get(i + 1), None | Some(b' ' | b'\n'))
    };
    if !(0..bytes.len()).any(spare) {
        return text;
    }
    let out = text
        .char_indices()
        .filter(|(i, _)| !spare(*i))
        .map(|(_, c)| c)
        .collect();
    Cow::Owned(out)
}

/// An argument given as text: a number to Fluent where it is written as one
/// ("3", "2.50") and reads back exactly so, as a count passed by value is, so
/// a message's plural chooses by `&n` as by `n` (Fluent compares text with a
/// plural's keys by its letters alone); anything else, a name too, is text.
fn value_of(s: &str) -> FluentValue<'_> {
    let numeral = !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'-');
    match numeral.then(|| s.parse::<FluentNumber>()) {
        Some(Ok(n)) if n.as_string() == s => FluentValue::Number(n),
        _ => FluentValue::from(s),
    }
}

fn report(id: &str, errors: &[FluentError]) {
    for e in errors {
        log::warn!("words: {id}: {e:?}");
    }
}

/// The accented test language's letters: each accented, its vowels doubled.
fn accented(s: &str) -> Cow<'_, str> {
    let mut out = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        match c {
            'a' => out.push_str("áá"),
            'e' => out.push_str("éé"),
            'i' => out.push_str("íí"),
            'o' => out.push_str("óó"),
            'u' => out.push_str("úú"),
            'A' => out.push_str("ÁÁ"),
            'E' => out.push_str("ÉÉ"),
            'I' => out.push_str("ÍÍ"),
            'O' => out.push_str("ÓÓ"),
            'U' => out.push_str("ÚÚ"),
            'c' => out.push('ç'),
            'C' => out.push('Ç'),
            'n' => out.push('ñ'),
            'N' => out.push('Ñ'),
            's' => out.push('š'),
            'S' => out.push('Š'),
            'y' => out.push('ý'),
            'Y' => out.push('Ý'),
            'z' => out.push('ž'),
            'Z' => out.push('Ž'),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// A text written out is its English: what a log line, the Terminal's
/// answers and a file keep, the same text whichever language shows. Read
/// back, it is a text shown as it is. A field that crosses to a process
/// that draws it (the engine's answers to the app) is sent by id instead,
/// with [`wire`].
impl serde::Serialize for Text {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.english())
    }
}

/// A [`Text`] sent to the process that draws it: a message
/// of the catalogue as `{"id", "args", "en"}`, its arguments by name, a number
/// as a number and another message as such an object; a text shown as it is
/// as a bare string. `en` is the English, for a reader whose catalogue has no
/// such id (an engine of another build) and for a log reading the JSON. A
/// bare string reads as a text shown as it is, so what was sent before
/// messages had ids still reads. A field is sent this way with
/// `#[serde(with = "cad_words::wire")]` (`wire::option` for an
/// `Option<Text>`, `wire::vec` for a `Vec<Text>`).
pub mod wire {
    use super::{Arg, Cow, Repr, Text};
    use serde::ser::{SerializeMap, SerializeSeq};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    /// The text in its wire form.
    pub struct Sent<'a>(pub &'a Text);

    impl Serialize for Sent<'_> {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let (id, args): (&str, &[(Cow<'static, str>, Arg)]) = match &self.0.0 {
                Repr::Verbatim(text) => {
                    crate::audit("sent", text);
                    return s.serialize_str(text);
                }
                // a command's title goes as its English: no process but the
                // app has the commands
                Repr::Title(_) => return s.serialize_str(&self.0.english()),
                Repr::Plain(m) => (m.id, &[]),
                Repr::With { id, args } => (id, args),
            };
            let mut map = s.serialize_map(Some(if args.is_empty() { 2 } else { 3 }))?;
            map.serialize_entry("id", id)?;
            if !args.is_empty() {
                let args: BTreeMap<&str, SentArg> =
                    args.iter().map(|(n, a)| (n.as_ref(), SentArg(a))).collect();
                map.serialize_entry("args", &args)?;
            }
            map.serialize_entry("en", &self.0.english())?;
            map.end()
        }
    }

    struct SentArg<'a>(&'a Arg);

    impl Serialize for SentArg<'_> {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match self.0 {
                Arg::Str(text) => {
                    crate::audit("argument", text);
                    s.serialize_str(text)
                }
                Arg::Num(n) => s.serialize_f64(*n),
                Arg::Shown(kept) => s.serialize_str(kept),
                Arg::Text(t) => Sent(t).serialize(s),
            }
        }
    }

    pub fn serialize<S: Serializer>(text: &Text, s: S) -> Result<S::Ok, S::Error> {
        Sent(text).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Text, D::Error> {
        Text::deserialize(d)
    }

    /// An `Option<Text>` sent by id.
    pub mod option {
        use super::*;

        pub fn serialize<S: Serializer>(text: &Option<Text>, s: S) -> Result<S::Ok, S::Error> {
            match text {
                Some(t) => s.serialize_some(&Sent(t)),
                None => s.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Text>, D::Error> {
            Option::<Text>::deserialize(d)
        }
    }

    /// A `Vec<Text>` sent by id.
    pub mod vec {
        use super::*;

        pub fn serialize<S: Serializer>(texts: &[Text], s: S) -> Result<S::Ok, S::Error> {
            let mut seq = s.serialize_seq(Some(texts.len()))?;
            for t in texts {
                seq.serialize_element(&Sent(t))?;
            }
            seq.end()
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Text>, D::Error> {
            Vec::<Text>::deserialize(d)
        }
    }
}

/// [`Text`] as read: its English, or its wire form ([`wire`]).
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Wire {
    Shown(String),
    Message {
        id: String,
        #[serde(default)]
        args: BTreeMap<String, WireArg>,
        #[serde(default)]
        en: String,
    },
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum WireArg {
    Num(f64),
    Shown(String),
    Text(Wire),
}

impl Wire {
    fn into_text(self) -> Text {
        match self {
            Wire::Shown(text) => Text::verbatim(text),
            // an id this catalogue has not: its English, as it came
            Wire::Message { id, en, .. }
                if catalogue(Language::EnGb).bundle.get_message(&id).is_none() =>
            {
                Text::verbatim(en)
            }
            Wire::Message { id, args, .. } => Text(Repr::With {
                id: Cow::Owned(id),
                args: args
                    .into_iter()
                    .map(|(n, a)| {
                        let a = match a {
                            WireArg::Num(n) => Arg::Num(n),
                            WireArg::Shown(s) => Arg::Str(Cow::Owned(s)),
                            WireArg::Text(w) => Arg::Text(Box::new(w.into_text())),
                        };
                        (Cow::Owned(n), a)
                    })
                    .collect(),
            }),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Text {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Text, D::Error> {
        Ok(Wire::deserialize(d)?.into_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_put_into_another_leaves_one_full_stop() {
        for (put, reads) in [
            (
                "Select a face.. Not included.",
                "Select a face. Not included.",
            ),
            (
                "It failed: The disk is full..",
                "It failed: The disk is full.",
            ),
            ("Is it open?. Close it.", "Is it open? Close it."),
            ("Wait... Then go", "Wait... Then go"),
            ("../parts/a.b", "../parts/a.b"),
            ("Open .. then", "Open .. then"),
        ] {
            assert_eq!(one_stop(Cow::Borrowed(put)), reads);
        }
    }

    #[test]
    fn a_message_without_arguments_reads_as_written() {
        assert_eq!(app::NOT_BUILT_YET.english(), "Not supported yet");
    }

    #[test]
    fn arguments_go_in_without_direction_marks() {
        let t = app::not_available("Zoom to Selection");
        assert_eq!(t.english(), "Zoom to Selection is not available right now");
    }

    #[test]
    fn a_message_can_be_an_argument() {
        let t = app::not_available(app::NOT_BUILT_YET);
        assert_eq!(t.english(), "Not supported yet is not available right now");
    }

    /// A message lowers the word it puts inside its sentence; a sentence put
    /// after another lowers its first letter alone, a name in it kept.
    #[test]
    fn a_message_lowers_what_it_puts_inside_it() {
        let t = ui::shell::nothing_to_verb(ui::shell::UNDO);
        assert_eq!(t.english(), "There is nothing to undo");
        let t = ui::feature_edit::name_wanted("Extrude1", "Click Body1");
        assert_eq!(t.english(), "Extrude1: click Body1");
        // the kind alone is lowered, the view's name kept
        let t =
            ui::drawing_panels::centre_of_element(ui::drawing_panels::kind_in_v("Edge", "View1"));
        assert_eq!(t.english(), "centre of edge in View1");
        // and raises the first letter of a reason that starts its sentence
        let t = ui::assembly_edit::broken_message(engine::assembly::A_COMPONENT_IT_MATES_IS_GONE);
        assert_eq!(t.english(), "Broken. A mated component was deleted.");
    }

    #[test]
    fn the_test_languages_are_made_from_the_english() {
        let acc = catalogue(Language::Accented);
        assert_eq!(acc.plain(app::NOT_BUILT_YET), "[Ñóót šúúppóórtééd ýéét]");
        let ids = catalogue(Language::Ids);
        assert_eq!(ids.plain(app::NOT_BUILT_YET), "app-not-built-yet");
        let t = app::not_available("Line");
        assert_eq!(t.render_in(ids), "app-not-available");
        // an argument is the data's, never accented
        assert_eq!(
            t.render_in(acc),
            format!("[Line{}]", accented(" is not available right now"))
        );
    }

    /// A count chooses the plural, in the test languages too: passed by
    /// value it is a number, and passed by reference it is text written as a
    /// number, which reads as one.
    #[test]
    fn a_count_chooses_its_plural_in_every_language() {
        let said =
            |l: Language, n: usize| app::n_components(n).render_in(catalogue(l)).into_owned();
        assert_eq!(said(Language::EnGb, 0), "0 components");
        assert_eq!(said(Language::EnGb, 1), "1 component");
        assert_eq!(said(Language::EnGb, 2), "2 components");
        assert_eq!(said(Language::EnGb, 1234), "1234 components");
        assert_eq!(said(Language::Accented, 1), "[1 çóómpóóñééñt]");
        assert_eq!(said(Language::Accented, 2), "[2 çóómpóóñééñtš]");
        assert_eq!(said(Language::Ids, 2), "app-n-components");
        // by reference too, as a sentence moved from format! passes it
        // (not under `make words-check`, which refuses a trait object)
        #[cfg(not(words_check))]
        {
            let by_ref = |n: &dyn std::fmt::Display| app::n_components(n).render().into_owned();
            assert_eq!(by_ref(&1), "1 component");
            assert_eq!(by_ref(&2), "2 components");
            assert_eq!(by_ref(&"1.0"), "1.0 components");
        }
    }

    /// A message crosses a process's edge with its id and arguments, so the
    /// reader draws it in its own language; a text shown as it is is a bare
    /// string, which is also how a sentence sent before ids reads; an id the
    /// A command's title kept by its id (an undo that failed names the
    /// command): drawn from the titles as it is drawn, an id with no title
    /// as the id, and sent as its English, as no other process has the
    /// commands.
    #[test]
    fn a_commands_title_is_kept_by_its_id() {
        let undo = command_text("edit.undo");
        assert_eq!(undo.english(), "Undo");
        assert_eq!(undo.id(), None);
        assert!(!undo.is(app::NOT_BUILT_YET));
        assert_eq!(command_text("no.such_command").english(), "no.such_command");
        let json = serde_json::to_value(wire::Sent(&undo)).unwrap();
        assert_eq!(json, serde_json::json!("Undo"));
        // a title inside a sentence is the title in the sentence
        let t = app::not_available(command_text("edit.undo"));
        assert_eq!(t.english(), "Undo is not available right now");
    }

    /// reader's catalogue has not reads as the English that came with it.
    #[test]
    fn a_text_crosses_the_wire_by_id_with_its_arguments() {
        let sent = app::list_and(app::n_bodies(1), app::n_parts(2usize));
        // written out anywhere else, it is its English
        let json = serde_json::to_value(&sent).unwrap();
        assert_eq!(json, serde_json::json!("1 body and 2 parts"));
        let json = serde_json::to_value(wire::Sent(&sent)).unwrap();
        assert_eq!(json["id"], "app-list-and");
        assert_eq!(json["en"], "1 body and 2 parts");
        assert_eq!(json["args"]["first"]["id"], "app-n-bodies");
        assert_eq!(json["args"]["first"]["args"]["n"], 1.0);
        let read: Text = serde_json::from_value(json).unwrap();
        assert_eq!(read.id(), Some("app-list-and"));
        assert_eq!(read.english(), "1 body and 2 parts");

        let shown = Text::verbatim("Fillet1 failed");
        let json = serde_json::to_value(wire::Sent(&shown)).unwrap();
        assert_eq!(json, serde_json::json!("Fillet1 failed"));
        let read: Text = serde_json::from_value(json).unwrap();
        assert_eq!(
            (read.id(), read.english()),
            (None, "Fillet1 failed".to_owned())
        );

        let unknown = serde_json::json!({"id": "engine-no-such", "en": "As it came"});
        let read: Text = serde_json::from_value(unknown).unwrap();
        assert_eq!((read.id(), read.english()), (None, "As it came".to_owned()));
    }

    /// Names listed as the catalogue lists them, and as a choice.
    #[test]
    fn names_list_with_the_catalogues_words() {
        let none: [&str; 0] = [];
        assert_eq!(and_list(&none), "");
        assert_eq!(and_list(&["Plate"]), "Plate");
        assert_eq!(and_list(&["Plate", "Pin"]), "Plate and Pin");
        assert_eq!(and_list(&["Plate", "Pin", "Bolt"]), "Plate, Pin and Bolt");
        assert_eq!(
            or_list(&[String::from("a"), "b".into(), "c".into()]),
            "a, b or c"
        );
        for names in [
            &[][..],
            &["Plate"],
            &["Plate", "Pin"],
            &["Plate", "Pin", "Bolt", "Nut"],
        ] {
            assert_eq!(and_list_text(names).english(), and_list(names));
            assert_eq!(or_list_text(names).english(), or_list(names));
        }
    }

    /// Text that is a number chooses as one, and reads exactly as given;
    /// text that only looks like one stays text.
    #[test]
    fn a_number_given_as_text_reads_as_written() {
        for s in [
            "0", "1", "-3", "2.50", "0.10", "1234", "007", "1.", ".5", "1-2", "1e5", "inf", "x",
        ] {
            let v = value_of(s);
            let shown = match &v {
                FluentValue::Number(n) => n.as_string().into_owned(),
                FluentValue::String(t) => t.to_string(),
                _ => unreachable!("text or a number"),
            };
            assert_eq!(shown, s);
        }
        assert!(matches!(value_of("2.50"), FluentValue::Number(_)));
        assert!(matches!(value_of("007"), FluentValue::String(_)));
        assert!(matches!(value_of("inf"), FluentValue::String(_)));
    }

    /// A number passed by value reads as one passed by reference.
    #[test]
    fn a_number_reads_as_rust_displays_it() {
        fn same<T: fmt::Display + NotWords + IntoArg + Copy>(n: T) {
            let shown = |a: Arg| match a {
                Arg::Num(n) => n.to_string(),
                Arg::Str(s) => s.into_owned(),
                Arg::Shown(s) => s,
                Arg::Text(_) => unreachable!("a number"),
            };
            assert_eq!(shown(n.into_arg()), shown((&n).into_arg()));
        }
        same(0.1f32);
        same(2.5e-7f32);
        same(0.1f64 + 0.2);
        same(u64::MAX);
        same(-7i32);
        assert_eq!(3usize.into_arg(), Arg::Num(3.0));
    }

    #[test]
    fn verbatim_text_is_the_same_in_every_language() {
        let t = Text::verbatim("bracket.step");
        assert_eq!(t.render_in(catalogue(Language::Accented)), "bracket.step");
    }

    #[test]
    fn codes_name_their_languages() {
        for l in Language::ALL {
            assert_eq!(Language::from_code(l.code()), Some(l));
        }
        assert_eq!(Language::from_code("accented"), Some(Language::Accented));
        assert_eq!(Language::from_code("FR"), Some(Language::Fr));
        assert_eq!(Language::from_code("nl"), None);
    }
}
