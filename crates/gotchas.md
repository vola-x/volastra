# Gotchas

What surprises in things we do not control: geometry, GPUI, the operating systems and
the build tools. Open CASCADE's are in `occt/gotchas.md`. Read the part you are about to
work on.

**Most work adds nothing here.** An entry goes in only if all three are true:

- the surprise comes from something we do not control;
- it would catch someone again;
- it cannot be a comment beside the code, or a test.

An entry is one to three lines: what happens, then what to do. How a bug of ours was
found and fixed belongs in its commit message. Change or remove an entry that is no longer
true, and look for one to add to before you write a new one.

## Geometry and solving

### Sketches and mates

- **An edge tangent to an edge, and their ends coincident, is one relation too many.** The tangent between the two ends says both.
- **Two arcs with one centre and one shared end have the same radius already**, so a second end or an Equal is redundant.
- **A solver meets contradictory directions by shrinking a line to a point**, and a curvature by a spline's weight going to nothing. Compare the result with what was there, over the whole sketch.
- **An equation with no slope where the solve starts holds it there**: an angle between two parallel faces, a distance between points in one place, a mate of faces exactly opposed. Start again from a nudge.
- **An arc's end level with its centre is not held by the distance that stands still there**, nor an ellipse's turn by a point at the end of its axis.
- **A spline's weights are unknowns unless its control points' circles hold them.**
- **A closed loop of tangent curves in space says its plane twice** and reads over-defined, though no relation can go.
- **A size put on an offset can pull it apart while the sketch says solved.** Check that the curves still meet, not the status alone.
- **A rounding error scaled to unit length counts as a freedom.** What rows reduce to under a tolerance is nothing.
- **Solve a drag from where it began**, not from where its last step left the sketch, or the sketch does not come back with the pointer.
- **A target nothing can reach has a step that says nothing of where it lands.** Take it only where the way back onto the relations is short.
- **The least change turns a component that need only slide.** Solve the turn first, then the move.
- **A mate not met is not one that over-defines.** Solve before asking.
- **A solver reaches the same answer from two starts only nearly**: what is kept by a hash of a solution needs the same start.

### Surfaces

- **Folds and sharpest curvature are not enough to judge a surface.** Measure how much the curvature goes up and down along a row, and look at its zebra stripes from several sides.
- **A mark in zebra stripes can be a real dip of hundredths of a millimetre, made large.** Measure before you blame the shader.
- **A tangency held as a whole derivative pins its length and lean too**, and the surface ripples. Hold only the part along the normal.
- **No smooth surface is tangent to a boundary where the boundary's curvature jumps.** Held hard, it ripples at each joint. A chain of lines and rounds needs its joints as double knots.
- **A constraint held exactly at more places than the net can meet never settles.** Stiff penalties in one solve do.
- **At a corner with an inside angle over 180° no fair surface keeps its slope**, and no number of spans is enough.
- **Two sides' normals at a corner must give one symmetric shape operator**, or the corner creases.
- **The row of control points beside an end folds back where the end curls more tightly than the join is long.**
- **Holding a surface to a guide at the guide's own pace folds it.** Let the points slide.
- **Two surfaces that share a guide do not share their own curve along it.** Bound both by the guide itself, or they do not knit.
- **Extending a spline by its last polynomial runs away**: at most one run of its parameter past the end.
- **A ramp smooth in slope alone kinks the bend.** Use the quintic smoothstep.

### Numbers and measures

- **A sign read from something nearly nothing is chance.** Say what happens there: which way a face square to its neighbour turns, which side of a line a vertex on it is.
- **"Flat" and "in a line" need a tolerance by size.** Rounding to f32 tips a thin triangle by degrees.
- **Coordinates in f32 lose small shapes far out**: steps of 0.06 mm at a million. A click through the window is known to about 1e-5 mm.
- **A nearest point found by plain Newton leaps across a tight round.** Halve the step until it comes nearer.
- **`normalize_or_zero` of the gap between two points that meet is not zero** but a unit vector of rounding.
- **The points of a polyline are on the curve and its chords are not.** An arc is dented by its sagitta: read a cubic through the points round it.
- **Two ends say nothing of where a curve runs**, and two halves of a circle share theirs, swapped.
- **How far a mesh strays is measured square to the face**, and is more along a slanted view.
- **A sum split among threads changes its last digits.** Share whole rows.
- **A body moved to a new centre of mass is not the parallel-axis rule applied to it**: that adds inertia the body does not have.

## GPUI

### Layout and drawing

