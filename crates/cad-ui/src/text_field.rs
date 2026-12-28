//! The text being typed into a field, edited the way a Mac text field
//! edits: a caret and a selection, Shift to extend,
//! Option for words, ⌘ for line ends, select all, cut, copy and paste
//! text, and undo inside the field (typing runs group into one step), so
//! ⌘Z while typing undoes typing, not the document. No GPUI here: the
//! views measure where a click lands and pass a byte offset.

/// Modifier keys held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyMods {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyMods {
    /// From a keymap chord: `cmd-shift-left`.
    pub fn from_chord(chord: &str) -> KeyMods {
        KeyMods {
            cmd: chord.contains("cmd-") || chord.contains("ctrl-"),
            shift: chord.contains("shift-"),
            alt: chord.contains("alt-"),
        }
    }
}

/// What the clipboard's keys ask of the field typed in: ⌘X, ⌘C and ⌘V
/// (Ctrl on Windows and Linux, which the keymap names `cmd` as well).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Cut,
    Copy,
    Paste,
}

impl Clip {
    /// The clipboard's key a chord is, if it is one.
    pub fn of_chord(chord: &str) -> Option<Clip> {
        match chord {
            "cmd-x" => Some(Clip::Cut),
            "cmd-c" => Some(Clip::Copy),
            "cmd-v" => Some(Clip::Paste),
            _ => None,
        }
    }
}

