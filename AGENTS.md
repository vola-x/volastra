# AGENTS.md: working on Volastra and Imbrex

Volastra is a CAD app written in Rust. Imbrex is its PDM server. The code calls
them `cad` and `pdm`.

`features/` says what the app does, one page per feature. How it does it is in the
code: each crate's `src/lib.rs` starts by saying what the crate is for.

Ask before you change how the app looks or behaves in a way you were not asked for.

## Rules

- **Mock up large visual features first.** Show a mockup of a new mode, tab, pane
  or flow before you build it. Smaller UI work follows the patterns that are
  there.
- **Look at what you changed.** Use `make app-shot` or `make app-script`, and
  include screenshots with a visual change.
- **Keep to the crate boundaries.** Only `cad-ui` and `cad-app` import `gpui`, and
  only `cad-occt` calls Open CASCADE. Logic goes in the crates without a UI, with
  unit tests. The app never depends on Imbrex's server (`imbrex/`). `make check`
  enforces this.
- **Every user action is a command** (`cad-commands`). Views, keys and menus
  never change state any other way.
- **Every colour is a `Theme` token.** If none fits, add one in `cad-theme`.
- **Change a protocol in one commit**: `cad-protocol`, the engine, the mock and the
  tests together. A breaking change to Imbrex's API also raises `PROTOCOL` in
  `pdm-protocol`.
- **Leave the gpui-ce revision alone.** It is our own fork, and moving it is a
  migration of its own.
- **Justify every new dependency** with a line in the commit message. Its
  licence must be compatible with the GPL 3.
- **Commit only what may be public.** No private parts, or anything measured on
  them, and no personal names, e-mail addresses or home folders. Keep your own
  parts in `temp/`, which git ignores.
- **Name no other CAD or design product**, except a file format, a library we use
  or a keyboard preset.
- **Write how things are, not how they came to be.** Comments and pages describe what
  the code does now, and why it must. Leave out dates, who asked for it, what it
  replaced and plans; those go in the commit message.
- **Say each thing once.** Explain code in the code, next to what it explains. A
  surprise in a library or an operating system is a comment where it is worked around, or
  an entry in `crates/gotchas.md` if it has no one place.
- **Run the checks before a merge** (next section). Say in the commit message what
  you ran, and report a failing test as failing.

## The feature pages

When you add a feature or change how one works, change its page in `features/`, or add
one and list it in `features/README.md`.

A page says what the feature does and how to use it, for someone who has never opened the
code. Use the names on screen. Leave out how it is built: file names, algorithms, figures
and limits belong to the code, and a second copy goes out of date. Leave out what is not
built yet, and tools' letter keys: they depend on the layout the user picks
(`crates/cad-ui/src/key_layouts.rs`).

## Build and check

`README.md` says what to install. `make` lists every target.

```sh
make occt         # once, and when occt/ changes: Open CASCADE with our patches
make app          # build and run the app (app-release: optimised; app-debug: quickest to build)
make run          # run the app as last built

make check        # boundaries, texts and tool contracts: fast
make clippy       # warnings are errors
make test         # unit tests of the crates without a UI
```

Run only the checks your change could break; the full set is for a release or a very
large feature. This table says which check covers what:

| changed | also run |
|---|---|
| `cad-ui`, `cad-app` | `cargo test -p cad-ui`, and look at it on screen |
| the engine, `cad-features`, `cad-occt` | `make engine-test`, `make geometry`, `make baselines` |
| `velarium` | `make velarium` with a scenario for the fix, and `make geometry` |
| the renderer or a shader | `make render` |
| a protocol, or anything called often | `make perf` |
| Imbrex, `pdm-*` | `cargo test -p pdm-server -p pdm-client -p pdm-protocol` |
| text a user reads | `make words-check` |
| a sketch curve, relation or tool | `make sketch-matrix` |

**A new modelling feature** also needs a tool contract (`cad-tools`), a geometry script
(`tests/geometry/README.md`), a place in the showcase part
(`crates/cad-kernel/src/showcase.rs`) and a case in `make opens`.

**If a saved feature now builds differently**, raise its number in
`cad_features::kind_rules` and raise `GEOMETRY_ENGINE`. Older files are only
rebuilt when these change.

## Code

- Rust 2024, `cargo fmt`, clippy clean. Libraries return errors with `thiserror`;
  only the app uses `anyhow`. No `unwrap` outside tests, unless a comment says why
  it cannot fail.
- Comments explain *why*. Unit tests sit next to the code.
- Python uses the standard library only.
- Lengths are millimetres. Angles are degrees wherever a user sees them, and
  radians where they place geometry in the protocol. Convert at the UI edge only.
