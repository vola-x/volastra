# Playing a script through the app

Built with the `harness` feature, the app plays a list of steps off-screen, writes
pictures and exits with a status. Open the pictures to see what it drew.

```sh
make app-shot                                  # shell + mock kernel -> target/app.png
make app-script SCRIPT=tests/app/smoke.json # play a script (THEME=everforest optional)
make app-flow                                  # blank part -> sketch, both scripts
cargo run -p cad-app --features harness -- \
    --mock-kernel --offscreen --size 1920x1080 --delay-ms 1200 \
    --script my.json --screenshot final.png
```

**Look at 1920x1080 (16:9) by default.** The make
targets use it. PNGs are at device scale (3840x2160 on a Retina Mac);
`sips -Z 1920 in.png --out out.png` gives a 1:1 copy. Drop `--mock-kernel` to run the same script on the app's engine
(`make app-script ENGINE=1`).

Example scripts are in `tests/app/`.

## Flags

| flag | meaning |
|------|---------|
| `--offscreen` | window at (-10000, -10000): a real, rendered window that nobody sees; the app never activates, has no Dock icon and opens unfocused, so runs do not take the keyboard or mouse |
| `--size WxH` | window size in points (default 1400x900; PNGs are at device scale, 2x on a Retina Mac) |
| `--script <file.json>` | steps to play after the window has settled |
| `--screenshot <out.png>` | final capture after the script (or on its own) |
| `--delay-ms <n>` | a fixed wait before the first step (default 500), on top of waiting for the app to be idle and drawn; `cad-visual` passes 0 |
| `--perf <out.json>` | after every step wait until the app is idle and write how long each took to settle, and what held the window past the click budget (`make perf`) |
| `--live <dir>` | stay open and take steps from `<dir>` as they are written (Live, below) |
| `--check-dir <dir>` | where `check` steps write (default `target/visual/actual`) |
| `--geometry-dir <dir>` | `check` steps write the part's geometry as numbers to `<dir>/<name>.json` and take no picture (`tests/geometry/README.md`) |
| `--mock-kernel` | the mock kernel, no engine needed; use it in scripts unless the engine is the thing under test |

`--script` and `--screenshot` without `--features harness` exit 2 with a
message. Everything else works in a normal build.

## Script format

A JSON array. Each step is one of:

```json
"view.fit"                                                   // command id, no args
{"command": "debug.screenshot", "args": {"path": "a.png"}}  // command with args
{"command": "file.showcase", "args": {"shared": true}}      // the showcase as both engines build it (no 3D sketch, bridge or sheet metal): a script clicking on its drawing plays alike on either
{"wait_ms": 250}
{"screenshot": "b.png"}                                      // shorthand for debug.screenshot
{"screenshot": "c.png", "busy": true}                        // a capture now, nothing waited for: what shows while something runs (a part rebuilding as it opened)
{"key": "cmd-enter"}                                         // a real key press: focus, keymap, command
{"key": "4"}                                                 // one character also types into a sketch field
{"key": "escape", "busy": true}                              // the same without waiting for the kernel first: mid-build
{"key": "s", "refused": true}                                // a key that must be refused, saying why (S while a tool runs); taken, the step fails
{"modifiers": ["cmd"]}                                       // modifier keys pressed, the pointer still: "cmd", "alt", "shift"; [] lets every one go (a real change of the keys)
{"type": "MAT: {{ti"}                                        // text, a key per character with what it types (notes, fields)
{"resize": [1500, 900]}                                      // the window, logical pixels, as dragging its corner would
{"hold_projections": true}                                   // projections wait (false lets them in): a view still projecting
{"hold_loading": true}                                       // a part opened waits for its model (false lets it in): the view still says Loading
{"hold_busy": true}                                          // kernel replies wait (false lets them in): their task holds the app at once, spinners still, the pill at 4 s ("stop": Stop offered, 12 s)
{"hold_import": 12}                                          // an Import's reports wait after 12 bodies, and the replies (false lets them in): it still loading
{"click": {"paper": [150, 98]}}                              // a point of the showing drawing's sheet, paper mm from its top-left ("sheet": 2 for another)
{"check": "sketch-rectangle-origin"}                         // settle, write the part's numbers (--geometry-dir, tests/geometry/README.md), else capture at logical size
{"move": [940, 690]}                                         // pointer, logical window pixels (better by name: Named targets)
{"click": {"on": "bar/sketch.line"}}                         // what a view drew under that name, its middle; + "by": [dx, dy] pixels from it
{"click": {"sketch": [40, 25]}}                              // a point of the open sketch, mm
{"move": {"world": [0, 0, 10]}}                              // a model point, mm (in an extension's tab, through its view)
{"move": {"gizmo": "arrow-x"}}                               // a handle of the transform gizmo showing: arrow-x|y|z, plane-xy|yz|zx, centre, ring-x|y|z, scale (its circle), arrow / ring (the first shown); + "by": [dx, dy] pixels from it
{"click": [940, 690]}                                        // + "button": "middle"|"right", "count": 2, "shift": true, "cmd": true (⌘), "alt": true (cad_tools::gesture's keys; a move takes them too)
{"click": [1266, 596], "busy": true}                         // any pointer step without waiting first: a click while something runs (Cancel while Sign In waits)
{"drag": {"from": [1490, 230], "to": [1440, 260]}}           // + "button", "shift"
{"drag": {"from": [150, 291], "to": [150, 250]}, "hold": true} // button stays down: check mid-drag
{"drag": {"from": {"gizmo": "ring-z"}, "to": {"gizmo": "ring-z", "by": [-60, 80]}}, "hold": true} // a gizmo's ring turned, held
{"move": [180, 240], "held": true}                           // the left button still down: one drag goes on (each `drag` presses again)
{"release": [150, 250]}                                      // + "button": ends a held drag
{"window": 1}                                                // the steps after it go to window 1 (0 the primary): clicks, keys, captures, commands run in it
{"mark": "second"}                                           // the open sketch's next geometry id, once the steps before settled: what the next tool adds first
{"command": "sketch.select", "args": {"items": [{"type": "edge", "geo": {"mark": "second"}}]}} // a mark where an id goes: the curve that tool added
{"release": {"gizmo": "arrow-x"}}                            // a gizmo point is found when its step runs: here, where the arrow is now (it moved with the drag), so the value stays
{"scroll": {"at": [940, 580], "lines": 3}}                   // mouse wheel
{"command": "debug.sketch_state", "args": {"path": "s.json"}} // the open sketch as the engine has it, as JSON: its numbers to read after the script
{"command": "debug.sketch_state", "args": {"path": "u.json", "underlay": true}} // what lies under it instead: the model's edges and the other sketches' curves it picks and snaps to, each by where it comes from
{"command": "debug.edit_dimension", "args": {"id": 8}}       // a sketch dimension's field opened as a double-click opens it: the steps after type into it
{"command": "debug.tool_state", "args": {"state": "refused"}} // the running tool's boxes filled from its contract's examples, nothing built; "filled", "refused" (its first entry refused), "lost" (lost) or "changed" (its note): make tool-shots
{"command": "debug.frame_times", "args": {"frames": 120}}     // the open model turned once round in so many frames: a frame's time flat out (all given to the GPU, waited for once: compare this one), then each waited for, its scene, encoding and GPU apart (a GPU left idle between them slows down, so they say more than it needs); in the status bar and the log. "window": true: the whole window's frames instead, as a turn by the mouse draws them: the app's own work for each, panes and all, and how often the screen took one (a window behind others gets 30 a second)
{"command": "debug.script", "args": {"action": "guide.show", "args": {"title": "…", "steps": []}}} // asked as a program asks over the socket ("doc": a name or number, else the one showing), set going at once so the next step waits for what comes of it; one refused is logged
{"command": "debug.language", "args": {"language": "accented"}} // the app's text in a test language: "accented" (every letter accented, a third longer, in brackets), "ids" (each message's id) or "en-GB"; no args, the next of them; "quiet": true leaves the status line as it was, so a message said before shows in the new language, and a part of it still in the old one was frozen as it was made; a target named by its words (`button/<label>`, `menu/<label>`) is named in the language showing
```

A script picks sketch geometry by a mark, never by a number of its own: a tool may add more than its curve (a Bezier its control
points, knots and the legs of its control polygon), so
the id of what the next tool draws moves when a tool before it changes.
A mark taken before a tool runs is the id of the first thing it adds, as
`joins_hold` takes its second curve's. Something a
tool remade rather than added (a control point inserted, the others
moving) is clicked where it is.

`key`, `move`, `click`, `drag` and `scroll` are delivered to the window as
platform events (`Window::dispatch_event`), so they exercise hit testing,
hover, focus and the keymap exactly as a user's input does. Coordinates are
window pixels at the script's window size; the scripts above assume
1920x1080. A key whose command fails (an error in the status bar) fails the
step, unless the step says `"refused": true`, which fails when it does not.
A click at a `sketch` or `world` point or on a gizmo's handle, or a drag from
one, fails where it is outside the view, or under a bar, a dock or a card laid
over it: it would land there and say nothing.

