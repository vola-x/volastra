//! Keymap file format, modelled on Zed's: a JSON array of blocks, each with an
//! optional `context` and a `bindings` map from key chord to command id.
//!
//! ```json
//! [
//!   { "bindings": { "cmd-shift-p": "window.palette", "cmd-z": "edit.undo" } },
//!   { "context": "sketch", "bindings": { "l": "sketch.line", "escape": "sketch.cancel" } }
//! ]
//! ```
//!
//! Chord syntax: lowercase modifiers joined by `-` then the key:
//! `ctrl-shift-z`, `cmd-s`, `l`, `escape`, `f3`. Chords are written as the Mac
//! has them: `cmd` is ⌘, `ctrl` is ⌃. On Windows and Linux ([`Keyboard::Pc`])
//! Ctrl does what ⌘ does on a Mac: Ctrl pressed is `cmd` ([`chord_of`]), a
//! `cmd` chord bound to nothing falls back to the Mac's `ctrl` one
//! ([`Keymap::resolve`]: Ctrl+1 is the Front view, the Mac's ⌃1), and chords
//! read as Windows writes them (`Ctrl+Shift+S`, [`chord_label`]).

use cad_words::commands_crate::keymap as words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeymapBlock {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    pub bindings: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Keymap {
    pub blocks: Vec<KeymapBlock>,
}

#[derive(Debug, Error)]
pub enum KeymapError {
    #[error("{}", cad_words::commands_crate::keymap::keymap_is_not_valid_json_value(.0.to_string()))]
    Json(#[from] serde_json::Error),
    #[error("{}", cad_words::commands_crate::keymap::binding_chord_refers_to_unknown_command(.chord, .command))]
    UnknownCommand { chord: String, command: String },
    #[error("{}", cad_words::commands_crate::keymap::invalid_chord_value(.0))]
    BadChord(String),
}

impl KeymapError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Json(what) => {
                cad_words::commands_crate::keymap::keymap_is_not_valid_json_value(what.to_string())
            }
            Self::UnknownCommand { chord, command } => {
                cad_words::commands_crate::keymap::binding_chord_refers_to_unknown_command(
                    chord, command,
                )
            }
            Self::BadChord(what) => cad_words::commands_crate::keymap::invalid_chord_value(what),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Platform primary modifier (Command on macOS, Control elsewhere).
    pub cmd: bool,
    pub key: String,
}

impl Chord {
    /// Parses a sequence such as `cmd-k cmd-t` (whitespace separated).
    pub fn parse_sequence(text: &str) -> Result<Vec<Chord>, KeymapError> {
        let parts: Vec<&str> = text.split_whitespace().collect();
        if parts.is_empty() {
            return Err(KeymapError::BadChord(text.to_owned()));
        }
        parts.into_iter().map(Chord::parse).collect()
    }

    pub fn parse(text: &str) -> Result<Chord, KeymapError> {
        let mut chord = Chord {
            ctrl: false,
            alt: false,
            shift: false,
            cmd: false,
            key: String::new(),
        };
        let parts: Vec<&str> = text.split('-').collect();
        if parts.is_empty() || text.is_empty() {
            return Err(KeymapError::BadChord(text.to_owned()));
        }
        // "-" itself as the key: "ctrl--" splits into ["ctrl", "", ""]
        let (mods, key): (&[&str], String) = if text.ends_with("--") || text == "-" {
            (&parts[..parts.len().saturating_sub(2)], "-".to_owned())
        } else {
            (&parts[..parts.len() - 1], parts[parts.len() - 1].to_owned())
        };
        for m in mods {
            match *m {
                "ctrl" => chord.ctrl = true,
                "alt" | "opt" => chord.alt = true,
                "shift" => chord.shift = true,
                "cmd" | "super" => chord.cmd = true,
                _ => return Err(KeymapError::BadChord(text.to_owned())),
            }
        }
        if key.is_empty() {
            return Err(KeymapError::BadChord(text.to_owned()));
        }
        chord.key = key.to_lowercase();
        Ok(chord)
    }
}

impl Keymap {
    pub fn parse(json: &str) -> Result<Keymap, KeymapError> {
        let keymap: Keymap = serde_json::from_str(json)?;
        for block in &keymap.blocks {
            for chord in block.bindings.keys() {
                Chord::parse_sequence(chord)?;
            }
        }
        Ok(keymap)
    }

    /// Builds the default keymap from the registry's `default_keys`, each
    /// in the block of its command's context (`When::key_context`, which
    /// Settings binds by too).
    pub fn defaults(registry: &crate::registry::CommandRegistry) -> Keymap {
        const ORDER: [Option<&str>; 8] = [
            None,
            Some("model"),
            Some(crate::command::FEATURE_TOOL),
            Some("sketch"),
            Some("drawing"),
            Some("assembly"),
            Some("assembly.mate"),
            Some("extension"),
        ];
        let block = |context: Option<&str>| KeymapBlock {
            context: context.map(str::to_owned),
            bindings: BTreeMap::new(),
        };
        let mut blocks: Vec<KeymapBlock> = ORDER.iter().map(|c| block(*c)).collect();
        let mut tools: BTreeMap<&'static str, KeymapBlock> = BTreeMap::new();
        for spec in registry.iter() {
            let context = spec.when.key_context();
            let target = match ORDER.iter().position(|c| *c == context) {
                Some(i) => &mut blocks[i],
                None => {
                    let c = context.unwrap_or_default();
                    tools.entry(c).or_insert_with(|| block(Some(c)))
                }
            };
            for key in spec.default_keys {
                target
                    .bindings
                    .insert((*key).to_owned(), spec.id.0.to_owned());
            }
        }
        blocks.extend(tools.into_values());
        Keymap { blocks }
    }

    /// Checks every binding names a registered command.
    pub fn validate(&self, registry: &crate::registry::CommandRegistry) -> Result<(), KeymapError> {
        for block in &self.blocks {
            for (chord, command) in &block.bindings {
                if registry.get(command).is_none() {
                    return Err(KeymapError::UnknownCommand {
                        chord: chord.clone(),
                        command: command.clone(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Resolves a chord in a context. Later blocks win over earlier ones;
    /// context blocks only apply when `context` matches. Contexts nest by
    /// dots: in `drawing.dimension` the `drawing` block applies too, the
    /// tool's own block first. On a PC a Ctrl chord (`cmd-…`) bound to
    /// nothing is the Mac's ⌃ chord of the same key, if that is bound.
    pub fn resolve(&self, chord: &str, context: Option<&str>) -> Option<&str> {
        self.resolve_on(chord, context, Keyboard::current())
    }

    /// [`Self::resolve`] for keys pressed on `keyboard`.
    pub fn resolve_on(
        &self,
        chord: &str,
        context: Option<&str>,
        keyboard: Keyboard,
    ) -> Option<&str> {
        self.resolve_exact(chord, context)
            .or_else(|| match keyboard {
                Keyboard::Mac => None,
                Keyboard::Pc => self.resolve_exact(&pc_fallback(chord)?, context),
            })
    }

    /// The chord exactly as written, in a context.
    fn resolve_exact(&self, chord: &str, context: Option<&str>) -> Option<&str> {
        let applies = |b: &KeymapBlock| match (&b.context, context) {
            (None, _) => true,
            (Some(c), Some(ctx)) => ctx == c || ctx.starts_with(&format!("{c}.")),
            (Some(_), None) => false,
        };
        let depth = |b: &KeymapBlock| b.context.as_ref().map_or(0, |c| c.split('.').count());
        let mut blocks: Vec<(usize, &KeymapBlock)> = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| applies(b))
            .collect();
        // The most specific context first, then the later block.
        blocks.sort_by(|a, b| depth(b.1).cmp(&depth(a.1)).then(b.0.cmp(&a.0)));
        blocks
            .into_iter()
            .find_map(|(_, b)| b.bindings.get(chord).map(String::as_str))
    }

    /// Every chord bound to `command` in the context, for key hints that
    /// follow the keymap. A plain key (one letter or digit, no modifier)
    /// comes first, as the key a hint teaches: X for Delete beside ⌫ and
    /// ⌦; then any other with no modifier: ↵ beside ⌘↵; the rest keep their order.
    pub fn keys_for(&self, command: &str, context: Option<&str>) -> Vec<String> {
        let mut out = Vec::new();
        for b in &self.blocks {
            for (chord, id) in &b.bindings {
                if id == command
                    && self.resolve(chord, context) == Some(command)
                    && !out.contains(chord)
                {
                    out.push(chord.clone());
                }
            }
        }
        let plain = |c: &String| {
            let mut chars = c.chars();
            matches!((chars.next(), chars.next()), (Some(k), None) if k.is_ascii_alphanumeric())
        };
        let bare = |c: &String| {
            Chord::parse(c).is_ok_and(|k| !(k.ctrl || k.alt || k.shift || k.cmd))
                && !c.contains(char::is_whitespace)
        };
        // stable: the others keep their order
        out.sort_by_key(|c| (!plain(c), !bare(c)));
        out
    }

    /// The chords bound to `command` in the block of `context` itself
    /// (`None` or `""`: the global one), as Settings changes them; a
    /// nested block's are not these.
    pub fn keys_in(&self, command: &str, context: Option<&str>) -> Vec<String> {
        let want = context.filter(|c| !c.is_empty());
        self.blocks
            .iter()
            .filter(|b| b.context.as_deref() == want)
            .flat_map(|b| b.bindings.iter())
            .filter(|(_, c)| *c == command)
            .map(|(k, _)| k.clone())
            .collect()
    }

    /// Makes `keys` the command's keys in a context's block (`None` or
    /// `""`: the global one): the others it had there go, and each of
    /// these is taken from the command that had it there, a key meaning
    /// one command in a block (a key set keeps the
    /// command's other keys only when they are among `keys`).
    pub fn set_keys(&mut self, context: Option<&str>, command: &str, keys: &[String]) {
        let want = context.filter(|c| !c.is_empty()).map(str::to_owned);
        let i = match self.blocks.iter().position(|b| b.context == want) {
            Some(i) => i,
            None => {
                self.blocks.push(KeymapBlock {
                    context: want,
                    bindings: BTreeMap::new(),
                });
                self.blocks.len() - 1
            }
        };
        let block = &mut self.blocks[i];
        block.bindings.retain(|_, c| c != command);
        for key in keys {
            block.bindings.insert(key.clone(), command.to_owned());
        }
    }

    /// Binds `chord` to `command` in a context's block, beside the keys it
    /// has there; the command that had the chord there loses it.
    pub fn bind(&mut self, context: Option<&str>, chord: &str, command: &str) {
        let mut keys = self.keys_in(command, context);
        if !keys.iter().any(|k| k == chord) {
            keys.push(chord.to_owned());
        }
        self.set_keys(context, command, &keys);
    }

    /// Takes every letter's and symbol's key away, in every context: alone,
    /// with Shift and with Option. A layout of its own (the app's profiles)
    /// starts from what is left: the ⌘ and Ctrl keys, the digits, the
    /// arrows and the named keys.
    pub fn clear_letters(&mut self) {
        for block in &mut self.blocks {
            block.bindings.retain(|chord, _| {
                Chord::parse(chord).is_ok_and(|k| {
                    let mut key = k.key.chars();
                    let one = matches!(
                        (key.next(), key.next()),
                        (Some(c), None) if !c.is_ascii_digit()
                    );
                    k.cmd || k.ctrl || !one
                })
            });
        }
    }

    /// Every chord a command has in `context` as the keys go there, with the
    /// command: what one press can run.
    pub fn bound(&self, context: Option<&str>) -> Vec<(&str, &str)> {
        let mut chords: Vec<&str> = self
            .blocks
            .iter()
            .flat_map(|b| b.bindings.keys().map(String::as_str))
            .collect();
        chords.sort_unstable();
        chords.dedup();
        chords
            .into_iter()
            .filter_map(|c| Some((c, self.resolve(c, context)?)))
            .collect()
    }

    /// Where `chord`, bound to `command` in `context`, meets another
    /// command: in its own context, the command the
    /// chord runs there now (a key from the global block included), which
    /// loses it; else in a context nested in it (any, for a global key),
    /// a command whose own key there stays and hides the new one. The
    /// context and the command; `None` when the chord is free wherever
    /// the binding applies.
    pub fn clash(&self, chord: &str, context: Option<&str>, command: &str) -> Option<Clash> {
        let other = |ctx: Option<&str>| {
            self.resolve(chord, ctx)
                .filter(|c| *c != command)
                .map(str::to_owned)
        };
        if let Some(other) = other(context) {
            return Some(Clash {
                context: context.map(str::to_owned),
                command: other,
                shadows: false,
            });
        }
        let here = self.resolve(chord, context);
        crate::command::key_contexts()
            .into_iter()
            .flatten()
            .filter(|c| match context {
                None => true,
                Some(own) => c.starts_with(&format!("{own}.")),
            })
            .find_map(|c| {
                let there = self.resolve(chord, Some(c));
                (there != here)
                    .then(|| other(Some(c)))
                    .flatten()
                    .map(|other| Clash {
                        context: Some(c.to_owned()),
                        command: other,
                        shadows: true,
                    })
            })
    }
}

/// A key that means something else where a new binding would apply
/// ([`Keymap::clash`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    /// The context it meets the other command in (`None`: everywhere).
    pub context: Option<String>,
    pub command: String,
    /// The other command keeps the key there, more specific than the new
    /// binding: the new key does nothing in that context.
    pub shadows: bool,
}

/// The keyboard keys are pressed on and read for: the Mac's, ⌘ and ⌃ apart
/// and written as glyphs, or a PC's (Windows, Linux), Ctrl doing what ⌘
/// does on a Mac and written as words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    Mac,
    Pc,
}

impl Keyboard {
    /// This system's.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Keyboard::Mac
        } else {
            Keyboard::Pc
        }
    }

    /// Whether the modifier that does what ⌘ does on a Mac is held: ⌘ there
    /// (`platform`), Ctrl on a PC. What extends a selection by a click, and
    /// turns off snapping while held.
    pub const fn primary(self, platform: bool, control: bool) -> bool {
        match self {
            Keyboard::Mac => platform,
            Keyboard::Pc => control,
        }
    }
}

/// The modifiers held as a key is pressed, as the platform says them:
/// `platform` is ⌘ on a Mac, the Windows (or Super) key on a PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub platform: bool,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
}

/// The keymap's chord for `key` pressed with `held` on `keyboard`:
/// `cmd-enter`, `ctrl-1`, `shift-r`, `s`. On a Mac ⌘ is `cmd` and ⌃ `ctrl`;
/// on a PC Ctrl is `cmd` (what ⌘ does on a Mac, Ctrl does there) and the
/// Windows key `super`, which no binding has.
pub fn chord_of(keyboard: Keyboard, held: Held, key: &str) -> String {
    let (cmd, ctrl, sup) = match keyboard {
        Keyboard::Mac => (held.platform, held.control, false),
        Keyboard::Pc => (held.control, false, held.platform),
    };
    let mut chord = String::new();
    for (on, name) in [
        (sup, "super-"),
        (cmd, "cmd-"),
        (ctrl, "ctrl-"),
        (held.alt, "alt-"),
        (held.shift, "shift-"),
    ] {
        if on {
            chord.push_str(name);
        }
    }
    chord.push_str(&key.to_lowercase());
    chord
}

/// What the digit row types with Shift, each digit's symbols at its place:
/// a US keyboard's, and a UK one's on a Mac (`£` on 3) and on a PC (`"` on 2
/// and `£` on 3). Another layout's are not read back ([`shifted_digit`]).
const SHIFTED_DIGITS: [&str; 10] = [")", "!", "@\"", "#£", "$", "%", "^", "&", "*", "("];

/// The chord with Shift and a digit that `chord` was pressed as, where the
/// system reported Shift and a digit as the symbol it types with Shift let
/// go: gpui does on every system, so Shift+1 comes as `!`, ⌘⇧1 as `cmd-!`,
/// and a binding `shift-1` never matched a keyboard.
/// `None` for a chord with Shift in it or a key not on the digit row of
/// [`SHIFTED_DIGITS`]' layouts. The window asks it only while Shift is held
/// and only where `chord` binds nothing: `"` is Shift and ' on a US
/// keyboard.
pub fn shifted_digit(chord: &str) -> Option<String> {
    let mut key = chord;
    for held in ["super-", "cmd-", "ctrl-", "alt-"] {
        if let Some(rest) = key.strip_prefix(held) {
            key = rest;
        }
    }
    let mut chars = key.chars();
    let (Some(symbol), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let digit = SHIFTED_DIGITS
        .iter()
        .position(|symbols| symbols.contains(symbol))?;
    let mods = &chord[..chord.len() - key.len()];
    Some(format!("{mods}shift-{digit}"))
}

/// The keys pressed on `keyboard` for a chord written as the keymap writes
/// it (the Mac's way), for what plays keys (the harness's scripts): on a PC
/// Ctrl for ⌘ and for the Mac's ⌃, which [`chord_of`] and
/// [`Keymap::resolve`] read back as the chord meant. As written on a Mac.
pub fn pressed_on(chord: &str, keyboard: Keyboard) -> String {
    if keyboard == Keyboard::Mac {
        return chord.to_owned();
    }
    chord
        .split_whitespace()
        .map(|one| {
            // "-" itself as the key, as `Chord::parse` reads it: "ctrl--"
            let (mods, key) = match one.strip_suffix("--") {
                Some(mods) => (mods, "-"),
                None if one == "-" => ("", "-"),
                None => one.rsplit_once('-').unwrap_or(("", one)),
            };
            let mut out: Vec<&str> = Vec::new();
            for m in mods.split('-').filter(|m| !m.is_empty()) {
                let m = if m == "cmd" { "ctrl" } else { m };
                if !out.contains(&m) {
                    out.push(m);
                }
            }
            out.push(key);
            out.join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The Mac's ⌃ chord a PC's Ctrl chord stands for where it is bound to
/// nothing: `cmd-1` -> `ctrl-1`. None for a chord without Ctrl.
fn pc_fallback(chord: &str) -> Option<String> {
    let rest = chord.strip_prefix("cmd-")?;
    Some(format!("ctrl-{rest}"))
}

/// A chord as this system's user reads it ([`chord_label_on`]).
pub fn chord_label(chord: &str) -> String {
    chord_label_on(chord, Keyboard::current())
}

/// A chord as a user of `keyboard` reads it, in the order it is written.
/// On a Mac: `cmd-enter` -> `⌘↵`, `cmd-down` -> `⌘↓`, `tab` -> `⇥`, `space`
/// -> `Space`. On a PC as Windows writes it, Ctrl for `cmd` (and the Mac's
/// `ctrl`): `cmd-shift-s` -> `Ctrl+Shift+S`, `alt-h` -> `Alt+H`, the keys
/// with no glyph a PC knows as words (`Backspace`, `Tab`), ↵ and the arrows
/// as on a Mac. A sequence (`cmd-k cmd-t`) reads chord by chord, a space
/// between. A named key no glyph stands for reads as
/// a word (`Home`), never upper-cased (`⌘DOWN`, `TAB`).
pub fn chord_label_on(chord: &str, keyboard: Keyboard) -> String {
    if chord.contains(char::is_whitespace) {
        return chord
            .split_whitespace()
            .map(|c| chord_label_on(c, keyboard))
            .collect::<Vec<_>>()
            .join(" ");
    }
    // "-" itself as the key, as `Chord::parse` reads it: "ctrl--"
    let (mods, key) = match chord.strip_suffix("--") {
        Some(mods) => (mods, "-"),
        None if chord == "-" => ("", "-"),
        None => chord.rsplit_once('-').unwrap_or(("", chord)),
    };
    let mods = mods.split('-').filter(|m| !m.is_empty());
    match keyboard {
        Keyboard::Mac => {
            let mut out: String = mods
                .map(|m| match m {
                    "cmd" | "super" => "⌘",
                    "ctrl" => "⌃",
                    "alt" | "opt" => "⌥",
                    "shift" => "⇧",
                    _ => "",
                })
                .collect();
            out.push_str(&key_label(key, keyboard));
            out
        }
        Keyboard::Pc => {
            let mut words: Vec<&str> = Vec::new();
            for m in mods {
                let word = match m {
                    "cmd" | "ctrl" => words::CTRL.text(),
                    "super" => words::WIN.text(),
                    "alt" | "opt" => words::ALT.text(),
                    "shift" => words::SHIFT.text(),
                    _ => continue,
                };
                if !words.contains(&word) {
                    words.push(word);
                }
            }
            let key = key_label(key, keyboard);
            words.push(&key);
            words.join("+")
        }
    }
}

/// One key of a chord: a glyph where the Mac has one (on a PC, the keys a
/// PC writes as words written so), a single character in capitals, else the
/// key's name as a word.
fn key_label(key: &str, keyboard: Keyboard) -> String {
    let word = match (key, keyboard) {
        ("backspace", Keyboard::Pc) => words::BACKSPACE.text(),
        ("delete", Keyboard::Pc) => words::DELETE.text(),
        ("tab", Keyboard::Pc) => words::TAB.text(),
        _ => "",
    };
    if !word.is_empty() {
        return word.to_owned();
    }
    let glyph = match key {
        "enter" => "↵",
        "escape" => words::ESC.text(),
        "backspace" => "⌫",
        "delete" => "⌦",
        "tab" => "⇥",
        "space" => words::SPACE.text(),
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "home" => words::HOME.text(),
        "end" => words::END.text(),
        "pageup" => words::PAGE_UP.text(),
        "pagedown" => words::PAGE_DOWN.text(),
        _ => "",
    };
    if !glyph.is_empty() {
        return glyph.to_owned();
    }
    let mut chars = key.chars();
    match (chars.next(), chars.clone().next()) {
        // a letter, a digit or a sign, and the function keys: F2
        (Some(_), None) => key.to_uppercase(),
        (Some('f'), Some(d)) if d.is_ascii_digit() => key.to_uppercase(),
        (Some(first), Some(_)) => first.to_uppercase().chain(chars).collect(),
        (None, _) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::When;
    use crate::registry::CommandRegistry;

    /// Named keys read as the Mac writes them, never
    /// upper-cased: the palette's Next and Previous Sheet, Next
    /// Orientation.
    #[test]
    fn chords_read_as_a_mac_writes_them() {
        for (chord, label) in [
            ("cmd-down", "⌘↓"),
            ("cmd-up", "⌘↑"),
            ("tab", "⇥"),
            ("shift-tab", "⇧⇥"),
            ("space", "Space"),
            ("up", "↑"),
            ("left", "←"),
            ("right", "→"),
            ("cmd-enter", "⌘↵"),
            ("cmd-shift-s", "⌘⇧S"),
            ("escape", "Esc"),
            ("backspace", "⌫"),
            ("home", "Home"),
            ("pagedown", "Page Down"),
            ("f2", "F2"),
            ("cmd-,", "⌘,"),
            ("ctrl--", "⌃-"),
            ("-", "-"),
            ("l", "L"),
            ("cmd-k cmd-t", "⌘K ⌘T"),
            ("insert", "Insert"),
        ] {
            assert_eq!(chord_label_on(chord, Keyboard::Mac), label, "{chord}");
        }
        // every default key reads without a name in capitals, on either keyboard
        let r = CommandRegistry::with_builtins();
        for spec in r.iter() {
            for k in spec.default_keys {
                for keyboard in [Keyboard::Mac, Keyboard::Pc] {
                    let l = chord_label_on(k, keyboard);
                    let shouted = l
                        .as_bytes()
                        .windows(2)
                        .any(|w| w[0].is_ascii_uppercase() && w[1].is_ascii_uppercase());
                    assert!(!shouted, "{k} reads {l}");
                }
            }
        }
    }

    /// On a PC chords read as Windows writes them: Ctrl for ⌘ and for the
    /// Mac's ⌃, words joined by +, ↵ and the arrows as on a Mac.
    #[test]
    fn chords_read_as_windows_writes_them_on_a_pc() {
        for (chord, label) in [
            ("cmd-s", "Ctrl+S"),
            ("cmd-shift-s", "Ctrl+Shift+S"),
            ("ctrl-1", "Ctrl+1"),
            ("alt-h", "Alt+H"),
            ("cmd-enter", "Ctrl+↵"),
            ("cmd-down", "Ctrl+↓"),
            ("enter", "↵"),
            ("backspace", "Backspace"),
            ("delete", "Delete"),
            ("shift-tab", "Shift+Tab"),
            ("escape", "Esc"),
            ("space", "Space"),
            ("cmd-,", "Ctrl+,"),
            ("cmd-[", "Ctrl+["),
            ("ctrl--", "Ctrl+-"),
            ("-", "-"),
            ("l", "L"),
            ("f2", "F2"),
            ("super-l", "Win+L"),
            ("cmd-k cmd-t", "Ctrl+K Ctrl+T"),
        ] {
            assert_eq!(chord_label_on(chord, Keyboard::Pc), label, "{chord}");
        }
    }

    /// A key pressed is the keymap's chord: on a Mac ⌘ is `cmd` and ⌃
    /// `ctrl`; on a PC Ctrl is `cmd` and the Windows key `super`.
    #[test]
    fn keys_pressed_are_chords_on_each_keyboard() {
        let held = |platform, control, alt, shift| Held {
            platform,
            control,
            alt,
            shift,
        };
        let none = Held::default();
        assert_eq!(
            chord_of(Keyboard::Mac, held(true, false, false, false), "S"),
            "cmd-s"
        );
        assert_eq!(
            chord_of(Keyboard::Mac, held(false, true, false, false), "1"),
            "ctrl-1"
        );
        assert_eq!(
            chord_of(Keyboard::Mac, held(true, false, false, true), "enter"),
            "cmd-shift-enter"
        );
        assert_eq!(
            chord_of(Keyboard::Pc, held(false, true, false, false), "s"),
            "cmd-s"
        );
        assert_eq!(
            chord_of(Keyboard::Pc, held(true, false, false, false), "l"),
            "super-l"
        );
        assert_eq!(
            chord_of(Keyboard::Pc, held(false, true, true, true), "z"),
            "cmd-alt-shift-z"
        );
        assert_eq!(chord_of(Keyboard::Pc, none, "Escape"), "escape");
        assert!(Keyboard::Mac.primary(true, false) && !Keyboard::Mac.primary(false, true));
        assert!(Keyboard::Pc.primary(false, true) && !Keyboard::Pc.primary(true, false));
    }

    /// Shift and a digit, which the system reports as the symbol typed with
    /// Shift let go, is the chord `shift-` and the digit, with the keys held
    /// besides it; nothing else is.
    #[test]
    fn shift_and_a_digit_reported_as_its_symbol_is_the_digits_chord() {
        for (chord, meant) in [
            ("!", "shift-1"),
            ("@", "shift-2"),
            ("\"", "shift-2"),
            ("#", "shift-3"),
            ("£", "shift-3"),
            ("$", "shift-4"),
            ("^", "shift-6"),
            ("(", "shift-9"),
            (")", "shift-0"),
            ("cmd-!", "cmd-shift-1"),
            ("cmd-alt-£", "cmd-alt-shift-3"),
            ("ctrl-$", "ctrl-shift-4"),
        ] {
            assert_eq!(shifted_digit(chord).as_deref(), Some(meant), "{chord}");
        }
        for chord in [
            "1",
            "shift-1",
            "a",
            "shift-a",
            "-",
            "cmd--",
            "escape",
            "cmd-shift-!",
        ] {
            assert_eq!(shifted_digit(chord), None, "{chord}");
        }
    }

    /// A chord a script writes the Mac's way, pressed as a PC presses it and
    /// read back, is the chord meant: every default key runs on a PC what it
    /// runs on a Mac.
    #[test]
    fn a_chord_pressed_on_a_pc_runs_what_it_runs_on_a_mac() {
        assert_eq!(pressed_on("cmd-shift-s", Keyboard::Pc), "ctrl-shift-s");
        assert_eq!(pressed_on("ctrl-1", Keyboard::Pc), "ctrl-1");
        assert_eq!(pressed_on("ctrl--", Keyboard::Pc), "ctrl--");
        assert_eq!(pressed_on("cmd-k cmd-t", Keyboard::Pc), "ctrl-k ctrl-t");
        assert_eq!(pressed_on("cmd-shift-s", Keyboard::Mac), "cmd-shift-s");
        // what a PC sends for the keys pressed: the modifiers it holds
        let read_back = |pressed: &str| -> String {
            let (mods, key) = match pressed.strip_suffix("--") {
                Some(mods) => (mods, "-"),
                None => pressed.rsplit_once('-').unwrap_or(("", pressed)),
            };
            let has = |m: &str| mods.split('-').any(|x| x == m);
            let held = Held {
                platform: false,
                control: has("ctrl"),
                alt: has("alt"),
                shift: has("shift"),
            };
            chord_of(Keyboard::Pc, held, key)
        };
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        for block in &k.blocks {
            let context = block.context.as_deref();
            for chord in block.bindings.keys() {
                if chord.contains(char::is_whitespace) {
                    continue;
                }
                let on_pc = read_back(&pressed_on(chord, Keyboard::Pc));
                assert_eq!(
                    k.resolve_on(&on_pc, context, Keyboard::Pc),
                    k.resolve_on(chord, context, Keyboard::Mac),
                    "{chord} pressed on a PC as {on_pc}"
                );
            }
        }
    }

    /// On a PC Ctrl and a key bound to nothing as ⌘ is the Mac's ⌃ binding
    /// of it (Ctrl+1, the Front view); no default key has both, so no ⌃ key
    /// is shadowed on a PC, and a Mac reads chords as written.
    #[test]
    fn a_pc_ctrl_chord_falls_back_to_the_macs_ctrl_binding() {
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        assert_eq!(
            k.resolve_on("cmd-1", Some("model"), Keyboard::Pc),
            Some("view.front")
        );
        assert_eq!(
            k.resolve_on("cmd-6", Some("model"), Keyboard::Pc),
            Some("view.bottom")
        );
        assert_eq!(k.resolve_on("cmd-1", Some("model"), Keyboard::Mac), None);
        assert_eq!(
            k.resolve_on("cmd-s", Some("model"), Keyboard::Pc),
            Some("file.save")
        );
        assert_eq!(
            k.resolve_on("ctrl-1", Some("model"), Keyboard::Mac),
            Some("view.front")
        );
        for spec in r.iter() {
            for key in spec.default_keys {
                if let Some(rest) = key.strip_prefix("ctrl-") {
                    let cmd = format!("cmd-{rest}");
                    assert!(
                        !r.iter().any(|s| s.default_keys.contains(&cmd.as_str())),
                        "{key} and {cmd} are one key on a PC"
                    );
                }
            }
        }
    }

    #[test]
    fn parses_chords() {
        let c = Chord::parse("ctrl-shift-z").unwrap();
        assert!(c.ctrl && c.shift && !c.cmd);
        assert_eq!(c.key, "z");
        assert_eq!(Chord::parse("escape").unwrap().key, "escape");
        assert!(Chord::parse("hyper-x").is_err());
        assert!(Chord::parse("").is_err());
        assert_eq!(Chord::parse_sequence("cmd-k cmd-t").unwrap().len(), 2);
    }

    #[test]
    fn default_keymap_is_valid_and_context_scoped() {
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        k.validate(&r).unwrap();
        // Line is Shift L in a sketch and in the model alike, L the
        // model's Loft
        assert_eq!(k.resolve("shift-l", Some("sketch")), Some("sketch.line"));
        // Drawing tools also work outside a sketch (they start one) ...
        assert_eq!(k.resolve("shift-l", Some("model")), Some("sketch.line"));
        assert_eq!(k.resolve("l", Some("model")), Some("feature.loft"));
        assert_eq!(k.resolve("c", Some("model")), Some("sketch.spline"));
        assert_eq!(k.resolve("b", Some("model")), Some("feature.fillet"));
        // ... sketch-only tools do not.
        assert_eq!(k.resolve("d", Some("model")), None);
        assert_eq!(k.resolve("d", Some("sketch")), Some("constraint.dimension"));
        assert_eq!(k.resolve("cmd-z", None), Some("edit.undo"));
        // a relation's keys work in a sketch only: outside one they are
        // free, or another context's (Show All, a drawing's ghosts)
        assert_eq!(
            k.resolve("shift-c", Some("sketch")),
            Some("constraint.coincident")
        );
        // (Shift V is the model's Boundary)
        assert_eq!(
            k.resolve("shift-v", Some("model")),
            Some("feature.boundary")
        );
        assert_eq!(k.resolve("shift-t", Some("assembly")), None);
        assert_eq!(k.resolve("shift-e", Some("extension")), None);
        // Show All gave Shift H up to Horizontal: Alt H
        assert_eq!(k.resolve("shift-h", Some("model")), None);
        assert_eq!(
            k.resolve("alt-h", Some("model")),
            Some("selection.show_all")
        );
        assert_eq!(
            k.resolve("shift-h", Some("drawing")),
            Some("drawing.toggle_ghosts")
        );
        let json = serde_json::to_string_pretty(&k).unwrap();
        let back = Keymap::parse(&json).unwrap();
        assert_eq!(back, k);
    }

    /// A sketch tool's key in an assembly or an
    /// extension's tab finds the tool, which does not hold there, so the
    /// key does nothing; in a part and a drawing it holds.
    #[test]
    fn sketch_tool_keys_hold_in_parts_and_drawings_only() {
        use crate::command::CommandContext;
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        let line = r.get("sketch.line").unwrap();
        let part = CommandContext {
            document_open: true,
            ..Default::default()
        };
        let assembly = CommandContext {
            assembly_active: true,
            ..part
        };
        let extension = CommandContext {
            extension_active: true,
            ..part
        };
        let drawing = CommandContext {
            drawing_active: true,
            ..part
        };
        assert!(line.when.holds(&part));
        assert!(line.when.holds(&drawing));
        assert!(!line.when.holds(&assembly));
        assert!(!line.when.holds(&extension));
        for chord in ["l", "r", "shift-r", "c", "a", "shift-a", "b", "p"] {
            let id = k.resolve(chord, Some("assembly"));
            let held = id
                .and_then(|id| r.get(id))
                .is_some_and(|s| s.when.holds(&assembly));
            assert!(
                !held || id.is_some_and(|id| id.starts_with("assembly.")),
                "{chord} in an assembly: {id:?}"
            );
        }
    }

    /// Space plays or pauses a motion showing in an
    /// extension's tab; with none showing its command does not hold, so
    /// the key does nothing, silently.
    #[test]
    fn space_holds_only_while_a_motion_shows() {
        use crate::command::CommandContext;
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        let id = k.resolve("space", Some("extension")).unwrap();
        assert_eq!(id, "playback.toggle");
        let toggle = r.get(id).unwrap();
        let tab = CommandContext {
            document_open: true,
            extension_active: true,
            ..Default::default()
        };
        assert!(!toggle.when.holds(&tab), "nothing playing");
        let playing = CommandContext {
            motion_showing: true,
            ..tab
        };
        assert!(toggle.when.holds(&playing));
        assert!(!toggle.when.holds(&CommandContext {
            extension_active: false,
            ..playing
        }));
    }

    /// A key clashes where the binding applies, its
    /// own context first, then those nested in it, where the other
    /// command keeps the key.
    #[test]
    fn a_key_clashes_where_its_binding_applies() {
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        // E everywhere: Extrude keeps it in a part
        let c = k.clash("e", None, "window.palette").unwrap();
        assert_eq!(c.context.as_deref(), Some("model"));
        assert_eq!(c.command, "feature.extrude");
        assert!(c.shadows);
        // ⌘S in a part: Save loses it there
        let c = k.clash("cmd-s", Some("model"), "feature.extrude").unwrap();
        assert_eq!(c.command, "file.save");
        assert!(!c.shadows);
        // a free key, and a command's own
        assert_eq!(k.clash("f9", None, "window.palette"), None);
        assert_eq!(k.clash("e", Some("model"), "feature.extrude"), None);
        // a drawing's key is the drawing's and its tools'
        let c = k.clash("h", Some("drawing"), "annotate.note").unwrap();
        assert_eq!(c.command, "drawing.toggle_hidden_lines");
        // each default key is its command's in its command's context
        for spec in r.iter() {
            for key in spec.default_keys {
                assert!(
                    k.keys_for(spec.id.0, spec.when.key_context())
                        .contains(&(*key).to_owned()),
                    "{} {key}",
                    spec.id
                );
            }
        }
    }

    /// No key leaves a sketch:
    /// Enter puts down what is armed (the editor's) and no
    /// more. ⌘Esc is Discard; Enter keeps its meaning in the model and a
    /// drawing. A user's own keys for Exit Sketch: ↵ hinted before ⌘↵.
    #[test]
    fn exit_sketch_has_no_key_and_cmd_escape_discards() {
        let r = CommandRegistry::with_builtins();
        let mut k = Keymap::defaults(&r);
        for chord in ["enter", "cmd-enter"] {
            assert_eq!(k.resolve(chord, Some("sketch")), None, "{chord}");
        }
        assert!(k.keys_for("sketch.exit", Some("sketch")).is_empty());
        assert_eq!(
            k.resolve("cmd-escape", Some("sketch")),
            Some("sketch.discard")
        );
        assert_eq!(k.resolve("escape", Some("sketch")), Some("sketch.cancel"));
        assert_eq!(k.resolve("enter", Some("model")), Some("feature.edit"));
        assert_eq!(k.resolve("enter", Some("drawing")), Some("drawing.done"));
        assert_eq!(
            k.clash("cmd-escape", Some("sketch"), "sketch.discard"),
            None
        );
        // a hint still teaches a letter first
        assert_eq!(
            k.keys_for("edit.delete", Some("sketch"))
                .first()
                .map(String::as_str),
            Some("x")
        );
        let own = r#"[{"context": "sketch",
            "bindings": {"cmd-enter": "sketch.exit", "enter": "sketch.exit"}}]"#;
        k.blocks.extend(Keymap::parse(own).unwrap().blocks);
        assert_eq!(
            k.keys_for("sketch.exit", Some("sketch")),
            ["enter", "cmd-enter"]
        );
    }

    /// Delete and Backspace delete wherever X does, and
    /// the hints still teach X; ⌘C, ⌘X, ⌘V and ⌘D reach a part's sketch
    /// as well as a drawing. In the model ⌘D is Duplicate's, Duplicate Material's while a
    /// material's panel is open.
    #[test]
    fn delete_backspace_and_the_clipboard_keys_reach_every_editor() {
        use crate::command::CommandContext;
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        for ctx in [
            "model",
            "sketch",
            "drawing",
            "assembly",
            "drawing.dimension",
        ] {
            for chord in ["x", "backspace", "delete"] {
                assert_eq!(
                    k.resolve(chord, Some(ctx)),
                    Some("edit.delete"),
                    "{chord} in {ctx}"
                );
            }
            assert_eq!(
                k.keys_for("edit.delete", Some(ctx))
                    .first()
                    .map(String::as_str),
                Some("x")
            );
        }
        // an extension's tab keeps its own Delete
        assert_eq!(
            k.resolve("backspace", Some("extension")),
            Some("extension.delete")
        );
        assert_eq!(
            k.resolve("delete", Some("extension")),
            Some("extension.delete")
        );
        // no other command loses a key to them in any context
        for chord in ["backspace", "delete", "cmd-c", "cmd-x", "cmd-v"] {
            let id = k.resolve(chord, None).unwrap();
            assert_eq!(
                k.clash(chord, None, id)
                    .filter(|c| c.command != "extension.delete"),
                None
            );
        }
        for (chord, id) in [
            ("cmd-c", "edit.copy"),
            ("cmd-x", "edit.cut"),
            ("cmd-v", "edit.paste"),
            ("cmd-d", "edit.duplicate"),
        ] {
            assert_eq!(
                k.resolve(chord, Some("sketch")),
                Some(id),
                "{chord} in a sketch"
            );
            assert_eq!(
                k.resolve(chord, Some("drawing")),
                Some(id),
                "{chord} in a drawing"
            );
        }
        assert_eq!(
            k.resolve("cmd-d", Some("model")),
            Some("transform.duplicate")
        );
        assert_eq!(
            k.resolve("cmd-d", Some(crate::command::LOOK_SELECTED)),
            Some("look.duplicate")
        );
        let copy = r.get("edit.copy").unwrap();
        let part = CommandContext {
            document_open: true,
            ..Default::default()
        };
        let sketch = CommandContext {
            sketch_active: true,
            ..part
        };
        let drawing = CommandContext {
            drawing_active: true,
            ..part
        };
        let assembly = CommandContext {
            assembly_active: true,
            ..part
        };
        assert!(copy.when.holds(&sketch) && copy.when.holds(&drawing));
        assert!(!copy.when.holds(&part));
        // an assembly's components copy, paste and duplicate, never cut
        for id in ["edit.copy", "edit.paste", "edit.duplicate"] {
            assert!(r.get(id).unwrap().when.holds(&assembly), "{id}");
            assert_eq!(
                k.resolve(r.get(id).unwrap().default_keys[0], Some("assembly")),
                Some(id)
            );
        }
        let cut = r.get("edit.cut").unwrap();
        assert!(cut.when.holds(&sketch) && cut.when.holds(&drawing));
        assert!(!cut.when.holds(&assembly) && !cut.when.holds(&part));
        // the select-all key is everywhere a document is
        assert_eq!(k.resolve("cmd-a", Some("model")), Some("selection.all"));
        assert_eq!(k.resolve("cmd-a", Some("assembly")), Some("selection.all"));
    }

    /// Setting a command's keys in a context replaces
    /// exactly those, the others it keeps among them stay; a key taken
    /// from another command leaves that one its other keys.
    #[test]
    fn a_commands_keys_are_set_whole_in_their_own_block() {
        let r = CommandRegistry::with_builtins();
        let mut k = Keymap::defaults(&r);
        let palette = k.keys_in("window.palette", None);
        assert!(palette.len() > 1, "the palette has more than one key");
        // one replaced: the others stay
        let mut keys = palette.clone();
        let gone = keys.remove(0);
        keys.push("cmd-p".into());
        k.set_keys(None, "window.palette", &keys);
        let now = k.keys_in("window.palette", None);
        assert!(now.contains(&"cmd-p".to_owned()));
        assert!(!now.contains(&gone));
        assert_eq!(now.len(), palette.len());
        assert_eq!(k.resolve("cmd-p", Some("model")), Some("window.palette"));
        assert_eq!(k.resolve(&gone, None), None);
        // a key taken from another command in the same block
        let undo = k.keys_in("edit.undo", None);
        k.set_keys(
            None,
            "window.palette",
            &[now.clone(), vec![undo[0].clone()]].concat(),
        );
        assert_eq!(k.resolve(&undo[0], None), Some("window.palette"));
        assert!(!k.keys_in("edit.undo", None).contains(&undo[0]));
        // a context's block is its own: a part's keys leave the global
        // block alone
        k.set_keys(Some("model"), "feature.extrude", &["x".into(), "e".into()]);
        assert_eq!(k.keys_in("feature.extrude", Some("model")), ["e", "x"]);
        assert!(k.keys_in("feature.extrude", None).is_empty());
        // none: the command has no key there
        k.set_keys(Some("model"), "feature.extrude", &[]);
        assert_eq!(k.resolve("e", Some("model")), None);
    }

    /// A running feature tool's keys (its options, OK and
    /// Cancel) are commands in `model.tool`, nested in the model's: each
    /// runs its own command there and meets no other, the model's keys
    /// still reach the tool, and a key bound elsewhere is told it stays
    /// the tool's while one runs.
    #[test]
    fn a_feature_tools_keys_are_its_own_and_clash_with_nothing() {
        use crate::command::{CommandContext, FEATURE_TOOL};
        let r = CommandRegistry::with_builtins();
        let k = Keymap::defaults(&r);
        let tool: Vec<_> = r.iter().filter(|s| s.when == When::FeatureTool).collect();
        assert!(tool.len() >= 11, "OK, Cancel and the options");
        let mut seen = std::collections::BTreeSet::new();
        for spec in &tool {
            assert_eq!(spec.when.key_context(), Some(FEATURE_TOOL));
            for key in spec.default_keys {
                assert!(seen.insert(*key), "{key} twice in a tool");
                assert_eq!(k.resolve(key, Some(FEATURE_TOOL)), Some(spec.id.0));
                // only Move, Rotate, Scale and Duplicate's own keys stand
                // over a tool's, in the context nested in it
                let clash = k.clash(key, Some(FEATURE_TOOL), spec.id.0);
                assert!(
                    clash.as_ref().is_none_or(|c| c.shadows
                        && c.context.as_deref() == Some(crate::command::TRANSFORM_TOOL)),
                    "{key}: {clash:?}"
                );
                assert_eq!(
                    k.keys_for(spec.id.0, Some(FEATURE_TOOL)).first(),
                    Some(&(*key).to_owned())
                );
            }
        }
        for (key, id) in [
            ("q", "feature.option_add"),
            ("w", "feature.option_cut"),
            ("u", "feature.option_surface"),
            ("r", "feature.option_reverse"),
            ("t", "feature.option_through_all"),
            ("m", "feature.option_mid_plane"),
            ("d", "feature.option_two_directions"),
            ("n", "feature.option_up_to_next"),
            ("enter", "feature.accept"),
            ("escape", "feature.cancel"),
        ] {
            assert_eq!(k.resolve(key, Some(FEATURE_TOOL)), Some(id), "{key}");
        }
        // Move, Rotate, Scale and Duplicate's own keys, a tool's OK and
        // Cancel and the model's beneath them
        let transform = Some(crate::command::TRANSFORM_TOOL);
        for (key, id) in [
            ("w", "transform.orientation"),
            ("v", "transform.place_pivot"),
            ("alt-v", "transform.clear_pivot"),
            ("enter", "feature.accept"),
            ("q", "feature.option_add"),
            ("e", "feature.extrude"),
        ] {
            assert_eq!(k.resolve(key, transform), Some(id), "{key}");
        }
        // the model's keys reach a tool where its own do not; outside
        // one, Enter and Esc are the model's
        assert_eq!(k.resolve("e", Some(FEATURE_TOOL)), Some("feature.extrude"));
        assert_eq!(
            k.resolve("f", Some(FEATURE_TOOL)),
            k.resolve("f", Some("model"))
        );
        assert_eq!(k.resolve("enter", Some("model")), Some("feature.edit"));
        assert_eq!(k.resolve("escape", Some("model")), Some("selection.clear"));
        // Q bound everywhere: it stays Add while a tool runs
        let c = k.clash("q", None, "window.palette").unwrap();
        assert_eq!(c.context.as_deref(), Some(FEATURE_TOOL));
        assert_eq!(c.command, "feature.option_add");
        assert!(c.shadows);
        // they hold while a tool runs in a part, nowhere else
        let part = CommandContext {
            document_open: true,
            ..Default::default()
        };
        let running = CommandContext {
            feature_tool: true,
            ..part
        };
        assert!(When::FeatureTool.holds(&running));
        assert!(!When::FeatureTool.holds(&part));
        assert!(!When::FeatureTool.holds(&CommandContext {
            sketch_active: true,
            ..running
        }));
        assert!(!When::FeatureTool.holds(&CommandContext {
            assembly_active: true,
            ..running
        }));
    }

    /// A tool's key moved in Settings is the tool's new
    /// key, its old one free there again.
    #[test]
    fn a_tool_option_remaps_in_its_own_block() {
        use crate::command::FEATURE_TOOL;
        let r = CommandRegistry::with_builtins();
        let mut k = Keymap::defaults(&r);
        k.set_keys(
            Some(FEATURE_TOOL),
            "feature.option_reverse",
            &["shift-r".into()],
        );
        assert_eq!(
            k.keys_for("feature.option_reverse", Some(FEATURE_TOOL)),
            ["shift-r"]
        );
        assert_eq!(
            k.resolve("r", Some(FEATURE_TOOL)),
            k.resolve("r", Some("model")),
            "R is the model's again in a tool"
        );
    }

    #[test]
    fn rejects_unknown_commands() {
        let r = CommandRegistry::with_builtins();
        let k = Keymap::parse(r#"[{"bindings": {"x": "nope.nothing"}}]"#).unwrap();
        assert!(matches!(
            k.validate(&r),
            Err(KeymapError::UnknownCommand { .. })
        ));
    }
}