- Commit messages: an imperative subject, then what you verified.

## Interface

Every tool, panel and view behaves the same way:

- **A tool takes what is selected**, or what is picked while it runs. Started with
  nothing, it opens and says what to select. Enter or a right-click finishes it, and Esc
  cancels it.
- **What a tool takes shows in pick boxes**, one for each input. The box taking clicks is
  ringed.
- **Every click answers within a tenth of a second.** Longer work runs off the UI
  thread and shows that it is running.
- **Show a message where the user is looking**, never only in the status bar.
- **Say why a button is greyed**, in its tooltip.
- **Nothing is "changed" unless the user changed it.** Opening, looking and
  rebuilding never ask for a save.
- **Unfinished commands stay hidden**, out of the palette and the keymap.
- **Take key names from the keymap**, never typed, so that a remapped key shows.
- **Text stays in its box**: it wraps, ends in "…" or its box grows.

Tools get most of this from their contract (`cad-tools`) and the shared controls
(`cad-ui`'s `pick_box`, `controls` and `kit`). Use those instead of writing your own.

## Text and languages

Never type text a user reads into the code. Every text is a message in
`crates/cad-words`, so that it can be translated; read the top of its `src/lib.rs`
before you add or change one. Change the English only: how the other languages follow is
in `crates/cad-words/translations/`.

**Write for a CAD user who has never seen the code.** You know what "it" is; they have only
the message.

- Say what happened, then what it means or what to do. Leave out what they can see.
- Name the thing. Don't start with "It", "Its", "That" or "What…" unless it has just been
  named.
- Use whole, ordinary sentences in British English, two at most. One has no full stop; two
  each have one. Don't join them with a colon.
- A refusal is "Unable to …", then the reason. A failure is "… could not be …", then the
  cause. Something that no longer exists "no longer exists": it is not "gone".
- Use the names on screen, never the code's. "Select" is for a thing in the model, "click"
  for a control, "choose" for a list.
- Command titles are in title case, and end in "…" if they ask for more before they act.

| not | but |
|---|---|
| The hole does not fill | The hole could not be filled |
| What it is placed by is no longer in the part | The geometry it references no longer exists |
| That is this part's own | This item already belongs to this part |
| A face round it would be squashed into a line: move it less far | A neighbouring face would collapse. Move it a shorter distance. |
| It is still going in | Wait for the component to finish loading |

**Read every new message by itself before you finish**, as someone who has never used the
app. `make check` refuses a new or changed message until this is done:
`python3 -I scripts/words-plain.py --read` prints each as the user sees it, and how to mark it
as read. Reword what you would have to explain. Then look at it on screen.

Never decide anything by a message's words: compare its id (`Text::is`), so that a new wording
changes nothing else.

Language changes what is drawn, never what is saved, sent, compared or looked up.
Refer to things by id, never by the title on screen.

## Names

Users read "Volastra" and "Imbrex"; code says `cad` and `pdm`. Take product names
and file extensions from `cad-brand`, never typed, so that a rename is one edit.

## Where to look

| for | look in |
|---|---|
| what a feature does | `features/` |
| windows, panels and the view | `cad-ui`, drawn by `cad-render` |
| commands and keys | `cad-commands` |
| what each tool takes | `cad-tools` |
| sketching: tools, snapping, the solver | `cad-sketch`, `cad-gcs` |
| the modelling engine | `cad-engine`, with `cad-features`, `cad-model` and `cad-topo` |
| Open CASCADE | `cad-occt`, and `occt/README.md` for our build of it |
| Velarium, the surface solver | `velarium` |
| messages between the app and the engine | `cad-protocol`, sent by `cad-kernel` |
| drawings | `cad-drawing` |
| files | `cad-files`, and `crates/cad-ui/src/files.rs` for what the app adds |
| algorithmic parts | `cad-algo`, `crates/cad-engine/src/script.rs` |
| scripts, agents and the Terminal | `cad-script`, `cad-terminal` |
| extensions | `cad-extension`; Flow is `extensions/flow/` |
| Imbrex | `imbrex/`, with `pdm-protocol` and `pdm-client` |
| playing a script through the app | `tests/visual/harness.md` |
| surprises in Open CASCADE | `occt/gotchas.md` |
| surprises in GPUI, geometry, the systems and build tools | `crates/gotchas.md` |
| translating | `crates/cad-words/translations/` |
| the app updating itself | `cad-update`, and `crates/cad-ui/src/app_update.rs` |
| making a release | `scripts/release/README.md` |