Under the harness a drawing's `{{date}}` and `{{time}}` are 2026-10-11
and 12:00, so title blocks and variable lists do not change with the
clock.

The PDM under the harness: `{"command":
"debug.pdm_server", "args": {"dir": "/tmp/cad-visual/<name>"}}`
starts a server of the script's own on a throwaway Postgres in `dir`
(`pdm-testing`; its port from the folder's name, so Settings shows
the same address each run), makes Acme Engineering with its made-up
members and projects (every password `pdm`, Mitch Kennedy the
admin) and an empty store, and points the app at them, signed out; then
`pdm.sign_in`. With `"bare": true` it starts the server only, and
the script types its address as a person would (its port is the
folder name's FNV-1a, 41000 + h mod 8000). `{"command": "debug.fresh_dir", "args": {"dir": "/tmp/…"}}`
empties a scratch folder first. `{"command": "debug.touch_file", "args": {"path":
"/tmp/…"}}` moves a scratch file's time on, as another program writing
it would, so a Save asks before writing over it. Under the harness and in tests the keychain is one
in memory, read and written on the worker as the system's is, so
scripts take the app's own way; the cache is
`/tmp/cad-harness/pdm-cache` unless a script sets one, never
the user's (and never moved at launch); the servers on this computer
are never looked for: `debug.pdm_servers {"servers": [{pid,
listen?, org?, protocol?, runs?, exe?, gone?, built_ms?}]}` gives
stand-ins, found as if they ran here and never signalled (one without
`listen` at the script's own server's address), and `{"here": true}`
looks at what really runs here and stops none of it;
`debug.pdm_elsewhere {"org"}` has another organisation's server
answer at the server's address; `debug.pdm_silent {"port"}` has
something listen at `127.0.0.1:<port>` and never answer (a server that
hangs: Check and Sign In refused after hello's 4 s, Sign In's Cancel
meanwhile, with a `"busy": true` click);
`debug.pdm_no_start` makes the PDM's next start fail as its
runtime refusing would (`{"fail": false}` lets it start);
`debug.pdm_drop_projects` drops the projects while the link stays
green, so the
app asks for them again within 10 s and an Add waits for them; and Check
shows no timing. Every time the PDM shows is 11 Oct 2026, 12:00, a
branch's date in its name too, and the device is "Volastra (scripted)" (the app's name, `cad-brand`).
`pdm.queue {"make_here": true}` makes a release's outputs in the
app itself, as the helper would (`cad --outputs`; scripts have no
keychain to start one with); with `"as_helper": true` from where the helper
starts, nothing listed, the cache shared and not connected yet.

Recovery under the harness: autosave is off until a script names a
folder, `{"command": "debug.recovery_root", "args": {"dir": "/tmp/…"}}`,
which also offers the sessions found there that stopped; with `"from":
"tests/visual/files/…"` the folder (a scratch one) is first made afresh
as a copy of that fixture, for a script whose Recover changes it.
`debug.autosave` copies what is unsaved at once.

The engine under the harness starts behind the window,
as in the app, and the first step waits for it. `debug.kill_kernel`
stops it as a crash would (a fourth stop in five minutes leaves it down,
said in a toast with Restart, `engine.restart`). `{"command":
"debug.engine", "args": {"fail": "missing"}}` starts it again as one
that cannot start (`missing`, `exits`, `hangs`, `version`: worded as the
real failures with nothing of the machine in them), the window's card
then up; `{"start": "held"}` starts it held, the window as it is while
the engine starts, until `{"start": "release"}`. A real engine that is
missing or hangs: `CAD_ENGINE_BIN=/nonexistent/cad-engine`, or
a script that sleeps named there and `CAD_ENGINE_TIMEOUT=<seconds>`,
on the command line.