- **A `Surface` element lays out at zero size.** Frames render and nothing shows. Give it `.size_full().object_fit(ObjectFit::Fill)`. It is composited as a rectangle: rounded clips do not reach it.
- **A pane scrolls only with an id, `overflow_y_scroll` and a bounded height**, its rows `flex_none`: rows squeeze before anything scrolls. Try each new list with more rows than fit.
- **`scroll_to_top_of_item` works at the next prepaint, and the first `scroll_to_item` of a pane is dropped.** Ask once, never from `render`, or set the offset yourself.
- **Text measures its least width as the whole line unwrapped.** In a flex row it needs `min_w_0`, or it pushes the row out of its box. `truncate()` on a `.flex()` box shows no "…".
- **A word longer than its line is never broken**, and a file's path is one word. Draw it with `kit::paths_wrap`.
- **A text's box leaves out the spaces it ends in**, so the next text is drawn over them. End it with a zero width space.
- **A box paints its border over its children.** What must cover the border is a sibling after it.
- **`.relative()` after `.absolute()` un-places a box.**
- **An SVG is a picture of its whole box at four pixels a point**, 8192 at most, in one colour from its alpha. Draw what repeats once and lay it out many times.
- **What is painted goes in front, or is dropped, by its box before it was turned.** Paint turned pieces inside one `paint_layer`.
- **An image is kept by its path for as long as the app runs.** After the file is written again: `cx.remove_asset`.
- **Assets are registered once, from `AssetSource::list("")` at the start.** A path not listed never loads.
- **An element costs far more than what it paints.** Thousands of dots go on one canvas, and long lists build the rows in sight.
- **Any `notify` draws the whole window**, as does a `.hover()` style. Notify on a pointer move only when what it lights changes.
- **A cached view used again runs nothing it holds**, so what its drawing records is not recorded.
- **A panic while drawing or in an event ends the app with no report.** `clamp` panics where the least is past the most, or either is NaN.

### Pointer and keys

- **Hover, clicks and drags are kept by element id.** Two elements with one id share one state: the later one's click never comes, two sliders answer one drag, and under the pointer they can redraw for ever. Ids name what they show, never a row's number.
- **An element is made again every frame**, so nothing it holds can live in its closures.
- **An element removed while hovered never hears the pointer leave.** Whatever removes a row that lit something puts that light out itself.
- **A drag an occluding layer comes over never gets `on_mouse_up`**, but the view's `on_mouse_up_out`. End every drag there too.
- **`on_mouse_up_out` runs before the `on_mouse_up` of the element let go on.** Put a close off with `Window::defer`.
- **An element's own listeners run last registered first.** One that stops the event silences those before it.
- **An element's capture listener runs only while its hitbox is hovered.** What must hear every press is the window's own (`window.on_mouse_event`).
- **A click is tested against the frame last drawn**, not the state now.
- **A key goes to bindings, then to key listeners from the focused element up, and only then to the text input.** `ModifiersChangedEvent` goes along that focus path alone.
- **After a key, nothing counts as hovered until the pointer moves.**
- **Shift and a digit come as the symbol they type**: Shift+1 is `!`, with no Shift.
- **A tooltip is kept as it was built while the pointer stays.** Give the element another id when its words change.
- **A trackpad flick's momentum comes as more `Moved` scrolls after `Ended`.** Drop them until the next `Started`.

### Windows and panels

- **Opening, raising or moving a window inside its own update panics.** Do it once the update is over (`cx.defer`). Synthetic input goes through `cx.update_window`, as it may draw.
- **`Window::refresh()` does nothing while a frame is drawn.** Ask with `window.on_next_frame`. Off-screen, `request_animation_frame` is never answered.
- **`App::activate(false)` still takes the focus.** An off-screen run sets `MacActivationPolicy::Accessory` and never activates.
- **`Window::bounds` is relative to the window's display**, not to the desktop.
- **`prompt_for_paths` shows no hidden files and takes no folder to start in.** Use `path_pick`; `make check` refuses the others.
- **`RenderImage` frames are BGRA**, and the windows' targets are not sRGB: encode by hand.
- **gpui-component's Focus event comes a frame late, and it paints its caret only in the active window.** Ask the focus handle.

## wgpu and shaders

- **Code a shader never runs still slows it.** A look that costs much has a pipeline of its own (an `override` constant).
- **A shader that blends or discards is run for every layer** on Apple's chips.
- **Setting a pipeline waits for it to be compiled.** Set it only where something is drawn.
- **A depth texture that is only read needs `TEXTURE_BINDING` on Direct3D 12**, or the device is lost at every frame. Metal and Vulkan take it.
- **On Windows wgpu compiles with the old FXC, twice as slowly, unless DXC is there.** We link DXC in.
- **A mesh past `max_buffer_size` (256 MB) ends the app.** Leave it undrawn and warn. The device has 4 storage buffers a stage and 16 KiB uniform buffers.
- **`wgpu::Device`'s `==` compares numbers within an instance**, not the devices.
- **Edges cost more to draw than faces**: each piece is a blended quad. Time them on many small bodies.
- **Waiting for each frame measures the GPU's clock speed**: 3 to 6 ms for what takes 1 drawn back to back.
- **A preview lying on a face fights it in depth at some zoom, whatever fixed offset it has.** Use the pipeline's depth bias.
- **In a parallel view the eye is a point its rays do not come from**: a normal turned towards it is up to 15° wrong at the sides.
- **A normal turned to the eye by itself is lit upside down near edge-on.** Go by the triangle's side.
- **WGSL's `round` takes a half to the even**, Rust's away from nought.

