//! How the mouse and a trackpad move the 3D view (Settings › General ›
//! Camera, and Get Started on a first run): which buttons and keys orbit,
//! pan, zoom and roll, how an orbit turns and about what, where the wheel
//! zooms, and what two fingers do; and the schemes of other programs to
//! start from, so someone coming from one finds the view where their hand
//! expects it. GPUI-free: the viewport asks it what a press does.
//!
//! A gesture is the button that drags, maybe with a second button held
//! with it (Left + Middle) or clicked while it is held, and the keys held as it starts. A gesture's keys need only be
//! among those held, the one asking the most of them winning: so ⌘ with
//! the middle button still orbits where only the middle button does.

use cad_words::ui::navigation as words;
use serde::{Deserialize, Serialize};

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    pub fn name(self) -> &'static str {
        match self {
            Button::Left => words::LEFT.text(),
            Button::Middle => words::MIDDLE.text(),
            Button::Right => words::RIGHT.text(),
        }
    }
}

/// The modifier keys held with a gesture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
}

impl Keys {
    pub const NONE: Keys = Keys {
        shift: false,
        ctrl: false,
        alt: false,
        cmd: false,
    };
    pub const SHIFT: Keys = Keys {
        shift: true,
        ..Keys::NONE
    };
    pub const CTRL: Keys = Keys {
        ctrl: true,
        ..Keys::NONE
    };
    pub const ALT: Keys = Keys {
        alt: true,
        ..Keys::NONE
    };

    fn count(self) -> usize {
        [self.shift, self.ctrl, self.alt, self.cmd]
            .into_iter()
            .filter(|&k| k)
            .count()
    }

    /// Whether every key of these is held in `held`.
    fn within(self, held: Keys) -> bool {
        (!self.shift || held.shift)
            && (!self.ctrl || held.ctrl)
            && (!self.alt || held.alt)
            && (!self.cmd || held.cmd)
    }

    /// The keys as a Mac writes them, in its order: ⌃ ⌥ ⇧ ⌘.
    pub fn label(self) -> String {
        let mut s = String::new();
        for (on, glyph) in [
            (self.ctrl, '⌃'),
            (self.alt, '⌥'),
            (self.shift, '⇧'),
            (self.cmd, '⌘'),
        ] {
            if on {
                s.push(glyph);
            }
        }
        s
    }
}

/// How a second button joins the one that drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Second {
    /// Held down with it, in either order.
    Held,
    /// Pressed and let go while it stays down.
    Clicked,
}

/// One way of starting a drag (see the module's header).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Gesture {
    pub button: Button,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<(Button, Second)>,
    #[serde(default)]
    pub keys: Keys,
}

impl Gesture {
    pub const fn of(button: Button) -> Self {
        Gesture {
            button,
            with: None,
            keys: Keys::NONE,
        }
    }

    pub const fn keys(self, keys: Keys) -> Self {
        Gesture { keys, ..self }
    }

    /// As Settings shows it: "⇧ Middle", "Middle + Right", "Middle, click
    /// Right".
    pub fn label(&self) -> String {
        let keys = self.keys.label();
        let buttons = match self.with {
            None => self.button.name().to_owned(),
            Some((b, Second::Held)) => format!("{} + {}", self.button.name(), b.name()),
            Some((b, Second::Clicked)) => {
                words::name_click_name2(&self.button.name(), &b.name()).to_string()
            }
        };
        if keys.is_empty() {
            buttons
        } else {
            format!("{keys} {buttons}")
        }
    }

    /// A plain left drag selects (a box, a handle, a sketch's curve): it
    /// is never the camera's.
    pub fn selects(&self) -> bool {
        self.button == Button::Left && self.with.is_none() && self.keys == Keys::NONE
    }

