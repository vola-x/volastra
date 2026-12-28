//! The command-stream harness: run the app, play commands
//! from a JSON script, write screenshots, exit with a status. This is how an
//! agent checks UI work before a human looks at it.
//!
//! The script parser and option types always compile; the runner needs the
//! `harness` cargo feature because it uses gpui-ce's `test-support`-gated
//! `Window::render_to_image`.

use serde_json::Value;
use std::fmt::Display;
use std::path::PathBuf;

/// What stops a script: a bad step, a file it cannot read or write, a
/// window gone. Its message says where (the script, the step's number)
/// and why; the harness prints it and exits non-zero.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct HarnessError(String);

impl HarnessError {
    #[cfg(feature = "harness")]
    pub(crate) fn new(message: String) -> Self {
        Self(message)
    }
}

pub type Result<T, E = HarnessError> = std::result::Result<T, E>;

/// A [`HarnessError`] of a formatted message.
macro_rules! fail {
    ($($t:tt)*) => {
        HarnessError(format!($($t)*))
    };
}

/// Returns a [`HarnessError`] of a formatted message.
macro_rules! bail {
    ($($t:tt)*) => {
        return Err(fail!($($t)*))
    };
}

/// Says what was being done when something failed ("read script x: No
/// such file"), on any error that displays, or on a `None`.
pub trait Context<T> {
    fn context(self, what: impl Display) -> Result<T>;
    fn with_context<D: Display>(self, what: impl FnOnce() -> D) -> Result<T>;
}

impl<T, E: Display> Context<T> for std::result::Result<T, E> {
    fn context(self, what: impl Display) -> Result<T> {
        self.map_err(|e| fail!("{what}: {e}"))
    }

    fn with_context<D: Display>(self, what: impl FnOnce() -> D) -> Result<T> {
        self.map_err(|e| fail!("{}: {e}", what()))
    }
}

impl<T> Context<T> for Option<T> {
    fn context(self, what: impl Display) -> Result<T> {
        self.ok_or_else(|| fail!("{what}"))
    }

    fn with_context<D: Display>(self, what: impl FnOnce() -> D) -> Result<T> {
        self.ok_or_else(|| fail!("{}", what()))
    }
}

/// `--script`, `--screenshot`, `--delay-ms`, `--check-dir` from the
/// command line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HarnessOptions {
    /// JSON script to play after the window has settled.
    pub script: Option<PathBuf>,
    /// Final screenshot, taken after the script (or alone).
    pub screenshot: Option<PathBuf>,
    /// A fixed wait before the first step, on top of waiting for the app
    /// to be idle and drawn (which the harness always does).
    pub delay_ms: u64,
    /// Where `check` steps write their captures (`<dir>/<name>.png`);
    /// default `target/visual/actual` (`tools/visual`).
    pub check_dir: Option<PathBuf>,
    /// Given, a `check` step writes the part's geometry as numbers to
    /// `<dir>/<name>.json` and takes no picture (`tests/geometry/README.md`).
    pub geometry_dir: Option<PathBuf>,
    /// Where to write how long each step took to settle (`make perf`): after every step the harness waits until the app is
    /// idle, kernel replies and animations done, and times it from the
    /// step's start; and what held the window past the click budget.
    pub perf: Option<PathBuf>,
    /// Given, every window-pixel point of a pointer step is written there
    /// with what it lands on, by name (`targets`): the
    /// run that turns a script's pixels into names
    /// (`scripts/name-targets.py`).
    pub names: Option<PathBuf>,
    /// Steps taken as they are written there, one batch at a time
    /// ([`live`]), after the script's: an agent looks at each answer before
    /// it decides the next step, as a person does.
    pub live: Option<PathBuf>,
}

/// Where a pointer step points. Window pixels are brittle (any layout
/// change moves them); sketch and world coordinates follow the camera and
/// the viewport, so visual tests use those.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Logical window pixels: `[x, y]`.
    Window([f32; 2]),
    /// A point of the open sketch, mm: `{"sketch": [x, y]}`.
    Sketch([f64; 2]),
    /// A model point, mm: `{"world": [x, y, z]}`.
    World([f64; 3]),
    /// A point of a drawing's sheet, paper mm from its top-left corner:
    /// `{"paper": [x, y]}`, or on another sheet `{"paper": [x, y],
    /// "sheet": 2}` (1-based).
    Paper([f64; 2], usize),
    /// A handle of the transform gizmo showing, by name
    /// (`gizmo_use::handle_named`: `arrow-x`, `plane-xy`, `centre`,
    /// `ring-z`, `arrow`), `by` pixels from it: `{"gizmo": "arrow-x",
    /// "by": [80, 40]}`.
    Gizmo(crate::gizmo_use::Named, [f64; 2]),
    /// What a view drew under that name (`targets`), its
    /// middle or `by` pixels from it: `{"on": "bar/sketch.line"}`, `{"on":
    /// "view", "by": [-120, 40]}`. Checked as the step runs: drawn this
    /// frame, once, in sight and in the window, else the step fails saying
    /// which. Leaked so a target stays `Copy`: a script is read once.
    On(&'static str, [f64; 2]),
}

/// Where a film goes, and the screen its windows are on.
#[derive(Clone, Debug, PartialEq)]
pub struct FilmTo {
    pub path: PathBuf,
    /// Logical pixels; the first window's own size when not said.
    pub stage: Option<[f32; 2]>,
    /// What is behind the windows; the theme's when not said.
    pub ground: Option<[u8; 3]>,
}

/// A window's place on the film's screen, by its number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placing {
    pub window: u32,
    pub at: Option<[f32; 2]>,
    pub size: Option<[f32; 2]>,
}

fn pair(v: &Value) -> Option<[f32; 2]> {
    match v.as_array()?.as_slice() {
        [x, y] => Some([x.as_f64()? as f32, y.as_f64()? as f32]),
        _ => None,
    }
}

fn film_to(v: &Value) -> Result<FilmTo> {
    let ground = match v["ground"].as_str() {
        None => None,
        Some(hex) => {
            let n = u32::from_str_radix(hex.trim_start_matches('#'), 16)
                .ok()
                .filter(|_| hex.trim_start_matches('#').len() == 6)
                .ok_or_else(|| fail!("a film's `ground` is a colour, \"#8a8378\""))?;
            Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
        }
    };
    Ok(FilmTo {
        path: v["to"]
            .as_str()
            .ok_or_else(|| fail!("a film needs `to`, its path"))?
            .into(),
        stage: pair(&v["stage"]),
        ground,
    })
}

fn placing(v: &Value) -> Result<Placing> {
    Ok(Placing {
        window: v["window"]
            .as_u64()
            .ok_or_else(|| fail!("`place` takes each window's number"))? as u32,
        at: pair(&v["at"]),
        size: pair(&v["size"]),
    })
}

