//! Docks and layouts: which panel
//! sits where, GPUI-free.
//!
//! Panels sit on three sides: an icon bar each on the left and right, and
//! the bottom dock under the view. A user can gather panels into a group,
//! with a name and an icon of its own, or drop one panel onto another: a
//! stack, the dropped one under it, which goes by the first one's name and
//! icon.
//!
//! A [`Layout`] holds one [`Arrangement`] for each kind of document: part,
//! assembly and drawing. The dock sizes and Icon
//! Bars are the layout's, shared by the three kinds, so the view keeps its
//! size between a part and its drawing.
//!
//! The app's layout is the one a user is on unless they made another, and a
//! change made while it shows goes into it, as into any layout (a copy made
//! by each small change to it piled up). What it comes as is code
//! ([`Layout::cad`]); Settings keep it as changed ([`Layouts::cad`]), and
//! Reset puts it back as it comes. A layout made with Save Layout As… starts
//! as a copy of the one showing.
//!
//! What is open on each side, whether a dock shows, and folds are not part
//! of a layout: they are use rather than arrangement, and live in the
//! window's state ([`View`]). Which layout shows is each window's too
//! ([`Layouts::current`] is the current window's, `windows.rs` swapping it).

use cad_words::ui::docks as words;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The app's layout's name, shown as the app's (`cad_brand`); no
/// layout of the user's takes it.
pub const CAD: &str = cad_brand::APP;
/// The bottom dock's height in pixels: least, default, most.
pub const BOTTOM: (f32, f32, f32) = (120.0, 250.0, 560.0);

/// The kinds of document a layout arranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Part,
    Assembly,
    Drawing,
    /// An algorithmic part: its script and the bodies it
    /// makes, no feature tree.
    Algo,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Part, Kind::Assembly, Kind::Drawing, Kind::Algo];
}

/// A panel: one thing the docks can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelId {
    /// The part's feature tree.
    Features,
    /// A part's bodies; an assembly's tree, where each component's display
    /// state and finish are set (an assembly has the one); a drawing's sheets
    /// and views.
    Outliner,
    /// A part's materials.
    Materials,
    /// A part's or an assembly's finishes: the Materials tab's other half,
    /// a panel of its own.
    Finishes,
    /// A part's display states: a panel of its own, out
    /// of the Outliner they were built in.
    DisplayStates,
    /// An assembly's exploded views.
    ExplodedViews,
    /// A part's configurations: the list, the one showing.
    Configurations,
    /// What varies in each configuration, in one table: the only place a
    /// value per configuration is changed. In the bottom dock.
    ConfigurationTable,
    Variables,
    /// A drawing's models.
    Models,
    /// A drawing's styles.
    Styles,
    /// What is selected, its properties; a part's sketch's details: the
    /// Selection panel. Its id stays `properties`,
    /// so a layout saved before keeps it where it was.
    Properties,
    /// A model's own properties: Core, Template, Model
    /// and Physical properties, edited in place.
    ModelProperties,
    /// The PDM's This Part (This Assembly, This Drawing), while the PDM
    /// is on. Its id stays `pdm`, the panel it was before Browse went
    /// apart, so a layout saved then keeps it where it was.
    Pdm,
    /// The PDM's Browse, while the PDM is on.
    Browse,
    /// Terminals, the same ones whichever document shows.
    Terminal,
    /// An algorithmic part's script.
    Script,
    /// An algorithmic part's arguments: a row each, what shows,
    /// and the part number they come to.
    Arguments,
}

impl PanelId {
    pub const ALL: [PanelId; 18] = [
        PanelId::Features,
        PanelId::Outliner,
        PanelId::Materials,
        PanelId::Finishes,
        PanelId::DisplayStates,
        PanelId::ExplodedViews,
        PanelId::Configurations,
        PanelId::ConfigurationTable,
        PanelId::Variables,
        PanelId::Models,
        PanelId::Styles,
        PanelId::Properties,
        PanelId::ModelProperties,
        PanelId::Pdm,
        PanelId::Browse,
        PanelId::Terminal,
        PanelId::Script,
        PanelId::Arguments,
    ];

    /// Its name on the icon's tooltip, its tab and its header.
    pub fn title(self, kind: Kind) -> &'static str {
        match self {
            PanelId::Features => words::FEATURES.text(),
            PanelId::Outliner => words::OUTLINER.text(),
            PanelId::Materials => words::MATERIALS.text(),
            PanelId::Finishes => words::FINISHES.text(),
            PanelId::DisplayStates => words::DISPLAY_STATES.text(),
            PanelId::ExplodedViews => words::EXPLODED_VIEWS.text(),
            PanelId::Configurations => words::CONFIGURATIONS.text(),
            PanelId::ConfigurationTable => words::CONFIGURATION_TABLE.text(),
            PanelId::Variables => words::VARIABLES.text(),
            PanelId::Models => words::MODELS.text(),
            PanelId::Styles => words::STYLES.text(),
            PanelId::Properties => words::SELECTION.text(),
            PanelId::ModelProperties => words::PROPERTIES.text(),
            PanelId::Pdm => match kind {
                Kind::Part | Kind::Algo => words::THIS_PART.text(),
                Kind::Assembly => words::THIS_ASSEMBLY.text(),
                Kind::Drawing => words::THIS_DRAWING.text(),
            },
            PanelId::Browse => words::BROWSE.text(),
            PanelId::Terminal => words::TERMINAL.text(),
            PanelId::Script => words::SCRIPT.text(),
            PanelId::Arguments => words::ARGUMENTS.text(),
        }
    }

    /// Its icon in `assets/icons`.
    pub fn icon(self) -> &'static str {
        match self {
            PanelId::Features => "dock-features",
            PanelId::Outliner => "dock-outliner",
            PanelId::Materials => "dock-materials",
            PanelId::Finishes => "dock-finishes",
            PanelId::DisplayStates => "dock-states",
            PanelId::ExplodedViews => "exploded-view",
            PanelId::Configurations => "dock-configurations",
            PanelId::ConfigurationTable => "dock-table",
            PanelId::Variables => "dock-variables",
            PanelId::Models => "dock-models",
            PanelId::Styles => "dock-styles",
            PanelId::Properties => "sliders",
            PanelId::ModelProperties => "tag",
            // the item's graph of versions; Browse, the PDM's mark
            PanelId::Pdm => "dock-graph",
            PanelId::Browse => "dock-pdm",
            PanelId::Terminal => "dock-terminal",
            PanelId::Script => "dock-script",
            PanelId::Arguments => "dock-arguments",
        }
    }

    /// The id commands and the harness name it by.
    pub fn id(self) -> &'static str {
        match self {
            PanelId::Features => "features",
            PanelId::Outliner => "outliner",
            PanelId::Materials => "materials",
            PanelId::Finishes => "finishes",
            PanelId::DisplayStates => "display_states",
            PanelId::ExplodedViews => "exploded_views",
            PanelId::Configurations => "configurations",
            PanelId::ConfigurationTable => "configuration_table",
            PanelId::Variables => "variables",
            PanelId::Models => "models",
            PanelId::Styles => "styles",
            PanelId::Properties => "properties",
            PanelId::ModelProperties => "model_properties",
            PanelId::Pdm => "pdm",
            PanelId::Browse => "browse",
            PanelId::Terminal => "terminal",
            PanelId::Script => "script",
            PanelId::Arguments => "arguments",
        }
    }

    pub fn parse(id: &str) -> Option<PanelId> {
        PanelId::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// The three docks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 3] = [Side::Left, Side::Right, Side::Bottom];

    pub fn id(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Bottom => "bottom",
        }
    }

    pub fn parse(id: &str) -> Option<Side> {
        Side::ALL.into_iter().find(|s| s.id() == id)
    }

    /// As titles name it: "Left", in Toggle Left Dock.
    pub fn title(self) -> &'static str {
        match self {
            Side::Left => words::LEFT.text(),
            Side::Right => words::RIGHT.text(),
            Side::Bottom => words::BOTTOM.text(),
        }
    }

    pub fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
            Side::Bottom => 2,
        }
    }
}

