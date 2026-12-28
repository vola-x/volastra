# Visual scripts

Each file here is a harness script that builds something
the way a user would, with `check` steps along the way. No capture of the
window is held to an accepted picture. Two things read these scripts:

```sh
make geometry-record FILTER=a,b   # keep what a script builds as numbers (tests/geometry/README.md)
make geometry-flows               # the scripts with accepted numbers, through the app
```

What a part *is* is held to numbers by `make geometry`, which plays what these
scripts asked of the engine with no app; what the renderer draws is held to
pictures of its own by `make render`; how the window looks is looked at when
it changes (`make app-script SCRIPT=tests/visual/<name>.json`). A script with no
accepted numbers (a drawing's, an assembly's) is played by hand. A change to the
window alone adds no script.

To play them with no comparison: `cargo run -q -p cad-visual -- run
[--filter a,b] [--engine all]`, with the app built with the harness
(`cargo build -p cad-app --features harness`). Each plays in its own app
(off-screen, 1920x1080, as many at a time as two thirds of the cores, `--jobs n`
to say, without taking the keyboard or mouse); captures go to
`target/visual/actual/` and logs to `target/visual/logs/`.

These are the app's. An extension's scripts are a suite of their own, beside
the extension (`extensions/<id>/visual/`): played by the same
runner with `--suite <id>`, into `target/visual-<id>/`, with their own timing
history. A visual test per tool is a suite too, written from the contracts
when it runs (`make tool-shots`, `--suite tools`): each
tool on the panel started on the showcase part, its panel waiting, filled,
an entry refused, one lost, one changed (`debug.tool_state`), into
`target/visual-tools/`.

## A script

Every step a script can have is in `harness.md`.

`<name>.json`: a description, an optional theme, an optional `"kernel":
"engine"` (tests that build solids, which the mock kernel cannot: played on
the app's engine, skipped and shown as skipped where it is not built), an
optional
`"needs": "postgres"` (a script using the PDM starts a server of its own
with `debug.pdm_server`, a throwaway Postgres under
`/tmp/cad-visual/<name>`; skipped where no Postgres is found, as
`pdm-testing` finds one), and harness steps
ending with a check named after the file:

```json
{
  "description": "Corner rectangle from the origin: two horizontal and two vertical relations.",
  "steps": [
    {"command": "selection.set", "args": {"object": "XY_Plane"}},
    {"key": "s"},
    {"key": "r"},
    {"click": {"sketch": [0.3, 0.2]}},
    {"click": {"sketch": [40, 25]}},
    {"move": {"sketch": [60, -25]}},
    {"check": "sketch-rectangle-origin"}
  ]
}
```

- **One feature per script**, built the way a user would: keys and clicks
  rather than commands where the keys are the feature.
- **Point in sketch or model coordinates** (`{"sketch": [x, y]}`,
  `{"world": [x, y, z]}`, a drawing's `{"paper": [x, y]}`), not window
  pixels, so layout changes do not break scripts or change what they build.
  Chrome (a button, a tab, a row, a panel) by name,
  `{"on": "bar/feature.extrude"}`: a pixel
  of chrome moves with the layout.
- **Checks**: `{"check": "<file name>"}` at the end; more along the way are
  named `<file name>.<step>` (`sketch-undo-redo.undone`).
- **End with the pointer somewhere neutral** (empty canvas): a pointer
  resting on a button for long shows its tooltip.
- **Determinism**: the harness waits for the kernel and animations before
  every pointer step and every check, and status messages stay until the
  next command, so a check does not depend on the machine's speed. If a
  script still flickers between runs, fix the cause, not the tolerance.
- **Files a script writes** (saves, a recovery folder) go in
  `/tmp/cad-visual/<file name>/`, which the runner empties before
  playing it, so one run's leftovers never reach the next.

## Time

Every run keeps how long each script took (the app started, the script
played, the app gone) in a history every worktree shares
and `cargo clean` leaves: `.git/cad-visual/history.jsonl`, or
`CAD_VISUAL_HISTORY`. The summary says
which scripts got **slower** (over a quarter longer than the median of
their last 5 runs) and which are **creeping** (the median of their last 5
runs a fifth longer than the median of the first 5 of their history, once
it holds 10), a second or more either way: a script 1% slower each change
passes every time and is reported once it adds up. A script's history starts again
when its steps change, and runs are compared only with runs that played
as many scripts at once. Where a script spends its time is in its log (the
harness writes each step's time): every slower script in
the summary names the time outside its steps (the app and its kernel starting and quitting) and its
three slowest steps. A script waits for the kernel and extensions by
itself; a `wait_ms` after a command only makes it slower. Reported, never failed; times depend on what else
the machine is doing, which the medians mostly take out. The thresholds
are in `tools/visual/src/timing.rs`.

`--engine own` (the default) plays each script on its own kernel, the mock
or, for `"kernel": "engine"`, the app's engine; `--engine all` plays every
script on the engine, the mock dropped (`make geometry-flows`, `make
tool-shots`). The app is started with `CAD_ENGINE_BIN` (`--engine-bin`,
else `target/release/cad-engine`).

## Captures

A capture is a logical-size PNG (Retina, averaged down). Fonts and GPU
rasterisation differ between platforms, so two captures compare only from one
machine.