/// One script step.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Dispatch a registry command with JSON args (`null` when absent).
    Command { id: String, args: Value },
    /// Sleep.
    Wait(u64),
    /// Capture the window to a PNG. Same as `debug.screenshot` with a path.
    Screenshot(PathBuf),
    /// A capture now, nothing waited for (`{"screenshot": p, "busy": true}`):
    /// what shows while something runs (a part rebuilding as it opened).
    ScreenshotNow(PathBuf),
    /// A key press delivered to the window like a real one, so it goes
    /// through focus and the keymap: `cmd-enter`, `s`, `ctrl-1`.
    Key(String),
    /// The same, without first waiting for the kernel (`{"key": "escape",
    /// "busy": true}`): a key pressed while a build is still running, as
    /// a person does on a slow part.
    KeyBusy(String),
    /// A key expected to be refused (`{"key": "s", "refused": true}`):
    /// the step passes only when the key says why in the status bar, as
    /// a start does while a tool runs, and fails when it
    /// is taken.
    KeyRefused(String),
    /// Modifier keys pressed or let go, nothing else (`{"modifiers":
    /// ["cmd"]}`, `[]` every one let go), delivered to the window as a real
    /// keyboard's change is: through focus, the pointer where it was. A move or a click says its own keys again.
    Modifiers { held: Held, shift: bool },
    /// Type text as a keyboard would, a key per character: `{"type":
    /// "MAT: {{ti"}`.
    Type(String),
    /// Pointer input delivered to the window.
    Mouse(Mouse),
    /// The same, without first waiting for the kernel or the PDM
    /// (`{"click": [x, y], "busy": true}`): a click while something still
    /// runs, as Cancel while Sign In waits on a server.
    MouseBusy(Mouse),
    /// Resize the window (logical pixels), as dragging its corner would.
    Resize(f32, f32),
    /// Wait until the kernel and animations are idle, then capture the
    /// window at logical size to `<check dir>/<name>.png`, or the part's
    /// numbers under `geometry_dir` (`tools/visual`).
    Check(String),
    /// Keep projections from arriving (`{"hold_projections": true}`) or let
    /// the held ones in (`false`), to look at a view still projecting.
    HoldProjections(bool),
    /// Keep a part opened from showing its model (`{"hold_loading":
    /// true}`), so the view still says Loading, or let it in.
    HoldLoading(bool),
    /// Hold kernel replies back so their jobs hold the app as a long task
    /// does, shown at once and still: `{"hold_busy": true}`,
    /// `"stop"` with Stop offered as after a long wait; `false` lets them
    /// in.
    HoldBusy(Option<crate::busy::Pose>),
    /// Hold an Import's reports after so many bodies, and the replies
    /// with them (`{"hold_import": 12}`), to look at it loading; `false`
    /// lets them in.
    HoldImport(Option<u32>),
    /// The steps after it go to window `n` (0 the
    /// primary): its clicks, keys and captures, its commands run in it.
    Window(u32),
    /// Remembers the open sketch's next geometry id, the one the next
    /// geometry added gets (`{"mark": "second"}`), once the steps before
    /// have settled: a later command's args say `{"mark": "second"}`
    /// where an id goes. So a test picks what a tool added, as
    /// `joins_hold` takes its second curve's id before its tool runs, not
    /// a number that moves when a tool adds more (a
    /// Bezier's control polygon became lines of the sketch).
    Mark(String),
    /// Records the steps after it to a film (`film`), or ends
    /// it: `{"film": "target/film/take.mkv"}`, `{"film": false}`. With more
    /// than one window to show, on a screen larger than the first: `{"film":
    /// {"to": path, "stage": [2880, 1620], "ground": "#8a8378"}}`.
    Film(Option<FilmTo>),
    /// What the film's cut shows larger from here: `{"zoom": {"at": {"on":
    /// "view"}, "scale": 1.8, "ms": 800}}`; no `at` shows the whole window.
    Zoom {
        at: Option<Target>,
        scale: f64,
        ms: u64,
    },
    /// Windows to places and sizes on the film's screen, over `ms` or at once:
    /// `{"place": {"windows": [{"window": 1, "at": [960, 0], "size": [960,
    /// 1080]}], "ms": 500}}`.
    Place { windows: Vec<Placing>, ms: u64 },
    /// How long the next pointer step takes on film (`{"pace_ms": 2500}`),
    /// where a hand's own pace is not wanted: a slow turn of the model.
    Pace(u64),
}

/// `args` with each `{"mark": name}` in it the id that mark remembered
/// (`Step::Mark`); a mark no step made is an error.
pub fn resolve_marks(
    args: &Value,
    marks: &std::collections::HashMap<String, i64>,
) -> Result<Value> {
    Ok(match args {
        Value::Object(map) if map.len() == 1 && map.contains_key("mark") => {
            let name = map["mark"]
                .as_str()
                .ok_or_else(|| fail!("a mark is named by a string"))?;
            let id = marks
                .get(name)
                .ok_or_else(|| fail!("no step marked `{name}`"))?;
            Value::from(*id)
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| Ok((k.clone(), resolve_marks(v, marks)?)))
                .collect::<Result<_>>()?,
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| resolve_marks(v, marks))
                .collect::<Result<_>>()?,
        ),
        other => other.clone(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// The keys a script's move or click holds besides Shift: `"cmd": true`
/// (⌘ on a Mac: the selection grammar's ⌘, no snap while drawing) and
/// `"alt": true` (`cad_tools::gesture`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub cmd: bool,
    pub alt: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mouse {
    Move {
        at: Target,
        /// The keys held as it moves (`Held`).
        keys: Held,
        /// The left button held down: a drag going on, as a hand moves
        /// the mouse after a `drag` with `hold` (each `drag` presses again).
        held: bool,
    },
    Click {
        at: Target,
        button: Button,
        count: usize,
        shift: bool,
        keys: Held,
    },
    Drag {
        from: Target,
        to: Target,
        button: Button,
        shift: bool,
        /// Leave the button down, to look mid-drag; a `release` ends it.
        hold: bool,
    },
    Release {
        at: Target,
        button: Button,
    },
    Scroll {
        at: Target,
        lines: f32,
    },
}

/// Parses a script: a JSON array whose items are either a command id string
/// (`"view.fit"`) or an object with exactly one of `command` (+ optional
/// `args`), `wait_ms`, `screenshot`, `key`, `modifiers`, `move` (+ optional `held`),
/// `click` (+ optional
/// `button`, `count`, `shift`), `drag` (`{from, to}` + optional `button`,
/// `shift`, `hold`), `release` (+ optional `button`) or `scroll`
/// (`{at, lines}`).
pub fn parse_script(text: &str) -> Result<Vec<Step>> {
    let value: Value = serde_json::from_str(text).context("script is not valid JSON")?;
    let Value::Array(items) = value else {
        bail!("script must be a JSON array of steps");
    };
    items
        .iter()
        .enumerate()
        .map(|(i, item)| parse_step(item).with_context(|| format!("step {}", i + 1)))
        .collect()
}

fn numbers<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let items = value.as_array()?;
    if items.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (o, v) in out.iter_mut().zip(items) {
        *o = v.as_f64()?;
    }
    Some(out)
}

fn point(value: &Value) -> Result<Target> {
    if let Some([x, y]) = numbers::<2>(value) {
        return Ok(Target::Window([x as f32, y as f32]));
    }
    if let Some(p) = value.get("sketch").and_then(numbers::<2>) {
        return Ok(Target::Sketch(p));
    }
    if let Some(p) = value.get("world").and_then(numbers::<3>) {
        return Ok(Target::World(p));
    }
    if let Some(name) = value.get("gizmo").and_then(Value::as_str) {
        let named = crate::gizmo_use::parse_named(name)
            .ok_or_else(|| fail!("no gizmo handle is called `{name}`"))?;
        let by = value.get("by").and_then(numbers::<2>).unwrap_or([0.0; 2]);
        return Ok(Target::Gizmo(named, by));
    }
    if let Some(name) = value.get("on").and_then(Value::as_str) {
        if name.is_empty() {
            bail!("`on` takes a name");
        }
        let by = value.get("by").and_then(numbers::<2>).unwrap_or([0.0; 2]);
        return Ok(Target::On(Box::leak(name.to_owned().into_boxed_str()), by));
    }
    if let Some(p) = value.get("paper").and_then(numbers::<2>) {
        let sheet = value
            .get("sheet")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1) as usize;
        return Ok(Target::Paper(p, sheet - 1));
    }
    bail!(
        "a point is {{\"on\": name}} (+ \"by\": [dx, dy]), [x, y] in window pixels, \
         {{\"sketch\": [x, y]}}, {{\"world\": [x, y, z]}}, {{\"paper\": [x, y]}} or {{\"gizmo\": handle}}"
    )
}

fn button(map: &serde_json::Map<String, Value>) -> Result<Button> {
    match map.get("button").and_then(Value::as_str) {
        None | Some("left") => Ok(Button::Left),
        Some("middle") => Ok(Button::Middle),
        Some("right") => Ok(Button::Right),
        Some(other) => bail!("unknown button `{other}`"),
    }
}