/// `s` as a one-line field takes it pasted: the line breaks at its ends
/// dropped (a link copied with its line's end), the others and tabs
/// spaces.
pub fn one_line(s: &str) -> String {
    s.trim_matches(['\r', '\n'])
        .replace("\r\n", " ")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    None,
    Typing,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextField {
    pub text: String,
    /// Byte offset of the caret.
    pub caret: usize,
    /// The other end of a selection (byte offset), when text is selected.
    pub anchor: Option<usize>,
    /// It takes a number or an expression: `text` has it as the app keeps
    /// it, and it is typed, pasted, copied and drawn ([`Self::shown`]) with
    /// the language's decimal mark.
    number: bool,
    history: Vec<(String, usize, Option<usize>)>,
    future: Vec<(String, usize, Option<usize>)>,
    last: Op,
}

impl Default for TextField {
    fn default() -> Self {
        TextField::new(String::new(), false)
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl TextField {
    /// `select_all`: a value meant to be replaced (a number, a name)
    /// starts selected; other text starts with the caret at the end.
    pub fn new(text: String, select_all: bool) -> TextField {
        let caret = text.len();
        TextField {
            text,
            caret,
            anchor: select_all.then_some(0),
            number: false,
            history: Vec::new(),
            future: Vec::new(),
            last: Op::None,
        }
    }

    /// A field for a number or an expression, `text` as the app keeps it.
    pub fn number(text: String, select_all: bool) -> TextField {
        TextField {
            number: true,
            ..TextField::new(text, select_all)
        }
    }

    /// The text as it is drawn and copied. Byte for byte as long as `text`,
    /// so the caret and the selection are the same in both.
    pub fn shown(&self) -> std::borrow::Cow<'_, str> {
        self.drawn(&self.text)
    }

    fn drawn<'a>(&self, kept: &'a str) -> std::borrow::Cow<'a, str> {
        if self.number && cad_words::decimal_comma() {
            cad_words::Shown::new(kept).to_string().into()
        } else {
            kept.into()
        }
    }

    /// `s` typed or pasted, as `text` has it.
    fn taken<'a>(&self, s: &'a str) -> std::borrow::Cow<'a, str> {
        if self.number {
            cad_words::kept_number(s)
        } else {
            s.into()
        }
    }

    /// A character typed, over the selection.
    pub fn type_char(&mut self, c: char) {
        self.type_str(&c.to_string());
    }

    /// What the user types or pastes, over the selection ([`Self::insert`]
    /// is for a text the app has: a variable's name).
    pub fn type_str(&mut self, s: &str) {
        let s = self.taken(s).into_owned();
        self.insert(&s);
    }

    /// The selected text as the clipboard takes it.
    pub fn copied(&self) -> Option<String> {
        self.selected_text().map(|s| self.drawn(s).into_owned())
    }

    /// The keys every one-line field takes: arrows, Home and End, erase,
    /// ⌘A, ⌘Z and ⌘⇧Z, and typed characters. False for the keys it leaves
    /// to its owner (Enter, Tab, Esc, ↑ ↓).
    pub fn key(&mut self, key: &str, ch: Option<char>, m: KeyMods) -> bool {
        match key {
            "left" | "right" => self.arrow(key == "right", m),
            "home" => self.move_to(0, m.shift),
            "end" => self.move_to(self.text.len(), m.shift),
            "backspace" | "delete" => self.erase(key == "delete", m),
            "a" if m.cmd => self.select_all(),
            "z" if m.cmd && m.shift => {
                self.redo();
            }
            "z" if m.cmd => {
                self.undo();
            }
            "space" => self.insert(" "),
            "enter" | "tab" | "escape" | "up" | "down" => return false,
            _ if m.cmd => return false,
            _ => match ch {
                Some(c) if !c.is_control() => self.type_char(c),
                _ => return false,
            },
        }
        true
    }

    /// The selected byte range, if any.
    pub fn selected(&self) -> Option<std::ops::Range<usize>> {
        let a = self.anchor?;
        (a != self.caret).then(|| a.min(self.caret)..a.max(self.caret))
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selected().map(|r| &self.text[r])
    }

    fn remember(&mut self, op: Op) {
        // a run of typing is one undo step
        if !(op == Op::Typing && self.last == Op::Typing) {
            self.history
                .push((self.text.clone(), self.caret, self.anchor));
        }
        self.future.clear();
        self.last = op;
    }

    /// Removes the selected text. `true` if there was some.
    pub fn take_selection(&mut self) -> bool {
        let Some(r) = self.selected() else {
            self.anchor = None;
            return false;
        };
        self.text.replace_range(r.clone(), "");
        self.caret = r.start;
        self.anchor = None;
        true
    }

    /// Types `s` over the selection. A character typed is a step of ⌘Z
    /// with those typed after it, one typed over a selection too (it
    /// starts the run: whatever made the selection ended the last).
    pub fn insert(&mut self, s: &str) {
        let typing = s.chars().count() == 1;
        self.remember(if typing { Op::Typing } else { Op::Other });
        self.take_selection();
        self.text.insert_str(self.caret, s);
        self.caret += s.len();
    }

    /// Replaces everything (a step of a number field, a picked preset).
    pub fn replace_all(&mut self, s: &str, select: bool) {
        self.remember(Op::Other);
        self.text = s.to_owned();
        self.caret = self.text.len();
        self.anchor = select.then_some(0);
    }

    pub fn prev(&self, i: usize) -> usize {
        self.text[..i]
            .char_indices()
            .next_back()
            .map(|(j, _)| j)
            .unwrap_or(0)
    }

    pub fn next(&self, i: usize) -> usize {
        self.text[i..]
            .chars()
            .next()
            .map(|c| i + c.len_utf8())
            .unwrap_or(i)
    }

    /// The start of the word before `i` (Option-←).
    pub fn word_left(&self, i: usize) -> usize {
        let mut j = i;
        while j > 0 && !self.text[..j].chars().next_back().is_some_and(is_word) {
            j = self.prev(j);
        }
        while j > 0 && self.text[..j].chars().next_back().is_some_and(is_word) {
            j = self.prev(j);
        }
        j
    }

    /// The end of the word after `i` (Option-→).
    pub fn word_right(&self, i: usize) -> usize {
        let mut j = i;
        while j < self.text.len() && !self.text[j..].chars().next().is_some_and(is_word) {
            j = self.next(j);
        }
        while j < self.text.len() && self.text[j..].chars().next().is_some_and(is_word) {
            j = self.next(j);
        }
        j
    }

    pub fn line_start(&self, i: usize) -> usize {
        self.text[..i].rfind('\n').map(|j| j + 1).unwrap_or(0)
    }

    pub fn line_end(&self, i: usize) -> usize {
        self.text[i..]
            .find('\n')
            .map(|j| i + j)
            .unwrap_or(self.text.len())
    }

    /// The same column on the line above (`up`) or below; at the first or
    /// last line, the start or end of the text (as a Mac field does).
    pub fn vertical(&self, i: usize, up: bool) -> usize {
        let start = self.line_start(i);
        let col = self.text[start..i].chars().count();
        let target = if up {
            if start == 0 {
                return 0;
            }
            self.line_start(start - 1)
        } else {
            let end = self.line_end(i);
            if end >= self.text.len() {
                return self.text.len();
            }
            end + 1
        };
        let end = self.line_end(target);
        self.text[target..end]
            .char_indices()
            .nth(col)
            .map(|(j, _)| target + j)
            .unwrap_or(end)
    }

    /// Moves the caret; `extend` (Shift) grows the selection instead.
    pub fn move_to(&mut self, to: usize, extend: bool) {
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = to.min(self.text.len());
        self.last = Op::None;
    }

    /// ← / →: with a selection and no Shift, to its start or end.
    pub fn arrow(&mut self, right: bool, m: KeyMods) {
        if !m.shift
            && let Some(r) = self.selected()
            && !m.cmd
            && !m.alt
        {
            self.move_to(if right { r.end } else { r.start }, false);
            return;
        }
        let i = self.caret;
        let to = match (right, m.cmd, m.alt) {
            (false, true, _) => self.line_start(i),
            (true, true, _) => self.line_end(i),
            (false, _, true) => self.word_left(i),
            (true, _, true) => self.word_right(i),
            (false, ..) => self.prev(i),
            (true, ..) => self.next(i),
        };
        self.move_to(to, m.shift);
    }

    /// Backspace (Option: the word, ⌘: to the line's start) and Delete.
    pub fn erase(&mut self, forward: bool, m: KeyMods) {
        if self.selected().is_some() {
            self.remember(Op::Other);
            self.take_selection();
            return;
        }
        let i = self.caret;
        let (a, b) = match (forward, m.cmd, m.alt) {
            (false, true, _) => (self.line_start(i), i),
            (false, _, true) => (self.word_left(i), i),
            (false, ..) => (self.prev(i), i),
            (true, _, true) => (i, self.word_right(i)),
            (true, ..) => (i, self.next(i)),
        };
        if a == b {
            return;
        }
        self.remember(Op::Other);
        self.text.replace_range(a..b, "");
        self.caret = a;
        self.anchor = None;
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.text.len();
        self.last = Op::None;
    }

    /// ⌘V: `s` typed in over the selection, one step of ⌘Z; on one line
    /// ([`one_line`]) unless the field takes `lines`. `false` with nothing
    /// to put in.
    pub fn paste(&mut self, s: &str, lines: bool) -> bool {
        let s = if lines {
            s.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            one_line(s)
        };
        if s.is_empty() {
            return false;
        }
        self.type_str(&s);
        true
    }

    /// The clipboard's key on the field, the same in every field: what
    /// goes on the clipboard (the selection, copied or cut), and whether
    /// the text changed. `pasted` is the clipboard's text, for ⌘V.
    pub fn clip(
        &mut self,
        clip: Clip,
        pasted: Option<&str>,
        lines: bool,
    ) -> (Option<String>, bool) {
        match clip {
            Clip::Copy => (self.copied(), false),
            Clip::Cut => {
                let out = self.cut();
                let changed = out.is_some();
                (out, changed)
            }
            Clip::Paste => (None, pasted.is_some_and(|p| self.paste(p, lines))),
        }
    }

    /// ⌘X: the selected text, gone from the field.
    pub fn cut(&mut self) -> Option<String> {
        let s = self.copied()?;
        self.remember(Op::Other);
        self.take_selection();
        Some(s)
    }

    /// A press in the field at byte `at`: 1 places the caret (Shift
    /// extends), 2 selects the word (a number with its point, `12.5`, as
    /// a browser takes it: a value double-clicked to be typed over), 3 everything.
    pub fn click(&mut self, at: usize, count: usize, extend: bool) {
        let at = self.snap(at);
        match count {
            2 => {
                let number = |c: char| c.is_ascii_digit() || c == '.';
                let on_number = self.text[at..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit())
                    || self.text[..at]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_ascii_digit());
                let (a, b) = if on_number {
                    (self.run_left_of(at, number), self.run_right_of(at, number))
                } else {
                    (self.word_left_of(at), self.word_right_of(at))
                };
                self.anchor = Some(a);
                self.caret = b;
            }
            n if n >= 3 => self.select_all(),
            _ => self.move_to(at, extend),
        }
        self.last = Op::None;
    }

    /// Dragging from a press: the selection runs from where it began.
    pub fn drag_to(&mut self, at: usize) {
        let at = self.snap(at);
        if self.anchor.is_none() {
            self.anchor = Some(self.caret);
        }
        self.caret = at;
        self.last = Op::None;
    }

    /// Whether anything typed is there to take back (⌘Z).
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    fn snap(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    fn word_left_of(&self, i: usize) -> usize {
        self.run_left_of(i, is_word)
    }

    fn word_right_of(&self, i: usize) -> usize {
        self.run_right_of(i, is_word)
    }

    /// The start of the run of characters `of` that ends at `i`.
    fn run_left_of(&self, i: usize, of: impl Fn(char) -> bool) -> usize {
        let mut j = i;
        while j > 0 && self.text[..j].chars().next_back().is_some_and(&of) {
            j = self.prev(j);
        }
        j
    }

    /// The end of the run of characters `of` that starts at `i`.
    fn run_right_of(&self, i: usize, of: impl Fn(char) -> bool) -> usize {
        let mut j = i;
        while j < self.text.len() && self.text[j..].chars().next().is_some_and(&of) {
            j = self.next(j);
        }
        j
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.history.pop() else {
            return false;
        };
        self.future
            .push((std::mem::take(&mut self.text), self.caret, self.anchor));
        (self.text, self.caret, self.anchor) = s;
        self.last = Op::None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.future.pop() else {
            return false;
        };
        self.history
            .push((std::mem::take(&mut self.text), self.caret, self.anchor));
        (self.text, self.caret, self.anchor) = s;
        self.last = Op::None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: KeyMods = KeyMods {
        cmd: false,
        shift: false,
        alt: false,
    };
    const SHIFT: KeyMods = KeyMods {
        cmd: false,
        shift: true,
        alt: false,
    };
    const ALT: KeyMods = KeyMods {
        cmd: false,
        shift: false,
        alt: true,
    };
    const CMD: KeyMods = KeyMods {
        cmd: true,
        shift: false,
        alt: false,
    };

    #[test]
    fn a_number_starts_selected_and_typing_replaces_it() {
        let mut f = TextField::new("12.5".into(), true);
        f.insert("3");
        assert_eq!(f.text, "3");
        assert!(f.undo());
        assert_eq!(f.text, "12.5");
    }

    #[test]
    fn shift_extends_and_option_moves_by_words() {
        let mut f = TextField::new("Ø6 THRU ALL".into(), false);
        f.arrow(false, ALT);
        assert_eq!(&f.text[f.caret..], "ALL");
        f.arrow(
            false,
            KeyMods {
                alt: true,
                shift: true,
                ..NONE
            },
        );
        assert_eq!(f.selected_text(), Some("THRU "));
        f.arrow(true, NONE);
        assert_eq!(&f.text[f.caret..], "ALL");
        f.arrow(false, CMD);
        assert_eq!(f.caret, 0);
        f.arrow(true, SHIFT);
        assert_eq!(f.selected_text(), Some("Ø"));
    }

    #[test]
    fn typing_runs_undo_together_and_redo() {
        let mut f = TextField::new(String::new(), false);
        for c in ["a", "b", "c"] {
            f.insert(c);
        }
        f.erase(false, ALT);
        assert_eq!(f.text, "");
        f.undo();
        assert_eq!(f.text, "abc");
        f.undo();
        assert_eq!(f.text, "");
        f.redo();
        assert_eq!(f.text, "abc");
    }

    #[test]
    fn clicks_place_select_words_and_all() {
        let mut f = TextField::new("MAT: STEEL".into(), false);
        f.click(6, 2, false);
        assert_eq!(f.selected_text(), Some("STEEL"));
        f.click(1, 1, false);
        assert_eq!((f.caret, f.anchor), (1, None));
        f.drag_to(3);
        assert_eq!(f.selected_text(), Some("AT"));
        f.click(0, 3, false);
        assert_eq!(f.selected_text(), Some("MAT: STEEL"));
        assert_eq!(f.cut().as_deref(), Some("MAT: STEEL"));
        assert_eq!(f.text, "");
    }

    #[test]
    fn up_and_down_keep_the_column_across_lines() {
        let mut f = TextField::new("ab\ncdef\ng".into(), false);
        f.move_to(5, false); // "cd|ef"
        assert_eq!(f.vertical(f.caret, true), 2); // "ab|"
        assert_eq!(f.vertical(f.caret, false), 9); // "g|"
        assert_eq!(f.vertical(1, true), 0);
    }

    /// A field for a number has it with a point whatever language shows; it
    /// is typed, pasted, drawn and copied with the language's own mark.
    #[test]
    fn a_number_is_typed_with_a_comma_and_kept_with_a_point() {
        use cad_words::{Language, in_language};
        for l in [Language::De, Language::Fr, Language::It] {
            in_language(l, || {
                let mut f = TextField::number("12.5".into(), true);
                assert_eq!(f.shown(), "12,5");
                assert_eq!(f.copied().as_deref(), Some("12,5"));
                for c in "3,75".chars() {
                    f.key(&c.to_string(), Some(c), KeyMods::default());
                }
                assert_eq!((f.text.as_str(), f.shown().as_ref()), ("3.75", "3,75"));
                // the caret and a selection are the same places in both
                f.click(1, 2, false);
                assert_eq!(f.selected(), Some(0..4));
                f.paste("1,25", false);
                assert_eq!(f.text, "1.25");
                f.paste("+0.5", false);
                assert_eq!(f.text, "1.25+0.5", "a point is a point too");
                assert!(f.undo());
                assert_eq!(f.text, "1.25");
                // a text has what is typed
                let mut f = TextField::new("1.5, rev. A".into(), false);
                f.type_char(',');
                assert_eq!(
                    (f.text.as_str(), f.shown().as_ref()),
                    ("1.5, rev. A,", "1.5, rev. A,")
                );
            });
        }
    }
}
