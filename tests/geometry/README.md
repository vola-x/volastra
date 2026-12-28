# Geometry tests

These hold what the part *is* to what was accepted: numbers, not pictures. A change to the window cannot fail them, and they see what one
camera does not: the back of a part, its inside, a change far under a pixel. They
run on the app's engine only.

```sh
make geometry                      # replay every trace with no app, compare (FILTER=a,b for some)
make geometry-accept               # accept what changed in the last run (CHECK=<script> for one)
make geometry-flows                # the same scripts through the app, the same numbers compared
make geometry-record FILTER=a,b    # play scripts through the app: keep their answers and their traces
```

## What is compared

At each `check` of a script (`tests/visual/<script>.json`), `part.geometry`
(`cad_protocol::geometry`) gives:

- **every body at the rollback bar**: solid or surface, OCCT's validity, shells,
  faces, edges, vertices, how many faces on each kind of surface, volume, area,
  centre, inertia, box;
- **what the view draws of it**: the mesh's area, volume and open edges, from the
  mesh the app's `shape.tessellate` gets by the same key, so a mesh kept past its
  shape's change shows;
- **the timeline's rows**: each `ok`, `failed`, `suppressed` or `rolled_back`, never
  a failure's words, which are the app's to reword;
- **made planes, axes, points and curves**, and **every sketch** as solved;
- **each sheet metal body as it lies flat**: that it does or does not,
  its thickness, the flat solid measured as a body is, and each bend's line, direction,
  angle, radius, allowance, deduction and K (a flat's `volume` over its thickness is the
  area of metal the outline holds);
- in an assembly, **its components** (where each is as a matrix, fixed or floating,
  freedoms, shown or hidden, missing), **its mates** (what each takes, how it came out)
  and **how defined it is**; `bodies` holds each body where its component puts it, named
  `Block<1> › Boss-Extrude1`.

A number matches within a millionth of itself, or of the largest in its list (a
box, an inertia), or 1e-6 where both are next to nothing; a mesh's within a
thousandth. Counts and words match exactly. Through the app it is a hundred-
thousandth and 1e-4, as a click goes through the window's f32s and is known only
so well; a replay's requests are exact. A failure reads as what changed:

```
bodies › Fillet1 › faces: 10 → 9
bodies › Fillet1 › volume: 5914.2 → 5931 (+0.28%)
```

Whatever was accepted, a body OCCT calls invalid, a mesh more than 5% from its
shape, or a check the engine refused fails the run. **The numbers say a thing is
the same as before, not that it is right**: a new check's first answer wants a look,
read against what its script's description says it builds. On 2026-11-07
each script's last answer was, and every check's refusals and failed
rows, which found wrong answers two runs alike could not. The checks along the way
were not each read.

## Accepted answers known to be wrong

Each is what the engine and the app do today, kept so a change shows, and each says
what to do when it is fixed. Accepting one of these as right is the mistake to avoid.

- `velarium-showcase`'s Clam: a valid solid of two Velar faces and one
  edge, drawn with 66 open sides, all along the rim the two faces share. When the mesh
  closes there, accept 0.

- `surface-showcase`'s Canopy, and the scripts that build that part (`part-left-tabs`,
  `surface-boundary-edit-picks`): its `box` reaches down to z = -242 though the canopy
  stands on its rim at z = 24, the quick box counting its Velarium face's whole surface,
  as `sheet-corners`' below. Its volume, area and mesh say it is the dome it should be:
  its mesh's lowest point is on the rim.

- `sheet-corners`' `box`: 121 by 81, and down to z = -1, for a part of 120 by 80 from 0. A
  body's box is the quick one (`quickBox`, as FreeCAD measures it), which counts a B-spline
  face's whole surface, and a cut wrapping a bend walls itself with ruled surfaces that run
  past the sheet by half its thickness. The part is the size it should be: its volume, area
  and mesh say so. It goes when a body's box is measured exactly.

## The two ways to run them

- **`make geometry`** sends a trace's requests to the engine in one process, with no
  window and no GPU; about 2 s. `tests/geometry/slow.txt` lists the scripts it leaves
  out: those that build a showcase first, and the `shell-kept-*` whose shells take ten
  seconds to a minute each; `make geometry-all` plays them too, about a minute and a half. Each `tests/geometry/traces/<script>.jsonl` is what the app
  asked of the engine while the script played, `part.geometry` among them where
  each check is. It proves the engine still answers those requests alike, whatever
  the app does now.
- **`make geometry-flows`** plays the scripts through the app, so it also proves the
  app still asks the same of the engine: a click that lands on another edge, a tool
  that sends something else, a preview that never updates. A script that no longer
  plays (`NO PLAY`, with why) is said apart from one whose numbers changed: it is
  a script to fix or a tool that broke, not a geometry change.

A window pixel in a script can still change what it builds, and that is a real
difference to the numbers: take a command or a model point for
what decides the part. And a Velar's full solve moves with the last bits of a click, so `velar-fill-edges.reopened` may differ through the app after
a layout change, and not in `make geometry`.

An assembly's scripts run through the app only, so they have `expected/` and no
`traces/`, and `make geometry` leaves them out: its parts reach it from engines of their
own, as attachments a trace does not keep, in an order one engine after another cannot
play. `make geometry-accept` reads replays, so a change to one is taken with
`make geometry-record FILTER=<script>`. The app solves a drag itself, so a check while
one is held (`assembly-drag.held`, `assembly-rotate.held`) says what the engine has: where
it started, or as far as the app has told it.

## Adding one

Name a script in `tests/visual/` that builds something, with `check` steps:
`make geometry-record FILTER=feature-shell`, look at its first answers in
`tests/geometry/expected/feature-shell.json`, commit the two files. A script
through the app writes under `/tmp/cad-visual/<script>/`, and a replay does again.

A recording rewrites traces that did not change: put back those
that differ only by an engine's lane, `part.library_step`'s clock or a float's last
digits, rather than commit them.

## What they do not do yet

- An assembly with no app: a replay wants what a part's engine sent kept in its trace.
- Drawings: their curves, once the engine projects. The comparison reads
  JSON, so a drawing's answer needs no comparison of its own.
- A picture of a change: the numbers say what changed; a picture of the model
  before and after is to follow (`cad_render::thumbnail`).
- The renderer: shaders, materials and what Hide shows are not geometry, and these
  do not see them. `make render` does (`crates/cad-render/tests/pictures.rs`).