Before the first step, and before every pointer, key and command step and every `check`, the harness waits (up to 30 s)
until no kernel reply or the PDM request is pending, the engine is not
starting, no extension is busy (a request, a tab
opening, a run) and no camera animation runs, so what is under a pixel
does not depend on timing. A script needs no `wait_ms` after a command
for its work to finish: a sleep is for what only time
brings (a hover's tooltip, motion played for a while). After each step
the log says how long it took (`harness: step 3 took 412 ms`). Under the harness, status-bar
messages stay until the next command instead of timing out. A key step
fails only on an error that key produced.

The scripts with `check` steps under `tests/visual/` are played by
`cad-visual`; see `tests/visual/README.md`.

Steps run in order. After every command the harness refreshes the window and
waits two frames, so a screenshot taken next shows that command's effect.
Commands go through the same `CommandHandler` as the palette and keymaps: a
command that is "not available right now" fails the script the same way it
would be greyed out in the palette. Parent directories of PNG paths are
created.

## Named targets

A window pixel clicks whatever the layout puts there: a pane 24 px wider, or the
docks, and a script clicks something else and may build something else, still playing to
the end. So what a script clicks says where it is drawn, by name: a view wraps an element
in `targets::Named::named` (`.named(|| "bar/sketch.line".into())`), or a builder whose
callers go on building its `Div` gives it a `targets::mark` child, and in a harness build
the element's rectangle is recorded each frame, clipped to what holds it. A step points at
it:

```json
{"click": {"on": "bar/feature.extrude"}}                     // its middle
{"move": {"on": "view", "by": [-159, 95]}}                   // pixels from its middle
{"drag": {"from": {"on": "icon/variables"}, "to": {"on": "icon/features", "by": [0, -12]}}}
```

The name is checked as the step runs: drawn this frame, once, in sight (not
scrolled away or clipped by what holds it), inside the window and of some
size, else the step fails saying which, with names alike that are drawn:

```
harness: FAILED: step 9 Click { … }: there is nothing called `tree/Sketch2` on screen (on screen: `tree/Sketch1`)
```

Other builds record nothing and never make the name. Regions (an island, the view, a panel) are named too: a point names
one only where nothing of its own is under it.

| name | what |
|------|------|
| `bar/<command>`, `tray/<command>`, `bar-tab/<tab>`, `bar/more`, `more/<command>` | the command bar: a tool, the tray's OK and Cancel, a tab, More and its list |
| `tab/<label>`, `tab/<label>/close`, `tab/+` | a document's tab, its ×, the new tab |
| `title/<command>`, `status/details`, `status/engine` | the title bar's buttons (undo, the docks' toggles, Settings, search, the layout's menu), the status bar's |
| `icon/<entry>`, `dock-tab/<entry>`, `icons/<side>/new-group` | a dock's icon on its bar (`features`, `group:2`), its tab where Icon Bars are off |
| `dock/<side>/title`, `/hide`, `/edit`, `/new-group`, `dock/bottom/edge`, `section/<panel>`, `fold/<panel>`, `sash/<panel>` | a dock's header and buttons, a group's section header, its fold, the sash above it |
| `layout/<name>`, `layout/save-as`, `group/ok`, `group/icon/<icon>` | the Layout menu, the group popover |
| `guide/<label>`, `show-me-view/Step`, `show-me-view/List` | Show Me How's card: its buttons by their words (`guide/Do This Step for Me`, `guide/Back`, `guide/Next`, `guide/Close`, `guide/Ask for a New Plan`, `guide/End Guide` the ×, `guide/Show It`), its Step and List |
| `tree/<label>`, `tree/rollback`, `body/<label>` | a feature tree's or an assembly's row, the rollback bar, an Outliner body |
| `menu/<label>` | a context menu's row (a drop-down's list too) |
| `option/<id>`, `<control id>/<label>`, `row/<label>`, `switch/<id>`, `button/<label>`, `slider/<id>` | a tool's drop-down, a segment or choice, a switch's row and its switch, a small or a dialog's button |
| `pick/<box>`, `pick/<box>/<entry>`, `…/x` | a pick box, an entry's row, its × |
| `dimension/<value>`, `copied-by/<label>`, `go-to-sketch` | while a feature is edited: a dimension of a sketch it uses by the value drawn (`dimension/40`), a feature that copied the face opened, in the line above the panel's title, Go to Sketch |
| `tool-section/<key>`, `tool-panel/edge`, `keys/OK`, `keys/Cancel` | a tool's card: a section's heading, its edge, the keys card's rows |
| `sketch-dock/<command>`, `ctx/<command>`, `navigator/+X`, `view/cancel-picking` | the sketch's docks, the view's floating bar, the navigator's balls |
| `start/<title>`, `start-recent/<name>`, `start-found/<title>`, `start-locked/<title>`, `insert/<label>`, `insert/browse`, `insert/pdm`, `missing/<n>/unlink`, `edge/left` | the start page's figures and links (`start/New Part`, `start/New Drawing`; `start/Search`, its field into the PDM, `start/Clear Search`, `start/Search All of the PDM`, `start/Open the PDM`), its Recent's rows (a file's name, an item's title), what its search finds, the items locked by the user, Insert Components' list, a sketch's lost reference, a pane's edge |
| `models-part/<label>`, `mv-part/<label>`, `…/file`, `…/pdm` | a drawing's open parts to add, in its Models tab and Model View |
| `ref-mark/<component>`, `ref-choice/<n>` | a component's version mark in an assembly's tree, and its picker's choices from the top |
| `import-from/<step\|cad\|pdm>` | Import's question, where its bodies come from: a row each |
| `pane-elsewhere/<project>` | Browse's (and Insert from the PDM's) rows under "In other projects": a project the words find items in |
| regions: `view`, `sheet`, `dock/<side>`, `panel/<panel>`, `icons/<side>`, `command-bar`, `tool-panel`, `title-bar`, `status-bar`, `navigator`, `menu/<level>`, `question`; the layers a click outside a menu lands on, `menu/away`, `more/away`, `layout/away`, `group/away` | where nothing named of its own is |