fn parse_step(item: &Value) -> Result<Step> {
    match item {
        Value::String(id) => Ok(Step::Command {
            id: id.clone(),
            args: Value::Null,
        }),
        Value::Object(map) => {
            const OPTIONS: [&str; 11] = [
                "args", "button", "count", "shift", "lines", "hold", "cmd", "alt", "busy", "held",
                "refused",
            ];
            let shift = map.get("shift").and_then(Value::as_bool).unwrap_or(false);
            let busy = map.get("busy").and_then(Value::as_bool).unwrap_or(false);
            let refused = map.get("refused").and_then(Value::as_bool).unwrap_or(false);
            // the model key went: ⌘ and Alt are each
            // a gesture's now, so a script says which it holds
            if map.contains_key("model") {
                return Err(fail!("`model` is gone: hold `cmd` or `alt`"));
            }
            let held = Held {
                cmd: map.get("cmd").and_then(Value::as_bool).unwrap_or(false),
                alt: map.get("alt").and_then(Value::as_bool).unwrap_or(false),
            };
            let keys: Vec<&str> = map
                .keys()
                .map(String::as_str)
                .filter(|k| !OPTIONS.contains(k))
                .collect();
            let step = match keys.as_slice() {
                ["command"] => {
                    let id = map["command"]
                        .as_str()
                        .ok_or_else(|| fail!("`command` must be a string"))?
                        .to_owned();
                    Ok(Step::Command {
                        id,
                        args: map.get("args").cloned().unwrap_or(Value::Null),
                    })
                }
                ["wait_ms"] => map["wait_ms"]
                    .as_u64()
                    .map(Step::Wait)
                    .ok_or_else(|| fail!("`wait_ms` must be a non-negative integer")),
                ["film"] => match &map["film"] {
                    Value::String(p) => Ok(Step::Film(Some(FilmTo {
                        path: p.into(),
                        stage: None,
                        ground: None,
                    }))),
                    Value::Bool(false) => Ok(Step::Film(None)),
                    to @ Value::Object(_) => film_to(to).map(|to| Step::Film(Some(to))),
                    _ => Err(fail!("`film` takes a path, {{\"to\": path}} or false")),
                },
                ["place"] => {
                    let place = &map["place"];
                    Ok(Step::Place {
                        windows: place["windows"]
                            .as_array()
                            .ok_or_else(|| fail!("`place` takes `windows`"))?
                            .iter()
                            .map(placing)
                            .collect::<Result<_>>()?,
                        ms: place["ms"].as_u64().unwrap_or(0),
                    })
                }
                ["pace_ms"] => map["pace_ms"]
                    .as_u64()
                    .map(Step::Pace)
                    .ok_or_else(|| fail!("`pace_ms` must be a non-negative integer")),
                ["zoom"] => {
                    let zoom = &map["zoom"];
                    Ok(Step::Zoom {
                        at: match &zoom["at"] {
                            Value::Null => None,
                            at => Some(point(at)?),
                        },
                        scale: zoom["scale"].as_f64().unwrap_or(1.0),
                        ms: zoom["ms"].as_u64().unwrap_or(800),
                    })
                }
                ["screenshot"] => map["screenshot"]
                    .as_str()
                    .map(|p| match busy {
                        true => Step::ScreenshotNow(p.into()),
                        false => Step::Screenshot(p.into()),
                    })
                    .ok_or_else(|| fail!("`screenshot` must be a path string")),
                ["check"] => map["check"]
                    .as_str()
                    .filter(|n| {
                        !n.is_empty()
                            && n.chars()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    })
                    .map(|n| Step::Check(n.to_owned()))
                    .ok_or_else(|| {
                        fail!("`check` must be a name of letters, digits, `-`, `_`, `.`")
                    }),
                ["resize"] => match map["resize"].as_array().map(|a| a.as_slice()) {
                    Some([w, h]) => match (w.as_f64(), h.as_f64()) {
                        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => {
                            Ok(Step::Resize(w as f32, h as f32))
                        }
                        _ => Err(fail!("`resize` takes [width, height] in pixels")),
                    },
                    _ => Err(fail!("`resize` takes [width, height] in pixels")),
                },
                ["hold_projections"] => map["hold_projections"]
                    .as_bool()
                    .map(Step::HoldProjections)
                    .ok_or_else(|| fail!("`hold_projections` takes true or false")),
                ["window"] => map["window"]
                    .as_u64()
                    .map(|n| Step::Window(n as u32))
                    .ok_or_else(|| fail!("`window` takes a window's number, 0 the primary")),
                ["mark"] => map["mark"]
                    .as_str()
                    .filter(|n| !n.is_empty())
                    .map(|n| Step::Mark(n.to_owned()))
                    .ok_or_else(|| fail!("`mark` takes a name")),
                ["hold_loading"] => map["hold_loading"]
                    .as_bool()
                    .map(Step::HoldLoading)
                    .ok_or_else(|| fail!("`hold_loading` takes true or false")),
                ["hold_busy"] => match &map["hold_busy"] {
                    Value::Bool(true) => Ok(Step::HoldBusy(Some(crate::busy::Pose::Held))),
                    Value::Bool(false) => Ok(Step::HoldBusy(None)),
                    Value::String(s) if s == "stop" => {
                        Ok(Step::HoldBusy(Some(crate::busy::Pose::Stop)))
                    }
                    _ => Err(fail!("`hold_busy` takes true, \"stop\" or false")),
                },
                ["hold_import"] => match &map["hold_import"] {
                    Value::Bool(false) => Ok(Step::HoldImport(None)),
                    Value::Number(n) if n.as_u64().is_some() => {
                        Ok(Step::HoldImport(n.as_u64().map(|n| n as u32)))
                    }
                    _ => Err(fail!("`hold_import` takes a number of bodies or false")),
                },
                ["type"] => map["type"]
                    .as_str()
                    .map(|k| Step::Type(k.to_owned()))
                    .ok_or_else(|| fail!("`type` takes text to type")),
                ["key"] => map["key"]
                    .as_str()
                    .map(|k| match (refused, busy) {
                        (true, _) => Step::KeyRefused(k.to_owned()),
                        (false, true) => Step::KeyBusy(k.to_owned()),
                        (false, false) => Step::Key(k.to_owned()),
                    })
                    .ok_or_else(|| fail!("`key` must be a chord string like `cmd-enter`")),
                ["modifiers"] => {
                    let names = map["modifiers"]
                        .as_array()
                        .ok_or_else(|| fail!("`modifiers` takes a list of keys held"))?;
                    let (mut held, mut shift) = (Held::default(), false);
                    for name in names {
                        match name.as_str() {
                            Some("cmd") => held.cmd = true,
                            Some("alt") => held.alt = true,
                            Some("shift") => shift = true,
                            _ => bail!("`modifiers` holds \"cmd\", \"alt\" and \"shift\""),
                        }
                    }
                    Ok(Step::Modifiers { held, shift })
                }
                ["move"] => Ok(Step::Mouse(Mouse::Move {
                    at: point(&map["move"])?,
                    keys: held,
                    held: map.get("held").and_then(Value::as_bool).unwrap_or(false),
                })),
                ["click"] => Ok(Step::Mouse(Mouse::Click {
                    at: point(&map["click"])?,
                    button: button(map)?,
                    count: map.get("count").and_then(Value::as_u64).unwrap_or(1) as usize,
                    shift,
                    keys: held,
                })),
                ["drag"] => {
                    let drag = &map["drag"];
                    Ok(Step::Mouse(Mouse::Drag {
                        from: point(&drag["from"])?,
                        to: point(&drag["to"])?,
                        button: button(map)?,
                        shift,
                        hold: map.get("hold").and_then(Value::as_bool).unwrap_or(false),
                    }))
                }
                ["release"] => Ok(Step::Mouse(Mouse::Release {
                    at: point(&map["release"])?,
                    button: button(map)?,
                })),
                ["scroll"] => {
                    let scroll = &map["scroll"];
                    Ok(Step::Mouse(Mouse::Scroll {
                        at: point(&scroll["at"])?,
                        lines: scroll["lines"]
                            .as_f64()
                            .ok_or_else(|| fail!("`scroll.lines` must be a number"))?
                            as f32,
                    }))
                }
                _ => bail!(
                    "expected exactly one of `command`, `wait_ms`, `screenshot`, `check`, `key`, \
                     `move`, `click`, `drag`, `release`, `scroll` (got {:?})",
                    keys
                ),
            };
            Ok(match step? {
                Step::Mouse(m) if busy => Step::MouseBusy(m),
                step => step,
            })
        }
        other => bail!("a step is a string or an object, not {other}"),
    }
}

/// Extracts the `path` from `debug.screenshot` args: `{"path": "..."}` or a
/// bare string.
pub fn screenshot_path(args: &Value) -> Result<PathBuf, String> {
    match args {
        Value::String(s) => Ok(s.into()),
        Value::Object(map) => map
            .get("path")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .ok_or_else(|| "debug.screenshot needs {\"path\": \"<file.png>\"}".to_owned()),
        _ => Err("debug.screenshot needs {\"path\": \"<file.png>\"}".to_owned()),
    }
}

#[cfg(feature = "harness")]
pub mod runner {
    //! Plays the script against the live window. Runs as one foreground task
    //! started right after the window opens; every step waits for the window
    //! to draw again before the next, so screenshots show the step's effect.

    use super::{Button, HarnessOptions, Held, Mouse, Step, Target, numbers, parse_script};
    use super::{Context as _, HarnessError, Result};
    use crate::app_state::AppState;
    use crate::shell::Workspace;
    use cad_commands::CommandHandler;
    use gpui::{
        App, AppContext, AsyncApp, Entity, KeyDownEvent, Keystroke, Modifiers, MouseButton,
        MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollWheelEvent,
        TouchPhase, WindowHandle, point, px,
    };
    use serde_json::Value;
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// Long enough for two frames at 60 Hz plus slack.
    const SETTLE: Duration = Duration::from_millis(80);

    /// The run takes its steps live (`--live`).
    static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// What a gpui call on a window that went says it was doing.
    pub(crate) const WINDOW: &str = "the window";

    pub fn schedule(
        cx: &mut App,
        window: WindowHandle<Workspace>,
        state: Entity<AppState>,
        options: HarnessOptions,
    ) {
        cx.spawn(
            async move |cx| match run(cx, window, state, options).await {
                Ok(summary) => {
                    log::info!(target: crate::logging::HARNESS, "harness: done: {summary}");
                    // Quitting ends the process on macOS. Elsewhere gpui returns
                    // from its loop and drops the app, and the leak check the
                    // harness's test-support turns on panics at the state the
                    // windows still hold: the process ends here instead, as
                    // quitting ends it on macOS (nothing waits on a quit).
                    #[cfg(target_os = "macos")]
                    cx.update(|cx| cx.quit());
                    #[cfg(not(target_os = "macos"))]
                    {
                        let _ = cx;
                        log::logger().flush();
                        std::process::exit(0);
                    }
                }
                Err(error) => {
                    log::error!(target: crate::logging::HARNESS, "harness: FAILED: {error:#}");
                    std::process::exit(2);
                }
            },
        )
        .detach();
    }

