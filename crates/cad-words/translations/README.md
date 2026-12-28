# The app in other languages

The app is written in British English and shown in German, French and Italian
too. Settings › General › Language chooses; System, the
default, is the language of the computer.

The English is `crates/cad-words/locales/en-GB`. A translation is the same
files and ids under `locales/de`, `fr` and `it`. A message with no translation
is shown in English, so new text needs nothing here to work.

## New and changed text

Over each translated message is the mark of the English it was made from
(`# 3fa9c1d2`), so what is new and what has changed since are found:

```sh
python3 -I scripts/words-translate.py                    # how much each language has
python3 -I scripts/words-translate.py todo de out/       # what is needed, in chunks: out/en/001.txt…
python3 -I scripts/words-translate.py check de out/      # whether out/de/*.txt is whole
python3 -I scripts/words-translate.py take de out/       # into locales/de
```

A translator, a person or an agent, reads this page, the language's own
([German](de.md), [French](fr.md), [Italian](it.md)) and `glossary.tsv`, and
writes `out/de/001.txt` for `out/en/001.txt`: the same numbers, `N = text`.
Never edit a translation without its mark: `take` writes it.

A translated message that no longer fits the English (its id is gone, or its
arguments changed) is left out as the app is built and shows in English, so
whoever changes the English leaves the translations alone. `build.rs` refuses
only a translation that does not parse or types a product's name.

A message with no words of its own (`{ $who }: { $what }`) is not in the
chunks: `take` writes it as each language does, French's space before a colon
and its quotes, no capital lost in German (`wordless`).

## The format (Fluent)

- `{ $name }` is filled in as the app runs: a name, a number or another text.
  Every variable stays, spelled the same, wherever the sentence needs it.
- `{ -app }`, `{ -pdm }`, `{ -apps }`, `{ -link }` and `{ -files-app }` are
  names, kept as they are.
- `{ $n -> [one] … *[other] … }` chooses by a count. A translation may choose
  where the English does not (an adjective that agrees, an English word that
  arrives in a variable: `{ $redo -> [undo] … *[redo] … }`). Keys that are
  words are the code's and are never translated.
- `LOWER`, `LOWER_FIRST` and `UPPER_FIRST` fit a text into another. German
  leaves LOWER off, for its nouns.
- `.keywords` under a command's title are what people type to find it. The
  English ones find it in every language, so give the language's own.

## How to write

- As good software in that language says it. Translate the meaning, not the
  words. The reader uses CAD all day.
- Short and plain, as the English is. Buttons, tabs, headings and cells have
  little room.
- No dash as punctuation, no filler, no explanation the English does not have.
- One term, one word: `glossary.tsv`.
- One English word can have two senses: Round (a fillet, a shape, around), Flat
  (a face, a flat pattern), Sheet (a drawing's page, sheet metal), Draft (tapered
  faces, a version not released), Release (in the PDM, letting go of the mouse),
  Close (a window, a tight fit), Fillet (a feature, a weld).
- Where the gender or number of `{ $name }` is not known, a wording that fits any.
- Stays English: names the app gives what is made (Sketch1), what the Terminal
  reads and answers, script words, file extensions, units.
- A number in an example has the language's decimal comma ("1,5 mm"): fields read
  numbers so. The name of a standard or a thread keeps its point (ASME Y14.5, M2.5).

## What a language never changes

A language is only what is drawn. What is kept in a file, sent to the engine or
Imbrex, compared or looked up is the same in every one, so a part saved in German
is the part saved in English:

- Everything refers by its id, never by its title. A title is only for reading.
- Front, Top and Right Plane, the axes and the origin are drawn in the language
  showing (`RefPlane::shown_label`, `Datum::shown_name`) and kept in English
  (`kept_label`, `kept_name`), as the library's own categories are
  (`Category::shown_name`). The Terminal reads and answers the English.
- A step of Undo is a `StepName`: English where it is sent and kept, drawn by
  `cad_words::shown_step`.
- A value is a `Shown`: a decimal comma where the language has one, a point in
  what is kept. In German, French and Italian a function's arguments are parted by
  a semicolon (`max(a; 2,5)`). A computer set to Switzerland writes German and
  Italian with a point.
- Any part, assembly or drawing made in the accented test language has none of
  its accented text in its file or its requests, and one made in German opens and
  saves the same in English (`make words-leaks`, `IN=de` for German).

## Looking at it

A debug build and the harness show a language without Settings:
`{"command": "debug.language", "args": {"language": "de"}}` (`tests/visual/harness.md`).
Put it first in a script: a sentence made before it stays as it was made.

## Not translated yet

What is printed on a drawing, messages Imbrex's server writes
itself, extensions, `commands-internal.ftl` and the mock
kernel. A drawing prints a decimal point in every language. The names the app
gives what is made (Sketch1, Boss-Extrude1) are English in every language, and so
is a step of Undo the engine names.