/// The icons a group can take, from the icon set.
pub const GROUP_ICONS: [&str; 12] = [
    "star", "eye", "bookmark", "tag", "pin", "folder", "layers", "grid", "gear", "globe", "lock",
    "user",
];

/// Panels the user gathered under a name and an icon of their own, or a
/// stack: panels dropped onto a panel on its own, which has neither and goes
/// by its first panel's. Groups don't nest. A
/// stack is there while it holds two panels: one left is that panel on its
/// own again ([`Arrangement::tidy`]); a group made by name stays, empty too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    /// Unique in its arrangement.
    pub id: u32,
    /// None for a stack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub panels: Vec<PanelId>,
}

impl Group {
    /// A group made by name, or what it is: a group by name, or a stack.
    pub fn named(id: u32, name: &str, icon: &str) -> Group {
        Group {
            id,
            name: Some(name.to_owned()),
            icon: Some(icon.to_owned()),
            panels: Vec::new(),
        }
    }

    /// Panels dropped onto a panel, with no name or icon of its own.
    pub fn is_stack(&self) -> bool {
        self.name.is_none()
    }

    /// Its name: a stack's is its first panel's.
    pub fn title(&self, kind: Kind) -> String {
        match (&self.name, self.panels.first()) {
            (Some(n), _) => n.clone(),
            (None, Some(p)) => p.title(kind).to_owned(),
            (None, None) => String::new(),
        }
    }

    /// Its icon: a stack's is its first panel's.
    pub fn icon(&self) -> String {
        match (&self.icon, self.panels.first()) {
            (Some(i), _) => i.clone(),
            (None, Some(p)) => p.icon().to_owned(),
            (None, None) => GROUP_ICONS[0].to_owned(),
        }
    }
}

/// One icon on a bar, or one tab of the bottom dock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entry {
    Panel(PanelId),
    Group(Group),
}

impl Entry {
    pub fn key(&self) -> Key {
        match self {
            Entry::Panel(p) => Key::Panel(*p),
            Entry::Group(g) => Key::Group(g.id),
        }
    }

    /// The panels it shows, in order.
    pub fn panels(&self) -> Vec<PanelId> {
        match self {
            Entry::Panel(p) => vec![*p],
            Entry::Group(g) => g.panels.clone(),
        }
    }

    /// Its name on its icon's tooltip, its tab and its header.
    pub fn title(&self, kind: Kind) -> String {
        match self {
            Entry::Panel(p) => p.title(kind).to_owned(),
            Entry::Group(g) => g.title(kind),
        }
    }

    pub fn icon(&self) -> String {
        match self {
            Entry::Panel(p) => p.icon().to_owned(),
            Entry::Group(g) => g.icon(),
        }
    }

    /// A panel on its own or a stack: what goes into a group, or onto a
    /// panel, as panels. A group made by name doesn't.
    pub fn is_loose(&self) -> bool {
        match self {
            Entry::Panel(_) => true,
            Entry::Group(g) => g.is_stack(),
        }
    }

    /// The panel it stands for as a tab would: a panel, a stack's first,
    /// a group's only one.
    pub fn lead(&self) -> Option<PanelId> {
        match self {
            Entry::Panel(p) => Some(*p),
            Entry::Group(g) if g.is_stack() || g.panels.len() == 1 => g.panels.first().copied(),
            Entry::Group(_) => None,
        }
    }
}

/// What an icon or a tab stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Panel(PanelId),
    Group(u32),
}

impl Key {
    /// As commands write it: `"features"`, or `"group:3"`.
    pub fn id(self) -> String {
        match self {
            Key::Panel(p) => p.id().to_owned(),
            Key::Group(g) => format!("group:{g}"),
        }
    }

    pub fn parse(id: &str) -> Option<Key> {
        match id.strip_prefix("group:") {
            Some(n) => n.parse().ok().map(Key::Group),
            None => PanelId::parse(id).map(Key::Panel),
        }
    }
}

/// Where one kind of document's panels are.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Arrangement {
    pub left: Vec<Entry>,
    pub right: Vec<Entry>,
    #[serde(serialize_with = "without_terminal")]
    pub bottom: Vec<Entry>,
    /// How a group's panels share its dock, by panel: a weight, 1 when
    /// missing (a sash dragged sets two).
    pub shares: BTreeMap<PanelId, f32>,
}

/// The bottom dock, the Terminal's own tab left out while it is last there,
/// where the app's layout puts it ([`Arrangement::upgrade`] puts it back):
/// an app from before there was one cannot read a layout naming it, and
/// would set every layout aside.
fn without_terminal<S: serde::Serializer>(list: &[Entry], s: S) -> Result<S::Ok, S::Error> {
    let kept = match list {
        [rest @ .., Entry::Panel(PanelId::Terminal)] => rest,
        all => all,
    };
    serde::Serialize::serialize(kept, s)
}

/// The dock sizes: the left and bottom in pixels, the right at Regular
/// density, as the right pane always was (`settings.right_pane`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sizes {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    /// An algorithmic part's left dock, its own: a script wants more room
    /// than a tree.
    pub algo_left: f32,
}

/// An algorithmic part's left dock's least, default and most width.
pub const ALGO_LEFT: (f32, f32, f32) = (240.0, 520.0, 900.0);

impl Default for Sizes {
    fn default() -> Self {
        Sizes {
            left: crate::settings::LEFT_PANE.1,
            right: crate::settings::RIGHT_PANE.1,
            bottom: BOTTOM.1,
            algo_left: ALGO_LEFT.1,
        }
    }
}

impl Sizes {
    pub fn get(&self, side: Side) -> f32 {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
        }
    }

    /// `side`'s size in a document of `kind`: an algorithmic part's left
    /// dock is its own.
    pub fn get_in(&self, kind: Kind, side: Side) -> f32 {
        match (kind, side) {
            (Kind::Algo, Side::Left) => self.algo_left,
            _ => self.get(side),
        }
    }

    /// [`Self::set`] in a document of `kind`.
    pub fn set_in(&mut self, kind: Kind, side: Side, size: f32) {
        match (kind, side) {
            (Kind::Algo, Side::Left) => {
                self.algo_left = size.clamp(ALGO_LEFT.0, ALGO_LEFT.2);
            }
            _ => self.set(side, size),
        }
    }

    /// Kept within the side's bounds.
    pub fn set(&mut self, side: Side, size: f32) {
        let (lo, _, hi) = bounds(side);
        let v = size.clamp(lo, hi);
        match side {
            Side::Left => self.left = v,
            Side::Right => self.right = v,
            Side::Bottom => self.bottom = v,
        }
    }
}

/// [`bounds`] in a document of `kind`.
pub fn bounds_in(kind: Kind, side: Side) -> (f32, f32, f32) {
    match (kind, side) {
        (Kind::Algo, Side::Left) => ALGO_LEFT,
        _ => bounds(side),
    }
}

/// A side's least, default and most size.
pub fn bounds(side: Side) -> (f32, f32, f32) {
    match side {
        Side::Left => crate::settings::LEFT_PANE,
        Side::Right => crate::settings::RIGHT_PANE,
        Side::Bottom => BOTTOM,
    }
}

/// A layout: an arrangement for each kind of document, and the sizes and
/// Icon Bars the three share.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub name: String,
    pub icon_bars: bool,
    pub sizes: Sizes,
    pub part: Arrangement,
    pub assembly: Arrangement,
    pub drawing: Arrangement,
    /// An algorithmic part's: a layout saved before it
    /// has none, and takes Volastra's.
    pub algo: Arrangement,
    /// The command bar as the user customised it (kept with the docks, so a
    /// layout saved keeps it and Reset resets it too).
    #[serde(skip_serializing_if = "crate::bar_custom::BarArrangement::is_empty")]
    pub bar: crate::bar_custom::BarArrangement,
}