    /// How closely this fits `held` buttons (in the order pressed), one
    /// `clicked` while the first stayed down, `keys` held: none if it does
    /// not; else a pair compared, the button form first, then how many
    /// keys it asks for.
    fn fit(&self, held: &[Button], clicked: Option<Button>, keys: Keys) -> Option<(u8, usize)> {
        if !self.keys.within(keys) {
            return None;
        }
        let form = match self.with {
            None => (held == [self.button]).then_some(1),
            Some((b, Second::Held)) => (held.len() == 2
                && held.contains(&self.button)
                && held.contains(&b)
                && self.button != b)
                .then_some(3),
            Some((b, Second::Clicked)) => {
                (held == [self.button] && clicked == Some(b)).then_some(2)
            }
        }?;
        Some((form, self.keys.count()))
    }
}

/// What a drag does to the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Orbit,
    Pan,
    Zoom,
    Roll,
}

impl Action {
    pub const ALL: [Action; 4] = [Action::Orbit, Action::Pan, Action::Zoom, Action::Roll];

    pub fn id(self) -> &'static str {
        match self {
            Action::Orbit => "orbit",
            Action::Pan => "pan",
            Action::Zoom => "zoom",
            Action::Roll => "roll",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Action::Orbit => words::ORBIT.text(),
            Action::Pan => words::PAN.text(),
            Action::Zoom => words::ZOOM.text(),
            Action::Roll => words::ROLL.text(),
        }
    }

    pub fn parse(id: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.id() == id)
    }
}

/// How an orbit turns the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrbitStyle {
    /// About the world's up, the model kept upright (Blender's Turntable).
    #[default]
    Turntable,
    /// About the screen's own axes, any way, over the top (SolidWorks' and
    /// Fusion's Free Orbit, Blender's Trackball).
    Free,
}

impl OrbitStyle {
    pub const ALL: [OrbitStyle; 2] = [OrbitStyle::Turntable, OrbitStyle::Free];

    pub fn id(self) -> &'static str {
        match self {
            OrbitStyle::Turntable => "turntable",
            OrbitStyle::Free => "free",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            OrbitStyle::Turntable => words::TURNTABLE.text(),
            OrbitStyle::Free => words::FREE.text(),
        }
    }
}

/// What an orbit turns about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pivot {
    /// Where the press meets the model; over empty space, the view's
    /// centre (Onshape's, Plasticity's).
    #[default]
    Pointer,
    /// The model's centre while all of it is in view, else where the press
    /// meets it (SolidWorks', Fusion's).
    Automatic,
    /// The centre of what shows, always.
    Model,
    /// The point the view looks at (Blender's).
    View,
}

impl Pivot {
    pub const ALL: [Pivot; 4] = [Pivot::Pointer, Pivot::Automatic, Pivot::Model, Pivot::View];

    pub fn id(self) -> &'static str {
        match self {
            Pivot::Pointer => "pointer",
            Pivot::Automatic => "automatic",
            Pivot::Model => "model",
            Pivot::View => "view",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Pivot::Pointer => words::POINTER.text(),
            Pivot::Automatic => words::AUTOMATIC.text(),
            Pivot::Model => words::MODEL.text(),
            Pivot::View => words::VIEW_CENTRE.text(),
        }
    }
}

/// What two fingers moving on a trackpad do; Shift does the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TwoFinger {
    #[default]
    Orbit,
    Pan,
}

impl TwoFinger {
    pub fn id(self) -> &'static str {
        match self {
            TwoFinger::Orbit => "orbit",
            TwoFinger::Pan => "pan",
        }
    }
}

/// How the view is moved, saved in Settings (`navigation`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Navigation {
    pub orbit: Vec<Gesture>,
    pub pan: Vec<Gesture>,
    /// A drag that zooms: up or right zooms in. The wheel always zooms.
    pub zoom: Vec<Gesture>,
    /// A drag that turns the picture about the line of sight.
    pub roll: Vec<Gesture>,
    pub style: OrbitStyle,
    pub pivot: Pivot,
    /// The wheel, a pinch and a zoom drag zoom about the pointer, else
    /// about the view's centre.
    pub zoom_at_pointer: bool,
    /// The user's whatever the scheme: no scheme says what a trackpad does.
    pub two_finger: TwoFinger,
}

impl Default for Navigation {
    fn default() -> Self {
        Preset::Cad.navigation()
    }
}