    async fn run(
        cx: &mut AsyncApp,
        window: WindowHandle<Workspace>,
        state: Entity<AppState>,
        options: HarnessOptions,
    ) -> Result<String> {
        // the window the steps go to (`{"window": n}`)
        let mut window = window;
        let mut target = crate::windows::WinId::PRIMARY;
        let steps = match &options.script {
            Some(path) => {
                let text = std::fs::read_to_string(path)
                    .with_context(|| format!("read script {}", path.display()))?;
                parse_script(&text).with_context(|| format!("script {}", path.display()))?
            }
            None => Vec::new(),
        };
        let started = Instant::now();
        cx.background_executor()
            .timer(Duration::from_millis(options.delay_ms))
            .await;
        // the first step lands on an app that has started its kernel and
        // drawn, not after a guess at how long that takes
        wait_idle(cx, &state).await;
        settle(cx, window).await?;
        log::info!(target: crate::logging::HARNESS, "harness: ready after {} ms", started.elapsed().as_millis());

        let mut shots = 0usize;
        let mut settled: Vec<(usize, String, Duration)> = vec![];
        // `{"mark": name}`: the sketch's next geometry id when it ran
        let mut marks: std::collections::HashMap<String, i64> = Default::default();
        // `--names`: each window-pixel point named, and where the last drag
        // began
        let mut named_points: Vec<Value> = vec![];
        let mut drag_from: Option<String> = None;
        let mut film: Option<crate::film::Film> = None;
        let mut queue = std::collections::VecDeque::from(steps);
        let mut live = options
            .live
            .clone()
            .map(super::live::Live::new)
            .transpose()?;
        LIVE.store(live.is_some(), std::sync::atomic::Ordering::Relaxed);
        let mut n = 0;
        loop {
            let Some(step) = queue.pop_front() else {
                let Some(live) = &mut live else { break };
                if let Some(asked) = live.answers() {
                    wait_idle(cx, &state).await;
                    settle(cx, window).await?;
                    if let Some(path) = &asked.shot {
                        capture_logical(cx, window, path).await?;
                    }
                    let said = state.update(cx, |s, _| super::live::Said {
                        status: s.status.as_ref().map(|(t, bad)| (t.english(), *bad)),
                        slow: std::mem::take(&mut s.perf.slow)
                            .iter()
                            .map(|h| (h.what.to_string(), h.took))
                            .collect(),
                    });
                    let drawn = crate::targets::with_board(window.window_id().as_u64(), |b| {
                        asked.targets_of(b)
                    });
                    live.answer(said, drawn)?;
                }
                let next = loop {
                    if let Some(next) = live.next() {
                        break next;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                };
                match next {
                    super::live::Next::Steps(steps) => queue.extend(steps),
                    super::live::Next::Quit => break,
                }
                continue;
            };
            let step = &step;
            n += 1;
            let began = Instant::now();
            let outcome: Result<()> = async {
            if let Some(f) = film.as_mut()
                && !matches!(step, Step::Film(_) | Step::Window(_))
            {
                f.play(cx, target, window, &state, n, step).await?;
                log::info!(target: crate::logging::HARNESS, "harness: step {n} filmed in {} ms", began.elapsed().as_millis());
                return Ok(());
            }
            match step {
                Step::Command { id, args } => {
                    let args = super::resolve_marks(args, &marks)
                        .map_err(|e| fail!("step {n} `{id}`: {e}"))?;
                    // Like pointer steps: a command lands on a settled
                    // state (view.fit during an isometric turn would fit a
                    // different camera each run).
                    wait_idle(cx, &state).await;
                    let outcome = state.update(cx, |state, cx| {
                        state.enter_used(target);
                        let Some(spec) = state.commands.get(id) else {
                            return Err(format!("unknown command `{id}`"));
                        };
                        // the harness's log is English, whatever shows
                        let result = state.execute(spec.id, args.clone()).map_err(|e| e.english());
                        cx.notify();
                        result
                    });
                    outcome.map_err(|e| fail!("step {n} `{id}`: {e}"))?;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} {id}: ok");
                    settle(cx, window).await?;
                    let pending = state.update(cx, |state, _| {
                        std::mem::take(&mut state.screenshot_requests)
                    });
                    for path in pending {
                        capture(cx, window, &path).await?;
                        shots += 1;
                    }
                }
                Step::Window(w) => {
                    // a window asked for opens first (`window_shell::pump`)
                    cx.update(|cx| crate::window_shell::pump(&state, cx));
                    target = crate::windows::WinId(*w);
                    window = crate::window_shell::handle(target)
                        .ok_or_else(|| fail!("step {n}: no window {w}"))?;
                    state.update(cx, |s, cx| {
                        s.enter_used(target);
                        cx.notify();
                    });
                    settle(cx, window).await?;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} window {}", target.0);
                }
                Step::Mark(name) => {
                    // what the steps before added is in the sketch first
                    wait_idle(cx, &state).await;
                    settle(cx, window).await?;
                    let next = state.read_with(cx, |s, _| {
                        s.sketch_editor().map(|e| {
                            e.model
                                .state
                                .geometry
                                .iter()
                                .map(|g| i64::from(g.id.0) + 1)
                                .max()
                                .unwrap_or(0)
                        })
                    });
                    let next = next.ok_or_else(|| fail!("step {n} `mark`: no sketch is open"))?;
                    marks.insert(name.clone(), next);
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} mark {name} = {next}");
                }
                Step::Resize(w, h) => {
                    window
                        .update(cx, |_, window, _| {
                            window.resize(gpui::size(gpui::px(*w), gpui::px(*h)))
                        })
                        .context(WINDOW)?;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} resize {w}x{h}");
                }
                Step::HoldProjections(on) => {
                    state.update(cx, |s, cx| {
                        s.hold_projections(*on);
                        cx.notify();
                    });
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} hold projections {on}");
                }
                Step::HoldLoading(on) => {
                    state.update(cx, |s, cx| {
                        s.hold_loading(*on);
                        cx.notify();
                    });
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} hold loading {on}");
                }
                Step::HoldImport(after) => {
                    state.update(cx, |s, cx| {
                        s.hold_import(*after);
                        cx.notify();
                    });
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} hold import {after:?}");
                }
                Step::HoldBusy(pose) => {
                    state.update(cx, |s, cx| {
                        s.hold_busy(*pose);
                        cx.notify();
                    });
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} hold busy {pose:?}");
                }
                Step::Modifiers { held, shift } => {
                    wait_idle(cx, &state).await;
                    // ⌘ as the platform has it: Ctrl on Windows and Linux
                    let mac = cad_commands::keymap::Keyboard::current()
                        == cad_commands::keymap::Keyboard::Mac;
                    let modifiers = Modifiers {
                        platform: held.cmd && mac,
                        control: held.cmd && !mac,
                        alt: held.alt,
                        shift: *shift,
                        ..Default::default()
                    };
                    cx.update_window(window.into(), |_, window, cx| {
                        window.dispatch_event(
                            PlatformInput::ModifiersChanged(gpui::ModifiersChangedEvent {
                                modifiers,
                                capslock: Default::default(),
                            }),
                            cx,
                        )
                    })
                    .context(WINDOW)?;
                    settle(cx, window).await?;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} modifiers {held:?} shift {shift}");
                }
                Step::Film(path) => {
                    if let Some(f) = film.take() {
                        let what = f.finish()?;
                        log::info!(target: crate::logging::HARNESS, "harness: step {n} film: {what}");
                    }
                    if let Some(to) = path {
                        wait_idle(cx, &state).await;
                        settle(cx, window).await?;
                        film = Some(crate::film::Film::start(cx, &state, to)?);
                    }
                }
                // a film's own, nothing to do where none is recorded
                Step::Zoom { .. } | Step::Place { .. } | Step::Pace(_) => {}
                Step::Wait(ms) => {
                    cx.background_executor()
                        .timer(Duration::from_millis(*ms))
                        .await;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} wait {ms} ms");
                }
                Step::Screenshot(path) => {
                    // a settled picture, as `check` and debug.screenshot
                    // (a command) take: it caught Normal To halfway round
                    wait_idle(cx, &state).await;
                    settle(cx, window).await?;
                    capture(cx, window, path).await?;
                    shots += 1;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} screenshot: ok");
                }
                Step::ScreenshotNow(path) => {
                    settle(cx, window).await?;
                    capture(cx, window, path).await?;
                    shots += 1;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} screenshot (busy): ok");
                }
                Step::Type(text) => {
                    wait_idle(cx, &state).await;
                    // how long each key holds the window, for the log
                    let started = std::time::Instant::now();
                    let mut slowest = std::time::Duration::ZERO;
                    for ch in text.chars() {
                        let key_started = std::time::Instant::now();
                        // what a keyboard sends: the key, and the character
                        // it types (`key_char`)
                        let key = match ch {
                            ' ' => "space".to_owned(),
                            c => c.to_lowercase().to_string(),
                        };
                        let mut keystroke = Keystroke::parse(&key)
                            .map_err(|e| fail!("step {n} type `{ch}`: {e}"))?;
                        keystroke.key_char = Some(ch.to_string());
                        keystroke.modifiers.shift = ch.is_uppercase();
                        // as a keyboard's: what nothing takes as a key goes
                        // on to the focused text input (the Script panel's
                        // editor); the app has no other
                        cx.update_window(window.into(), |_, window, cx| {
                            window.dispatch_keystroke(keystroke, cx)
                        })
                        .context(WINDOW)?;
                        slowest = slowest.max(key_started.elapsed());
                    }
                    let typed = started.elapsed();
                    settle(cx, window).await?;
                    log::info!(
                        target: crate::logging::HARNESS,
                        "harness: step {n} type {text:?}: ok ({} keys in {typed:?}, the slowest {slowest:?}; drawn after {:?})",
                        text.chars().count(),
                        started.elapsed()
                    );
                }
                Step::Key(chord) | Step::KeyBusy(chord) | Step::KeyRefused(chord) => {
                    if !matches!(step, Step::KeyBusy(_)) {
                        wait_idle(cx, &state).await;
                    }
                    // written the Mac's way: on Windows and Linux ⌘ is Ctrl
                    let pressed = cad_commands::keymap::pressed_on(
                        chord,
                        cad_commands::keymap::Keyboard::current(),
                    );
                    let keystroke = Keystroke::parse(&pressed)
                        .map_err(|e| fail!("step {n} key `{chord}`: {e}"))?;
                    let before = state.read_with(cx, |s, _| s.status.clone());
                    // `update_window`, not `window.update`: dispatch may
                    // redraw, which renders the root view, so it must not be
                    // leased.
                    let handled = cx
                        .update_window(window.into(), |_, window, cx| {
                            window.dispatch_event(
                                PlatformInput::KeyDown(KeyDownEvent {
                                    keystroke,
                                    is_held: false,
                                    prefer_character_input: false,
                                }),
                                cx,
                            )
                        })
                        .context(WINDOW)?;
                    // A new error from this key fails the step (an old one
                    // still showing does not), unless it was to be refused.
                    let failure = state.update(cx, |s, _| match &s.status {
                        Some((message, true)) if s.status != before => Some(message.clone()),
                        _ => None,
                    });
                    match (failure, matches!(step, Step::KeyRefused(_))) {
                        (Some(message), false) => {
                            return Err(fail!("step {n} key `{chord}`: {message}"));
                        }
                        (Some(message), true) => {
                            log::info!(target: crate::logging::HARNESS, "harness: step {n} key {chord}: refused: {message}");
                        }
                        (None, true) => {
                            return Err(fail!(
                                "step {n} key `{chord}`: taken, where it was to be refused"
                            ));
                        }
                        (None, false) => log::info!(
                        target: crate::logging::HARNESS,
                                    "harness: step {n} key {chord}: {}",
                                    if handled.propagate { "not bound" } else { "ok" }
                                ),
                    }
                    settle(cx, window).await?;
                    let pending = state.update(cx, |state, _| {
                        std::mem::take(&mut state.screenshot_requests)
                    });
                    for path in pending {
                        capture(cx, window, &path).await?;
                        shots += 1;
                    }
                }
                Step::Check(name) if options.geometry_dir.is_some() => {
                    let dir = options.geometry_dir.clone().unwrap_or_default();
                    wait_idle(cx, &state).await;
                    let path = dir.join(format!("{name}.json"));
                    state.update(cx, |s, _| s.ask_geometry(name.clone(), path));
                    wait_idle(cx, &state).await;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} check {name}: ok");
                }
                Step::Check(name) => {
                    let dir = options
                        .check_dir
                        .clone()
                        .unwrap_or_else(|| "target/visual/actual".into());
                    wait_idle(cx, &state).await;
                    settle(cx, window).await?;
                    let path = dir.join(format!("{name}.png"));
                    capture_logical(cx, window, &path).await?;
                    shots += 1;
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} check {name}: ok");
                }
                Step::Mouse(mouse) | Step::MouseBusy(mouse) => {
                    // Pointer input lands on a settled picture: what is
                    // under a pixel (and the sketch point it maps to) must
                    // not depend on how far an animation or a kernel reply
                    // has got, or captures would differ between runs.
                    if matches!(step, Step::Mouse(_)) && wait_idle(cx, &state).await {
                        settle(cx, window).await?;
                    }
                    if let Some(path) = &options.names {
                        let mut named = names_of(window, n, mouse, &mut drag_from);
                        // a point on a drawing's sheet is a point of its
                        // paper; one on the model, where its faces are
                        for rec in &mut named {
                            if rec["on"] == "view"
                                && let Some([x, y]) = numbers::<2>(&rec["px"])
                                && let Some(w) = world_of(cx, window, &state, [x, y])
                            {
                                let mm = |v: f64| (v * 1000.).round() / 1000.;
                                rec["world"] = serde_json::json!([mm(w.x), mm(w.y), mm(w.z)]);
                            }
                            if rec["on"] == "sheet"
                                && let Some([x, y]) = numbers::<2>(&rec["px"])
                                && let Some((paper, sheet)) =
                                    paper_of(cx, window, &state, [x, y])
                            {
                                let mm = |v: f64| (v * 1000.).round() / 1000.;
                                rec["paper"] = serde_json::json!([mm(paper[0]), mm(paper[1])]);
                                rec["sheet"] = Value::from(sheet + 1);
                            }
                        }
                        named_points.extend(named);
                        let text = serde_json::to_string_pretty(&named_points)
                            .context("the names")?;
                        std::fs::write(path, text)
                            .with_context(|| format!("write {}", path.display()))?;
                    }
                    let pressed = pressed_on_the_model(mouse);
                    let mouse = resolve(cx, window, &state, mouse)
                        .map_err(|e| fail!("step {n} {mouse:?}: {e}"))?;
                    for (i, event) in mouse_events(&mouse).into_iter().enumerate() {
                        let at = match &event {
                            PlatformInput::MouseMove(e) => Some(e.position),
                            _ => None,
                        };
                        cx.update_window(window.into(), |_, window, cx| {
                            window.dispatch_event(event, cx);
                        })
                        .context(WINDOW)?;
                        settle(cx, window).await?;
                        // the pointer is there and nothing is pressed yet: what lies
                        // over the view would take the press, and say nothing
                        if i == 0
                            && let (Some(t), Some(at)) = (pressed, at)
                            && crate::kit::on_what_is_over_the_view(at)
                        {
                            return Err(fail!(
                                "step {n} {t:?} is under a bar, a dock or a card (window {:.0}, {:.0}): move the view first, as a `scroll` does",
                                f32::from(at.x),
                                f32::from(at.y)
                            ));
                        }
                    }
                    log::info!(target: crate::logging::HARNESS, "harness: step {n} {mouse:?}: ok");
                }
            }
            Ok(())
            }
            .await;
            match &mut live {
                // a live run goes on past a step that failed, saying so
                Some(live) if live.running() => {
                    wait_idle(cx, &state).await;
                    let failed = outcome.is_err();
                    live.played(&step_label(step), began.elapsed(), outcome.err());
                    if failed {
                        queue.clear();
                    }
                    continue;
                }
                _ => outcome?,
            }
            // where a script spends its time, for the visual report
            log::info!(target: crate::logging::HARNESS, "harness: step {n} took {} ms", began.elapsed().as_millis());
            if options.perf.is_some() {
                wait_idle(cx, &state).await;
                settled.push((n, step_label(step), began.elapsed()));
            }
        }
        if let Some(path) = &options.screenshot {
            settle(cx, window).await?;
            capture(cx, window, path).await?;
            shots += 1;
        }
        // what held the window past the budget, the run's own and the
        // app's start
        let slow = state.update(cx, |state, _| state.perf.slow.clone());
        for h in &slow {
            log::info!(
                target: crate::logging::HARNESS,
                "harness: slow: {} held the window {} ms (budget {} ms)",
                h.what,
                h.took.as_millis(),
                crate::perf::BUDGET.as_millis()
            );
        }
        if let Some(path) = &options.perf {
            let ms = |d: Duration| (d.as_secs_f64() * 1e4).round() / 10.0;
            let report = serde_json::json!({
                "steps": settled.iter().map(|(n, step, took)| serde_json::json!({
                    "n": n, "step": step, "ms": ms(*took),
                })).collect::<Vec<_>>(),
                "slow": slow.iter().map(|h| serde_json::json!({
                    "what": h.what, "ms": ms(h.took),
                })).collect::<Vec<_>>(),
            });
            let text = serde_json::to_string_pretty(&report).context("the timings")?;
            std::fs::write(path, text).with_context(|| format!("write {}", path.display()))?;
        }
        Ok(format!(
            "{} steps, {shots} screenshots, {} slow",
            n,
            slow.len()
        ))
    }

    /// A step as the perf report names it: a command's id, a key's name,
    /// what a pointer does.
    fn step_label(step: &Step) -> String {
        match step {
            Step::Command { id, .. } => id.clone(),
            Step::Key(k) | Step::KeyBusy(k) | Step::KeyRefused(k) => format!("key {k}"),
            Step::Type(t) => format!("type {t}"),
            Step::Modifiers { held, shift } => format!("modifiers {held:?} shift {shift}"),
            Step::Check(name) => format!("check {name}"),
            Step::Wait(ms) => format!("wait {ms}"),
            Step::Mouse(m) | Step::MouseBusy(m) => format!("{m:?}")
                .split([' ', '(', '{'])
                .next()
                .unwrap_or("pointer")
                .to_lowercase(),
            other => format!("{other:?}")
                .split([' ', '(', '{'])
                .next()
                .unwrap_or("step")
                .to_lowercase(),
        }
    }

    /// Waits (up to 30 s) until no kernel reply is pending and no camera
    /// animation runs, so a check captures a settled picture. The showcase
    /// takes longer than 5 s to open: a shorter wait ran the
    /// next step on an empty part.
    /// Also whether a long task held the app meanwhile:
    /// the frame on screen may still have its layer, which takes the
    /// pointer, so pointer input waits for the next frames.
    async fn wait_idle(cx: &mut AsyncApp, state: &Entity<AppState>) -> bool {
        let mut held = false;
        // a live run answers with what shows after a few seconds of long
        // work, as a person sees it; a script waits for its end
        let turns = if LIVE.load(std::sync::atomic::Ordering::Relaxed) {
            200
        } else {
            1500
        };
        for _ in 0..turns {
            let (busy, holding) =
                state.read_with(cx, |s, _| (s.is_animating(), s.held_task().is_some()));
            held |= holding;
            if !busy {
                return held;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        log::warn!(target: crate::logging::HARNESS, "harness: warning: still busy after {} s, capturing anyway", turns / 50);
        held
    }

    /// The point of the model, or the gizmo's part, a click or a drag's start is
    /// on, where it is one.
    fn pressed_on_the_model(mouse: &Mouse) -> Option<Target> {
        let (Mouse::Click { at, .. } | Mouse::Drag { from: at, .. }) = *mouse else {
            return None;
        };
        matches!(at, Target::World(_) | Target::Sketch(_) | Target::Gizmo(..)).then_some(at)
    }

    /// Window pixels for every target of a pointer step.
    pub(crate) fn resolve(
        cx: &mut AsyncApp,
        window: WindowHandle<Workspace>,
        state: &Entity<AppState>,
        mouse: &Mouse,
    ) -> Result<Mouse> {
        let bounds = window
            .update(cx, |ws, _, cx| ws.viewport_bounds(cx))
            .context(WINDOW)?;
        let canvas = window
            .update(cx, |ws, _, cx| ws.canvas_bounds(cx))
            .context(WINDOW)?;
        // A click or a drag's start on the model outside the view would land
        // on a pane and do nothing, or something else.
        let press = |t: Target, at: Target| -> Result<Target> {
            if let (Target::World(_) | Target::Sketch(_) | Target::Gizmo(..), Target::Window(p)) =
                (t, at)
                && !bounds.contains(&gpui::point(gpui::px(p[0]), gpui::px(p[1])))
            {
                return Err(fail!(
                    "{t:?} is outside the view (window {:.0}, {:.0}): show it first, as `view.fit` does",
                    p[0],
                    p[1]
                ));
            }
            Ok(at)
        };
        let at = |t: Target, cx: &mut AsyncApp| -> Result<Target> {
            if let Target::Paper(p, sheet) = t {
                let (x, y, w, h) = (
                    f64::from(canvas.origin.x),
                    f64::from(canvas.origin.y),
                    f64::from(canvas.size.width),
                    f64::from(canvas.size.height),
                );
                let px = state
                    .read_with(cx, |s, _| {
                        let d = s.drawing()?;
                        let id = d.drawing.sheets.get(sheet)?.id;
                        let o = d.drawing.sheet_origin(id);
                        Some(d.camera.world_to_px([p[0] + o[0], p[1] + o[1]], w, h))
                    })
                    .ok_or_else(|| fail!("no drawing (or no such sheet) is showing"))?;
                return Ok(Target::Window([(x + px[0]) as f32, (y + px[1]) as f32]));
            }
            let (x, y, w, h) = (
                f64::from(bounds.origin.x),
                f64::from(bounds.origin.y),
                f64::from(bounds.size.width),
                f64::from(bounds.size.height),
            );
            if let Target::Gizmo(named, by) = t {
                let p = state
                    .read_with(cx, |s, _| s.gizmo_handle_px(named, w, h))
                    .ok_or_else(|| fail!("no gizmo handle {named:?} shows"))?;
                return Ok(Target::Window([
                    (x + p.0 + by[0]) as f32,
                    (y + p.1 + by[1]) as f32,
                ]));
            }
            if let Target::On(name, by) = t {
                let r = named(cx, window, name)?;
                let c = r.centre();
                return Ok(Target::Window([c[0] + by[0] as f32, c[1] + by[1] as f32]));
            }
            let world = match t {
                Target::Window(_) | Target::Paper(..) | Target::Gizmo(..) | Target::On(..) => {
                    return Ok(t);
                }
                Target::World(p) => Some(glam::DVec3::from_array(p)),
                Target::Sketch(p) => {
                    state.read_with(cx, |s, _| s.active().and_then(|d| d.sketch_to_world(p)))
                }
            }
            .ok_or_else(|| fail!("no sketch is open"))?;
            // an extension's tab has its own camera
            let projected = state
                .read_with(cx, |s, _| {
                    s.ext_tab()
                        .map(|t| t.camera)
                        .or_else(|| s.active().map(|d| d.camera))
                        .and_then(|c| c.project(world, w, h))
                })
                .ok_or_else(|| fail!("the point is not in view"))?;
            Ok(Target::Window([
                (x + projected.0) as f32,
                (y + projected.1) as f32,
            ]))
        };
        Ok(match *mouse {
            Mouse::Move { at: p, keys, held } => Mouse::Move {
                at: at(p, cx)?,
                keys,
                held,
            },
            Mouse::Click {
                at: p,
                button,
                count,
                shift,
                keys,
            } => Mouse::Click {
                at: press(p, at(p, cx)?)?,
                button,
                count,
                shift,
                keys,
            },
            Mouse::Drag {
                from,
                to,
                button,
                shift,
                hold,
            } => Mouse::Drag {
                from: press(from, at(from, cx)?)?,
                to: at(to, cx)?,
                button,
                shift,
                hold,
            },
            Mouse::Release { at: p, button } => Mouse::Release {
                at: at(p, cx)?,
                button,
            },
            Mouse::Scroll { at: p, lines } => Mouse::Scroll {
                at: at(p, cx)?,
                lines,
            },
        })
    }

    /// The part of what `name` names that a pointer can land on, in this
    /// window's last frame, or why there is none.
    pub(crate) fn named(
        cx: &mut AsyncApp,
        window: WindowHandle<Workspace>,
        name: &str,
    ) -> Result<crate::targets::Rect> {
        let size = window
            .update(cx, |_, window, _| window.viewport_size())
            .context(WINDOW)?;
        let whole =
            crate::targets::Rect::new(0., 0., f32::from(size.width), f32::from(size.height));
        crate::targets::with_board(window.window_id().as_u64(), |b| b.find(name, whole))
            .map_err(|miss| fail!("{}", miss.say(name)))
    }

    /// Where a window pixel's ray meets the part's faces, in a part's tab
    /// (an extension's has a camera of its own).
    fn world_of(
        cx: &mut AsyncApp,
        window: WindowHandle<Workspace>,
        state: &Entity<AppState>,
        p: [f64; 2],
    ) -> Option<glam::DVec3> {
        let view = window.update(cx, |ws, _, cx| ws.viewport_bounds(cx)).ok()?;
        let (x, y, w, h) = (
            f64::from(view.origin.x),
            f64::from(view.origin.y),
            f64::from(view.size.width),
            f64::from(view.size.height),
        );
        state.read_with(cx, |s, _| {
            if s.ext_tab().is_some() || s.drawing().is_some() {
                return None;
            }
            s.pick_point(p[0] - x, p[1] - y, w, h)
        })
    }

    /// A window pixel on the drawing showing as a point of its paper: mm
    /// from the top-left of the sheet under it (else the first), and which
    /// sheet, as `{"paper": [x, y], "sheet": n}` takes it.
    fn paper_of(
        cx: &mut AsyncApp,
        window: WindowHandle<Workspace>,
        state: &Entity<AppState>,
        p: [f64; 2],
    ) -> Option<([f64; 2], usize)> {
        let canvas = window.update(cx, |ws, _, cx| ws.canvas_bounds(cx)).ok()?;
        let (x, y, w, h) = (
            f64::from(canvas.origin.x),
            f64::from(canvas.origin.y),
            f64::from(canvas.size.width),
            f64::from(canvas.size.height),
        );
        state.read_with(cx, |s, _| {
            let d = s.drawing()?;
            let at = d.camera.px_to_world([p[0] - x, p[1] - y], w, h);
            let id = d
                .drawing
                .sheet_at(at)
                .or(d.drawing.sheets.first().map(|s| s.id))?;
            let k = d.drawing.sheets.iter().position(|s| s.id == id)?;
            let o = d.drawing.sheet_origin(id);
            Some(([at[0] - o[0], at[1] - o[1]], k))
        })
    }

    /// Each window-pixel point of `mouse`, named as the recording run
    /// writes it (`--names`): what is under it, `by` pixels from its
    /// middle. Where a drag ends, a release or a held move lands on
    /// nothing named of its own, it is named from where the drag began
    /// (`from`), so a pane's edge dragged 50 px stays 50 px.
    fn names_of(
        window: WindowHandle<Workspace>,
        n: usize,
        mouse: &Mouse,
        from: &mut Option<String>,
    ) -> Vec<Value> {
        let id = window.window_id().as_u64();
        let mut out = vec![];
        match *mouse {
            Mouse::Move { at, held, .. } => {
                name_at(
                    id,
                    n,
                    "move",
                    at,
                    held.then_some(()).and(from.as_deref()),
                    &mut out,
                );
            }
            Mouse::Click { at, .. } => {
                name_at(id, n, "click", at, None, &mut out);
            }
            Mouse::Drag { from: a, to: b, .. } => {
                if let Target::Window(_) = a {
                    *from = name_at(id, n, "from", a, None, &mut out);
                }
                name_at(id, n, "to", b, from.as_deref(), &mut out);
            }
            Mouse::Release { at, .. } => {
                name_at(id, n, "release", at, from.as_deref(), &mut out);
            }
            Mouse::Scroll { at, .. } => {
                name_at(id, n, "at", at, None, &mut out);
            }
        }
        out
    }

    /// One point of [`names_of`]: `follows`, the name a drag began on,
    /// stands for a point on no name of its own.
    fn name_at(
        window: u64,
        n: usize,
        kind: &str,
        t: Target,
        follows: Option<&str>,
        out: &mut Vec<Value>,
    ) -> Option<String> {
        let Target::Window(p) = t else {
            return None;
        };
        let found = crate::targets::with_board(window, |b| {
            let under = b.under(p).cloned();
            let here = match (&under, follows) {
                (Some(d), Some(f)) if d.region && d.name != f => b
                    .drawn()
                    .into_iter()
                    .find(|d| d.name == f)
                    .cloned()
                    .or(under),
                (None, Some(f)) => b.drawn().into_iter().find(|d| d.name == f).cloned(),
                _ => under,
            };
            here.map(|d| {
                let c = d.shown.centre();
                (d.name, d.region, [p[0] - c[0], p[1] - c[1]], d.shown)
            })
        });
        let round = |v: f32| (f64::from(v) * 100.).round() / 100.;
        // `CAD_HARNESS_DRAWN`: everything named on screen too, to say
        // what a pixel that hits nothing of its own was meant for
        let drawn = std::env::var_os("CAD_HARNESS_DRAWN").is_some().then(|| {
            crate::targets::with_board(window, |b| {
                b.drawn()
                    .iter()
                    .filter(|d| !d.shown.is_empty())
                    .map(|d| {
                        let r = d.shown;
                        serde_json::json!([d.name, round(r.x), round(r.y), round(r.w), round(r.h)])
                    })
                    .collect::<Vec<_>>()
            })
        });
        out.push(match &found {
            Some((on, region, by, shown)) => serde_json::json!({
                "step": n, "point": kind, "px": [p[0], p[1]], "on": on,
                "region": region, "by": [round(by[0]), round(by[1])],
                "size": [round(shown.w), round(shown.h)],
            }),
            None => serde_json::json!({"step": n, "point": kind, "px": [p[0], p[1]], "on": null}),
        });
        if let (Some(drawn), Some(last)) = (drawn, out.last_mut()) {
            last["drawn"] = Value::from(drawn);
        }
        found.map(|f| f.0)
    }

    fn gpui_button(button: Button) -> MouseButton {
        match button {
            Button::Left => MouseButton::Left,
            Button::Middle => MouseButton::Middle,
            Button::Right => MouseButton::Right,
        }
    }

    /// The platform events a real pointer would produce for a step.
    /// `mouse` must be resolved to window targets ([`resolve`]).
    pub(crate) fn mouse_events(mouse: &Mouse) -> Vec<PlatformInput> {
        let xy = |t: Target| match t {
            Target::Window(p) => p,
            _ => unreachable!("resolved before dispatch"),
        };
        let at = |t: Target| {
            let p = xy(t);
            point(px(p[0]), px(p[1]))
        };
        let keys = |shift: bool, held: Held| Modifiers {
            shift,
            platform: held.cmd,
            alt: held.alt,
            ..Default::default()
        };
        let mods = |shift: bool| keys(shift, Held::default());
        let moved_with = |p: Target, pressed: Option<MouseButton>, modifiers: Modifiers| {
            PlatformInput::MouseMove(MouseMoveEvent {
                position: at(p),
                pressed_button: pressed,
                modifiers,
            })
        };
        let moved = |p: Target, pressed: Option<MouseButton>, shift: bool| {
            moved_with(p, pressed, mods(shift))
        };
        match *mouse {
            Mouse::Move {
                at: p,
                keys: held_keys,
                held,
            } => vec![moved_with(
                p,
                held.then_some(MouseButton::Left),
                keys(false, held_keys),
            )],
            Mouse::Click {
                at: p,
                button,
                count,
                shift,
                keys: held,
            } => {
                let button = gpui_button(button);
                let modifiers = keys(shift, held);
                let mut events = vec![moved_with(p, None, modifiers)];
                for click_count in 1..=count.max(1) {
                    events.push(PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position: at(p),
                        modifiers,
                        click_count,
                        first_mouse: false,
                    }));
                    events.push(PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: at(p),
                        modifiers,
                        click_count,
                    }));
                }
                events
            }
            Mouse::Drag {
                from,
                to,
                button,
                shift,
                hold,
            } => {
                let button = gpui_button(button);
                let mut events = vec![
                    moved(from, None, shift),
                    PlatformInput::MouseDown(MouseDownEvent {
                        button,
                        position: at(from),
                        modifiers: mods(shift),
                        click_count: 1,
                        first_mouse: false,
                    }),
                ];
                let (a, b) = (xy(from), xy(to));
                for i in 1..=8 {
                    let k = i as f32 / 8.0;
                    let p = Target::Window([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
                    events.push(moved(p, Some(button), shift));
                }
                if !hold {
                    events.push(PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: at(to),
                        modifiers: mods(shift),
                        click_count: 1,
                    }));
                }
                events
            }
            Mouse::Release { at: p, button } => {
                let button = gpui_button(button);
                vec![
                    moved(p, Some(button), false),
                    PlatformInput::MouseUp(MouseUpEvent {
                        button,
                        position: at(p),
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }),
                ]
            }
            Mouse::Scroll { at: p, lines } => vec![
                moved(p, None, false),
                PlatformInput::ScrollWheel(ScrollWheelEvent {
                    position: at(p),
                    delta: ScrollDelta::Lines(point(0.0, lines)),
                    modifiers: Modifiers::default(),
                    touch_phase: TouchPhase::Moved,
                }),
            ],
        }
    }

    async fn settle(cx: &mut AsyncApp, window: WindowHandle<Workspace>) -> Result<()> {
        window
            .update(cx, |_, window, _| window.refresh())
            .context(WINDOW)?;
        cx.background_executor().timer(SETTLE).await;
        Ok(())
    }

    /// Captures at logical size (device pixels averaged down): smaller, and
    /// the same on 1x and 2x screens.
    async fn capture_logical(
        cx: &mut AsyncApp,
        window: WindowHandle<Workspace>,
        path: &Path,
    ) -> Result<()> {
        let (image, scale) = window
            .update(cx, |_, window, _| {
                (window.render_to_image(), window.scale_factor())
            })
            .context(WINDOW)?;
        let image = image.context("render_to_image")?;
        let (w, h) = (
            (image.width() as f32 / scale).round() as u32,
            (image.height() as f32 / scale).round() as u32,
        );
        let image = if (w, h) == (image.width(), image.height()) {
            image
        } else {
            image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle)
        };
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        image
            .save(path)
            .with_context(|| format!("write {}", path.display()))?;
        log::info!(target: crate::logging::HARNESS, "harness: wrote {} ({w}x{h})", path.display());
        Ok(())
    }

    async fn capture(
        cx: &mut AsyncApp,
        window: WindowHandle<Workspace>,
        path: &Path,
    ) -> Result<()> {
        let image = window
            .update(cx, |_, window, _| window.render_to_image())
            .context(WINDOW)?
            .context("render_to_image")?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        image
            .save(path)
            .with_context(|| format!("write {}", path.display()))?;
        log::info!(
                target: crate::logging::HARNESS,
            "harness: wrote {} ({}x{})",
            path.display(),
            image.width(),
            image.height()
        );
        Ok(())
    }
}