impl Default for Layout {
    fn default() -> Self {
        Layout::cad()
    }
}

impl Layout {
    /// The app's own: every panel on its own, the left pane's tabs on the
    /// left in their order, the model's Properties after them, Selection
    /// and the PDM on the right.
    pub fn cad() -> Layout {
        let mut l = Layout {
            name: CAD.into(),
            icon_bars: true,
            sizes: Sizes::default(),
            part: Arrangement::default(),
            assembly: Arrangement::default(),
            drawing: Arrangement::default(),
            algo: Arrangement::default(),
            bar: Default::default(),
        };
        for kind in Kind::ALL {
            *l.arrangement_mut(kind) = Arrangement::cad(kind);
        }
        l
    }

    pub fn arrangement(&self, kind: Kind) -> &Arrangement {
        match kind {
            Kind::Part => &self.part,
            Kind::Assembly => &self.assembly,
            Kind::Drawing => &self.drawing,
            Kind::Algo => &self.algo,
        }
    }

    pub fn arrangement_mut(&mut self, kind: Kind) -> &mut Arrangement {
        match kind {
            Kind::Part => &mut self.part,
            Kind::Assembly => &mut self.assembly,
            Kind::Drawing => &mut self.drawing,
            Kind::Algo => &mut self.algo,
        }
    }

    /// A layout saved by an older app, or edited by hand, brought
    /// into shape: each kind holds its own panels once each, a missing one
    /// put where the app's layout has it.
    pub fn upgrade(&mut self) {
        for kind in Kind::ALL {
            self.arrangement_mut(kind).upgrade(kind);
        }
        for side in Side::ALL {
            let s = self.sizes.get(side);
            self.sizes.set(side, s);
        }
        let a = self.sizes.algo_left;
        self.sizes.set_in(Kind::Algo, Side::Left, a);
    }

    /// Makes `op` on `kind`'s arrangement (or on what the three share).
    /// Whether anything changed.
    pub fn apply(&mut self, kind: Kind, op: &Op) -> Result<bool, cad_words::Text> {
        let before = self.clone();
        match op {
            Op::Size(side, size) => self.sizes.set_in(kind, *side, *size),
            Op::IconBars(on) => self.icon_bars = *on,
            _ => self.arrangement_mut(kind).apply(kind, op)?,
        }
        Ok(*self != before)
    }
}

/// The panels each kind of document has, in the app's order, and on
/// which side the app's layout puts them.
pub fn panels_of(kind: Kind) -> &'static [(PanelId, Side)] {
    use PanelId::*;
    match kind {
        Kind::Part => &[
            (Features, Side::Left),
            (Outliner, Side::Left),
            (Materials, Side::Left),
            (Finishes, Side::Left),
            (DisplayStates, Side::Left),
            (Configurations, Side::Left),
            (Variables, Side::Left),
            (ModelProperties, Side::Left),
            (ConfigurationTable, Side::Bottom),
            (Terminal, Side::Bottom),
            (Properties, Side::Right),
            (Pdm, Side::Right),
            (Browse, Side::Right),
        ],
        // its tree is its Outliner; its properties a
        // part's
        Kind::Assembly => &[
            (Outliner, Side::Left),
            (Finishes, Side::Left),
            (DisplayStates, Side::Left),
            (ExplodedViews, Side::Left),
            (Configurations, Side::Left),
            (Variables, Side::Left),
            (ModelProperties, Side::Left),
            (ConfigurationTable, Side::Bottom),
            (Terminal, Side::Bottom),
            (Properties, Side::Right),
            (Pdm, Side::Right),
            (Browse, Side::Right),
        ],
        // its script and the bodies it makes: no feature tree, variables or
        // configurations, its script making them; the Arguments panel
        // stacked over the Script panel
        Kind::Algo => &[
            (Arguments, Side::Left),
            (Script, Side::Left),
            (Outliner, Side::Right),
            (Properties, Side::Right),
            (Terminal, Side::Bottom),
            (Pdm, Side::Right),
            (Browse, Side::Right),
        ],
        // a drawing's properties are over its sheet: no Selection panel
        Kind::Drawing => &[
            (Outliner, Side::Left),
            (Models, Side::Left),
            (Styles, Side::Left),
            (Variables, Side::Left),
            (Terminal, Side::Bottom),
            (Pdm, Side::Right),
            (Browse, Side::Right),
        ],
    }
}

/// What can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dragged {
    /// An icon, a tab or a dock's title: the panel or the group.
    Entry(Key),
    /// A group's section by its header: that one panel.
    Section(PanelId),
}

/// Where a drag lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drop {
    /// Before or after an icon or a tab, on its side.
    Before(Key),
    After(Key),
    /// Into a group (its icon's middle, its tab's, its empty body), last.
    Into(u32),
    /// Onto a panel on its own (its icon's middle, its tab's, its body):
    /// a stack of the two, the one dropped under it.
    Merge(PanelId),
    /// Before or after a section of a group.
    BeforeSection(PanelId),
    AfterSection(PanelId),
    /// Last on a side: the empty end of a bar or a tab strip, the bottom
    /// band of the view.
    End(Side),
}

/// A change to a layout.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Move {
        what: Dragged,
        to: Drop,
    },
    NewGroup {
        side: Side,
        name: String,
        icon: String,
    },
    EditGroup {
        id: u32,
        name: String,
        icon: String,
    },
    DeleteGroup(u32),
    Size(Side, f32),
    /// A sash between two of a group's panels: their new weights.
    Shares(Vec<(PanelId, f32)>),
    /// Two of a group's panels' shares made even (a sash's double-click).
    EvenShares(PanelId, PanelId),
    IconBars(bool),
}

impl Arrangement {
    /// The app's for `kind`.
    pub fn cad(kind: Kind) -> Arrangement {
        let mut a = Arrangement::default();
        for (p, side) in panels_of(kind) {
            a.side_mut(*side).push(Entry::Panel(*p));
        }
        // an algorithmic part's arguments over its script, in one
        // dock, the script given the most room
        if kind == Kind::Algo {
            a.left = vec![Entry::Group(Group {
                id: 1,
                name: None,
                icon: None,
                panels: vec![PanelId::Arguments, PanelId::Script],
            })];
            a.shares.insert(PanelId::Arguments, 0.42);
            a.shares.insert(PanelId::Script, 0.58);
        }
        a
    }