impl Navigation {
    pub fn gestures(&self, action: Action) -> &[Gesture] {
        match action {
            Action::Orbit => &self.orbit,
            Action::Pan => &self.pan,
            Action::Zoom => &self.zoom,
            Action::Roll => &self.roll,
        }
    }

    pub fn gestures_mut(&mut self, action: Action) -> &mut Vec<Gesture> {
        match action {
            Action::Orbit => &mut self.orbit,
            Action::Pan => &mut self.pan,
            Action::Zoom => &mut self.zoom,
            Action::Roll => &mut self.roll,
        }
    }

    /// What a drag does with `held` buttons down (in the order pressed),
    /// `clicked` pressed and let go while the first stayed down, and
    /// `keys` held: the action of the gesture that fits most closely.
    pub fn action(&self, held: &[Button], clicked: Option<Button>, keys: Keys) -> Option<Action> {
        let mut best: Option<((u8, usize), Action)> = None;
        for action in Action::ALL {
            for g in self.gestures(action) {
                if let Some(fit) = g.fit(held, clicked, keys)
                    && best.is_none_or(|(b, _)| fit > b)
                {
                    best = Some((fit, action));
                }
            }
        }
        best.map(|(_, a)| a)
    }

    /// `gesture` for `action`, in place of its `index`th or added; any
    /// other action that had it loses it, so one press never means two
    /// things.
    pub fn set(&mut self, action: Action, index: Option<usize>, gesture: Gesture) {
        let replaced = index.and_then(|i| self.gestures(action).get(i).copied());
        if replaced == Some(gesture) {
            return;
        }
        for other in Action::ALL {
            self.gestures_mut(other).retain(|g| *g != gesture);
        }
        let list = self.gestures_mut(action);
        match replaced.and_then(|r| list.iter().position(|g| *g == r)) {
            Some(i) => list[i] = gesture,
            None => list.push(gesture),
        }
    }

    /// The scheme these are, if any: the wheel's direction too (Settings'
    /// `invert_zoom`); what two fingers do is no scheme's.
    pub fn preset(&self, invert_zoom: bool) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| {
            let mut theirs = p.navigation();
            theirs.two_finger = self.two_finger;
            theirs == *self && p.invert_zoom() == invert_zoom
        })
    }
}