#[cfg_attr(not(feature = "harness"), allow(dead_code))]
#[path = "harness_live.rs"]
mod live;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_step_form() {
        let steps = parse_script(
            r#"[
              "view.fit",
              {"command": "view.top"},
              {"command": "debug.screenshot", "args": {"path": "a.png"}},
              {"wait_ms": 250},
              {"screenshot": "b.png"}
            ]"#,
        )
        .unwrap();
        assert_eq!(steps.len(), 5);
        assert_eq!(
            steps[0],
            Step::Command {
                id: "view.fit".into(),
                args: Value::Null
            }
        );
        assert_eq!(steps[3], Step::Wait(250));
        assert_eq!(steps[4], Step::Screenshot("b.png".into()));
        assert!(matches!(&steps[2], Step::Command { args, .. } if args["path"] == "a.png"));
    }

    #[test]
    fn parses_the_modifiers_held() {
        let steps =
            parse_script(r#"[{"modifiers": ["cmd", "shift"]}, {"modifiers": []}]"#).unwrap();
        assert_eq!(
            steps[0],
            Step::Modifiers {
                held: Held {
                    cmd: true,
                    alt: false
                },
                shift: true
            }
        );
        assert_eq!(
            steps[1],
            Step::Modifiers {
                held: Held::default(),
                shift: false
            }
        );
        assert!(parse_script(r#"[{"modifiers": ["ctrl"]}]"#).is_err());
    }

    #[test]
    fn parses_the_busy_hold() {
        use crate::busy::Pose;
        let steps =
            parse_script(r#"[{"hold_busy": true}, {"hold_busy": "stop"}, {"hold_busy": false}]"#)
                .unwrap();
        assert_eq!(
            steps,
            [
                Step::HoldBusy(Some(Pose::Held)),
                Step::HoldBusy(Some(Pose::Stop)),
                Step::HoldBusy(None)
            ]
        );
        assert!(parse_script(r#"[{"hold_busy": "soon"}]"#).is_err());
    }

    /// A mark names the id the next geometry gets, and a
    /// command's args say it where an id goes, nested anywhere.
    #[test]
    fn marks_stand_for_the_ids_they_remembered() {
        let steps = parse_script(r#"[{"mark": "second"}]"#).unwrap();
        assert_eq!(steps, [Step::Mark("second".into())]);
        assert!(parse_script(r#"[{"mark": ""}]"#).is_err());
        assert!(parse_script(r#"[{"mark": 3}]"#).is_err());
        let marks = [("first".to_owned(), 0), ("second".to_owned(), 10)].into();
        let args = serde_json::json!({ "items": [
            {"type": "edge", "geo": {"mark": "first"}},
            {"type": "edge", "geo": {"mark": "second"}},
            {"type": "point", "geo": 3, "pos": "mid"}
        ]});
        assert_eq!(
            resolve_marks(&args, &marks).unwrap(),
            serde_json::json!({ "items": [
                {"type": "edge", "geo": 0},
                {"type": "edge", "geo": 10},
                {"type": "point", "geo": 3, "pos": "mid"}
            ]})
        );
        let err = resolve_marks(&serde_json::json!({ "geo": {"mark": "third"} }), &marks);
        assert!(err.unwrap_err().to_string().contains("third"));
    }

    #[test]
    fn rejects_bad_steps() {
        assert!(parse_script("{}").is_err());
        assert!(parse_script("[42]").is_err());
        assert!(parse_script(r#"[{"command": "x", "wait_ms": 1}]"#).is_err());
        assert!(parse_script(r#"[{"wait_ms": -1}]"#).is_err());
        let err = parse_script(r#"["ok", {"nope": 1}]"#).unwrap_err();
        assert!(format!("{err:#}").contains("step 2"), "{err:#}");
    }

    #[test]
    fn parses_named_targets() {
        // What a view drew under a name, its middle or
        // `by` pixels from it
        let steps = parse_script(
            r#"[
              {"click": {"on": "bar/feature.extrude"}},
              {"drag": {"from": {"on": "icon/variables"}, "to": {"on": "icon/features", "by": [0, -12.5]}}},
              {"move": {"on": "view", "by": [-120, 40]}}
            ]"#,
        )
        .unwrap();
        assert_eq!(
            steps[0],
            Step::Mouse(Mouse::Click {
                at: Target::On("bar/feature.extrude", [0.0, 0.0]),
                button: Button::Left,
                count: 1,
                shift: false,
                keys: Held::default(),
            })
        );
        assert_eq!(
            steps[1],
            Step::Mouse(Mouse::Drag {
                from: Target::On("icon/variables", [0.0, 0.0]),
                to: Target::On("icon/features", [0.0, -12.5]),
                button: Button::Left,
                shift: false,
                hold: false,
            })
        );
        assert_eq!(
            steps[2],
            Step::Mouse(Mouse::Move {
                at: Target::On("view", [-120.0, 40.0]),
                keys: Held::default(),
                held: false,
            })
        );
        assert!(parse_script(r#"[{"click": {"on": ""}}]"#).is_err());
        assert!(parse_script(r#"[{"click": {"on": 3}}]"#).is_err());
    }

    #[test]
    fn parses_input_steps() {
        let steps = parse_script(
            r#"[
              {"key": "cmd-enter"},
              {"move": [10, 20]},
              {"click": [5, 6], "button": "middle", "count": 2, "shift": true},
              {"drag": {"from": [1, 2], "to": [3, 4]}},
              {"scroll": {"at": [7, 8], "lines": -2}},
              {"drag": {"from": [1, 2], "to": [3, 4]}, "hold": true},
              {"release": [3, 4]},
              {"key": "s", "refused": true}
            ]"#,
        )
        .unwrap();
        assert_eq!(steps[0], Step::Key("cmd-enter".into()));
        assert_eq!(steps[7], Step::KeyRefused("s".into()));
        assert_eq!(
            steps[1],
            Step::Mouse(Mouse::Move {
                at: Target::Window([10.0, 20.0]),
                keys: Held::default(),
                held: false
            })
        );
        assert_eq!(
            steps[2],
            Step::Mouse(Mouse::Click {
                at: Target::Window([5.0, 6.0]),
                button: Button::Middle,
                count: 2,
                shift: true,
                keys: Held::default()
            })
        );
        assert!(matches!(
            steps[3],
            Step::Mouse(Mouse::Drag {
                button: Button::Left,
                ..
            })
        ));
        assert!(matches!(
            steps[5],
            Step::Mouse(Mouse::Drag { hold: true, .. })
        ));
        assert!(matches!(
            steps[6],
            Step::Mouse(Mouse::Release {
                button: Button::Left,
                ..
            })
        ));
        assert!(parse_script(r#"[{"click": [1]}]"#).is_err());
        let steps = parse_script(
            r#"[{"click": {"sketch": [40, 25]}}, {"move": {"world": [0, 0, 10]}}, {"check": "rect.final"}]"#,
        )
        .unwrap();
        assert!(matches!(
            steps[0],
            Step::Mouse(Mouse::Click {
                at: Target::Sketch([40.0, 25.0]),
                ..
            })
        ));
        assert!(matches!(
            steps[1],
            Step::Mouse(Mouse::Move {
                at: Target::World(_),
                ..
            })
        ));
        assert_eq!(steps[2], Step::Check("rect.final".into()));
        assert!(matches!(
            parse_script(r#"[{"click": [1, 2], "cmd": true, "alt": true}]"#).unwrap()[0],
            Step::Mouse(Mouse::Click {
                keys: Held {
                    cmd: true,
                    alt: true
                },
                ..
            })
        ));
        assert!(parse_script(r#"[{"click": [1, 2], "model": true}]"#).is_err());
        assert!(parse_script(r#"[{"check": "../x"}]"#).is_err());
        assert!(parse_script(r#"[{"click": [1, 2], "button": "thumb"}]"#).is_err());
        // a click while something still runs (Cancel while Sign In waits)
        assert!(matches!(
            parse_script(r#"[{"click": [1, 2], "busy": true}]"#).unwrap()[0],
            Step::MouseBusy(Mouse::Click { .. })
        ));
    }

    #[test]
    fn screenshot_path_forms() {
        assert_eq!(
            screenshot_path(&serde_json::json!({"path": "x.png"})).unwrap(),
            PathBuf::from("x.png")
        );
        assert_eq!(
            screenshot_path(&Value::String("y.png".into())).unwrap(),
            PathBuf::from("y.png")
        );
        assert!(screenshot_path(&Value::Null).is_err());
    }
}