    pub fn side(&self, side: Side) -> &[Entry] {
        match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
            Side::Bottom => &self.bottom,
        }
    }

    fn side_mut(&mut self, side: Side) -> &mut Vec<Entry> {
        match side {
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
            Side::Bottom => &mut self.bottom,
        }
    }

    /// The entry an icon or tab stands for, and its side.
    pub fn entry(&self, key: Key) -> Option<(Side, &Entry)> {
        Side::ALL.into_iter().find_map(|side| {
            self.side(side)
                .iter()
                .find(|e| e.key() == key)
                .map(|e| (side, e))
        })
    }

    /// Where a panel is: its side and the entry showing it (itself, or
    /// its group).
    pub fn holder(&self, p: PanelId) -> Option<(Side, Key)> {
        Side::ALL.into_iter().find_map(|side| {
            self.side(side)
                .iter()
                .find(|e| e.panels().contains(&p))
                .map(|e| (side, e.key()))
        })
    }

    fn group_mut(&mut self, id: u32) -> Option<&mut Group> {
        [&mut self.left, &mut self.right, &mut self.bottom]
            .into_iter()
            .flat_map(|v| v.iter_mut())
            .find_map(|e| match e {
                Entry::Group(g) if g.id == id => Some(g),
                _ => None,
            })
    }

    fn next_group_id(&self) -> u32 {
        Side::ALL
            .into_iter()
            .flat_map(|s| self.side(s).iter())
            .filter_map(|e| match e {
                Entry::Group(g) => Some(g.id),
                Entry::Panel(_) => None,
            })
            .max()
            .map_or(1, |m| m + 1)
    }

    /// Takes an entry out, wherever it is.
    fn take(&mut self, key: Key) -> Option<(Side, usize, Entry)> {
        for side in Side::ALL {
            let v = self.side_mut(side);
            if let Some(i) = v.iter().position(|e| e.key() == key) {
                return Some((side, i, v.remove(i)));
            }
        }
        None
    }

    /// Takes a panel out of the group holding it (the group stays, empty
    /// or not).
    fn take_section(&mut self, p: PanelId) -> bool {
        for v in [&mut self.left, &mut self.right, &mut self.bottom] {
            for e in v.iter_mut() {
                if let Entry::Group(g) = e
                    && let Some(i) = g.panels.iter().position(|q| *q == p)
                {
                    g.panels.remove(i);
                    return true;
                }
            }
        }
        false
    }

    /// Where `to` puts an entry: its side and index, after `taken` left.
    fn place(&self, to: Drop) -> Option<(Side, usize)> {
        match to {
            Drop::Before(k) | Drop::After(k) => {
                let after = matches!(to, Drop::After(_));
                Side::ALL.into_iter().find_map(|side| {
                    self.side(side)
                        .iter()
                        .position(|e| e.key() == k)
                        .map(|i| (side, i + usize::from(after)))
                })
            }
            Drop::End(side) => Some((side, self.side(side).len())),
            _ => None,
        }
    }

    /// Makes `op`: all of it, or on an error nothing.
    pub fn apply(&mut self, kind: Kind, op: &Op) -> Result<(), cad_words::Text> {
        let before = self.clone();
        let r = self.apply_inner(kind, op);
        match r {
            Ok(()) => self.tidy(),
            Err(_) => *self = before,
        }
        r
    }

    fn apply_inner(&mut self, kind: Kind, op: &Op) -> Result<(), cad_words::Text> {
        match op {
            Op::Move { what, to } => self.move_to(*what, *to),
            Op::NewGroup { side, name, icon } => {
                let id = self.next_group_id();
                self.side_mut(*side)
                    .push(Entry::Group(Group::named(id, name, icon)));
                Ok(())
            }
            Op::EditGroup { id, name, icon } => {
                let g = self
                    .group_mut(*id)
                    .ok_or(cad_words::Text::from(words::NO_SUCH_GROUP))?;
                // a stack given a name and an icon is a group by name
                let name = name.trim();
                let name = if name.is_empty() {
                    g.title(kind)
                } else {
                    name.to_owned()
                };
                g.name = Some(name);
                g.icon = Some(icon.clone());
                Ok(())
            }
            Op::DeleteGroup(id) => {
                let (side, i, e) = self
                    .take(Key::Group(*id))
                    .ok_or(cad_words::Text::from(words::NO_SUCH_GROUP))?;
                let v = self.side_mut(side);
                for (j, p) in e.panels().into_iter().enumerate() {
                    v.insert(i + j, Entry::Panel(p));
                }
                Ok(())
            }
            Op::Shares(pairs) => {
                for (p, w) in pairs {
                    self.shares.insert(*p, w.max(0.05));
                }
                Ok(())
            }
            Op::EvenShares(a, b) => {
                self.shares.remove(a);
                self.shares.remove(b);
                Ok(())
            }
            Op::Size(..) | Op::IconBars(_) => {
                debug_assert!(false, "a layout's, not an arrangement's: {kind:?}");
                Ok(())
            }
        }
    }

    fn move_to(&mut self, what: Dragged, to: Drop) -> Result<(), cad_words::Text> {
        // a section of a panel on its own moves as that panel
        let what = match what {
            Dragged::Section(p) => match self.holder(p) {
                Some((_, Key::Panel(_))) => Dragged::Entry(Key::Panel(p)),
                Some(_) => what,
                None => return Err(words::no_panel_id(&p.id())),
            },
            other => other,
        };
        match (what, to) {
            // onto itself: nothing
            (Dragged::Entry(k), Drop::Before(t) | Drop::After(t)) if k == t => Ok(()),
            (Dragged::Entry(k), Drop::Before(_) | Drop::After(_) | Drop::End(_)) => {
                let (from, i, e) = self
                    .take(k)
                    .ok_or(cad_words::Text::from(words::NOTHING_TO_MOVE))?;
                match self.place(to) {
                    Some((side, j)) => {
                        self.side_mut(side).insert(j, e);
                        Ok(())
                    }
                    None => {
                        self.side_mut(from).insert(i, e);
                        Err(words::NOWHERE_TO_PUT_IT.into())
                    }
                }
            }
            (Dragged::Section(p), Drop::Before(_) | Drop::After(_) | Drop::End(_)) => {
                let (side, j) = self
                    .place(to)
                    .ok_or(cad_words::Text::from(words::NOWHERE_TO_PUT_IT))?;
                self.take_section(p);
                // the index again, its group perhaps before it
                let j = self.place(to).map_or(j, |(_, j)| j);
                self.side_mut(side).insert(j, Entry::Panel(p));
                Ok(())
            }
            (
                _,
                Drop::Into(_) | Drop::BeforeSection(_) | Drop::AfterSection(_) | Drop::Merge(_),
            ) => self.gather(what, to),
        }
    }

    /// What is dragged goes in as panels: into a group, among a group's
    /// sections, or onto a panel on its own, which makes a stack. A stack
    /// dragged goes as its panels; a group made by name doesn't go in.
    fn gather(&mut self, what: Dragged, to: Drop) -> Result<(), cad_words::Text> {
        let moving: Vec<PanelId> = match what {
            Dragged::Section(p) | Dragged::Entry(Key::Panel(p)) => vec![p],
            Dragged::Entry(k @ Key::Group(_)) => match self.entry(k) {
                Some((_, Entry::Group(g))) if g.is_stack() => g.panels.clone(),
                Some(_) => return Err(words::A_GROUP_CANT_GO_INTO_A.into()),
                None => return Err(words::NO_SUCH_GROUP.into()),
            },
        };
        let holder = |a: &Self, p: PanelId| a.holder(p).map(|(_, k)| k);
        // where they go; onto themselves, nothing
        match to {
            Drop::Into(g) => {
                if self.group_mut(g).is_none() {
                    return Err(words::NO_SUCH_GROUP.into());
                }
                if moving
                    .iter()
                    .all(|p| holder(self, *p) == Some(Key::Group(g)))
                {
                    return Ok(());
                }
            }
            Drop::BeforeSection(t) | Drop::AfterSection(t) => {
                if moving.contains(&t) {
                    return Ok(());
                }
                if !matches!(holder(self, t), Some(Key::Group(_))) {
                    return Err(words::ONLY_A_GROUP_TAKES_A_PANEL.into());
                }
            }
            Drop::Merge(t) => {
                if moving.contains(&t) {
                    return Ok(());
                }
                if holder(self, t) != Some(Key::Panel(t)) {
                    return Err(words::ONLY_A_PANEL_ON_ITS_OWN.into());
                }
            }
            Drop::Before(_) | Drop::After(_) | Drop::End(_) => {
                return Err(words::NOWHERE_TO_PUT_IT.into());
            }
        }
        // out of where they are
        match what {
            Dragged::Entry(k) => {
                self.take(k);
            }
            Dragged::Section(p) => {
                self.take_section(p);
            }
        }
        // and in
        match to {
            Drop::Into(g) => {
                if let Some(g) = self.group_mut(g) {
                    g.panels.extend(moving);
                }
            }
            Drop::BeforeSection(t) | Drop::AfterSection(t) => {
                let after = matches!(to, Drop::AfterSection(_));
                if let Some(Key::Group(g)) = holder(self, t)
                    && let Some(g) = self.group_mut(g)
                {
                    let i = g.panels.iter().position(|q| *q == t).unwrap_or(0) + usize::from(after);
                    g.panels.splice(i..i, moving);
                }
            }
            Drop::Merge(t) => {
                let id = self.next_group_id();
                let stack = Entry::Group(Group {
                    id,
                    name: None,
                    icon: None,
                    panels: std::iter::once(t).chain(moving).collect(),
                });
                if let Some(e) = [&mut self.left, &mut self.right, &mut self.bottom]
                    .into_iter()
                    .flat_map(|v| v.iter_mut())
                    .find(|e| **e == Entry::Panel(t))
                {
                    *e = stack;
                }
            }
            Drop::Before(_) | Drop::After(_) | Drop::End(_) => {}
        }
        Ok(())
    }

    /// A stack of one panel is that panel on its own; an empty stack goes.
    fn tidy(&mut self) {
        for v in [&mut self.left, &mut self.right, &mut self.bottom] {
            v.retain(|e| !matches!(e, Entry::Group(g) if g.is_stack() && g.panels.is_empty()));
            for e in v.iter_mut() {
                if let Entry::Group(g) = e
                    && g.is_stack()
                    && let [p] = g.panels[..]
                {
                    *e = Entry::Panel(p);
                }
            }
        }
    }

    /// Each of `kind`'s panels once, a missing one where the app puts it;
    /// another kind's panels and duplicates out.
    fn upgrade(&mut self, kind: Kind) {
        let own: Vec<PanelId> = panels_of(kind).iter().map(|(p, _)| *p).collect();
        let mut seen = std::collections::HashSet::new();
        for v in [&mut self.left, &mut self.right, &mut self.bottom] {
            v.retain_mut(|e| match e {
                Entry::Panel(p) => own.contains(p) && seen.insert(*p),
                Entry::Group(g) => {
                    g.panels.retain(|p| own.contains(p) && seen.insert(*p));
                    true
                }
            });
        }
        // one missing (a layout saved before it was a panel) goes after the
        // one before it in the app's, where that sits on the same side
        // alone, else last there
        let cad = panels_of(kind);
        // an algorithmic part's arguments, missing from a layout saved
        // before they were a panel, stacked over its script
        if kind == Kind::Algo && !seen.contains(&PanelId::Arguments) {
            let next = self.next_group_id();
            for v in [&mut self.left, &mut self.right, &mut self.bottom] {
                for e in v.iter_mut() {
                    match e {
                        Entry::Group(g) if g.panels.contains(&PanelId::Script) => {
                            g.panels.insert(0, PanelId::Arguments);
                            seen.insert(PanelId::Arguments);
                        }
                        Entry::Panel(PanelId::Script) => {
                            *e = Entry::Group(Group {
                                id: next,
                                name: None,
                                icon: None,
                                panels: vec![PanelId::Arguments, PanelId::Script],
                            });
                            seen.insert(PanelId::Arguments);
                        }
                        _ => {}
                    }
                }
            }
        }
        for (i, (p, side)) in cad.iter().enumerate() {
            if seen.contains(p) {
                continue;
            }
            let v = self.side_mut(*side);
            let after = i
                .checked_sub(1)
                .and_then(|j| v.iter().position(|e| *e == Entry::Panel(cad[j].0)));
            match after {
                Some(at) => v.insert(at + 1, Entry::Panel(*p)),
                None => v.push(Entry::Panel(*p)),
            }
            seen.insert(*p);
        }
        // a group's ids unique
        let mut ids = std::collections::HashSet::new();
        let mut next = self.next_group_id();
        for v in [&mut self.left, &mut self.right, &mut self.bottom] {
            for e in v.iter_mut() {
                if let Entry::Group(g) = e
                    && !ids.insert(g.id)
                {
                    g.id = next;
                    ids.insert(next);
                    next += 1;
                }
            }
        }
        self.shares.retain(|p, _| own.contains(p));
        self.tidy();
    }
}