A point on a drawing's sheet is better said as paper (`{"paper": [x, y]}`), a
point of the model as `{"world": …}`, of the open sketch as `{"sketch": …}`:
those follow the camera, where a view's offset only follows the view. A cached view (`AnyView::cached`) reuses its
last frame without running what it holds, so it is wrapped in
`targets::scope`, which keeps what it recorded while it is reused.

To turn a script's window pixels into names, play it once with `--names
<out.json>` (a suite: `cad-visual run --names <dir>`), which writes each
pixel point with what it landed on, and `scripts/name-targets.py <dir>
<script.json>…` rewrites them in the script's own text. A click or a hover on a
small target (a button, an icon) names it alone; elsewhere, and at a drag's
ends (where on an icon it lands decides where it drops), it keeps where in it
it was (`by`), so it does exactly what it did; on a drawing's sheet it is a
point of its paper. A pixel that landed on nothing
named, or that the run never reached, stays and is listed. With
`CAD_HARNESS_DRAWN=1` each point also lists everything named on screen
then, with its rectangle: what to name a pixel by when the layout has moved
what it was meant for (a script the layout broke still plays to the end).

## Live

`--live <dir>` keeps the app open and takes steps as they are written, so
each can be chosen from what the last one did, on a document that takes a
minute to open. Write a batch to `<dir>/1.json`, then `2.json` and on (under
another name, then moved, so half a file is never read):

```json
{"steps": ["view.fit", {"wait_ms": 200}], "shot": "a.png", "targets": "tree/"}
{"quit": true}
```

or a bare array of steps. The answer is `<dir>/<n>.out.json`: what each step
took to settle (`steps`, ms), the first that failed (`failed`; the rest of
its batch is dropped and the app stays), the status bar's message, what held
the window past the click budget (`slow`), and the `targets` drawn whose name
has the word, with where they are.

## Exit codes and output

| code | meaning |
|------|---------|
| 0 | every step ran, every PNG written; stderr ends with `harness: done: N steps, M screenshots, K slow` |
| 2 | first failing step, named: `harness: FAILED: step 2 \`view.isometric\`: Isometric is not available right now` |

Each step logs one `harness:` line; each PNG logs its path and size.
At the end, every command, tick, render or pointer move that held the
window past the budget (`cad_ui::perf::BUDGET`, a tenth of a
second) logs `harness: slow: <command> held the window N ms` (a render
or a move as `render`, `viewport render`, `pointer move`, …), and the
`done` line counts them: a click must answer at once and do the rest off the UI
thread. A debug build is slower than a release one, so read a slow line
as a lead, not a verdict.

The `harness:` lines go through the app's log (target `harness`)
and are printed on stderr as they are, whatever
`RUST_LOG` says. A scripted run writes no log file unless
`CAD_LOG_DIR` names a folder for it; `debug.panic` (`{"abort":
true}` for an abort with no panic) crashes the app to try what the log
keeps of a crash.

## What to look at before handing over

Open every PNG and check, at least: panels where the layout says they are;
no zero-sized or overflowing panel; text readable against its background in
the theme under test; viewport background and any geometry present; status
bar text sane. Say in the handover which PNGs were checked and what changed.

## Limits

- Commands that take features by argument want the object's name (`Loft004`),
  not the tree's label (`Loft5`).
- The engine keeps no results between runs unless `CAD_ENGINE_CACHE` names a
  folder, so what depends on them (an algorithmic part's merges, why a feature
  failed) is not there when a script opens a file again.
- A script that saves a template sets `templates_dir` first (`settings.set`),
  or it writes into your own templates folder.
- Linux needs a display, which a virtual one (Xvfb, weston) provides.
- Native window chrome (the traffic lights) is drawn by the OS, not by
  GPUI, so it is missing from the PNGs; the title bar leaves 76 px for it.
- A window pixel can still be written, and a layout change moves what it
  clicks: name the target instead (Named targets). Check the PNGs, not only
  the exit code.