## Operating systems

### macOS

- **An app opened from the Finder has only `/usr/bin:/bin:/usr/sbin:/sbin` on its `PATH`**, and `/usr/bin/python3` is 3.9, or a stand-in that asks to install the Command Line Tools.
- **Every program is checked at its first start, more slowly the more files its folder holds**: a minute each in a folder of 570,000. Clear `target`.
- **A signed app must not write into itself**, and a copy of a Developer ID signed program is killed as it starts. Use a symbolic link.
- **`shutil.copyfile` keeps `com.apple.quarantine`.** Reading and writing the bytes does not.
- **An Objective-C exception that unwinds into Rust aborts the app with no report**, as does a panic in an AppKit callback. File panels open inside `objc2::exception::catch`.
- **A Save panel's types are set before its name**, or `x.volapart` becomes `x.volapart.volapart`.
- **AppKit moves a window from anywhere in a transparent title bar**, whatever is drawn there. The harness never sees it.
- **A titled window is fitted to the main screen**, off-screen windows too.
- **gpui answers `applicationWillTerminate:` only, which cannot refuse.** Without the delegate method we add, the Dock's Quit would lose unsaved work.
- **The Local Network permission belongs to the program responsible for a process**, and Apple's own are exempt: `curl` reaches a server the app cannot.
- **`~/Library/Caches` is emptied when the Mac needs room, and Time Machine skips it.** Nothing unsaved belongs there.
- **`/usr/bin/nice`, `time` and `perl` drop `DYLD_LIBRARY_PATH`**, so a test of another library runs the old one and looks fine. Check with `DYLD_PRINT_LIBRARIES=1`.
- **bash is 3.2**: under `set -u` an empty array is unbound. `${a[@]+"${a[@]}"}`.
- **What a program has in use is not its footprint.** Read `malloc_zone_statistics`.
- **A core file is written only by a program signed with `get-task-allow`**, under `ulimit -c unlimited`.
- **File names ignore case**: `Brkt` and `brkt` are one file.
- **`File::sync_all` flushes the whole drive** (3 to 4 ms).

### Windows

- **There is no rpath.** A program finds a DLL beside it or on `PATH`, and the Visual C++ runtime is there on a developer's PC and not on a user's.
- **A path with a root and no drive (`/tmp/x`) is relative.**
- **A Rust program opens a console window** unless it is `windows_subsystem = "windows"`. Then its own output reaches no console, and each console program it starts opens one without `CREATE_NO_WINDOW`.
- **A pipe opened without overlapped I/O does one read or write at a time**: a waiting read holds up the write.
- **A program named bare is looked for in the current folder first.** Name PowerShell by its whole path.
- **MSVC's `streambuf` counts what is left as an `int`**: nothing over 2 GB goes through one.
- **A cache of many small blocks slows every small allocation** in the program.
- **The Mac's answers are not Windows' to the last digit.** Hold a change made there to a Windows run of master, and accept nothing there.
- **Git Bash turns an argument that starts with `/` into a path.** `MSYS2_ARG_CONV_EXCL='*'`.
- **Git checks text out with CRLF** unless `.gitattributes` says otherwise: scripts fail and patches do not apply.
- **Over SSH there is no display for DirectX.**

### Linux and Docker

- **A RUNPATH covers a program's own libraries, not theirs.** Build them with `$ORIGIN`.
- **A window's icon comes only from a desktop file named as its app id.**
- **`xdg-mime query filetype` may see only a zip in a part.** Ask `gio`.
- **A link starts the app again with the link as its argument**, as on Windows: `on_open_urls` is macOS's alone. A browser can also put a slash into it (`app://join/?…`), so take it apart by scheme, host and query.
- **`pkill -f` and `pgrep -f` match the shell that runs them.** Bracket a letter.
- **Docker's "permission denied" is not "stopped"**: the account is not in the group, and a new group needs a new login.
- **A container published on an address the computer does not have now does not start.** Publish on every address.

## Build tools, Rust and C++