/// The user's layouts, as Settings keeps them, and which one shows.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Layouts {
    /// The user's own, in the order made; the app's is never among them.
    pub saved: Vec<Layout>,
    /// The layout showing; none is the app's.
    pub current: Option<String>,
    /// The app's, as the user changed it; none: as it comes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cad: Option<Layout>,
}

impl Layouts {
    /// The layout showing: the app's when none of the user's is.
    pub fn current(&self) -> std::borrow::Cow<'_, Layout> {
        static CAD_LAYOUT: std::sync::LazyLock<Layout> = std::sync::LazyLock::new(Layout::cad);
        match self.current_index() {
            Some(i) => std::borrow::Cow::Borrowed(&self.saved[i]),
            None => std::borrow::Cow::Borrowed(self.cad.as_ref().unwrap_or(&CAD_LAYOUT)),
        }
    }

    /// The command bar's arrangement in the layout showing.
    pub fn bar(&self) -> &crate::bar_custom::BarArrangement {
        static NONE: std::sync::LazyLock<crate::bar_custom::BarArrangement> =
            std::sync::LazyLock::new(Default::default);
        match self.current_index() {
            Some(i) => &self.saved[i].bar,
            None => self.cad.as_ref().map_or(&NONE, |l| &l.bar),
        }
    }

    /// Whether the app's was changed from what it comes as (Reset puts it
    /// back).
    pub fn cad_changed(&self) -> bool {
        self.cad.as_ref().is_some_and(|l| *l != Layout::cad())
    }

    /// The app's as it comes again.
    pub fn reset_cad(&mut self) {
        self.cad = None;
    }

    fn current_index(&self) -> Option<usize> {
        let name = self.current.as_deref()?;
        self.saved.iter().position(|l| l.name == name)
    }

    /// Whether the app's shows.
    pub fn is_cad(&self) -> bool {
        self.current_index().is_none()
    }

    /// Every layout's name, the app's first.
    pub fn names(&self) -> Vec<String> {
        std::iter::once(CAD.to_owned())
            .chain(self.saved.iter().map(|l| l.name.clone()))
            .collect()
    }

    /// `name`, or `name 2`, `name 3`… so no two layouts share one.
    pub fn unique(&self, name: &str, except: Option<usize>) -> String {
        let taken = |n: &str| {
            n == CAD
                || self
                    .saved
                    .iter()
                    .enumerate()
                    .any(|(i, l)| Some(i) != except && l.name == n)
        };
        if !taken(name) {
            return name.to_owned();
        }
        (2..)
            .map(|k| format!("{name} {k}"))
            .find(|n| !taken(n))
            .unwrap_or_else(|| name.to_owned())
    }

    /// Makes `op` on the layout showing, the app's too; whether it changed
    /// anything. The app's as it comes is kept only once it changes.
    pub fn apply(&mut self, kind: Kind, op: &Op) -> Result<bool, cad_words::Text> {
        match self.current_index() {
            Some(i) => self.saved[i].apply(kind, op),
            None => {
                let mut l = self.cad.clone().unwrap_or_else(Layout::cad);
                if !l.apply(kind, op)? {
                    return Ok(false);
                }
                self.cad = Some(l);
                Ok(true)
            }
        }
    }

    /// Changes the command bar's arrangement in the layout showing,
    /// the app's too (kept only once it changes); whether it changed.
    pub fn change_bar(&mut self, f: impl FnOnce(&mut crate::bar_custom::BarArrangement)) -> bool {
        match self.current_index() {
            Some(i) => {
                let before = self.saved[i].bar.clone();
                f(&mut self.saved[i].bar);
                self.saved[i].bar != before
            }
            None => {
                let mut l = self.cad.clone().unwrap_or_else(Layout::cad);
                let before = l.bar.clone();
                f(&mut l.bar);
                if l.bar == before {
                    return false;
                }
                self.cad = Some(l);
                true
            }
        }
    }

    /// The command bar's arrangement put back in the layout called `name`
    /// (Cancel while customising); the layout showing when it is gone.
    pub fn put_bar(&mut self, name: Option<&str>, bar: crate::bar_custom::BarArrangement) {
        match name {
            // a layout deleted since keeps nothing
            Some(n) => {
                if let Some(l) = self.saved.iter_mut().find(|l| l.name == n) {
                    l.bar = bar;
                }
            }
            // the app's, whichever layout shows now
            None => {
                let mut l = self.cad.clone().unwrap_or_else(Layout::cad);
                if l.bar != bar {
                    l.bar = bar;
                    self.cad = Some(l);
                }
            }
        }
    }

    /// Shows the layout called `name` (the app's for its own name).
    pub fn switch(&mut self, name: &str) -> Result<(), cad_words::Text> {
        if name == CAD {
            self.current = None;
            return Ok(());
        }
        if !self.saved.iter().any(|l| l.name == name) {
            return Err(words::no_layout_called_name(&name));
        }
        self.current = Some(name.to_owned());
        Ok(())
    }

    /// A copy of the layout showing, called `name` (made unique), which
    /// then shows. Its name.
    pub fn save_as(&mut self, name: &str) -> Result<String, cad_words::Text> {
        let name = name.trim();
        if name.is_empty() {
            return Err(words::NAME_THE_LAYOUT.into());
        }
        let mut l = self.current().into_owned();
        l.name = self.unique(name, None);
        let n = l.name.clone();
        self.saved.push(l);
        self.current = Some(n.clone());
        Ok(n)
    }

    /// Renames the layout showing; the app's keeps its name.
    pub fn rename(&mut self, name: &str) -> Result<String, cad_words::Text> {
        let i = self
            .current_index()
            .ok_or(words::VOLASTRAS_LAYOUT_CANNOT_BE_RENAMED)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(words::NAME_THE_LAYOUT.into());
        }
        let n = self.unique(name, Some(i));
        self.saved[i].name = n.clone();
        self.current = Some(n.clone());
        Ok(n)
    }

    /// Deletes the layout showing; the app's then shows. The app's is
    /// always there.
    pub fn delete(&mut self) -> Result<String, cad_words::Text> {
        let i = self
            .current_index()
            .ok_or(words::VOLASTRAS_LAYOUT_IS_ALWAYS_THERE)?;
        let gone = self.saved.remove(i).name;
        self.current = None;
        Ok(gone)
    }

    /// Settings read from a file brought into shape.
    pub fn upgrade(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.saved
            .retain(|l| l.name != CAD && !l.name.trim().is_empty() && seen.insert(l.name.clone()));
        for l in &mut self.saved {
            l.upgrade();
        }
        if let Some(l) = &mut self.cad {
            l.upgrade();
            l.name = CAD.to_owned();
        }
        if self.cad.as_ref().is_some_and(|l| *l == Layout::cad()) {
            self.cad = None;
        }
        if self.current_index().is_none() {
            self.current = None;
        }
    }
}