/// Another program's mouse controls, as it ships them, to start from:
/// the programs whose keys `key_presets` has too, so Get Started's two lists name the same six.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    /// The app's own: the middle or right button orbits
    /// about the pointer, Shift with it pans.
    Cad,
    SolidWorks,
    Fusion,
    Onshape,
    Plasticity,
    Blender,
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Preset::Cad,
        Preset::SolidWorks,
        Preset::Fusion,
        Preset::Onshape,
        Preset::Plasticity,
        Preset::Blender,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Preset::Cad => "cad",
            Preset::SolidWorks => "solidworks",
            Preset::Fusion => "fusion",
            Preset::Onshape => "onshape",
            Preset::Plasticity => "plasticity",
            Preset::Blender => "blender",
        }
    }

    /// As the user reads it: the app's own by its product name
    /// (cad-brand).
    pub fn name(self) -> &'static str {
        match self {
            Preset::Cad => cad_brand::APP,
            Preset::SolidWorks => "SolidWorks",
            Preset::Fusion => words::FUSION.text(),
            Preset::Onshape => words::ONSHAPE.text(),
            Preset::Plasticity => words::PLASTICITY.text(),
            Preset::Blender => words::BLENDER.text(),
        }
    }

    pub fn parse(id: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.id() == id)
    }

    /// Whether the wheel turned towards you zooms in (Settings'
    /// `invert_zoom`): the mechanical programs' way, pulling the model
    /// closer; the others zoom in as the wheel turns away.
    pub fn invert_zoom(self) -> bool {
        matches!(self, Preset::SolidWorks | Preset::Fusion)
    }

    /// The scheme, from each program's documentation: its defaults as
    /// shipped, the trackpad left as the user has it.
    pub fn navigation(self) -> Navigation {
        use Button::{Middle, Right};
        let g = Gesture::of;
        let (orbit, pan, zoom, roll, style, pivot, zoom_at_pointer) = match self {
            Preset::Cad => (
                vec![g(Middle), g(Right)],
                vec![g(Middle).keys(Keys::SHIFT), g(Right).keys(Keys::SHIFT)],
                vec![],
                vec![],
                OrbitStyle::Turntable,
                Pivot::Pointer,
                true,
            ),
            // Ctrl pans, Shift zooms, Alt rolls, all with the middle button
            Preset::SolidWorks => (
                vec![g(Middle)],
                vec![g(Middle).keys(Keys::CTRL)],
                vec![g(Middle).keys(Keys::SHIFT)],
                vec![g(Middle).keys(Keys::ALT)],
                OrbitStyle::Free,
                Pivot::Automatic,
                true,
            ),
            Preset::Plasticity => (
                vec![g(Middle)],
                vec![g(Right)],
                vec![g(Middle).keys(Keys::CTRL)],
                vec![],
                OrbitStyle::Turntable,
                Pivot::Pointer,
                true,
            ),
            Preset::Blender => (
                vec![g(Middle)],
                vec![g(Middle).keys(Keys::SHIFT)],
                vec![g(Middle).keys(Keys::CTRL)],
                vec![],
                OrbitStyle::Turntable,
                Pivot::View,
                false,
            ),
            Preset::Fusion => (
                vec![g(Middle).keys(Keys::SHIFT)],
                vec![g(Middle)],
                vec![],
                vec![],
                OrbitStyle::Free,
                Pivot::Automatic,
                true,
            ),
            Preset::Onshape => (
                vec![g(Right)],
                vec![g(Middle), g(Right).keys(Keys::CTRL)],
                vec![],
                vec![],
                OrbitStyle::Free,
                Pivot::Pointer,
                true,
            ),
        };
        Navigation {
            orbit,
            pan,
            zoom,
            roll,
            style,
            pivot,
            zoom_at_pointer,
            two_finger: TwoFinger::Orbit,
        }
    }
}

/// A gesture being shown to Settings (`camera_capture`): drag in its box
/// as you would to orbit, and it is what was held when the pointer first
/// moved, or, a click with no drag, what was held when the first button
/// came up. So "middle, click right, then drag" and "middle and right
/// held, then drag" come out apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Capture {
    held: Vec<Button>,
    clicked: Option<Button>,
    keys: Keys,
    start: Option<(f32, f32)>,
}

impl Capture {
    pub fn press(&mut self, button: Button, keys: Keys, at: (f32, f32)) {
        if self.held.is_empty() {
            *self = Capture {
                held: vec![button],
                clicked: None,
                keys,
                start: Some(at),
            };
        } else if !self.held.contains(&button) && self.held.len() < 2 {
            self.held.push(button);
        }
    }

    /// The gesture, once the pointer has moved a few pixels with a button
    /// down.
    pub fn moved(&mut self, at: (f32, f32)) -> Option<Gesture> {
        let start = self.start?;
        if self.held.is_empty() || (at.0 - start.0).abs() + (at.1 - start.1).abs() < 4.0 {
            return None;
        }
        let g = self.gesture();
        *self = Capture::default();
        g
    }

    /// A button let go: the gesture once it is the first.
    pub fn release(&mut self, button: Button) -> Option<Gesture> {
        let first = *self.held.first()?;
        if button != first {
            self.held.retain(|&b| b != button);
            self.clicked = Some(button);
            return None;
        }
        let g = self.gesture();
        *self = Capture::default();
        g
    }

    fn gesture(&self) -> Option<Gesture> {
        let first = *self.held.first()?;
        let with = match (self.held.get(1), self.clicked) {
            (Some(&b), _) => Some((b, Second::Held)),
            (None, Some(b)) => Some((b, Second::Clicked)),
            (None, None) => None,
        };
        Some(Gesture {
            button: first,
            with,
            keys: self.keys,
        })
    }
}