- **Worktrees must not share a `build-dir`.** Cargo names a crate's artifacts by its path inside the workspace, so one worktree is given another's crate. `scripts/builds.py` seeds each its own.
- **Cargo tells freshness by file times.** `git archive` gives files their commit's time and `cargo vendor` one fixed date, so older sources pass for built ones, in Docker too. Touch them.
- **A build stopped part way, or by a full disk, can leave a crate that does not link**: "symbol(s) not found" in a crate nobody changed. `cargo clean -p` it.
- **Cargo never deletes what a build replaced**: `make clean-builds`.
- **Cargo turns a dependency's features on for every crate of a build.** A crate that uses one without declaring it compiles in the workspace and fails alone, and serde_json's key order and exactness change with what is built beside it. Sort a map before you hash it.
- **serde_json without `float_roundtrip` reads a number one digit off**, so one sent and echoed is not `==`. NaN and infinity become null.
- **A tagged serde enum buffers what it reads**: a map with numbers for keys, or a field named as the tag, is written and never reads back.
- **`cargo build -p a -p b --bin b` does not build `a`'s program**, and `cargo test -p x` does not build `x`'s for another package's test.
- **`cargo test` stops at the first test binary that fails.** `--no-fail-fast` runs the rest.
- **A `[patch]` goes by the crate's own name.** One with `package =` is ignored without a word.
- **A `rustc-link-arg` of a library reaches only its own tests.** Every crate that links OCCT has a `build.rs` for the rpath.
- **A name of a cxx bridge's function must be the only one in the program.** Two link with a warning ("duplicate symbol") and calls crash. A second bridge can share opaque types, never structs.
- **Bulk data crosses cxx as a `CxxVector`**: a `rust::Vec` filled from C++ costs a call for every element.
- **C++ and Rust round differently**: clang fuses `a * b + c` into one rounding (`mul_add`), and `pow(x, 2)` is not always `x * x`.
- **Rust's `{:.N}` rounds an exact tie to even**: 12.5 is 12.
- **A thread waiting in a rayon `join` takes up other work**, a whole other body among it, and finishes only after that. `cad_occt::spread` does not.
- **A pass whose threads read what others in it write gives another answer now and then**, with a lock or without. Read what was there before, note the changes, write them in order. Only several runs at once show it.
- **A profile hides work on a thread pool from what asked for it.** What an edit waits for is one chain: hold a change to the whole rebuild's time.
- **Dropping a future does not stop the file work it waits for**, while its locks go at once. In a `tokio::select!`, keep a future that is not cancel-safe across the loop.
- **A cache keyed by a pointer shows another object** once the first is dropped and its place is used again.
- **zstd finds what repeats megabytes apart only in one frame with a long window.** Say the size first, or each small pack takes the whole window.
- **A zip entry's header says what it inflates to, and may lie.** Read to the listed size and one byte more.
- **A process id kept in a file can be another program's by now.** A lock held (`flock`) goes with the process however it ends.
- **`git am` strips a patch's carriage returns** unless given `--keep-cr`.
- **`rustfmt --check` on stdin always exits 0.** Count its `Diff in` lines.
- **`tracing`'s `log` feature sends gpui's spans at Info**, many a frame, once the log's level is Debug.

## Other programs we use

- **Fluent wraps each argument in invisible direction marks** unless told not to. A language written right to left needs them.
- **mruby: a stop raised at a handler's first instruction finds that handler again, for ever.** The hook moves the program counter on first.
- **mruby's compiler ends the process when an allocation fails, cannot be stopped, and makes a tree as deep as `1+1+1…` is long.** Compiling runs outside the memory limit, and a script's length is capped.
- **mruby: addresses reach a script by C as well as Ruby** (class names in strings, `hash`, `__id__`), and a script must give the same answer at every run.
- **`python3 -I` leaves the current folder off the path**, so `python3 -I -m unittest test_x` runs nothing. A script named as a standard module (`types.py`) replaces it for whatever starts beside it.
- **Postgres plans a prepared statement for its values five times, then once for all.** A scale test runs each query more than five times.
- **axum's graceful shutdown waits for open WebSockets, and a pool's close for the listener's connection.** Give both a limit.
- **OpenFOAM stops in a folder whose path has a space**, as `~/Library/Application Support` has.
- **OpenFOAM meshed in parallel is not the same twice**, and a face exactly on a background cell's face is a tie: a symmetric wing lifted at 0° until the grid was offset from it.
- **OpenFOAM's `forceCoeffs` roll and yaw are the opposite of an aircraft's**, and `freestreamValue` is read once, when the solver starts.
- **flow5 always exits 0.** Failures are lines in its log, whose end it can lose as it quits.
- **XFoil in flow5 never returns on a section whose first and last points are the same**, or two points nearly so. Give it a time limit.
- **AVL aborts without a display, and asks before it writes over a file.**
- **About a tenth of crates are published without their licence text**, and a Python bundle can bring a GPL library no list of dependencies shows. Go by what the files load.