/// What the window keeps of the docks that is not a layout's: use, not
/// arrangement.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The entry each side last showed, by [`Side::index`].
    pub open: [Option<Key>; 3],
    /// The bottom dock shows (the left's and right's are `show_tree` and
    /// `show_properties`, as they always were).
    pub show_bottom: bool,
    /// Sections folded in a group.
    pub folds: std::collections::BTreeSet<PanelId>,
    /// What a drag running carries, and where it would land.
    pub drag: Option<Dragged>,
    pub over: Option<Drop>,
    /// The Layout menu, open; its name field, typing to save a copy or to
    /// rename (`Some(true)` renames).
    pub menu: bool,
    pub naming: Option<bool>,
    /// Reset's question, open: the app's layout back as it comes?
    pub resetting: bool,
    /// The group popover: making one on a side, or editing one; the icon
    /// picked so far.
    pub popover: Option<Popover>,
    /// A sash dragged: the two panels, where the pointer started, their
    /// sizes then and their weights then.
    pub sash: Option<Sash>,
    /// A dock's edge dragged: the side, the pointer's start, the size then.
    pub edge: Option<(Side, f32, f32)>,
    /// The panel the document showing last asked for (its tab), and which
    /// document and kind: one asked for since shows (`sync_docks`).
    pub asked: Option<(Option<usize>, Kind, PanelId)>,
    /// The name being typed: the group popover's, or the Layout menu's
    /// while `naming`.
    pub field: Option<crate::text_field::TextField>,
    /// Each group section's height (or width, side by side) as last
    /// drawn, for a sash dragged between two.
    pub section_px: std::cell::RefCell<BTreeMap<PanelId, f32>>,
    /// The bottom dock's width this frame: the room between the side
    /// docks (the shell sets it as it lays them out).
    pub bottom_w: std::cell::Cell<f32>,
    /// Where the Layout button and each bar's + were last drawn: the menu
    /// and the popover open by them.
    pub anchors: std::cell::RefCell<BTreeMap<&'static str, Anchor>>,
}

/// Where something was drawn: left, top, width, height.
pub type Anchor = (f32, f32, f32, f32);

#[derive(Clone, Debug, PartialEq)]
pub struct Popover {
    /// Making a group on this side, or editing this group.
    pub side: Side,
    pub editing: Option<u32>,
    pub icon: String,
    /// The name it opened with (the group's, editing it).
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sash {
    pub a: PanelId,
    pub b: PanelId,
    /// Side by side (the bottom dock): the pointer's x counts, else its y.
    pub across: bool,
    pub start: f32,
    pub size_a: f32,
    pub size_b: f32,
    pub weight_a: f32,
    pub weight_b: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use PanelId::*;

    fn part() -> Arrangement {
        Arrangement::cad(Kind::Part)
    }

    fn mv(a: &mut Arrangement, what: Dragged, to: Drop) -> Result<(), cad_words::Text> {
        a.apply(Kind::Part, &Op::Move { what, to })
    }

    fn panel(p: PanelId) -> Dragged {
        Dragged::Entry(Key::Panel(p))
    }

    /// The keys on a side, as its bar shows them.
    fn keys(a: &Arrangement, side: Side) -> Vec<Key> {
        a.side(side).iter().map(Entry::key).collect()
    }

    fn group(a: &Arrangement, id: u32) -> &Group {
        match a.entry(Key::Group(id)) {
            Some((_, Entry::Group(g))) => g,
            other => panic!("no group {id}: {other:?}"),
        }
    }

    #[test]
    fn cads_layout_has_each_kinds_panels_once_where_it_puts_them() {
        for kind in Kind::ALL {
            let a = Arrangement::cad(kind);
            for (p, side) in panels_of(kind) {
                // alone, or stacked in a group (an algorithmic part's
                // Arguments over its Script)
                match a.holder(*p) {
                    Some((s, Key::Panel(q))) => {
                        assert_eq!((s, q), (*side, *p), "{kind:?} {p:?}");
                    }
                    Some((s, Key::Group(g))) => {
                        assert_eq!(s, *side, "{kind:?} {p:?}");
                        assert!(group(&a, g).panels.contains(p), "{kind:?} {p:?}");
                    }
                    other => panic!("{kind:?} {p:?}: {other:?}"),
                }
            }
            let all: usize = Side::ALL
                .iter()
                .flat_map(|s| a.side(*s))
                .map(|e| match e {
                    Entry::Group(g) => g.panels.len(),
                    _ => 1,
                })
                .sum();
            assert_eq!(all, panels_of(kind).len(), "{kind:?}: nothing else");
        }
        assert!(Arrangement::cad(Kind::Drawing).holder(Properties).is_none());
    }

    #[test]
    fn an_icon_moves_before_or_after_another_or_to_a_sides_end() {
        let mut a = part();
        mv(&mut a, panel(Variables), Drop::Before(Key::Panel(Features))).unwrap();
        assert_eq!(
            keys(&a, Side::Left)[..2],
            [Key::Panel(Variables), Key::Panel(Features)]
        );
        mv(
            &mut a,
            panel(Variables),
            Drop::After(Key::Panel(Properties)),
        )
        .unwrap();
        assert_eq!(
            a.holder(Variables),
            Some((Side::Right, Key::Panel(Variables)))
        );
        assert_eq!(
            keys(&a, Side::Right)[..2],
            [Key::Panel(Properties), Key::Panel(Variables)]
        );
        mv(&mut a, panel(Materials), Drop::End(Side::Bottom)).unwrap();
        // after the Configuration table and the Terminal,
        // the app's panels there
        assert_eq!(
            keys(&a, Side::Bottom),
            [
                Key::Panel(ConfigurationTable),
                Key::Panel(Terminal),
                Key::Panel(Materials)
            ]
        );
        // onto itself: nothing
        let before = a.clone();
        mv(&mut a, panel(Features), Drop::After(Key::Panel(Features))).unwrap();
        assert_eq!(a, before);
    }

    #[test]
    fn a_panel_goes_into_a_group_made_by_name_and_out_again_by_its_section() {
        let mut a = part();
        let new = Op::NewGroup {
            side: Side::Left,
            name: "Look".into(),
            icon: "eye".into(),
        };
        a.apply(Kind::Part, &new).unwrap();
        let id = group(&a, 1).id;
        mv(&mut a, panel(Materials), Drop::Into(id)).unwrap();
        mv(&mut a, panel(Finishes), Drop::Into(id)).unwrap();
        mv(&mut a, panel(Outliner), Drop::BeforeSection(Finishes)).unwrap();
        assert_eq!(group(&a, id).panels, [Materials, Outliner, Finishes]);
        assert_eq!(a.holder(Finishes), Some((Side::Left, Key::Group(id))));
        // its section dragged out: a panel on its own again, where dropped
        mv(
            &mut a,
            Dragged::Section(Outliner),
            Drop::After(Key::Panel(Features)),
        )
        .unwrap();
        assert_eq!(
            keys(&a, Side::Left)[..2],
            [Key::Panel(Features), Key::Panel(Outliner)]
        );
        assert_eq!(group(&a, id).panels, [Materials, Finishes]);
        // a group by name stays when emptied
        mv(&mut a, Dragged::Section(Materials), Drop::End(Side::Left)).unwrap();
        mv(&mut a, Dragged::Section(Finishes), Drop::End(Side::Left)).unwrap();
        assert!(group(&a, id).panels.is_empty());
        assert_eq!(group(&a, id).title(Kind::Part), "Look");
    }

    #[test]
    fn a_group_by_name_does_not_go_into_another_and_a_refused_move_changes_nothing() {
        let mut a = part();
        for (name, icon) in [("A", "star"), ("B", "tag")] {
            let op = Op::NewGroup {
                side: Side::Left,
                name: name.into(),
                icon: icon.into(),
            };
            a.apply(Kind::Part, &op).unwrap();
        }
        mv(&mut a, panel(Materials), Drop::Into(1)).unwrap();
        let before = a.clone();
        assert!(mv(&mut a, Dragged::Entry(Key::Group(1)), Drop::Into(2)).is_err());
        assert!(mv(&mut a, Dragged::Entry(Key::Group(1)), Drop::Merge(Features)).is_err());
        assert!(mv(&mut a, panel(Features), Drop::Into(9)).is_err());
        // a panel goes among a group's sections only
        assert!(mv(&mut a, panel(Features), Drop::BeforeSection(Variables)).is_err());
        assert_eq!(a, before);
    }

    #[test]
    fn a_panel_dropped_onto_a_panel_makes_a_stack_named_as_the_first() {
        let mut a = part();
        mv(&mut a, panel(Variables), Drop::Merge(Features)).unwrap();
        let (side, e) = a.entry(Key::Group(1)).expect("a stack");
        assert_eq!(side, Side::Left);
        assert_eq!(e.panels(), [Features, Variables]);
        assert!(e.is_loose(), "a stack goes where a panel goes");
        assert_eq!(e.title(Kind::Part), "Features");
        assert_eq!(e.icon(), Features.icon());
        assert_eq!(e.lead(), Some(Features));
        // where Features was
        assert_eq!(keys(&a, Side::Left)[0], Key::Group(1));
        // a third under them, and the stack onto a panel goes as its panels
        mv(&mut a, panel(Materials), Drop::Merge(Features)).unwrap_err();
        mv(&mut a, panel(Materials), Drop::Into(1)).unwrap();
        mv(
            &mut a,
            Dragged::Entry(Key::Group(1)),
            Drop::Merge(Properties),
        )
        .unwrap();
        let (side, key) = a.holder(Properties).unwrap();
        assert_eq!(side, Side::Right);
        let (_, e) = a.entry(key).expect("onto Properties");
        assert_eq!(e.panels(), [Properties, Features, Variables, Materials]);
        assert!(
            keys(&a, Side::Left)
                .iter()
                .all(|k| matches!(k, Key::Panel(_))),
            "the old stack went"
        );
    }

    #[test]
    fn a_stack_left_with_one_panel_is_that_panel_again() {
        let mut a = part();
        mv(&mut a, panel(Variables), Drop::Merge(Features)).unwrap();
        // its first dragged out: the stack goes by the one left
        mv(&mut a, Dragged::Section(Features), Drop::End(Side::Right)).unwrap();
        assert_eq!(keys(&a, Side::Left)[0], Key::Panel(Variables));
        assert!(a.entry(Key::Group(1)).is_none());
        assert_eq!(keys(&a, Side::Right).last(), Some(&Key::Panel(Features)));
        // a stack into a group: its panels go, the stack goes
        mv(&mut a, panel(Materials), Drop::Merge(Outliner)).unwrap();
        let op = Op::NewGroup {
            side: Side::Right,
            name: "G".into(),
            icon: "pin".into(),
        };
        a.apply(Kind::Part, &op).unwrap();
        let stack = a.holder(Outliner).unwrap().1;
        let Key::Group(g) = keys(&a, Side::Right).last().copied().unwrap() else {
            panic!("a group last on the right");
        };
        mv(&mut a, Dragged::Entry(stack), Drop::Into(g)).unwrap();
        assert_eq!(group(&a, g).panels, [Outliner, Materials]);
        assert!(a.entry(stack).is_none());
    }

    #[test]
    fn onto_itself_or_into_its_own_group_is_nothing() {
        let mut a = part();
        mv(&mut a, panel(Variables), Drop::Merge(Features)).unwrap();
        let before = a.clone();
        mv(&mut a, Dragged::Section(Variables), Drop::Into(1)).unwrap();
        mv(
            &mut a,
            Dragged::Section(Features),
            Drop::AfterSection(Features),
        )
        .unwrap();
        mv(&mut a, panel(Outliner), Drop::Merge(Outliner)).unwrap();
        assert_eq!(a, before);
        // a panel in a group takes nothing under it as a panel on its own does
        assert!(mv(&mut a, panel(Outliner), Drop::Merge(Variables)).is_err());
        assert_eq!(a, before);
    }

    #[test]
    fn a_stack_named_is_a_group_by_name_and_a_group_deleted_leaves_its_panels() {
        let mut a = part();
        mv(&mut a, panel(Variables), Drop::Merge(Features)).unwrap();
        // no name typed: it keeps the one it showed
        let op = Op::EditGroup {
            id: 1,
            name: "  ".into(),
            icon: "star".into(),
        };
        a.apply(Kind::Part, &op).unwrap();
        assert!(!group(&a, 1).is_stack());
        assert_eq!(group(&a, 1).title(Kind::Part), "Features");
        assert_eq!(group(&a, 1).icon(), "star");
        // emptied, it stays
        mv(&mut a, Dragged::Section(Features), Drop::End(Side::Left)).unwrap();
        mv(&mut a, Dragged::Section(Variables), Drop::End(Side::Left)).unwrap();
        assert!(group(&a, 1).panels.is_empty());
        mv(&mut a, panel(Features), Drop::Into(1)).unwrap();
        mv(&mut a, panel(Variables), Drop::Into(1)).unwrap();
        let at = keys(&a, Side::Left)
            .iter()
            .position(|k| *k == Key::Group(1))
            .unwrap();
        a.apply(Kind::Part, &Op::DeleteGroup(1)).unwrap();
        assert_eq!(
            keys(&a, Side::Left)[at..at + 2],
            [Key::Panel(Features), Key::Panel(Variables)]
        );
        assert!(a.apply(Kind::Part, &Op::DeleteGroup(1)).is_err());
    }

    #[test]
    fn group_ids_are_new_each_time() {
        let mut a = part();
        mv(&mut a, panel(Variables), Drop::Merge(Features)).unwrap();
        let op = Op::NewGroup {
            side: Side::Right,
            name: "G".into(),
            icon: "pin".into(),
        };
        a.apply(Kind::Part, &op).unwrap();
        mv(&mut a, panel(Materials), Drop::Merge(Outliner)).unwrap();
        let ids: Vec<u32> = Side::ALL
            .iter()
            .flat_map(|s| a.side(*s))
            .filter_map(|e| match e {
                Entry::Group(g) => Some(g.id),
                Entry::Panel(_) => None,
            })
            .collect();
        assert_eq!(ids.len(), 3);
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 3, "{ids:?}");
    }

    #[test]
    fn a_change_to_cads_layout_goes_into_it_and_reset_undoes_it() {
        let mut l = Layouts::default();
        assert!(l.is_cad());
        // changing nothing keeps nothing
        let same = Op::Move {
            what: panel(Features),
            to: Drop::Before(Key::Panel(Features)),
        };
        assert_eq!(l.apply(Kind::Part, &same), Ok(false));
        assert!(l.cad.is_none());
        let op = Op::Move {
            what: panel(Variables),
            to: Drop::End(Side::Right),
        };
        assert_eq!(l.apply(Kind::Part, &op), Ok(true));
        // no layout of the user's made: the app's changed
        assert!(l.saved.is_empty());
        assert!(l.is_cad());
        assert!(l.cad_changed());
        assert_eq!(l.current().name, CAD);
        assert_eq!(
            l.current().part.holder(Variables).map(|h| h.0),
            Some(Side::Right)
        );
        assert_eq!(l.apply(Kind::Part, &Op::IconBars(false)), Ok(true));
        assert!(!l.current().icon_bars);
        // a copy starts as the one showing
        assert_eq!(l.save_as("Mine"), Ok("Mine".to_owned()));
        assert!(!l.current().icon_bars);
        l.switch(CAD).unwrap();
        l.reset_cad();
        assert!(!l.cad_changed());
        assert!(l.current().icon_bars);
        assert_eq!(l.current().part, Arrangement::cad(Kind::Part));
        // the copy keeps what it had
        l.switch("Mine").unwrap();
        assert!(!l.current().icon_bars);
    }

    #[test]
    fn layouts_save_as_rename_and_delete_with_cads_kept() {
        let mut l = Layouts::default();
        assert!(l.rename("Mine").is_err(), "The app's keeps its name");
        assert!(l.delete().is_err(), "The app's is always there");
        assert!(l.save_as("  ").is_err());
        assert_eq!(
            l.save_as(CAD),
            Ok(format!("{CAD} 2")),
            "never the app's name"
        );
        assert_eq!(l.save_as("Wide"), Ok("Wide".to_owned()));
        assert_eq!(l.save_as("Wide"), Ok("Wide 2".to_owned()));
        assert_eq!(l.current().name, "Wide 2");
        // renamed to its own name: kept, not made "Wide 2 2"
        assert_eq!(l.rename("Wide 2"), Ok("Wide 2".to_owned()));
        // to another's name: its own again, the next free number being its
        assert_eq!(l.rename("Wide"), Ok("Wide 2".to_owned()));
        assert_eq!(l.rename("Narrow"), Ok("Narrow".to_owned()));
        assert!(l.switch("Nothing").is_err());
        l.switch("Wide").unwrap();
        assert_eq!(l.delete(), Ok("Wide".to_owned()));
        assert!(l.is_cad());
        assert_eq!(
            l.names(),
            [CAD.to_owned(), format!("{CAD} 2"), "Narrow".to_owned()]
        );
    }

    #[test]
    fn a_saved_layout_is_brought_into_shape() {
        let mut l = Layout::cad();
        // Display states missing (saved before it was a panel), Features
        // twice, a drawing's Models in a part, two groups of one id
        l.part.left.retain(|e| *e != Entry::Panel(DisplayStates));
        l.part.left.push(Entry::Panel(Features));
        l.part.right.push(Entry::Panel(Models));
        let mut g = Group::named(4, "A", "star");
        g.panels = vec![Variables];
        l.part.left.retain(|e| *e != Entry::Panel(Variables));
        l.part.left.push(Entry::Group(g));
        l.part.left.push(Entry::Group(Group::named(4, "B", "tag")));
        l.part.shares.insert(Styles, 2.);
        l.sizes.left = 1.;
        l.upgrade();
        let a = &l.part;
        for (p, _) in panels_of(Kind::Part) {
            let n: usize = Side::ALL
                .iter()
                .flat_map(|s| a.side(*s))
                .filter(|e| e.panels().contains(p))
                .count();
            assert_eq!(n, 1, "{p:?} once");
        }
        assert!(a.holder(Models).is_none());
        // after the one before it in the app's
        let left = keys(a, Side::Left);
        let i = left
            .iter()
            .position(|k| *k == Key::Panel(Finishes))
            .unwrap();
        assert_eq!(left[i + 1], Key::Panel(DisplayStates));
        assert_ne!(group(a, 4).title(Kind::Part), "B", "the second renumbered");
        assert!(a.shares.is_empty());
        assert!(l.sizes.left > 1., "a size kept in bounds");
    }

    #[test]
    fn settings_layouts_are_brought_into_shape() {
        let mut l = Layouts {
            saved: vec![
                Layout {
                    name: CAD.into(),
                    ..Layout::cad()
                },
                Layout {
                    name: "A".into(),
                    ..Layout::cad()
                },
                Layout {
                    name: "A".into(),
                    icon_bars: false,
                    ..Layout::cad()
                },
                Layout {
                    name: " ".into(),
                    ..Layout::cad()
                },
            ],
            current: Some("Gone".into()),
            // the app's kept as it comes is no change
            cad: Some(Layout::cad()),
        };
        l.upgrade();
        assert!(l.cad.is_none());
        assert_eq!(l.names(), [CAD, "A"]);
        assert!(l.saved[0].icon_bars, "the first of a name kept");
        assert!(
            l.is_cad(),
            "a layout not there is not the current display state"
        );
    }

    #[test]
    fn a_stack_saves_without_a_name_and_reads_back() {
        let mut a = part();
        mv(&mut a, panel(Variables), Drop::Merge(Features)).unwrap();
        let op = Op::NewGroup {
            side: Side::Right,
            name: "G".into(),
            icon: "pin".into(),
        };
        a.apply(Kind::Part, &op).unwrap();
        let text = serde_json::to_string(&a).unwrap();
        assert!(
            text.contains(r#"{"group":{"id":1,"panels":["features","variables"]}}"#),
            "{text}"
        );
        assert!(text.contains(r#""name":"G","icon":"pin""#), "{text}");
        // the Terminal left out of what is written, for an older app,
        // and put back as it is read
        assert!(!text.contains("terminal"), "{text}");
        let mut back: Arrangement = serde_json::from_str(&text).unwrap();
        back.upgrade(Kind::Part);
        assert_eq!(back, a);
        assert!(group(&back, 1).is_stack());
    }
}
