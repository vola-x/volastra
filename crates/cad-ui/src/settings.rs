//! Settings and the first-run Get Started dialog (D25): defaults for new drawings, the keymap with
//! remapping, where formats and templates live, the theme, the command bar's button sizes
//! (`bar_layout`). Saved as JSON in the user's Application Support folder as they change, each save
//! whole and only what changed here written over another copy of the app's, a file that does not
//! read kept aside and said, never taken for a first run; never read or written under the harness
//! or in tests, so runs do not depend on the machine. No GPUI.

use crate::app_state::AppState;
use crate::drawing_state::FirstViews;
use cad_brand::{APP, PDM, pdm};
use cad_drawing::standard::{Paper, Projection, Standard};
use cad_render::effects::Quality;
use cad_words::ui::settings as words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The model's edges before Settings' Edge colour is chosen: dark, in
/// dark themes too. The theme the app starts
/// with takes it as well, before any saved settings are read (the harness
/// reads none).
pub const EDGE_COLOUR: cad_theme::EdgeTone = cad_theme::EdgeTone::Dark;

/// What Reset All says, greyed, when no key was changed.
pub const KEYS_ARE_DEFAULTS: cad_words::Msg = words::EVERY_KEY_IS_ITS_DEFAULT;

/// The left pane's width: least, default, most (pixels).
pub const LEFT_PANE: (f32, f32, f32) = (200.0, 272.0, 560.0);
/// Settings' own size: 1120 × 800, and the least it may be dragged to.
pub const SETTINGS_SIZE: (f32, f32) = (1120.0, 800.0);
pub const SETTINGS_MIN: (f32, f32) = (760.0, 520.0);

/// The right pane's width (properties, the PDM's): least, default, most.
pub const RIGHT_PANE: (f32, f32, f32) = (260.0, 312.0, 720.0);

/// An extension's report pane (Flow's reports, beside the PDM's under
/// it): least, default, most (it was fixed at 560).
pub const REPORT_PANE: (f32, f32, f32) = (420.0, 560.0, 900.0);
/// The height of the models over a merge's lists: least, its
/// own, most.
pub const MERGE_MODELS: (f32, f32, f32) = (120.0, 270.0, 1200.0);
/// The height of a material's picture on the Library's page:
/// least, its own, most.
pub const LOOK_PREVIEW: (f32, f32, f32) = (140.0, 260.0, 1200.0);

/// The PDM tab's middle island, a folder's contents:
/// least, default, most.
pub const PDM_LIST: (f32, f32, f32) = (340.0, 640.0, 1600.0);

/// A floating tool panel, by what floats it: each its own
/// width, kept in Settings and set by its right edge
/// (`window.tool_panel_width`), as the panes' are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolPanel {
    /// A part's feature tool, and the Mate's and Insert's in an assembly
    /// (`feature_overlay`).
    Part,
    /// Measure, Mass Properties, Section View (`evaluate_panels`).
    Evaluate,
    /// An extension's selected node's settings (`extension_views`).
    Extension,
    /// A drawing's tool or selection (`drawing_panels`).
    Drawing,
}

impl ToolPanel {
    pub const ALL: [ToolPanel; 4] = [
        ToolPanel::Part,
        ToolPanel::Evaluate,
        ToolPanel::Extension,
        ToolPanel::Drawing,
    ];

    /// Its name in `window.tool_panel_width`'s args.
    pub fn id(self) -> &'static str {
        match self {
            ToolPanel::Part => "part",
            ToolPanel::Evaluate => "evaluate",
            ToolPanel::Extension => "extension",
            ToolPanel::Drawing => "drawing",
        }
    }

    pub fn parse(id: &str) -> Option<ToolPanel> {
        ToolPanel::ALL.into_iter().find(|p| p.id() == id)
    }

    /// Its width at Regular density: least, default (what each was
    /// fixed at), most.
    pub fn bounds(self) -> (f32, f32, f32) {
        match self {
            ToolPanel::Part => (220.0, 248.0, 560.0),
            ToolPanel::Evaluate => (220.0, 268.0, 560.0),
            ToolPanel::Extension => (240.0, 272.0, 600.0),
            ToolPanel::Drawing => (260.0, 340.0, 680.0),
        }
    }
}

/// The floating tool panels' widths at Regular density, as their edges
/// were dragged (`ToolPanel`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolPanels {
    pub part: f32,
    pub evaluate: f32,
    pub extension: f32,
    pub drawing: f32,
}

impl Default for ToolPanels {
    fn default() -> Self {
        ToolPanels {
            part: ToolPanel::Part.bounds().1,
            evaluate: ToolPanel::Evaluate.bounds().1,
            extension: ToolPanel::Extension.bounds().1,
            drawing: ToolPanel::Drawing.bounds().1,
        }
    }
}

impl ToolPanels {
    pub fn get(&self, panel: ToolPanel) -> f32 {
        match panel {
            ToolPanel::Part => self.part,
            ToolPanel::Evaluate => self.evaluate,
            ToolPanel::Extension => self.extension,
            ToolPanel::Drawing => self.drawing,
        }
    }

    /// Sets it, within its bounds.
    pub fn set(&mut self, panel: ToolPanel, width: f32) {
        let (lo, _, hi) = panel.bounds();
        let w = width.clamp(lo, hi);
        match panel {
            ToolPanel::Part => self.part = w,
            ToolPanel::Evaluate => self.evaluate = w,
            ToolPanel::Extension => self.extension = w,
            ToolPanel::Drawing => self.drawing = w,
        }
    }
}

/// Zoom per wheel click, percent: least, default (half what drawings
/// zoomed before), most.
pub const ZOOM_STEP: (f64, f64, f64) = (1.0, 7.0, 50.0);

/// [`Settings::language`] where the app shows the computer's own.
pub const SYSTEM_LANGUAGE: &str = "system";

/// What Settings decides, saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub standard: Standard,
    pub projection: Projection,
    /// The units new drawings' dimensions are in (Settings › Drawings,
    /// Get Started): any of the five; saved before as `inches`, read by
    /// [`Settings::load_from`].
    pub units: cad_core::units::LengthUnit,
    pub paper: Paper,
    /// The way up New Drawing picked last ("landscape", "portrait").
    pub orientation: String,
    /// The sheet template New Drawing used last, by key:
    /// listed first and chosen next time.
    pub last_template: String,
    pub first_views: String,
    /// The decimals new drawings' dimensions show. Saved
    /// as `drawing_precision`: a `precision` saved before never reached a
    /// dimension (the standard's style fixed one decimal), so it is not
    /// read and the units' usual applies ([`Settings::from_json`]).
    #[serde(rename = "drawing_precision")]
    pub precision: u8,
    /// Dimension text for new drawings, by kind (`{{dim}}` is the value);
    /// each drawing keeps its own copy (Drawing Properties).
    pub linear_text: String,
    pub angle_text: String,
    pub radius_text: String,
    pub diameter_text: String,
    /// How much one wheel click zooms, percent (drawings and parts).
    pub zoom_step: f64,
    /// Wheel down zooms in.
    pub invert_zoom: bool,
    /// How the mouse and a trackpad move the 3D view: the buttons that
    /// orbit, pan, zoom and roll, the orbit's style and pivot
    /// (`navigation`, Settings › General › Camera).
    pub navigation: crate::navigation::Navigation,
    pub live_update: bool,
    /// Programs on this computer may drive the app: its
    /// command line, scripts, the agents in its Terminal.
    pub scripting: bool,
    pub snap_views: bool,
    /// What a sketch snaps to, the dock's switches as last left
    /// (they were on again at every launch).
    pub sketch_snaps: crate::sketch_edit::Snaps,
    /// How thick sketches' curves are, how big their points, and how near a point
    /// picks over a curve beside it (Appearance › Sketch).
    pub sketch_look: crate::sketch_edit::SketchLook,
    /// The tool each group of the sketch's tool dock shows, by group: the
    /// one used last (`sketch_docks::GROUPS`). A group not
    /// here shows its first.
    pub sketch_tools: std::collections::BTreeMap<String, String>,
    /// A drawing view shows lines worked out from the part's mesh until
    /// the engine's exact ones come.
    pub quick_views: bool,
    pub theme: String,
    /// Corner radius: "square", "tight" or "relaxed" (`kit::Corners`).
    pub corners: String,
    /// Icon sizes and room round them, panel gaps too: "compact",
    /// "regular" or "comfortable" (`kit::Density`).
    pub density: String,
    /// Tools' icons each in its family's colour from the theme, else one
    /// colour as the text (`icon_look::IconStyle`).
    pub coloured_icons: bool,
    /// How large icons are in their boxes: "small", "standard" or
    /// "large" (`icon_look::IconSize`).
    pub icon_size: String,
    /// How finely the view works out shadows and ambient occlusion, each
    /// "low", "medium" or "high" (`effects::Quality`): the
    /// computer's, not the part's, so Settings keeps them.
    pub shadow_quality: String,
    pub occlusion_quality: String,
    /// How finely the view meshes parts (Appearance › 3D view's Mesh
    /// quality): this computer's, as the shadows' are.
    pub view_mesh: crate::mesh_quality::MeshQuality,
    /// How finely drawings draw their curves (Drawings' Curve quality).
    pub drawing_curves: crate::mesh_quality::CurveQuality,
    /// The model's edges in the 3D view: "theme", "dark" or "light", dark
    /// or light whatever the theme (`cad_theme::EdgeTone`); sketches
    /// keep the theme's colours. Dark unless chosen.
    pub edge_colour: String,
    /// Sketches in colours of the user's own, whatever the theme: on, each of `sketch_colours` replaces the theme's.
    pub custom_sketch_colours: bool,
    /// Each sketch colour set, `#rrggbb` by its `SketchColour::id`; one
    /// not here is the theme's. Turning the colours on fills them from the
    /// theme showing, so a theme chosen after changes none of them.
    pub sketch_colours: std::collections::BTreeMap<String, String>,
    /// The view refined while it is still (a trial):
    /// its edges and silhouettes smoothed over a few frames once it stops.
    pub refine_still: bool,
    pub formats_dir: String,
    pub templates_dir: String,
    pub styles_dir: String,
    /// Where the material library is, `library.json`.
    pub materials_dir: String,
    pub keep_next_to_part: bool,
    pub autosave: bool,
    /// Newer versions of the app are looked for and downloaded (About).
    pub check_updates: bool,
    /// One downloaded is installed as the app next starts, without asking.
    pub install_updates: bool,
    /// How much goes in the app's log (General › Diagnostics): errors only unless asked for more.
    pub log_level: crate::logging::Level,
    /// The language the app shows (General › Language): a
    /// language's code, or [`SYSTEM_LANGUAGE`].
    pub language: String,
    /// The key preset the user started from.
    pub keys: String,
    /// An older app's key bindings, (context, chord, command), each
    /// the command's one key there: read into `command_keys` (`tidy`) and
    /// never written again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<(String, String, String)>,
    /// The commands whose keys the user changed, each with all its keys in
    /// its context, over the defaults (a key changed or
    /// added keeps the command's others).
    pub command_keys: Vec<CommandKeys>,
    /// Get Started has been answered.
    pub started: bool,
    /// The left pane's width in pixels, parts and drawings alike.
    pub left_pane: f32,
    /// Settings' size, dragged by its edges (`window.settings_size`).
    pub settings_size: (f32, f32),
    /// The right pane's width in pixels at Regular density (scaled by
    /// Density as the pane always was): the properties pane and
    /// the PDM's (This Part, Browse, a review's compare) alike.
    pub right_pane: f32,
    /// An extension's report pane's width at Regular density, as the right
    /// pane's.
    pub report_pane: f32,
    /// The models' over a merge's lists.
    pub merge_models: f32,
    /// A material's picture's on the Library's page.
    pub look_preview: f32,
    /// Only what either branch changed is listed in a merge.
    pub merge_only_changes: bool,
    /// The PDM tab's middle island's width: the item picked shows in
    /// what is left.
    pub pdm_list: f32,
    /// The floating tool panels' widths.
    pub tool_panels: ToolPanels,
    /// Files opened or saved lately, most recent first (`files`).
    pub recent: Vec<crate::files::RecentFile>,
    /// The user's layouts of the docks and which one shows (`docks`): the app's is code, never written here.
    pub layouts: crate::docks::Layouts,
    /// A group's panels in one island, lines between, instead of an island
    /// each (the other kept to try).
    pub one_island: bool,
    /// A click or double-click on the model scrolls the Features tree to
    /// the feature behind it, in the tree's middle (VS
    /// Code's Auto Reveal): on until turned off in the Features panel's ⋯.
    pub tree_follows_view: bool,
    /// The command bar's button sizes the user picked, by tab and command
    /// (`bar_layout`); a tab not here is as the app lays it
    /// out.
    pub command_bar: crate::bar_layout::Sizes,
    /// The Commands list's height while customising the command bar, its lower edge dragged.
    pub command_bar_list: f32,
    /// The PDM: off by default.
    pub pdm: PdmSettings,
    /// What the user told each extension (its manifest's `settings`: a
    /// program it drives, picked with Browse… on its own page), by
    /// extension id and setting id; passed to it when it starts. A setting not here, or empty, is not passed.
    pub extensions: std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
}

/// A command's keys in one keymap context as the user set them: all of
/// them, the defaults it keeps among them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandKeys {
    /// The keymap context (`""`: everywhere).
    pub context: String,
    pub command: String,
    pub keys: Vec<String>,
}

/// Settings › the PDM. The device's token is not here
/// (`pdm_keychain`): Settings get sent round.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PdmSettings {
    pub enabled: bool,
    /// The server's address as typed: `pdm.example:7341` or with
    /// `http://`.
    pub server: String,
    /// The store's folder as this computer sees it (a NAS share's mount).
    pub store: String,
    /// Where this computer keeps its copies of versions.
    pub cache: String,
    /// The cache's limit, in GB.
    pub cache_limit_gb: u32,
    /// A release's outputs go on being made and uploaded after the app
    /// quits.
    pub background_outputs: bool,
    /// The email last signed in with.
    pub email: String,
    /// Who this computer was signed in as when it last heard the server:
    /// away from it, the cache still opens (`crate::pdm_link::Config::me`).
    pub me: Option<pdm_protocol::Me>,
    /// Every device this computer was signed in as, the latest last: a
    /// lock last taken or committed from one of them is held here, signing
    /// out and in again making a new device (a lock is the person's; `AppState::pdm_this_computer`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<pdm_protocol::DeviceId>,
    /// Items opened lately, most recent first (the PDM tab's Recent).
    pub recent: Vec<pdm_protocol::ItemId>,
    /// When each was opened, in ms since the epoch: the start page's Recent
    /// puts them among the files by it (none for those opened before).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub recent_at: std::collections::BTreeMap<pdm_protocol::ItemId, i64>,
    /// The versions opened of each, the latest first: Recent's pills
    /// (`pdm_recent`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub opened: std::collections::BTreeMap<pdm_protocol::ItemId, Vec<crate::pdm_recent::Opened>>,
    /// The folder of the server Set Up on This Computer made, if any
    /// (`pdm_here`): its compose and settings.
    pub local: String,
    /// Its address (`127.0.0.1:<port>`): it is the
    /// server in use only when that is this address, not any other server
    /// on this computer. Empty in settings from before it was kept.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub local_address: String,
    /// The container engine it runs in, as people call it ("Docker
    /// Desktop"): the Server page's Runs in.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub local_engine: String,
    /// The store of the server in use, kept past a sign-out: Disconnect…
    /// signed out finds this server's downloaded files by it (who signed
    /// in is forgotten then).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_id: Option<pdm_protocol::StoreId>,
    /// The address whose sign-in this app saved in the keychain and has not
    /// removed itself: the keychain not giving it back then is a sign-in
    /// lost, said (`pdm_trouble`), never a quiet sign-out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in_at: Option<String>,
    /// Where Save puts a release's files, a
    /// folder for each item and revision in it.
    pub downloads: String,
    /// Set Up in the Cloud not finished: what it chose and made, so the
    /// next Set Up… carries on with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloud_resume: Option<CloudResume>,
    /// The servers Set Up in the Cloud made from this computer, until they are
    /// deleted: what of each is in the account, for Delete Server….
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cloud_servers: Vec<CloudServer>,
}

/// A server set up in the cloud. Ids alone, as [`CloudResume`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloudServer {
    pub address: String,
    pub org: String,
    /// The region's slug (`fra1`).
    pub region: String,
    pub domain: String,
    /// The keychain has a token to delete it with.
    pub delete_later: bool,
    pub made: pdm_cloud::Made,
}

/// A cloud build not finished. Ids alone: the token, the setup code, the
/// database's connection string and the bucket key's secret are never
/// here (the token and setup code are in the keychain).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloudResume {
    /// The region's slug (`fra1`).
    pub region: String,
    /// The domain; empty, the IP address alone.
    pub domain: String,
    /// The user adds its DNS record.
    pub own_dns: bool,
    pub spaces: bool,
    pub managed_database: bool,
    /// The token may delete what is made too, and is in the keychain for it.
    pub delete_later: bool,
    pub org: String,
    pub name: String,
    pub email: String,
    pub project: String,
    pub made: pdm_cloud::Made,
}

/// Where a server on this computer listens (Set Up on This Computer's,
/// `pdm-dev`'s): the address Settings starts with.
pub const DEFAULT_PDM_SERVER: &str = "127.0.0.1:7341";

impl Default for PdmSettings {
    fn default() -> Self {
        PdmSettings {
            enabled: false,
            server: DEFAULT_PDM_SERVER.into(),
            store: String::new(),
            cache: default_cache().display().to_string(),
            cache_limit_gb: 50,
            background_outputs: true,
            email: String::new(),
            me: None,
            devices: Vec::new(),
            recent: Vec::new(),
            recent_at: Default::default(),
            opened: Default::default(),
            local: String::new(),
            local_address: String::new(),
            local_engine: String::new(),
            store_id: None,
            signed_in_at: None,
            downloads: default_downloads().display().to_string(),
            cloud_resume: None,
            cloud_servers: Vec::new(),
        }
    }
}

/// `~/Downloads/Pdm`: where a person looks for what they saved, and
/// not the cache (`~/Library/Caches`, hidden, and the system's to clear).
pub fn default_downloads() -> PathBuf {
    std::env::home_dir()
        .unwrap_or_default()
        .join("Downloads")
        .join(pdm!())
}

/// A folder of Windows' own by its environment variable (`APPDATA`,
/// `LOCALAPPDATA`), else under the home folder where it usually is. The
/// folders under the home are Windows' own names, the same in every language
/// the app shows, never the catalogue's words.
#[cfg(windows)]
fn windows_dir(var: &str, under_home: &[&str]) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let mut home = std::env::home_dir()?;
            home.extend(under_home);
            Some(home)
        })
}

/// `~/Library/Application Support/Volastra/Imbrex` (macOS; the products'
/// names, cad-brand), `%LOCALAPPDATA%\Volastra\Imbrex` on Windows
/// (this computer's, never roaming: a working copy is this computer's),
/// the XDG data folder elsewhere
/// (`volastra/imbrex`): the PDM's files on this computer hold the
/// working copies of locked items, work not committed among them, so they
/// live with the app's data, never in a cache folder the system empties
/// when short of space and backups skip.
pub fn default_cache() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    #[cfg(windows)]
    if let Some(local) = windows_dir("LOCALAPPDATA", &["AppData", "Local"]) {
        return local.join(APP).join(PDM);
    }
    if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join(APP)
            .join(PDM)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("share"))
            .join(cad_brand::APP_ID)
            .join(cad_brand::PDM_ID)
    }
}

/// Where the engine keeps the results an open had to build again, for the
/// next open of the same save: the system's cache folder,
/// which may be emptied at any time, everything in it built again then
/// (`~/Library/Caches` on macOS, the XDG cache folder elsewhere, the local
/// application data on Windows).
pub fn results_cache_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        windows_dir("LOCALAPPDATA", &["AppData", "Local"])
            .map(|d| d.join(APP).join("Cache").join("Results"))
    }
    #[cfg(not(windows))]
    {
        let home = std::env::home_dir()?;
        if cfg!(target_os = "macos") {
            Some(
                home.join("Library")
                    .join("Caches")
                    .join(APP)
                    .join("Results"),
            )
        } else {
            Some(
                std::env::var_os("XDG_CACHE_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".cache"))
                    .join(cad_brand::APP_ID)
                    .join("results"),
            )
        }
    }
}

/// Where [`default_cache`] was in earlier versions (`~/Library/Caches`, the
/// XDG cache folder): a cache Settings still has there is moved at launch.
/// Under the older names, as it was then, each with a capital but on Linux.
/// Windows had none: a folder never made, so nothing moves.
pub fn former_cache() -> PathBuf {
    use cad_brand::older;
    let titled = |s: &str| format!("{}{}", s[..1].to_uppercase(), &s[1..]);
    let home = std::env::home_dir().unwrap_or_default();
    #[cfg(windows)]
    if let Some(local) = windows_dir("LOCALAPPDATA", &["AppData", "Local"]) {
        return local.join(titled(older::CAD)).join(titled(older::PDM));
    }
    if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Caches")
            .join(titled(older::CAD))
            .join(titled(older::PDM))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"))
            .join(older::CAD)
            .join(older::PDM)
    }
}

impl Default for Settings {
    fn default() -> Self {
        let support = support_dir().unwrap_or_default();
        let d = |sub: &str| support.join(sub).display().to_string();
        Settings {
            standard: Standard::Iso,
            projection: Projection::First,
            units: cad_core::units::LengthUnit::Mm,
            paper: Paper::A3,
            orientation: "landscape".into(),
            last_template: String::new(),
            first_views: "standard3".into(),
            precision: 1,
            linear_text: "{{dim}}".into(),
            angle_text: "{{dim}}°".into(),
            radius_text: "R{{dim}}".into(),
            diameter_text: "Ø{{dim}}".into(),
            zoom_step: ZOOM_STEP.1,
            invert_zoom: false,
            navigation: Default::default(),
            live_update: true,
            scripting: true,
            snap_views: true,
            sketch_snaps: Default::default(),
            sketch_look: Default::default(),
            sketch_tools: Default::default(),
            quick_views: true,
            theme: cad_theme::builtin::DEFAULT.into(),
            corners: "relaxed".into(),
            density: "regular".into(),
            coloured_icons: true,
            icon_size: "standard".into(),
            shadow_quality: Quality::default().id().into(),
            occlusion_quality: Quality::default().id().into(),
            view_mesh: Default::default(),
            drawing_curves: Default::default(),
            refine_still: false,
            edge_colour: EDGE_COLOUR.id().into(),
            custom_sketch_colours: false,
            sketch_colours: Default::default(),
            formats_dir: d("formats"),
            templates_dir: d("templates"),
            styles_dir: d("styles"),
            materials_dir: d("materials"),
            keep_next_to_part: true,
            autosave: true,
            check_updates: true,
            install_updates: false,
            log_level: crate::logging::Level::Error,
            language: SYSTEM_LANGUAGE.into(),
            keys: "cad".into(),
            bindings: Vec::new(),
            command_keys: Vec::new(),
            started: false,
            left_pane: LEFT_PANE.1,
            settings_size: SETTINGS_SIZE,
            right_pane: RIGHT_PANE.1,
            report_pane: REPORT_PANE.1,
            merge_models: MERGE_MODELS.1,
            look_preview: LOOK_PREVIEW.1,
            merge_only_changes: true,
            pdm_list: PDM_LIST.1,
            tool_panels: ToolPanels::default(),
            recent: Vec::new(),
            layouts: Default::default(),
            one_island: false,
            tree_follows_view: true,
            command_bar: Default::default(),
            command_bar_list: crate::app_bar_custom::LIST.1,
            pdm: PdmSettings::default(),
            extensions: Default::default(),
        }
    }
}

/// `~/Library/Application Support/Volastra` (macOS), `%APPDATA%\Volastra` (Windows, roaming as
/// settings do), the XDG config folder's `volastra` elsewhere: the app's name (cad-brand), so a
/// rename starts the settings afresh.
pub fn support_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        windows_dir("APPDATA", &["AppData", "Roaming"]).map(|d| d.join(APP))
    }
    #[cfg(not(windows))]
    {
        let home = std::env::home_dir()?;
        if cfg!(target_os = "macos") {
            Some(home.join("Library").join("Application Support").join(APP))
        } else {
            Some(
                std::env::var_os("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".config"))
                    .join(cad_brand::APP_ID),
            )
        }
    }
}

/// What reading the settings file found (an unreadable
/// one was taken for a first run and written over).
#[derive(Debug)]
pub enum Loaded {
    /// No file: a first run.
    Missing,
    /// Read whole.
    Read(Settings),
    /// Read, but these keys did not (a value of the wrong kind, from a
    /// newer app or a hand edit): they are their defaults. `kept`
    /// is the file without them, keys the app does not know included.
    Partly {
        settings: Settings,
        unread: Vec<String>,
        kept: Value,
    },
    /// Not settings at all (cut short, not JSON): why.
    Unreadable(String),
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        support_dir().map(|d| d.join("settings.json"))
    }

    /// Shadows' and ambient occlusion's qualities, as the renderer takes
    /// them; one not read is Medium.
    pub fn effects_quality(&self) -> cad_render::effects::EffectsQuality {
        let q = |s: &str| Quality::parse(s).unwrap_or_default();
        cad_render::effects::EffectsQuality {
            shadows: q(&self.shadow_quality),
            occlusion: q(&self.occlusion_quality),
        }
    }

    /// The language to show: the one chosen, else the computer's.
    pub fn language(&self) -> cad_words::Language {
        cad_words::Language::from_code(&self.language)
            .filter(|l| !l.is_test())
            .unwrap_or_else(crate::system_language::preferred)
    }

    /// The units new drawings show (Settings › Drawings).
    pub fn units(&self) -> cad_core::units::LengthUnit {
        self.units
    }

    /// The drafting chosen, as Get Started and Settings › Drawings show it.
    pub fn drafting(&self) -> Drafting {
        Drafting::of(self.standard, self.projection)
    }

    /// The settings file at `path`, read key by key ([`Self::from_json`]).
    pub fn load_from(path: &Path) -> Loaded {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing,
            Err(e) => return Loaded::Unreadable(e.to_string()),
        };
        let json: Value = match serde_json::from_str(&text) {
            Ok(json) => from_older(json),
            Err(e) => return Loaded::Unreadable(e.to_string()),
        };
        // one saved before Precision applied (no
        // `drawing_precision`) starts new drawings at its units' usual
        // decimals: an inch drawing's .123
        let before = json.get("drawing_precision").is_none();
        // one saved before the five units (`inches`, millimetres or
        // inches) keeps its inches
        let inches = json.get("units").is_none()
            && json.get("inches").and_then(Value::as_bool) == Some(true);
        let upgraded = |mut s: Settings| {
            if inches {
                s.units = cad_core::units::LengthUnit::In;
            }
            if before {
                s.precision = s.units().precision();
            }
            s
        };
        match Self::from_json(&json) {
            None => Loaded::Unreadable(words::IT_IS_NOT_A_SETTINGS_FILE.text().into()),
            Some((settings, unread, _)) if unread.is_empty() => Loaded::Read(upgraded(settings)),
            Some((settings, unread, kept)) => Loaded::Partly {
                settings: upgraded(settings),
                unread,
                kept,
            },
        }
    }

    /// Settings from a file's JSON, key by key: a key that does not read
    /// takes its default and is named (`pdm.server` inside an
    /// object, whose other keys are kept), so one bad value does not
    /// lose the rest; keys the app does not know are kept in the JSON
    /// returned, for whichever the app does. `None` when it is not an
    /// object.
    pub fn from_json(json: &Value) -> Option<(Settings, Vec<String>, Value)> {
        let Value::Object(map) = json else {
            return None;
        };
        if let Ok(s) = serde_json::from_value::<Settings>(json.clone()) {
            return Some((s, Vec::new(), json.clone()));
        }
        let reads = |m: &serde_json::Map<String, Value>| {
            serde_json::from_value::<Settings>(Value::Object(m.clone())).is_ok()
        };
        let mut good = serde_json::Map::new();
        let mut unread = Vec::new();
        for (k, v) in map {
            let mut trial = good.clone();
            trial.insert(k.clone(), v.clone());
            if reads(&trial) {
                good = trial;
                continue;
            }
            // an object (the PDM's): what of it reads
            let mut kept = false;
            if let Value::Object(inner) = v {
                let mut part = serde_json::Map::new();
                for (ik, iv) in inner {
                    let mut with = part.clone();
                    with.insert(ik.clone(), iv.clone());
                    let mut trial = good.clone();
                    trial.insert(k.clone(), Value::Object(with.clone()));
                    if reads(&trial) {
                        part = with;
                    } else {
                        unread.push(format!("{k}.{ik}"));
                    }
                }
                let mut trial = good.clone();
                trial.insert(k.clone(), Value::Object(part));
                if reads(&trial) {
                    good = trial;
                    kept = true;
                }
            }
            if !kept {
                unread.push(k.clone());
            }
        }
        let kept = Value::Object(good);
        let settings = serde_json::from_value(kept.clone()).ok()?;
        Some((settings, unread, kept))
    }

    /// Brings settings read from a file up to date: an older app's
    /// key bindings become `command_keys`, each the command's one key in
    /// its context as it was; a command's keys in a context are listed
    /// once and the recent files once each (two Cads' saves joined,
    /// [`merge`]), as many as are kept.
    pub fn tidy(&mut self) {
        for (context, chord, command) in std::mem::take(&mut self.bindings) {
            // the key was taken from whatever had it there
            for e in self
                .command_keys
                .iter_mut()
                .filter(|e| e.context == context)
            {
                e.keys.retain(|k| *k != chord);
            }
            match self
                .command_keys
                .iter_mut()
                .find(|e| e.context == context && e.command == command)
            {
                Some(e) => e.keys = vec![chord],
                None => self.command_keys.push(CommandKeys {
                    context,
                    command,
                    keys: vec![chord],
                }),
            }
        }
        let mut seen = std::collections::HashSet::new();
        self.command_keys
            .retain(|e| seen.insert((e.context.clone(), e.command.clone())));
        let mut paths = std::collections::HashSet::new();
        self.recent.retain(|r| paths.insert(r.path.clone()));
        self.recent.truncate(crate::files::RECENT_MAX);
        for list in self.pdm.opened.values_mut() {
            crate::pdm_recent::tidy(list);
        }
        self.layouts.upgrade();
        // a pane widened before there were layouts stays as wide: its
        // sizes go into the app's layout
        if self.layouts.saved.is_empty()
            && self.layouts.cad.is_none()
            && (self.left_pane != LEFT_PANE.1 || self.right_pane != RIGHT_PANE.1)
        {
            let mut l = crate::docks::Layout::cad();
            l.sizes.set(crate::docks::Side::Left, self.left_pane);
            l.sizes.set(crate::docks::Side::Right, self.right_pane);
            self.layouts.cad = Some(l);
        }
        // the panes are as wide as the layout showing says
        let sizes = self.layouts.current().sizes;
        self.left_pane = sizes.left;
        self.right_pane = sizes.right;
    }

    /// Saves these settings (`ours`) to `path` as another copy of the app may
    /// have left it since this one last read or wrote it (`base`): only
    /// what changed here is written over it ([`merge`]), and keys the app
    /// does not know stay. Under a lock beside the file, so two saving
    /// at once take turns, and written whole or not at all
    /// ([`write_atomic`]).
    pub fn save_merged(path: &Path, base: &Settings, ours: &Settings) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("lock"))?;
        lock.lock()?;
        let base = serde_json::to_value(base).map_err(std::io::Error::other)?;
        let ours = serde_json::to_value(ours).map_err(std::io::Error::other)?;
        // a file gone or unreadable since: as this app last knew it
        let disk = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .filter(Value::is_object)
            .map(from_older)
            .unwrap_or_else(|| base.clone());
        let merged = merge(&base, &ours, &disk);
        let text = serde_json::to_string_pretty(&merged).map_err(std::io::Error::other)?;
        // the lock goes with its file handle, once written
        write_atomic(path, &text)
    }

    pub fn first_views(&self) -> FirstViews {
        match self.first_views.as_str() {
            "model_view" => FirstViews::ModelView,
            "empty" => FirstViews::Empty,
            _ => FirstViews::Standard3,
        }
    }
}

/// A settings file's JSON with the older names of keys, commands, panels
/// and presets (`cad_brand::older`) as they are now. Read and merged so
/// alike, or a change to one of the PDM's settings would leave its others
/// under a key no longer read. Text the user typed (an address, a path) is
/// left alone, whatever is in it.
fn from_older(mut json: Value) -> Value {
    use cad_brand::older;
    fn keys(map: &mut serde_json::Map<String, Value>) {
        for (k, now) in map
            .keys()
            .filter_map(|k| Some((k.clone(), older::id(k)?)))
            .collect::<Vec<_>>()
        {
            if let Some(v) = map.remove(&k) {
                // one saved since under the newer name is the newer
                map.entry(now).or_insert(v);
            }
        }
    }
    // the commands' ids are `pdm.commit`, a panel's or a preset's the
    // name alone; a layout's own name is the user's
    fn ids(v: &mut Value) {
        match v {
            Value::String(s) => {
                if let Some(now) = older::id(s) {
                    *s = now;
                }
            }
            Value::Array(all) => all.iter_mut().for_each(ids),
            Value::Object(map) => {
                keys(map);
                for (k, v) in map.iter_mut() {
                    if !["name", "title", "current"].contains(&k.as_str()) {
                        ids(v);
                    }
                }
            }
            _ => {}
        }
    }
    let Value::Object(map) = &mut json else {
        return json;
    };
    keys(map);
    for k in ["keys", "bindings", "command_keys", "command_bar", "layouts"] {
        if let Some(v) = map.get_mut(k) {
            ids(v);
        }
    }
    if let Some(Value::String(key)) = map.get_mut("last_template")
        && let Some(id) = key
            .strip_prefix(older::PDM)
            .and_then(|k| k.strip_prefix(':'))
    {
        *key = format!("pdm:{id}");
    }
    json
}

/// Settings JSON as two Cads leave it: what changed
/// from `base` to `ours` laid over `disk`, which another may have written
/// since. An object merges key by key, a key only `disk` changed staying
/// as it is there; a list keeps what either added and loses what either
/// took out, ours' new entries first (a file opened here leads the
/// recent files); anything else is ours where ours changed it, else
/// disk's. Who is signed in to the PDM goes whole.
pub fn merge(base: &Value, ours: &Value, disk: &Value) -> Value {
    merge_at("", Some(base), Some(ours), Some(disk)).unwrap_or(Value::Null)
}

fn merge_at(
    at: &str,
    base: Option<&Value>,
    ours: Option<&Value>,
    disk: Option<&Value>,
) -> Option<Value> {
    if ours == base {
        return disk.cloned();
    }
    match (base, ours, disk) {
        (Some(Value::Object(b)), Some(Value::Object(o)), Some(Value::Object(d)))
            if at != "pdm.me" =>
        {
            let mut out = serde_json::Map::new();
            for k in d.keys().chain(o.keys().filter(|k| !d.contains_key(*k))) {
                let path = if at.is_empty() {
                    k.clone()
                } else {
                    format!("{at}.{k}")
                };
                if let Some(v) = merge_at(&path, b.get(k), o.get(k), d.get(k)) {
                    out.insert(k.clone(), v);
                }
            }
            Some(Value::Object(out))
        }
        (Some(Value::Array(b)), Some(Value::Array(o)), Some(Value::Array(d))) => {
            let ours_new = o.iter().filter(|x| !b.contains(x));
            let theirs_new = d.iter().filter(|x| !b.contains(x) && !o.contains(x));
            let kept = o.iter().filter(|x| b.contains(x) && d.contains(x));
            Some(Value::Array(
                ours_new.chain(theirs_new).chain(kept).cloned().collect(),
            ))
        }
        _ => ours.cloned(),
    }
}

/// Writes `text` to `path` whole or not at all: into a file beside it,
/// then renamed over it, so a crash, a full disk or a second copy of the app
/// never leaves half a file.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Puts the file at `path` aside as `<name>.bad` (`.bad.2`, … when one is
/// there already) where nothing writes over it: moved, or copied when
/// `copy` (what of it reads stays in use). Where it went.
pub fn keep_aside(path: &Path, copy: bool) -> std::io::Result<PathBuf> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let aside = (1..1000)
        .map(|i| match i {
            1 => path.with_file_name(format!("{name}.bad")),
            i => path.with_file_name(format!("{name}.bad.{i}")),
        })
        .find(|p| !p.exists())
        .ok_or_else(|| std::io::Error::other(words::NO_FREE_NAME_BESIDE_IT.text()))?;
    if copy {
        std::fs::copy(path, &aside)?;
    } else {
        std::fs::rename(path, &aside)?;
    }
    Ok(aside)
}

/// The material library's file in a folder.
pub fn library_path(dir: &str) -> PathBuf {
    PathBuf::from(dir).join("library.json")
}

/// The material library in `dir`, if there is one there, brought up to
/// date: a file from before categories takes them, and built-ins added
/// since join it (`Library::upgrade`). It is written in the
/// new format at its next edit.
pub fn load_library(dir: &str) -> Option<cad_core::materials::Library> {
    let text = std::fs::read_to_string(library_path(dir)).ok()?;
    let mut lib: cad_core::materials::Library = serde_json::from_str(&text).ok()?;
    lib.upgrade();
    Some(lib)
}

pub fn save_library(dir: &str, lib: &cad_core::materials::Library) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_string_pretty(lib).map_err(std::io::Error::other)?;
    write_atomic(&library_path(dir), &text)
}

/// The Settings sections (General, Hotkeys, Appearance, File Locations,
/// About), with Drawings for the defaults new drawings take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Drawings,
    Keymap,
    Appearance,
    Files,
    /// The PDM, between Files and About.
    Pdm,
    /// An extension's own page, named as it is (Settings › Flow), when its
    /// manifest has settings: the extension's index among the host's. Between the PDM and About.
    Extension(usize),
    About,
}

impl Page {
    pub const ALL: [Page; 7] = [
        Page::General,
        Page::Drawings,
        Page::Keymap,
        Page::Appearance,
        Page::Files,
        Page::Pdm,
        Page::About,
    ];

    /// The page's id: what `window.settings {"page": …}` and a saved
    /// session name it by, the code name for the PDM's.
    pub fn name(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Drawings => "Drawings",
            Page::Keymap => "Keymap",
            Page::Appearance => "Appearance",
            Page::Files => "Files",
            Page::Pdm => "PDM",
            Page::Extension(_) => "Extension",
            Page::About => "About",
        }
    }

    /// The page's title where it is listed: the PDM's in the PDM's name
    /// (`cad_brand`).
    pub fn title(self) -> &'static str {
        match self {
            Page::General => words::GENERAL.text(),
            Page::Drawings => words::DRAWINGS.text(),
            Page::Keymap => words::KEYMAP.text(),
            Page::Appearance => words::APPEARANCE.text(),
            Page::Files => words::FILES.text(),
            Page::Pdm => cad_brand::PDM,
            Page::Extension(_) => words::EXTENSION.text(),
            Page::About => words::ABOUT.text(),
        }
    }

    fn from(s: &str) -> Page {
        Page::ALL
            .into_iter()
            .find(|p| p.name().eq_ignore_ascii_case(s) || p.title().eq_ignore_ascii_case(s))
            .unwrap_or_default()
    }
}

/// The keymap contexts the Keymap page filters by.
pub const KEY_CONTEXTS: [(cad_words::Msg, Option<&str>); 6] = [
    (words::ALL, None),
    (words::PART, Some("model")),
    (words::SKETCH, Some("sketch")),
    (words::DRAWING, Some("drawing")),
    (words::ASSEMBLY, Some("assembly")),
    (words::EXTENSION, Some("extension")),
];

/// The open Settings page's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsView {
    /// Held for Get Started's Imbrex fields (its server, account and Set
    /// Up): their typing, Tab and Enter as Settings' own, the page not
    /// drawn. Opening Settings shows it.
    pub embedded: bool,
    pub page: Page,
    /// The Keymap page's context filter (index into `KEY_CONTEXTS`).
    pub key_context: usize,
    /// A command waiting for a key: the one it replaces, or a new one.
    pub capture: Option<KeyCapture>,
    /// A camera gesture waited for in its box (General › Camera).
    pub camera_capture: Option<CameraCapture>,
    /// Reset All asked: the question shows in its place.
    pub confirm_reset: bool,
    /// A key that clashes: the chord, where and with what
    /// (`Keymap::clash`).
    pub clash: Option<(String, cad_commands::Clash)>,
    /// The field being typed: its setting and text.
    pub field: Option<SettingsField>,
    /// The Keymap search, and whether it has the keys.
    pub search: crate::text_field::TextField,
    pub searching: bool,
    /// Where the typed field and the search are on screen (window
    /// pixels), so a press inside them does not confirm them.
    pub edit_boxes: std::rc::Rc<std::cell::RefCell<Vec<[f32; 4]>>>,
    /// The page's fields as drawn, for Tab (`tab_order`).
    pub tab_order: crate::tab_order::TabOrder<String>,
}

/// A key being waited for on the Keymap page.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyCapture {
    pub command: String,
    /// The keymap context its keys live in (`None`: everywhere).
    pub context: Option<String>,
    /// The key the one pressed replaces; `None` adds it, the command's
    /// other keys kept either way.
    pub replacing: Option<String>,
}

/// A camera gesture being waited for (General › Camera): the action it
/// is for, which of its gestures it replaces (none adds one), and what
/// its box has seen of the buttons so far.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraCapture {
    pub action: crate::navigation::Action,
    pub replacing: Option<usize>,
    pub seen: crate::navigation::Capture,
}

/// What a plain left drag in the camera's box is refused with: it selects.
pub const LEFT_SELECTS: cad_words::Msg = words::A_LEFT_DRAG_SELECTS_HOLD_A;

/// A setting being typed (a dimension text, the zoom step).
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsField {
    pub key: String,
    pub buf: crate::text_field::TextField,
    /// The highlighted `{{` suggestion.
    pub suggestion: usize,
}

impl SettingsField {
    pub fn is_number(&self) -> bool {
        is_number_key(&self.key)
    }
}

/// A setting typed as a number: the zoom step, the qualities' numbers, and the sketch's look.
/// Get Started's pages, in order: how the app looks and the mouse and keys work, the drafting
/// standards, where work is kept, and Imbrex's connection while it is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GetStartedStep {
    #[default]
    Look,
    Standards,
    Storage,
    Imbrex,
}

impl GetStartedStep {
    pub const ALL: [GetStartedStep; 4] = [
        GetStartedStep::Look,
        GetStartedStep::Standards,
        GetStartedStep::Storage,
        GetStartedStep::Imbrex,
    ];

    pub fn id(self) -> &'static str {
        match self {
            GetStartedStep::Look => "look",
            GetStartedStep::Standards => "standards",
            GetStartedStep::Storage => "storage",
            GetStartedStep::Imbrex => "imbrex",
        }
    }

    /// As the steps along the top name it.
    pub fn name(self) -> &'static str {
        match self {
            GetStartedStep::Look => words::LOOK_AND_FEEL.text(),
            GetStartedStep::Standards => words::STANDARDS.text(),
            GetStartedStep::Storage => words::STORAGE.text(),
            GetStartedStep::Imbrex => cad_brand::PDM,
        }
    }

    pub fn parse(id: &str) -> Option<GetStartedStep> {
        GetStartedStep::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// A drafting as Get Started and Settings › Drawings offer it: ISO, ANSI,
/// or AS 1100 (Australia's and New Zealand's; Japan's JIS B 0001 draws
/// alike), ISO's rules, sheets and millimetres with third angle. A set of defaults over `Standard`, read back
/// from what is set, so drawings need nothing new: ISO with third angle
/// is AS 1100's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drafting {
    Iso,
    Ansi,
    As1100,
}

impl Drafting {
    pub const ALL: [Drafting; 3] = [Drafting::Iso, Drafting::Ansi, Drafting::As1100];

    pub fn id(self) -> &'static str {
        match self {
            Drafting::Iso => "iso",
            Drafting::Ansi => "ansi",
            Drafting::As1100 => "as1100",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Drafting::Iso => words::ISO.text(),
            Drafting::Ansi => words::ANSI.text(),
            Drafting::As1100 => words::AS_1100.text(),
        }
    }

    pub fn parse(id: &str) -> Option<Drafting> {
        Drafting::ALL.into_iter().find(|d| d.id() == id)
    }

    pub fn of(standard: Standard, projection: Projection) -> Drafting {
        match (standard, projection) {
            (Standard::Ansi, _) => Drafting::Ansi,
            (Standard::Iso, Projection::Third) => Drafting::As1100,
            (Standard::Iso, Projection::First) => Drafting::Iso,
        }
    }

    pub fn standard(self) -> Standard {
        match self {
            Drafting::Ansi => Standard::Ansi,
            Drafting::Iso | Drafting::As1100 => Standard::Iso,
        }
    }

    pub fn projection(self) -> Projection {
        match self {
            Drafting::Iso => Projection::First,
            Drafting::Ansi | Drafting::As1100 => Projection::Third,
        }
    }

    pub fn units(self) -> cad_core::units::LengthUnit {
        match self {
            Drafting::Ansi => cad_core::units::LengthUnit::In,
            Drafting::Iso | Drafting::As1100 => cad_core::units::LengthUnit::Mm,
        }
    }
}

/// The sheets a standard's drawings start on, smallest first.
pub fn papers_of(standard: Standard) -> Vec<Paper> {
    match standard {
        Standard::Iso => vec![Paper::A4, Paper::A3, Paper::A2, Paper::A1, Paper::A0],
        Standard::Ansi => vec![
            Paper::Letter,
            Paper::Tabloid,
            Paper::AnsiC,
            Paper::AnsiD,
            Paper::AnsiE,
        ],
    }
}

/// A sheet's size as its standard says it, landscape: "420 × 297 mm",
/// "17 × 11 in".
pub fn paper_size(p: Paper) -> String {
    use cad_core::units::{LengthUnit, Quantity, Units};
    let [w, h] = p.landscape();
    // ISO's in millimetres, ANSI's in inches, as each standard sizes them
    let u = if p.is_iso() || p == Paper::Custom {
        crate::drawing_edit::PAPER
    } else {
        Units::of(LengthUnit::In)
    };
    format!(
        "{} × {}",
        u.number(w, Quantity::Length),
        u.show(h, Quantity::Length)
    )
}

/// Where a menu asked for opens: `{"at": [x, y]}` in window pixels.
pub(crate) fn menu_at(args: &Value) -> (f32, f32) {
    args.get("at")
        .and_then(Value::as_array)
        .map(|a| {
            let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            (n(0), n(1))
        })
        .unwrap_or((0.0, 0.0))
}

pub fn is_number_key(key: &str) -> bool {
    key == "zoom_step" || quality_number(key).is_some() || sketch_number(key).is_some()
}

/// Appearance › Sketch's numbers (`sketch_look.<n>`): what each is called where it is said wrong,
/// its least and most, and how far ↑ ↓ and the spinner step it.
fn sketch_number(key: &str) -> Option<(&'static str, (f64, f64), f64)> {
    use crate::sketch_edit::SketchLook;
    match key {
        "sketch_look.line" => Some((words::THE_LINE_WIDTH.text(), SketchLook::LINE, 0.5)),
        "sketch_look.point" => Some((words::THE_POINT_SIZE.text(), SketchLook::POINT, 0.5)),
        "sketch_look.point_reach" => Some((
            words::THE_PICK_DISTANCE.text(),
            SketchLook::POINT_REACH,
            1.0,
        )),
        _ => None,
    }
}

/// A sketch look's number by its key.
fn sketch_value(look: &crate::sketch_edit::SketchLook, key: &str) -> f64 {
    match key {
        "sketch_look.line" => look.line,
        "sketch_look.point" => look.point,
        _ => look.point_reach,
    }
}

/// `n` stepped by `by` steps of `key`'s, within its least and most, kept to
/// its step (the zoom step's, a sketch look's, a quality's number's as its
/// spinner steps it: ↑ ↓ in its field held it to the zoom step's 1 to 50).
fn number_stepped(key: &str, n: f64, by: f64) -> f64 {
    if let Some((_, which)) = quality_number(key) {
        return crate::mesh_quality::stepped(which, n, by > 0.0);
    }
    match sketch_number(key) {
        Some((_, (lo, hi), step)) => (((n + by * step) / step).round() * step).clamp(lo, hi),
        None => (n + by).clamp(ZOOM_STEP.0, ZOOM_STEP.2).round(),
    }
}

/// A quality's number setting, `view_mesh.<n>` or `drawing_curves.<n>`:
/// (whether it is the view's, which number).
fn quality_number(key: &str) -> Option<(bool, &str)> {
    let (whole, which) = key.split_once('.')?;
    match (whole, which) {
        ("view_mesh", "deviation" | "angle" | "per_size") => Some((true, which)),
        ("drawing_curves", "deviation" | "per_size") => Some((false, which)),
        _ => None,
    }
}

/// What a quality's number is called where it is said wrong.
fn quality_label(key: &str) -> &'static str {
    match quality_number(key) {
        Some((_, "angle")) => words::THE_ANGLE.text(),
        Some((_, "per_size")) => words::THE_SIZE_RATIO.text(),
        _ => words::THE_DEVIATION.text(),
    }
}

/// Where a command's keys live: its context, by when it applies; the
/// default keymap's answer too (`When::key_context`).
pub fn context_of(spec: &cad_commands::CommandSpec) -> Option<&'static str> {
    spec.when.key_context()
}

/// A keymap context as Settings names it.
pub fn context_label(context: Option<&str>) -> String {
    use cad_commands::DrawingTool;
    match context {
        None => words::EVERYWHERE.text().into(),
        Some("model") => words::PART.text().into(),
        Some(cad_commands::FREE_MODEL) => words::FREEFORM.text().into(),
        // a running feature tool's options, OK and Cancel
        Some(
            cad_commands::FEATURE_TOOL | cad_commands::TRANSFORM_TOOL | cad_commands::FREE_TOOL,
        ) => words::FEATURE_TOOL.text().into(),
        Some("sketch") => words::SKETCH.text().into(),
        Some("drawing") => words::DRAWING.text().into(),
        Some("assembly") => words::ASSEMBLY.text().into(),
        Some("assembly.mate") => words::MATE.text().into(),
        Some(cad_commands::ALGO_MODEL | cad_commands::ALGO_RUNNING) => {
            words::ALGORITHMIC_PART.text().into()
        }
        Some(cad_commands::LOOK_SELECTED) => words::MATERIALS_AND_FINISHES.text().into(),
        Some("extension") => words::EXTENSION.text().into(),
        Some(c) => match DrawingTool::ALL.iter().find(|t| t.context() == c) {
            Some(DrawingTool::Dimension) => words::AUTOMODE_DIMENSION.text().into(),
            Some(DrawingTool::Section) => words::SECTION_VIEW.text().into(),
            Some(DrawingTool::Projected) => words::PROJECTED_VIEW.text().into(),
            Some(DrawingTool::ModelView) => words::MODEL_VIEW.text().into(),
            Some(DrawingTool::Note) => words::NOTE.text().into(),
            Some(DrawingTool::Reattach) => words::RE_ATTACH.text().into(),
            None => c.to_owned(),
        },
    }
}

/// Where a command's key works, as its row says: its context, or for a
/// global key what holds it (a sketch tool's is a part's and a drawing's).
pub fn where_label(spec: &cad_commands::CommandSpec) -> String {
    match (context_of(spec), spec.when) {
        (None, cad_commands::When::SketchTool | cad_commands::When::CurveTool) => {
            words::PART_AND_DRAWING.text().into()
        }
        (ctx, _) => context_label(ctx),
    }
}

/// A command's keys as its Keymap row shows them and Settings changes
/// them: those that run it in its own context.
pub fn shown_keys(keymap: &cad_commands::Keymap, spec: &cad_commands::CommandSpec) -> Vec<String> {
    let ctx = context_of(spec);
    let keys = keymap.keys_for(spec.id.0, Some(ctx.unwrap_or("")));
    if keys.is_empty() {
        keymap.keys_for(spec.id.0, ctx)
    } else {
        keys
    }
}

impl AppState {
    /// Reads the settings file at `path` at launch: none
    /// is a first run (Get Started); one that does not read is never
    /// taken for one nor written over: when `repair`, it is kept aside as
    /// `settings.json.bad` and a toast says so, the app going on with
    /// what of it reads (its defaults when nothing does), written back
    /// at once. The outputs helper reads without repairing.
    pub(crate) fn read_settings(&mut self, path: &Path, repair: bool) {
        let (title, gone, aside) = match Settings::load_from(path) {
            Loaded::Missing => return self.first_run(),
            Loaded::Read(read) => return self.take_settings(read),
            Loaded::Partly {
                settings,
                unread,
                kept,
            } => {
                self.take_settings(settings);
                if !repair {
                    return;
                }
                // the file without what did not read (their defaults from
                // now on, keys the app does not know kept), once a copy
                // of it as it was is safe
                let aside = keep_aside(path, true);
                if aside.is_ok() {
                    let text = serde_json::to_string_pretty(&kept).unwrap_or_default();
                    let _ = write_atomic(path, &text);
                }
                (
                    words::SOME_SETTINGS_COULD_NOT_BE_READ,
                    words::join_went_back_to_their_defaults(
                        &unread.join(cad_words::app::LIST_SEPARATOR.text()),
                    ),
                    aside,
                )
            }
            Loaded::Unreadable(why) => {
                if !repair {
                    return;
                }
                let aside = keep_aside(path, false);
                // not a first run: Get Started is not asked again
                self.settings.started = true;
                (
                    words::SETTINGS_COULD_NOT_BE_READ,
                    words::volastra_started_with_its_defaults_recent(&why),
                    aside,
                )
            }
        };
        let detail = match &aside {
            Ok(p) => words::gone_the_file_as_it_was(
                gone,
                &(p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()),
            ),
            // never written over: not saved this time
            Err(e) => {
                self.settings_persist = false;
                words::gone_it_could_not_be_kept(&e, gone)
            }
        };
        self.toast(false, title, Some(detail), aside.ok());
        if let Some(t) = self.toasts.last_mut() {
            t.warning = true;
        }
        if self.settings_persist {
            let _ = Settings::save_merged(path, &self.settings_base, &self.settings);
            self.settings_base = self.settings.clone();
        }
    }

    /// A first run: Get Started shows and, where Omarchy is installed, the
    /// app follows its theme, unless the launch named another (`--theme`).
    pub(crate) fn first_run(&mut self) {
        self.get_started = true;
        if self.omarchy.current.is_some() && self.theme_id == cad_theme::builtin::DEFAULT {
            self.settings.theme = cad_theme::omarchy::ID.into();
            let _ = self.set_theme(cad_theme::omarchy::ID);
        }
        self.apply_keys();
    }

    /// Settings read from the file become this app's: tidied,
    /// applied, and remembered as the file had them (`settings_base`), so
    /// a save writes over another copy of the app's only what changes here.
    pub(crate) fn take_settings(&mut self, read: Settings) {
        self.settings_base = read.clone();
        let mut s = read;
        s.tidy();
        // a key goes where its command's keys live, whatever an older
        // Settings saved (it bound an extension's globally)
        for e in &mut s.command_keys {
            if let Some(spec) = self.commands.get(&e.command) {
                e.context = context_of(spec).unwrap_or("").to_owned();
            }
        }
        self.settings = s;
        self.apply_settings();
    }

    /// Applies the settings held (startup).
    pub(crate) fn apply_settings(&mut self) {
        let s = &self.settings;
        let (theme, corners, density) = (s.theme.clone(), s.corners.clone(), s.density.clone());
        if self.set_theme(&theme).is_err() {
            let _ = self.set_theme(cad_theme::builtin::DEFAULT);
        }
        crate::kit::set_corners(crate::kit::Corners::from_id(&corners));
        crate::kit::set_density(crate::kit::Density::from_id(&density));
        crate::kit::set_icon_style(icon_style(self.settings.coloured_icons));
        crate::kit::set_icon_size(crate::icon_look::IconSize::from_id(
            &self.settings.icon_size,
        ));
        self.apply_keys();
        self.drawing_defaults.standard = self.settings.standard;
        self.drawing_defaults.paper = self.settings.paper;
        // the sketch's snap switches as saved
        self.snaps = self.settings.sketch_snaps;
        crate::logging::set_level(self.settings.log_level);
    }

    /// The keymap: the defaults, with each command's keys the user set
    /// over them in turn.
    /// Get Started's pages as they stand: Imbrex's while it is on.
    pub fn get_started_steps(&self) -> Vec<GetStartedStep> {
        GetStartedStep::ALL
            .into_iter()
            .filter(|s| {
                *s != GetStartedStep::Imbrex || self.get_started_imbrex || self.settings.pdm.enabled
            })
            .collect()
    }

    /// Whether Get Started shows its last page.
    pub fn get_started_last(&self) -> bool {
        self.get_started_steps().last() == Some(&self.get_started_step)
    }

    /// Whether Start finishes Get Started: on Imbrex's page once signed in
    /// (joined, or set up here); else always.
    pub fn get_started_ready(&self) -> bool {
        self.get_started_step != GetStartedStep::Imbrex || self.pdm.me.is_some()
    }

    /// The keys before the user's own changes: the app's with the preset
    /// started from over them (Settings › Keymap marks what differs).
    pub fn preset_keymap(&self) -> cad_commands::Keymap {
        let mut keymap = cad_commands::Keymap::defaults(&self.commands);
        let preset = crate::key_presets::KeyPreset::parse(&self.settings.keys)
            .unwrap_or(crate::key_presets::KeyPreset::Solids);
        if let Some(layout) = preset.layout() {
            keymap.clear_letters();
            for (context, (chord, command)) in layout.keys() {
                if self.commands.get(command).is_some() {
                    keymap.bind(context, chord, command);
                } else {
                    debug_assert!(false, "a key for {command}, no command");
                }
            }
        }
        for (command, keys) in preset.keys() {
            if let Some(spec) = self.commands.get(command) {
                let keys: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
                keymap.set_keys(spec.when.key_context(), command, &keys);
            }
        }
        // a key that is the command's in one context alone
        for (context, command, keys) in preset.keys_in() {
            if self.commands.get(command).is_some() {
                let keys: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
                keymap.set_keys(Some(context), command, &keys);
            }
        }
        keymap
    }

    fn apply_keys(&mut self) {
        // the program the user started from, over the app's own; their
        // own changes over both
        self.keymap = self.preset_keymap();
        for e in &self.settings.command_keys {
            if self.commands.get(&e.command).is_some() {
                self.keymap
                    .set_keys(Some(e.context.as_str()), &e.command, &e.keys);
            }
        }
    }

    /// A command's keys in its context become `keys`, in the keymap and
    /// in Settings; a key it takes leaves every other command's keys
    /// there.
    fn set_command_keys(&mut self, command: &str, context: &str, keys: Vec<String>) {
        for e in self
            .settings
            .command_keys
            .iter_mut()
            .filter(|e| e.context == context && e.command != command)
        {
            e.keys.retain(|k| !keys.contains(k));
        }
        match self
            .settings
            .command_keys
            .iter_mut()
            .find(|e| e.context == context && e.command == command)
        {
            Some(e) => e.keys = keys.clone(),
            None => self.settings.command_keys.push(CommandKeys {
                context: context.to_owned(),
                command: command.to_owned(),
                keys: keys.clone(),
            }),
        }
        self.keymap.set_keys(Some(context), command, &keys);
        self.save_settings();
    }

    /// The key pressed for a capture: it replaces the key the capture
    /// was for, or joins the command's keys; the others stay.
    fn take_key(&mut self, capture: KeyCapture, chord: &str) {
        let Some(spec) = self.commands.get(&capture.command) else {
            return;
        };
        let mut keys = shown_keys(&self.keymap, spec);
        if let Some(old) = &capture.replacing {
            keys.retain(|k| k != old);
        }
        if !keys.iter().any(|k| k == chord) {
            keys.push(chord.to_owned());
        }
        let context = capture.context.unwrap_or_default();
        self.set_command_keys(&capture.command, &context, keys);
    }

    /// Saves Settings over the file as another copy of the app may have left it
    /// (`Settings::save_merged`): what changed here since
    /// this one last read or wrote it, nothing else.
    pub(crate) fn save_settings(&mut self) {
        if !self.settings_persist {
            return;
        }
        let Some(path) = Settings::path() else {
            return;
        };
        match Settings::save_merged(&path, &self.settings_base, &self.settings) {
            Ok(()) => self.settings_base = self.settings.clone(),
            Err(e) => self.say_status(words::settings_could_not_be_saved_e(&e), true),
        }
    }

    /// `settings.*` commands; `None` when `id` is not one.
    pub(crate) fn settings_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        let b = |k: &str| args.get(k).and_then(Value::as_bool);
        let r = match id {
            "window.settings" => {
                self.settings_view = match self.settings_view.take() {
                    // Get Started's typing: Settings shows over it
                    Some(mut v) if v.embedded => {
                        v.embedded = false;
                        Some(v)
                    }
                    Some(_) => None,
                    None => Some(SettingsView::default()),
                };
                if let Some(page) = s("page") {
                    let page = self.settings_page(&page);
                    if let Some(v) = &mut self.settings_view {
                        v.page = page;
                    }
                }
                self.pdm_page_shown();
                Ok(())
            }
            // Choose Theme…: a quick list, each theme tried as it is lit; Settings › Appearance keeps its cards
            "window.theme" => {
                self.open_theme_picker();
                Ok(())
            }
            "settings.page" => {
                let page = self.settings_page(&s("page").unwrap_or_default());
                let v = self.settings_view.get_or_insert_with(SettingsView::default);
                v.page = page;
                v.capture = None;
                v.camera_capture = None;
                v.clash = None;
                v.confirm_reset = false;
                self.pdm_page_shown();
                Ok(())
            }
            "settings.key_context" => {
                if let Some(v) = &mut self.settings_view {
                    v.key_context =
                        args.get("index")
                            .and_then(Value::as_u64)
                            .unwrap_or(0)
                            .min(KEY_CONTEXTS.len() as u64 - 1) as usize;
                }
                Ok(())
            }
            // {"command", "context", "key"?}: the next key pressed
            // replaces `key`, or without one joins the command's keys; no command stops waiting
            "settings.capture" => {
                if let Some(v) = &mut self.settings_view {
                    v.capture = s("command").map(|command| KeyCapture {
                        command,
                        context: s("context"),
                        replacing: s("key"),
                    });
                    v.clash = None;
                    v.confirm_reset = false;
                }
                Ok(())
            }
            // {"action", "index"?}: the camera's box waits for a gesture
            // that replaces the action's `index`th, or without one joins
            // its gestures; no action stops waiting
            "settings.camera_capture" => {
                let action = s("action").and_then(|a| crate::navigation::Action::parse(&a));
                let replacing = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|i| i as usize);
                if let Some(v) = &mut self.settings_view {
                    v.camera_capture = action.map(|action| CameraCapture {
                        action,
                        replacing,
                        seen: Default::default(),
                    });
                    v.capture = None;
                    v.clash = None;
                    v.confirm_reset = false;
                }
                Ok(())
            }
            // {"action", "index"?, "gesture"}: the gesture is the action's,
            // in place of its `index`th or added, and no other action's
            "settings.camera_set" => {
                let Some(action) = s("action").and_then(|a| crate::navigation::Action::parse(&a))
                else {
                    return Some(Err(words::ORBIT_PAN_ZOOM_OR_ROLL.into()));
                };
                let gesture = args
                    .get("gesture")
                    .cloned()
                    .and_then(|g| serde_json::from_value::<crate::navigation::Gesture>(g).ok());
                let Some(gesture) = gesture else {
                    return Some(Err(words::WHICH_BUTTONS.into()));
                };
                if let Some(v) = &mut self.settings_view {
                    v.camera_capture = None;
                }
                if gesture.selects() {
                    return Some(Err(LEFT_SELECTS.into()));
                }
                let index = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|i| i as usize);
                self.settings.navigation.set(action, index, gesture);
                self.save_settings();
                Ok(())
            }
            // {"action", "index"}: the action's `index`th gesture goes
            "settings.camera_remove" => {
                let action = s("action").and_then(|a| crate::navigation::Action::parse(&a));
                let index = args
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|i| i as usize);
                if let (Some(action), Some(i)) = (action, index) {
                    let list = self.settings.navigation.gestures_mut(action);
                    if i < list.len() {
                        list.remove(i);
                    }
                    if let Some(v) = &mut self.settings_view {
                        v.camera_capture = None;
                    }
                    self.save_settings();
                }
                Ok(())
            }
            // {"at": [x, y]}: the camera's schemes in a menu there
            // (Settings' Controls like, Get Started's Camera)
            "settings.camera_menu" => {
                let at = args
                    .get("at")
                    .and_then(Value::as_array)
                    .map(|a| {
                        let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                        (n(0), n(1))
                    })
                    .unwrap_or((0.0, 0.0));
                let now = self.settings.navigation.preset(self.settings.invert_zoom);
                let entries = crate::navigation::Preset::ALL
                    .into_iter()
                    .map(|p| {
                        crate::menus::MenuEntry::Item(crate::menus::MenuItem {
                            label: p.name().to_owned(),
                            icon: None,
                            command: Some((
                                "settings.set",
                                json!({ "key": "camera_preset", "value": p.id() }),
                            )),
                            key_for: None,
                            keys: None,
                            enabled: true,
                            note: None,
                            danger: false,
                            checked: now == Some(p),
                            children: vec![],
                            many: false,
                            views: None,
                        })
                    })
                    .collect();
                self.menu = Some(crate::menus::OpenMenu::new(at, entries));
                Ok(())
            }
            // the programs whose keys to start from (`key_presets`), the
            // one now ticked
            "settings.keys_menu" => {
                let at = menu_at(args);
                let now = self.settings.keys.clone();
                let entries = crate::key_presets::KeyPreset::ALL
                    .into_iter()
                    .map(|p| {
                        crate::menus::MenuEntry::Item(crate::menus::MenuItem {
                            label: p.name().to_owned(),
                            icon: None,
                            command: Some((
                                "settings.set",
                                json!({ "key": "keys", "value": p.id() }),
                            )),
                            key_for: None,
                            keys: None,
                            enabled: true,
                            note: None,
                            danger: false,
                            checked: now == p.id(),
                            children: vec![],
                            many: false,
                            views: None,
                        })
                    })
                    .collect();
                self.menu = Some(crate::menus::OpenMenu::new(at, entries));
                Ok(())
            }
            // the sheets of the standard's paper, New Drawing's first
            "settings.paper_menu" => {
                let at = menu_at(args);
                let now = self.settings.paper;
                let entries = papers_of(self.settings.standard)
                    .into_iter()
                    .map(|p| {
                        crate::menus::MenuEntry::Item(crate::menus::MenuItem {
                            label: cad_words::app::clauses(p.name(), &paper_size(p)).to_string(),
                            icon: None,
                            command: Some((
                                "settings.set",
                                json!({ "key": "paper", "value": p.label() }),
                            )),
                            key_for: None,
                            keys: None,
                            enabled: true,
                            note: None,
                            danger: false,
                            checked: now == p,
                            children: vec![],
                            many: false,
                            views: None,
                        })
                    })
                    .collect();
                self.menu = Some(crate::menus::OpenMenu::new(at, entries));
                Ok(())
            }
            "settings.reassign" => {
                // the clash's key moves here; the other command loses it
                // in this context (where it keeps it, nested, it still
                // has it there: Bind Anyway)
                let Some(v) = &mut self.settings_view else {
                    return Some(Ok(()));
                };
                let (Some((chord, _)), Some(capture)) = (v.clash.take(), v.capture.take()) else {
                    return Some(Ok(()));
                };
                self.take_key(capture, &chord);
                Ok(())
            }
            // a setting typed in place: {"key": "linear_text"}
            "settings.edit" => {
                let Some(key) = s("key") else {
                    return Some(Err(words::WHICH_SETTING.into()));
                };
                self.settings_commit();
                let text = self.settings_text(&key);
                // in Get Started (its Imbrex step): Settings' typing, held
                // apart from Settings' page
                let embedded = self.get_started && self.settings_view.is_none();
                let v = self.settings_view.get_or_insert_with(|| SettingsView {
                    embedded,
                    page: if embedded { Page::Pdm } else { Page::default() },
                    ..SettingsView::default()
                });
                let number = is_number_key(&key);
                v.field = Some(SettingsField {
                    key,
                    buf: match number {
                        true => crate::text_field::TextField::number(text, true),
                        false => crate::text_field::TextField::new(text, false),
                    },
                    suggestion: 0,
                });
                v.searching = false;
                Ok(())
            }
            // the zoom step's spinner: {"by": 1} or {"by": -1}; a quality's
            // number's: {"key": "view_mesh.deviation", "by": 1}
            "settings.step" => {
                let by = args.get("by").and_then(Value::as_f64).unwrap_or(0.0);
                if let Some(key) = s("key").filter(|k| quality_number(k).is_some()) {
                    let Some(now) = self.quality_value(&key) else {
                        return Some(Ok(()));
                    };
                    let (_, which) = quality_number(&key).expect("a quality's number");
                    let to = crate::mesh_quality::stepped(which, now, by > 0.0);
                    return self
                        .settings_command("settings.set", &json!({ "key": key, "value": to }));
                }
                if let Some(key) = s("key").filter(|k| sketch_number(k).is_some()) {
                    let now = sketch_value(&self.settings.sketch_look, &key);
                    let to = number_stepped(&key, now, by.signum());
                    return self
                        .settings_command("settings.set", &json!({ "key": key, "value": to }));
                }
                let (lo, _, hi) = ZOOM_STEP;
                self.settings.zoom_step = (self.settings.zoom_step + by).clamp(lo, hi).round();
                self.save_settings();
                Ok(())
            }
            "settings.search" => {
                self.settings_commit();
                if let Some(v) = &mut self.settings_view {
                    v.searching = true;
                    if let Some(text) = s("text") {
                        v.search = crate::text_field::TextField::new(text, false);
                    }
                }
                Ok(())
            }
            // one command's keys back to its defaults
            "settings.reset_key" => {
                let Some(command) = s("command") else {
                    return Some(Ok(()));
                };
                self.settings.command_keys.retain(|e| e.command != command);
                self.apply_keys();
                self.save_settings();
                Ok(())
            }
            // every key back to its default, once asked:
            // without `"confirm": true` Settings › Keymap asks first,
            // `"cancel": true` drops the question
            "settings.reset_keys" => {
                if args.get("cancel").and_then(Value::as_bool) == Some(true) {
                    if let Some(v) = &mut self.settings_view {
                        v.confirm_reset = false;
                    }
                    return Some(Ok(()));
                }
                if args.get("confirm").and_then(Value::as_bool) != Some(true) {
                    if self.settings.command_keys.is_empty() {
                        self.say_status(KEYS_ARE_DEFAULTS, false);
                        return Some(Ok(()));
                    }
                    let v = self.settings_view.get_or_insert_with(SettingsView::default);
                    v.page = Page::Keymap;
                    v.capture = None;
                    v.clash = None;
                    v.confirm_reset = true;
                    return Some(Ok(()));
                }
                self.settings.command_keys.clear();
                self.apply_keys();
                if let Some(v) = &mut self.settings_view {
                    v.confirm_reset = false;
                }
                self.save_settings();
                Ok(())
            }
            "settings.set" => {
                let Some(key) = s("key") else {
                    return Some(Err(words::SETTINGS_SET_NEEDS_A_KEY.into()));
                };
                let was_style = self.settings.navigation.style;
                let st = &mut self.settings;
                let v = args.get("value").cloned().unwrap_or(Value::Null);
                let vs = v.as_str().unwrap_or_default().to_owned();
                let mut library_moved = false;
                let mut templates_moved = false;
                let (mut remesh, mut redraw) = (false, false);
                match key.as_str() {
                    // a drafting brings its projection, sheet and units
                    // (AS 1100's: ISO's with third angle)
                    "standard" => {
                        let d = Drafting::parse(&vs).unwrap_or(Drafting::Iso);
                        st.standard = d.standard();
                        st.projection = d.projection();
                        st.paper = if st.standard == Standard::Ansi {
                            Paper::Tabloid
                        } else {
                            Paper::A3
                        };
                        st.units = d.units();
                        st.precision = st.units().precision();
                    }
                    "projection" => {
                        st.projection = if vs == "third" {
                            Projection::Third
                        } else {
                            Projection::First
                        }
                    }
                    // a unit brings its usual decimals:
                    // inches .123
                    "units" => {
                        let Some(u) = cad_core::units::LengthUnit::ALL
                            .into_iter()
                            .find(|u| u.suffix() == vs)
                        else {
                            return Some(Err(words::THE_UNITS_ARE_MM_CM_M.into()));
                        };
                        if st.units != u {
                            st.units = u;
                            st.precision = u.precision();
                        }
                    }
                    "invert_zoom" => st.invert_zoom = b("value").unwrap_or(st.invert_zoom),
                    // another program's mouse controls, the wheel's way
                    // with them; what two fingers do stays the user's
                    "camera_preset" => match crate::navigation::Preset::parse(&vs) {
                        Some(p) => {
                            let two_finger = st.navigation.two_finger;
                            st.navigation = p.navigation();
                            st.navigation.two_finger = two_finger;
                            st.invert_zoom = p.invert_zoom();
                        }
                        None => {
                            return Some(Err(words::no_camera_controls_called_vs(&vs)));
                        }
                    },
                    "camera_style" => {
                        use crate::navigation::OrbitStyle;
                        match OrbitStyle::ALL.into_iter().find(|o| o.id() == vs) {
                            Some(o) => st.navigation.style = o,
                            None => {
                                return Some(Err(words::THE_ORBIT_IS_TURNTABLE_OR_FREE.into()));
                            }
                        }
                    }
                    "camera_pivot" => {
                        use crate::navigation::Pivot;
                        match Pivot::ALL.into_iter().find(|p| p.id() == vs) {
                            Some(p) => st.navigation.pivot = p,
                            None => {
                                return Some(Err(words::THE_ORBIT_TURNS_ABOUT_THE_POINTER.into()));
                            }
                        }
                    }
                    "camera_zoom_at_pointer" => {
                        st.navigation.zoom_at_pointer =
                            b("value").unwrap_or(st.navigation.zoom_at_pointer)
                    }
                    "camera_two_finger" => {
                        use crate::navigation::TwoFinger;
                        st.navigation.two_finger = if vs == "pan" {
                            TwoFinger::Pan
                        } else {
                            TwoFinger::Orbit
                        };
                    }
                    "zoom_step" => {
                        let n = v
                            .as_f64()
                            .or_else(|| vs.trim().trim_end_matches('%').trim().parse().ok());
                        match n {
                            Some(n) if n.is_finite() => {
                                st.zoom_step = n.clamp(ZOOM_STEP.0, ZOOM_STEP.2)
                            }
                            _ => {
                                return Some(Err(words::THE_ZOOM_STEP_IS_A_PERCENTAGE.into()));
                            }
                        }
                    }
                    "linear_text" => st.linear_text = vs,
                    "angle_text" => st.angle_text = vs,
                    "radius_text" => st.radius_text = vs,
                    "diameter_text" => st.diameter_text = vs,
                    // folders chosen in Settings › Files
                    "formats_dir" if !vs.is_empty() => st.formats_dir = vs.clone(),
                    "templates_dir" if !vs.is_empty() => {
                        templates_moved = st.templates_dir != vs;
                        st.templates_dir = vs.clone();
                    }
                    "styles_dir" if !vs.is_empty() => st.styles_dir = vs.clone(),
                    "materials_dir" if !vs.is_empty() => {
                        library_moved = st.materials_dir != vs;
                        st.materials_dir = vs.clone();
                    }
                    "paper" => {
                        if let Some(p) = Paper::ALL
                            .into_iter()
                            .find(|p| p.label() == vs || p.short() == vs)
                        {
                            st.paper = p;
                        }
                    }
                    "first_views" => st.first_views = vs,
                    "precision" => st.precision = vs.parse().unwrap_or(st.precision).min(4),
                    "live_update" => st.live_update = b("value").unwrap_or(st.live_update),
                    "scripting" => st.scripting = b("value").unwrap_or(st.scripting),
                    "refine_still" => st.refine_still = b("value").unwrap_or(st.refine_still),
                    "snap_views" => {
                        st.snap_views = b("value").unwrap_or(st.snap_views);
                        let on = st.snap_views;
                        for d in &mut self.drawings {
                            d.snap_views = on;
                        }
                    }
                    "quick_views" => {
                        st.quick_views = b("value").unwrap_or(st.quick_views);
                        let on = st.quick_views;
                        for d in &mut self.drawings {
                            d.set_quick_views(on);
                        }
                    }
                    "keep_next_to_part" => {
                        st.keep_next_to_part = b("value").unwrap_or(st.keep_next_to_part)
                    }
                    "autosave" => st.autosave = b("value").unwrap_or(st.autosave),
                    "check_updates" => st.check_updates = b("value").unwrap_or(st.check_updates),
                    "install_updates" => {
                        st.install_updates = b("value").unwrap_or(st.install_updates);
                    }
                    // the log's level, from the next record on
                    "log_level" => match crate::logging::Level::parse(&vs) {
                        Some(level) => {
                            st.log_level = level;
                            crate::logging::set_level(level);
                        }
                        None => {
                            return Some(Err(words::THE_LOG_LEVEL_IS_ERROR_WARNING.into()));
                        }
                    },
                    // every window is drawn again in it (`sync_language`)
                    "language" => {
                        let known = cad_words::Language::SPOKEN.map(|l| l.code());
                        if vs != SYSTEM_LANGUAGE && !known.contains(&vs.as_str()) {
                            return Some(Err(words::the_language_is_system_or(
                                cad_words::or_list_text(&known),
                            )));
                        }
                        st.language = vs;
                        cad_words::set_language(st.language());
                    }
                    // another program's keys under the user's own
                    // changes, which stay (Settings › Keymap's Reset All
                    // takes them back to the preset's)
                    "keys" => {
                        if crate::key_presets::KeyPreset::parse(&vs).is_none() {
                            return Some(Err(words::no_keys_called_vs(&vs)));
                        }
                        st.keys = vs;
                        self.apply_keys();
                    }
                    "theme" => {
                        st.theme = vs.clone();
                        let _ = self.set_theme(&vs);
                    }
                    // the model's edges dark or light, whatever the theme
                    "edge_colour" => {
                        st.edge_colour = cad_theme::EdgeTone::from_id(&vs).id().into();
                        // the theme showing, whatever Settings saved (a
                        // launch's --theme)
                        let theme = self.theme_id.clone();
                        let _ = self.set_theme(&theme);
                    }
                    // the user's own sketch colours: on,
                    // each not set yet takes the theme's showing, so a
                    // theme chosen after changes none of them
                    "custom_sketch_colours" => {
                        st.custom_sketch_colours = b("value").unwrap_or(st.custom_sketch_colours);
                        if st.custom_sketch_colours {
                            for which in cad_theme::SketchColour::ALL {
                                st.sketch_colours
                                    .entry(which.id().to_owned())
                                    .or_insert_with(|| which.of(&self.theme).to_hex());
                            }
                        }
                        let theme = self.theme_id.clone();
                        let _ = self.set_theme(&theme);
                    }
                    // one of them, "#rrggbb"; with "preview", shown while
                    // the picker is dragged, neither kept nor saved
                    k if k.starts_with("sketch_colour.") => {
                        let Some(which) = cad_theme::SketchColour::from_id(
                            k.trim_start_matches("sketch_colour."),
                        ) else {
                            return Some(Err(words::no_setting_called_k(&k)));
                        };
                        let Some(colour) =
                            cad_theme::Rgba::from_hex(&vs).map(|c| c.with_alpha(1.0))
                        else {
                            return Some(Err(words::label_is_a_colour_like_3d7bff(which.label())));
                        };
                        if b("preview").unwrap_or(false) {
                            self.theme = self.theme.clone().with_sketch_colour(which, colour);
                            return Some(Ok(()));
                        }
                        st.sketch_colours
                            .insert(which.id().to_owned(), colour.to_hex());
                        let theme = self.theme_id.clone();
                        let _ = self.set_theme(&theme);
                    }
                    // the theme's colours again, for every one
                    "sketch_colours_reset" => {
                        st.sketch_colours.clear();
                        let theme = self.theme_id.clone();
                        let _ = self.set_theme(&theme);
                        if self.settings.custom_sketch_colours {
                            for which in cad_theme::SketchColour::ALL {
                                self.settings
                                    .sketch_colours
                                    .insert(which.id().to_owned(), which.of(&self.theme).to_hex());
                            }
                            // the theme as Settings now has it
                            let _ = self.set_theme(&theme);
                        }
                    }
                    "corners" => {
                        let v = crate::kit::Corners::from_id(&vs);
                        st.corners = v.id().into();
                        crate::kit::set_corners(v);
                    }
                    "density" => {
                        let v = crate::kit::Density::from_id(&vs);
                        st.density = v.id().into();
                        crate::kit::set_density(v);
                    }
                    "coloured_icons" => {
                        st.coloured_icons = b("value").unwrap_or(st.coloured_icons);
                        crate::kit::set_icon_style(icon_style(st.coloured_icons));
                    }
                    "icon_size" => {
                        let v = crate::icon_look::IconSize::from_id(&vs);
                        st.icon_size = v.id().into();
                        crate::kit::set_icon_size(v);
                    }
                    "shadow_quality" | "occlusion_quality" => {
                        let Some(q) = Quality::parse(&vs) else {
                            return Some(Err(words::THE_QUALITY_IS_LOW_MEDIUM_OR.into()));
                        };
                        if key == "shadow_quality" {
                            st.shadow_quality = q.id().into();
                        } else {
                            st.occlusion_quality = q.id().into();
                        }
                    }
                    // the view's Mesh quality and drawings' Curve quality: "view_mesh.advanced", ".level" or a
                    // number, the same of "drawing_curves"
                    k if k.starts_with("view_mesh.") || k.starts_with("drawing_curves.") => {
                        let (whole, which) = k.split_once('.').expect("it has one");
                        let view = whole == "view_mesh";
                        let (was_mesh, was_curves) =
                            (st.view_mesh.asked(), st.drawing_curves.asked());
                        match which {
                            "advanced" => {
                                let on = b("value").unwrap_or(vs == "advanced");
                                if view {
                                    st.view_mesh.set_advanced(on);
                                } else {
                                    st.drawing_curves.set_advanced(on);
                                }
                            }
                            "level" => {
                                let Some(q) = Quality::parse(&vs) else {
                                    return Some(Err(words::THE_QUALITY_IS_LOW_MEDIUM_OR.into()));
                                };
                                if view {
                                    st.view_mesh.level = q.id().into();
                                } else {
                                    st.drawing_curves.level = q.id().into();
                                }
                            }
                            number => {
                                let n = v
                                    .as_f64()
                                    .or_else(|| vs.trim().parse().ok())
                                    .filter(|n: &f64| n.is_finite());
                                let Some(n) = n else {
                                    return Some(Err(words::k_is_a_number(&quality_label(k))));
                                };
                                let known = if view {
                                    st.view_mesh.set_number(number, n)
                                } else {
                                    st.drawing_curves.set_number(number, n)
                                };
                                if !known {
                                    return Some(Err(words::no_setting_called_k(&k)));
                                }
                            }
                        }
                        remesh = st.view_mesh.asked() != was_mesh;
                        redraw = st.drawing_curves.asked() != was_curves;
                    }
                    // Appearance › Sketch: a number of pixels, within its
                    // least and most
                    k if sketch_number(k).is_some() => {
                        let (label, (lo, hi), _) = sketch_number(k).expect("matched");
                        let n = v
                            .as_f64()
                            .or_else(|| vs.trim().trim_end_matches("px").trim().parse().ok())
                            .filter(|n: &f64| n.is_finite());
                        let Some(n) = n else {
                            return Some(Err(words::label_is_a_number_of_pixels(&label)));
                        };
                        let n = n.clamp(lo, hi);
                        match k {
                            "sketch_look.line" => st.sketch_look.line = n,
                            "sketch_look.point" => st.sketch_look.point = n,
                            _ => st.sketch_look.point_reach = n,
                        }
                        let look = st.sketch_look;
                        self.sketch_look_changed(look);
                    }
                    k if k.starts_with("pdm.") => {
                        return Some(self.pdm_setting(k, &v));
                    }
                    // an extension's: "ext.<extension>.<setting>", a path
                    // or "" for none
                    k if k.starts_with("ext.") => {
                        return Some(self.extension_setting(k, &vs));
                    }
                    other => return Some(Err(words::no_setting_called_other(&other))),
                }
                if remesh {
                    self.view_mesh_changed();
                }
                if redraw {
                    for d in &mut self.drawings {
                        d.curves_changed();
                    }
                }
                // Turntable again after Free (the setting or a preset): the
                // view stands upright, the tumble's roll gone (it stayed, a
                // turntable going on from it)
                {
                    use crate::navigation::OrbitStyle;
                    if was_style == OrbitStyle::Free
                        && self.settings.navigation.style == OrbitStyle::Turntable
                    {
                        self.stand_upright();
                    }
                }
                let st = self.settings.clone();
                self.drawing_defaults.standard = st.standard;
                self.drawing_defaults.paper = st.paper;
                self.save_settings();
                if key == "scripting" {
                    self.script_listen();
                }
                // the sheet templates there: a script's
                // read at once, so what it captures is the folder's
                if templates_moved {
                    if self.settings_persist {
                        self.read_templates();
                    } else {
                        self.read_templates_now();
                    }
                }
                // the library there, or this one taken there
                if library_moved && self.settings_persist {
                    match load_library(&st.materials_dir) {
                        Some(lib) => {
                            self.show_library(lib);
                            self.take_shared_materials();
                        }
                        None => {
                            let lib = (*self.library).clone();
                            self.set_library(lib);
                        }
                    }
                }
                Ok(())
            }
            "window.get_started" => {
                self.get_started = true;
                self.get_started_step = GetStartedStep::Look;
                Ok(())
            }
            // Get Started's pages: {"step": "look" | "standards" |
            // "storage" | "imbrex"}, or "next" and "back"; Imbrex's only
            // while it is chosen
            "settings.get_started_step" => {
                self.settings_commit();
                // the storage page's choice: `{"imbrex": bool}`, nothing
                // connected by it (Not now takes Imbrex off too)
                if let Some(on) = b("imbrex") {
                    self.get_started_imbrex = on;
                    if !on && self.settings.pdm.enabled {
                        self.run(
                            "settings.set",
                            serde_json::json!({ "key": "pdm.enabled", "value": false }),
                        );
                    }
                    if s("step").is_none() {
                        return Some(Ok(()));
                    }
                }
                let steps = self.get_started_steps();
                let at = steps
                    .iter()
                    .position(|s| *s == self.get_started_step)
                    .unwrap_or(0);
                let to = match s("step").as_deref() {
                    Some("next") => steps.get(at + 1).copied(),
                    Some("back") => at.checked_sub(1).and_then(|i| steps.get(i).copied()),
                    Some(id) => GetStartedStep::parse(id).filter(|s| steps.contains(s)),
                    None => None,
                };
                match to {
                    Some(step) => {
                        self.get_started_step = step;
                        Ok(())
                    }
                    None => Err(words::NO_SUCH_STEP_IN_GET_STARTED.into()),
                }
            }
            "log.show" => {
                self.show_log();
                Ok(())
            }
            "window.licences" => {
                self.show_licences();
                Ok(())
            }
            // a command's panic caught as in the app, for a script to see it said
            "debug.catch_panics" => {
                self.catch_panics = true;
                Ok(())
            }
            // a crash asked for, to try the log
            "debug.panic" => {
                if b("abort") == Some(true) {
                    log::warn!("debug.panic: aborting, as a crash with no panic would");
                    std::process::abort();
                }
                panic!("debug.panic: a panic asked for, to try the log");
            }
            "settings.get_started_done" => {
                self.settings_commit();
                if self.settings_view.as_ref().is_some_and(|v| v.embedded) {
                    self.settings_view = None;
                }
                self.settings.started = true;
                self.get_started = false;
                self.get_started_step = GetStartedStep::Look;
                self.save_settings();
                Ok(())
            }
            _ => return None,
        };
        Some(r)
    }

    /// Show Log (`log.show`): the log in the Finder, or
    /// its folder while nothing has been written; under the harness and
    /// in tests, where no Finder may open, the status bar says where.
    fn show_log(&mut self) {
        let (path, _) = crate::logging::shown();
        let Some(path) = path else {
            self.say_status(words::VOLASTRA_HAS_NO_FOLDER_FOR_ITS, true);
            return;
        };
        let shown = if path.is_file() {
            path
        } else {
            match path.parent().filter(|d| d.is_dir()) {
                Some(folder) => folder.to_owned(),
                None => {
                    self.say_status(words::NOTHING_HAS_BEEN_LOGGED_YET, false);
                    return;
                }
            }
        };
        if self.files.native {
            self.files
                .dialogs
                .push(crate::files::FileDialog::Reveal { path: shown });
        } else {
            self.say_status(
                words::the_log_is_in_shown(
                    &(crate::file_views::home_relative(shown.parent().unwrap_or(&shown))),
                ),
                false,
            );
        }
    }

    /// Show Licences (`window.licences`): the notices of the
    /// open-source software the app carries, in the app that opens text;
    /// under the harness and in tests, the status bar says where.
    fn show_licences(&mut self) {
        let Some(path) = notices() else {
            self.say_status(words::THIS_BUILD_HAS_NO_NOTICES_MAKE, true);
            return;
        };
        if self.files.native {
            self.files
                .dialogs
                .push(crate::files::FileDialog::OpenWithSystem { path });
        } else {
            self.say_status(
                words::the_licences_are_in_path(&(crate::file_views::home_relative(&path))),
                false,
            );
        }
    }

    /// The Settings pages in the order they show, each with its name:
    /// the app's, and before About each extension's that has settings
    /// (Settings › Flow).
    pub fn settings_pages(&self) -> Vec<(Page, String)> {
        let mut out = Vec::new();
        for p in Page::ALL {
            if p == Page::About {
                for (i, m) in self.extensions.host.manifests().enumerate() {
                    if !m.settings.is_empty() {
                        out.push((Page::Extension(i), m.name.clone()));
                    }
                }
            }
            out.push((p, p.title().to_owned()));
        }
        out
    }

    /// A page by its name ("Flow" too), General when there is none.
    fn settings_page(&self, name: &str) -> Page {
        self.settings_pages()
            .into_iter()
            .find(|(_, n)| n.eq_ignore_ascii_case(name))
            .map(|(p, _)| p)
            .unwrap_or_else(|| Page::from(name))
    }

    /// `settings.set {"key": "ext.<extension>.<setting>", "value": path}`:
    /// where an extension finds a program it drives (its manifest's
    /// `settings`), "" for where it is usually installed. It reads them
    /// when it starts: one running starts again for them, once nothing
    /// runs in it.
    fn extension_setting(&mut self, key: &str, value: &str) -> Result<(), cad_words::Text> {
        let mut parts = key.splitn(3, '.').skip(1);
        let (Some(ext), Some(id)) = (parts.next(), parts.next()) else {
            return Err(words::no_setting_called_key(&key));
        };
        let Some(m) = self.extensions.host.manifest(ext) else {
            return Err(words::no_extension_ext(&ext));
        };
        let Some(decl) = m.settings.iter().find(|d| d.id == id) else {
            return Err(words::name_has_no_setting_id(&id, &m.name));
        };
        let (name, label) = (m.name.clone(), decl.label.clone());
        let value = value.trim();
        if !value.is_empty() && !std::path::Path::new(value).exists() {
            return Err(words::value_is_not_on_this_computer(&value));
        }
        let mine = self.settings.extensions.entry(ext.to_owned()).or_default();
        if value.is_empty() {
            mine.remove(id);
        } else {
            mine.insert(id.to_owned(), value.to_owned());
        }
        if mine.is_empty() {
            self.settings.extensions.remove(ext);
        }
        self.save_settings();
        self.extensions.set_env(&self.settings.extensions);
        if self.extensions.restart_waits(ext) {
            let busy = self
                .extensions
                .tabs
                .iter()
                .any(|t| t.extension == ext && !t.runs().is_empty());
            let what = if value.is_empty() {
                words::look_for_label_itself(&label).to_string()
            } else {
                words::use_this_label(&label).to_string()
            };
            self.say_status(
                if busy {
                    words::name_starts_again_to_what_once(&name, &what)
                } else {
                    words::name_starts_again_to_what(&name, &what)
                },
                false,
            );
        }
        Ok(())
    }

    /// A quality's number as set.
    fn quality_value(&self, key: &str) -> Option<f64> {
        let (view, which) = quality_number(key)?;
        if view {
            self.settings.view_mesh.number(which)
        } else {
            self.settings.drawing_curves.number(which)
        }
    }

    /// A setting's value as typed text.
    fn settings_text(&self, key: &str) -> String {
        let st = &self.settings;
        match key {
            "linear_text" => st.linear_text.clone(),
            "angle_text" => st.angle_text.clone(),
            "radius_text" => st.radius_text.clone(),
            "diameter_text" => st.diameter_text.clone(),
            "zoom_step" => format!("{}", st.zoom_step),
            k if sketch_number(k).is_some() => format!("{}", sketch_value(&st.sketch_look, k)),
            // a sketch colour as it shows
            k if k.starts_with("sketch_colour.") => {
                cad_theme::SketchColour::from_id(k.trim_start_matches("sketch_colour."))
                    .map(|which| which.of(&self.theme).to_hex())
                    .unwrap_or_default()
            }
            k if quality_number(k).is_some() => self
                .quality_value(k)
                .map(|v| format!("{v}"))
                .unwrap_or_default(),
            "pdm.server" => st.pdm.server.clone(),
            "pdm.store" => st.pdm.store.clone(),
            "pdm.cache" => st.pdm.cache.clone(),
            "pdm.email" => self.pdm.email.clone(),
            // never shown again once typed
            "pdm.password" => String::new(),
            _ => String::new(),
        }
    }

    /// The typed fields of the page showing, in Tab's order.
    pub(crate) fn settings_tab_order(&self) -> Vec<&'static str> {
        match self.settings_view.as_ref().map(|v| v.page) {
            Some(Page::Pdm) => self.pdm_tab_order(),
            _ => Vec::new(),
        }
    }

    /// The typed setting is confirmed (Enter, Tab, a click elsewhere).
    pub fn settings_commit(&mut self) -> bool {
        let Some(f) = self.settings_view.as_mut().and_then(|v| v.field.take()) else {
            return false;
        };
        let r = self.settings_command(
            "settings.set",
            &json!({ "key": f.key, "value": f.buf.text }),
        );
        if let Some(Err(e)) = r {
            self.say_status(e, true);
        }
        true
    }

    /// The `{{` suggestions for the typed dimension text: what a
    /// dimension's text can name.
    pub fn settings_suggestions(&self) -> Vec<cad_drawing::vars::Suggestion> {
        let Some(f) = self.settings_view.as_ref().and_then(|v| v.field.as_ref()) else {
            return vec![];
        };
        let Some(prefix) = cad_drawing::vars::variable_prefix(&f.buf.text[..f.buf.caret]) else {
            return vec![];
        };
        let prefix = prefix.as_str();
        let mut dim = cad_drawing::vars::Scope::new(words::DIMENSION.text());
        dim.number("dim", 25.0, words::THE_MEASURED_VALUE.text())
            .text(
                "dim_unit",
                self.settings.units.suffix(),
                words::ITS_UNIT.text(),
            );
        let mut d = cad_drawing::vars::Scope::new(words::DRAWING.text());
        d.text(
            "units",
            self.settings.units.suffix(),
            words::THE_DRAWINGS_UNITS.text(),
        )
        .text(
            "projection",
            self.settings.projection.label(),
            words::PROJECTION_ANGLE.text(),
        )
        .text("drawing_name", "Drawing1", words::THE_DRAWINGS_NAME.text());
        cad_drawing::vars::Resolver::new(self.settings.precision)
            .with(dim)
            .with(d)
            .suggest(prefix)
    }

    /// The field the keyboard went on to: all of it selected, and in view.
    fn settings_opened_by_tab(&mut self) {
        if let Some(f) = self.settings_view.as_mut().and_then(|v| v.field.as_mut()) {
            f.buf.select_all();
        }
        self.field_presses.show_opened();
    }

    /// Keys while Settings is open: the typed field, the Keymap search,
    /// and Esc to close. Returns whether it took the key.
    pub fn settings_key(&mut self, key: &str, ch: Option<char>, chord: &str) -> bool {
        if self.settings_view.is_none() {
            return false;
        }
        let m = crate::text_field::KeyMods::from_chord(chord);
        let suggestions = self.settings_suggestions().len();
        let Some(v) = self.settings_view.as_mut() else {
            return false;
        };
        if v.capture.is_some() {
            return false;
        }
        if v.camera_capture.is_some() && key == "escape" {
            v.camera_capture = None;
            return true;
        }
        if let Some(f) = v.field.as_mut() {
            match key {
                "up" | "down" if suggestions > 0 => {
                    f.suggestion = if key == "up" {
                        f.suggestion.saturating_sub(1)
                    } else {
                        (f.suggestion + 1).min(suggestions - 1)
                    };
                    return true;
                }
                // a number field's ↑ ↓ step it
                "up" | "down" if f.is_number() => {
                    let n: f64 = f.buf.text.trim().parse().unwrap_or(ZOOM_STEP.1);
                    let n = number_stepped(&f.key, n, if key == "up" { 1.0 } else { -1.0 });
                    f.buf.replace_all(&format!("{n}"), true);
                    return true;
                }
                "enter" | "tab" if suggestions > 0 => {
                    let i = f.suggestion;
                    let pick = self.settings_suggestions().get(i).cloned();
                    if let (Some(pick), Some(f)) = (
                        pick,
                        self.settings_view.as_mut().and_then(|v| v.field.as_mut()),
                    ) {
                        let (text, caret) = cad_drawing::vars::complete_variable(
                            &f.buf.text,
                            f.buf.caret,
                            &pick.name,
                        );
                        f.buf.replace_all(&text, false);
                        f.buf.move_to(caret, false);
                        f.suggestion = 0;
                    }
                    return true;
                }
                "enter" | "tab" => {
                    let key_was = f.key.clone();
                    let text = f.buf.text.clone();
                    let back = chord.contains("shift");
                    // Tab on a page's fields as they are drawn, round at
                    // the ends; one left as it was sets nothing (a sketch
                    // colour gone past stays the theme's). Imbrex's page
                    // has its own order (below)
                    if key == "tab"
                        && !self.settings_tab_order().contains(&key_was.as_str())
                        && let Some((cmd, args)) = self
                            .settings_view
                            .as_ref()
                            .and_then(|v| v.tab_order.next(&key_was, back))
                    {
                        if text == self.settings_text(&key_was) {
                            if let Some(v) = self.settings_view.as_mut() {
                                v.field = None;
                            }
                        } else {
                            self.settings_commit();
                        }
                        self.run(cmd, args);
                        self.settings_opened_by_tab();
                        return true;
                    }
                    self.settings_commit();
                    // Tab goes on to the page's next field (Shift-Tab back);
                    // Enter in the PDM's does what their button does, or
                    // goes on where there is none
                    let order = self.settings_tab_order();
                    let at = order.iter().position(|k| *k == key_was);
                    let next = at.and_then(|i| {
                        if back {
                            i.checked_sub(1).map(|j| order[j])
                        } else {
                            order.get(i + 1).copied()
                        }
                    });
                    let go_on = match (key, key_was.as_str()) {
                        ("tab", _) => next,
                        ("enter", "pdm.password") => {
                            self.run("pdm.sign_in", json!({ "from": "settings" }));
                            None
                        }
                        ("enter", "pdm.server") => {
                            self.run("pdm.check_server", json!({}));
                            None
                        }
                        ("enter", k) if k.starts_with("pdm.") => next,
                        _ => None,
                    };
                    if let Some(n) = go_on {
                        self.run("settings.edit", json!({ "key": n }));
                        self.settings_opened_by_tab();
                    }
                    return true;
                }
                "escape" => {
                    v.field = None;
                    return true;
                }
                _ => {
                    let used = f.buf.key(key, ch, m);
                    if used {
                        f.suggestion = 0;
                    }
                    return used;
                }
            }
        }
        if v.searching {
            match key {
                "escape" if !v.search.text.is_empty() => {
                    v.search = crate::text_field::TextField::default();
                    return true;
                }
                "escape" | "enter" | "tab" => {
                    v.searching = false;
                    return true;
                }
                _ => return v.search.key(key, ch, m),
            }
        }
        // Reset All's question: Esc keeps the keys, Enter resets them
        if v.confirm_reset {
            match key {
                "escape" => {
                    v.confirm_reset = false;
                    return true;
                }
                "enter" => {
                    self.run("settings.reset_keys", json!({ "confirm": true }));
                    return true;
                }
                _ => {}
            }
        }
        if key == "escape" {
            self.settings_view = None;
            return true;
        }
        false
    }

    /// A button pressed in the camera's box (`CameraCapture`), with the
    /// keys held, at window pixels.
    pub fn camera_capture_press(
        &mut self,
        button: crate::navigation::Button,
        keys: crate::navigation::Keys,
        at: (f32, f32),
    ) {
        if let Some(c) = self
            .settings_view
            .as_mut()
            .and_then(|v| v.camera_capture.as_mut())
        {
            c.seen.press(button, keys, at);
        }
    }

    /// The pointer moved over the camera's box: the gesture, once it is
    /// known, taken.
    pub fn camera_capture_move(&mut self, at: (f32, f32)) {
        let got = self
            .settings_view
            .as_mut()
            .and_then(|v| v.camera_capture.as_mut())
            .and_then(|c| c.seen.moved(at));
        self.camera_capture_take(got);
    }

    /// A button let go over the camera's box.
    pub fn camera_capture_release(&mut self, button: crate::navigation::Button) {
        let got = self
            .settings_view
            .as_mut()
            .and_then(|v| v.camera_capture.as_mut())
            .and_then(|c| c.seen.release(button));
        self.camera_capture_take(got);
    }

    fn camera_capture_take(&mut self, got: Option<crate::navigation::Gesture>) {
        let Some(gesture) = got else { return };
        let Some(c) = self
            .settings_view
            .as_ref()
            .and_then(|v| v.camera_capture.clone())
        else {
            return;
        };
        let mut args = json!({
            "action": c.action.id(),
            "gesture": serde_json::to_value(gesture).unwrap_or(Value::Null),
        });
        if let Some(i) = c.replacing {
            args["index"] = json!(i);
        }
        self.run("settings.camera_set", args);
    }

    /// A key while the Keymap page waits for one. Returns whether it took
    /// it.
    pub fn capture_key(&mut self, chord: &str) -> bool {
        let Some(v) = &mut self.settings_view else {
            return false;
        };
        let Some(capture) = v.capture.clone() else {
            return false;
        };
        if chord == "escape" {
            v.capture = None;
            v.clash = None;
            return true;
        }
        if matches!(chord, "shift" | "cmd" | "alt" | "ctrl") {
            return true;
        }
        // A key clashes where it would apply (decision 7): its own
        // context, a global key's included, and those nested in it, where
        // another command keeping it would hide it.
        match self
            .keymap
            .clash(chord, capture.context.as_deref(), &capture.command)
        {
            Some(clash) => {
                v.clash = Some((chord.to_owned(), clash));
            }
            None => {
                v.capture = None;
                v.clash = None;
                self.take_key(capture, chord);
            }
        }
        true
    }
}

/// The notices of the open-source software the app carries, and their
/// licences (scripts/release/notices.py): a release's, in
/// its Resources; run from source, what `make notices` wrote into target/.
pub fn notices() -> Option<PathBuf> {
    let path = match cad_kernel::launcher::packaged_dir() {
        Some(dir) => dir.join("NOTICES.txt"),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/NOTICES.txt"),
    };
    path.canonicalize().ok().filter(|p| p.is_file())
}

/// Settings' Coloured icons switch as the style icons draw in.
fn icon_style(coloured: bool) -> crate::icon_look::IconStyle {
    if coloured {
        crate::icon_look::IconStyle::Coloured
    } else {
        crate::icon_look::IconStyle::Plain
    }
}

#[cfg(test)]
mod tests {
    use cad_brand::older;
    /// Settings as `from_json` reads a file's text (the tests' shorthand).
    fn read_json(text: &str) -> Settings {
        Settings::from_json(&serde_json::from_str::<serde_json::Value>(text).unwrap())
            .unwrap()
            .0
    }

    /// Settings as `load_from` reads them from a file written with `text`:
    /// what an older file's missing keys come to (`drawing_precision`).
    fn read_file(text: &str) -> Settings {
        let dir = std::env::temp_dir().join(format!("cad-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.json", text.len()));
        std::fs::write(&path, text).unwrap();
        match Settings::load_from(&path) {
            Loaded::Read(s) => s,
            Loaded::Partly { settings, .. } => settings,
            other => panic!("{other:?}"),
        }
    }

    use super::*;
    use crate::LaunchOptions;

    fn state() -> AppState {
        AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap()
    }

    /// One language, or the computer's; a test language or one
    /// this build has not is the computer's too.
    #[test]
    fn the_language_is_the_one_chosen_or_the_computers() {
        use cad_words::Language;
        let of = |code: &str| {
            Settings {
                language: code.into(),
                ..Default::default()
            }
            .language()
        };
        assert_eq!(Settings::default().language, SYSTEM_LANGUAGE);
        assert_eq!(of("de"), Language::De);
        assert_eq!(of("en-GB"), Language::EnGb);
        let system = crate::system_language::preferred();
        for code in [SYSTEM_LANGUAGE, "accented", "tlh"] {
            assert_eq!(of(code), system, "{code}");
        }
    }

    #[test]
    fn every_place_a_key_works_has_words() {
        for context in cad_commands::key_contexts() {
            let label = context_label(context);
            assert!(!label.contains('.'), "{context:?} is shown as {label}");
        }
    }

    #[test]
    fn the_right_pane_is_as_wide_as_its_edge_is_dragged_within_bounds() {
        // The right pane resizes as the left does
        let mut s = state();
        assert_eq!(s.settings.right_pane, RIGHT_PANE.1);
        s.run(
            "window.right_pane_width",
            serde_json::json!({ "width": 480 }),
        );
        assert_eq!(s.settings.right_pane, 480.);
        s.run(
            "window.right_pane_width",
            serde_json::json!({ "width": 40 }),
        );
        assert_eq!(s.settings.right_pane, RIGHT_PANE.0);
        s.run(
            "window.right_pane_width",
            serde_json::json!({ "width": 4000 }),
        );
        assert_eq!(s.settings.right_pane, RIGHT_PANE.2);
        // the left pane's is its own
        assert_eq!(s.settings.left_pane, LEFT_PANE.1);
    }

    /// Every floating tool panel resizes by its right
    /// edge, each its own width within its bounds, a double-click's
    /// default its old fixed one.
    #[test]
    fn a_tool_panel_is_as_wide_as_its_edge_is_dragged_within_bounds() {
        let mut s = state();
        for panel in ToolPanel::ALL {
            let (lo, default, hi) = panel.bounds();
            assert_eq!(s.settings.tool_panels.get(panel), default);
            assert!(lo < default && default < hi);
            assert_eq!(ToolPanel::parse(panel.id()), Some(panel));
        }
        s.run(
            "window.tool_panel_width",
            serde_json::json!({ "panel": "part", "width": 400 }),
        );
        assert_eq!(s.settings.tool_panels.part, 400.);
        assert_eq!(
            s.settings.tool_panels.drawing,
            ToolPanel::Drawing.bounds().1,
            "each its own"
        );
        s.run(
            "window.tool_panel_width",
            serde_json::json!({ "panel": "part", "width": 10 }),
        );
        assert_eq!(s.settings.tool_panels.part, ToolPanel::Part.bounds().0);
        s.run(
            "window.tool_panel_width",
            serde_json::json!({ "panel": "drawing", "width": 9000, "done": true }),
        );
        assert_eq!(
            s.settings.tool_panels.drawing,
            ToolPanel::Drawing.bounds().2
        );
        // kept as Settings are, an older file's read with the defaults
        let back: Settings =
            serde_json::from_value(serde_json::to_value(&s.settings).unwrap()).unwrap();
        assert_eq!(back.tool_panels, s.settings.tool_panels);
        let old: Settings =
            serde_json::from_value(serde_json::json!({ "left_pane": 300 })).unwrap();
        assert_eq!(old.tool_panels, ToolPanels::default());
    }

    #[test]
    fn an_extensions_report_pane_is_as_wide_as_its_edge_is_dragged_within_bounds() {
        // every island resizes: the report its own
        let mut s = state();
        assert_eq!(s.settings.report_pane, REPORT_PANE.1);
        s.run(
            "window.report_pane_width",
            serde_json::json!({ "width": 700 }),
        );
        assert_eq!(s.settings.report_pane, 700.);
        s.run(
            "window.report_pane_width",
            serde_json::json!({ "width": 40 }),
        );
        assert_eq!(s.settings.report_pane, REPORT_PANE.0);
        assert_eq!(s.settings.right_pane, RIGHT_PANE.1);
    }

    #[test]
    fn pdms_middle_island_is_as_wide_as_its_edge_is_dragged_within_bounds() {
        // Every island beside another resizes
        let mut s = state();
        assert_eq!(s.settings.pdm_list, PDM_LIST.1);
        s.run("window.pdm_list_width", serde_json::json!({ "width": 500 }));
        assert_eq!(s.settings.pdm_list, 500.);
        s.run("window.pdm_list_width", serde_json::json!({ "width": 10 }));
        assert_eq!(s.settings.pdm_list, PDM_LIST.0);
        s.run(
            "window.pdm_list_width",
            serde_json::json!({ "width": 9000, "done": true }),
        );
        assert_eq!(s.settings.pdm_list, PDM_LIST.2);
    }

    #[test]
    fn corners_and_density_are_set_apart() {
        // Corner radius and density, two settings; panel
        // gaps follow density
        use crate::kit::{Corners, Density, dense, gap, radius};
        let mut s = state();
        let set = |s: &mut AppState, k: &str, v: &str| {
            s.run("settings.set", serde_json::json!({ "key": k, "value": v }));
        };
        set(&mut s, "corners", "square");
        assert_eq!(s.settings.corners, "square");
        assert_eq!((radius(10.), gap(6.)), (gpui::px(0.), gpui::px(6.)));
        set(&mut s, "corners", "tight");
        assert_eq!(radius(10.), gpui::px(5.));
        set(&mut s, "density", "compact");
        assert_eq!(s.settings.density, "compact");
        assert_eq!((gap(6.), radius(10.)), (gpui::px(3.), gpui::px(5.)));
        assert!(dense(20.) < gpui::px(20.));
        set(&mut s, "density", "comfortable");
        assert_eq!(gap(6.), gpui::px(9.));
        assert!(dense(20.) > gpui::px(20.));
        set(&mut s, "corners", "nonsense");
        set(&mut s, "density", "nonsense");
        assert_eq!(
            (crate::kit::corners(), crate::kit::density()),
            (Corners::Relaxed, Density::Regular)
        );
        assert_eq!(
            (radius(10.), gap(6.), dense(20.)),
            (gpui::px(10.), gpui::px(6.), gpui::px(20.))
        );
    }

    #[test]
    fn coloured_icons_and_icon_size_are_settings() {
        // A switch and three sizes, the icon's box alone
        // growing
        use crate::icon_look::{IconSize, IconStyle};
        use crate::kit::{icon_px, icon_size, icon_style};
        let mut s = state();
        // coloured unless switched off
        assert!(s.settings.coloured_icons);
        assert_eq!(icon_style(), IconStyle::Coloured);
        s.run(
            "settings.set",
            serde_json::json!({ "key": "coloured_icons", "value": false }),
        );
        assert!(!s.settings.coloured_icons);
        assert_eq!(icon_style(), IconStyle::Plain);
        let size = |s: &mut AppState, v: &str| {
            s.run(
                "settings.set",
                serde_json::json!({ "key": "icon_size", "value": v }),
            );
        };
        size(&mut s, "large");
        assert_eq!(s.settings.icon_size, "large");
        assert_eq!(icon_px(20.), gpui::px(24.));
        size(&mut s, "small");
        assert_eq!(icon_px(20.), gpui::px(17.));
        size(&mut s, "nonsense");
        assert_eq!(
            (icon_size(), icon_px(20.)),
            (IconSize::Standard, gpui::px(20.))
        );
        s.run(
            "settings.set",
            serde_json::json!({ "key": "coloured_icons", "value": true }),
        );
        assert_eq!(icon_style(), IconStyle::Coloured);
    }

    #[test]
    fn dimension_text_is_typed_in_place_and_new_drawings_take_it() {
        let mut s = state();
        s.settings_persist = false;
        s.run("window.settings", serde_json::json!({ "page": "drawings" }));
        s.run("settings.edit", serde_json::json!({ "key": "linear_text" }));
        // {{ lists what a dimension can show; Enter takes the one lit
        for ch in " {{dim_".chars() {
            s.settings_key(&ch.to_string(), Some(ch), &ch.to_string());
        }
        assert_eq!(s.settings_suggestions()[0].name, "dim_unit");
        s.settings_key("enter", None, "enter");
        assert_eq!(
            s.settings_view
                .as_ref()
                .unwrap()
                .field
                .as_ref()
                .unwrap()
                .buf
                .text,
            "{{dim}} {{dim_unit}}"
        );
        // Enter again confirms it; a press elsewhere would too
        s.settings_key("enter", None, "enter");
        assert_eq!(s.settings.linear_text, "{{dim}} {{dim_unit}}");
        // Esc closes Settings
        s.settings_key("escape", None, "escape");
        assert!(s.settings_view.is_none());
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        assert_eq!(
            s.drawing().unwrap().drawing.settings.linear_text,
            "{{dim}} {{dim_unit}}"
        );
    }

    #[test]
    fn the_zoom_step_is_typed_or_stepped_within_bounds() {
        let mut s = state();
        s.settings_persist = false;
        assert!((s.wheel_zoom(1.0) - 1.07).abs() < 1e-9, "half the old 15 %");
        s.run(
            "settings.set",
            serde_json::json!({ "key": "zoom_step", "value": "500" }),
        );
        assert_eq!(s.settings.zoom_step, ZOOM_STEP.2);
        s.run("settings.step", serde_json::json!({ "by": 1 }));
        assert_eq!(s.settings.zoom_step, ZOOM_STEP.2);
        s.run(
            "settings.set",
            serde_json::json!({ "key": "invert_zoom", "value": true }),
        );
        assert!(s.wheel_zoom(1.0) < 1.0);
    }

    #[test]
    fn one_key_resets_alone() {
        let mut s = state();
        s.settings_persist = false;
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "drawing.section_view", "context": "drawing" }),
        );
        s.run("window.settings", serde_json::json!({ "page": "keymap" }));
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "drawing.section_view", "context": "drawing" }),
        );
        assert!(s.capture_key("j"));
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "annotate.centre_mark", "context": "drawing" }),
        );
        assert!(s.capture_key("q"));
        s.run(
            "settings.reset_key",
            serde_json::json!({ "command": "drawing.section_view" }),
        );
        assert_eq!(
            s.keymap.resolve("s", Some("drawing")),
            Some("drawing.section_view")
        );
        assert_eq!(
            s.keymap.resolve("q", Some("drawing")),
            Some("annotate.centre_mark")
        );
    }

    #[test]
    fn a_new_key_clashes_only_in_its_own_context() {
        let mut s = state();
        s.run("window.settings", serde_json::json!({ "page": "keymap" }));
        // D is Automode Dimension in a drawing: giving it to Note clashes
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "annotate.note", "context": "drawing" }),
        );
        assert!(s.capture_key("d"));
        let (chord, clash) = s.settings_view.as_ref().unwrap().clash.clone().unwrap();
        assert_eq!(chord, "d");
        assert_eq!(clash.command, "annotate.smart_dimension");
        assert!(!clash.shadows);
        s.run("settings.reassign", Value::Null);
        assert_eq!(
            s.keymap.resolve("d", Some("drawing")),
            Some("annotate.note")
        );
        // a key free in the drawing is taken at once, whatever a part does
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "annotate.centre_mark", "context": "drawing" }),
        );
        assert!(s.capture_key("q"));
        assert_eq!(
            s.keymap.resolve("q", Some("drawing")),
            Some("annotate.centre_mark")
        );
        assert_eq!(s.settings.command_keys.len(), 2);
        // Reset All asks first
        s.run("settings.reset_keys", Value::Null);
        assert!(s.settings_view.as_ref().unwrap().confirm_reset);
        assert_eq!(
            s.keymap.resolve("d", Some("drawing")),
            Some("annotate.note")
        );
        // Esc drops the question, Settings stays
        assert!(s.settings_key("escape", None, "escape"));
        assert!(!s.settings_view.as_ref().unwrap().confirm_reset);
        assert_eq!(s.settings.command_keys.len(), 2);
        s.run("settings.reset_keys", Value::Null);
        s.run(
            "settings.reset_keys",
            serde_json::json!({ "confirm": true }),
        );
        assert_eq!(
            s.keymap.resolve("d", Some("drawing")),
            Some("annotate.smart_dimension")
        );
        assert!(s.settings.command_keys.is_empty());
        assert!(!s.settings_view.as_ref().unwrap().confirm_reset);
    }

    /// A key changed replaces that key alone, + adds one,
    /// and the command keeps its others, after a restart too (the bug:
    /// Command Palette moved to ⌘P lost ⌘⇧P). ⌘P is Print's now, so a free key stands in for it: taking a key
    /// another command has asks first, as the last part shows.
    #[test]
    fn rebinding_keeps_the_commands_other_keys() {
        let mut s = state();
        s.run("window.settings", serde_json::json!({ "page": "keymap" }));
        let keys = |s: &AppState| shown_keys(&s.keymap, s.commands.get("window.palette").unwrap());
        assert_eq!(keys(&s), ["cmd-k", "cmd-shift-p"]);
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "window.palette", "context": null, "key": "cmd-k" }),
        );
        assert!(s.capture_key("cmd-j"));
        assert_eq!(keys(&s), ["cmd-j", "cmd-shift-p"]);
        assert_eq!(s.keymap.resolve("cmd-k", Some("model")), None);
        // + adds one, shown first: a key with no modifier leads
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "window.palette", "context": null }),
        );
        assert!(s.capture_key("f9"));
        assert_eq!(keys(&s), ["f9", "cmd-j", "cmd-shift-p"]);
        // a key it has already changes nothing
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "window.palette", "context": null }),
        );
        assert!(s.capture_key("f9"));
        assert_eq!(keys(&s), ["f9", "cmd-j", "cmd-shift-p"]);
        // a key taken from another leaves that one its others
        s.run(
            "settings.capture",
            serde_json::json!({ "command": "annotate.note", "context": "drawing" }),
        );
        assert!(s.capture_key("d"));
        s.run("settings.reassign", Value::Null);
        let note = shown_keys(&s.keymap, s.commands.get("annotate.note").unwrap());
        assert_eq!(note, ["d", "n"]);
        // as the next launch reads them
        let saved = s.settings.clone();
        let mut t = state();
        t.take_settings(saved);
        assert_eq!(keys(&t), ["f9", "cmd-j", "cmd-shift-p"]);
        assert_eq!(
            t.keymap.resolve("d", Some("drawing")),
            Some("annotate.note")
        );
        assert_eq!(
            t.keymap.resolve("n", Some("drawing")),
            Some("annotate.note")
        );
        // Reset gives the palette its own back, the others' stay
        t.run(
            "settings.reset_key",
            serde_json::json!({ "command": "window.palette" }),
        );
        // F too: every keyboard profile has it for Find
        assert_eq!(keys(&t), ["f", "cmd-k", "cmd-shift-p"]);
        assert_eq!(
            t.keymap.resolve("d", Some("drawing")),
            Some("annotate.note")
        );
    }

    /// An older app's bindings, each a command's one key there, read
    /// as they were and written in the new form.
    #[test]
    fn an_older_cads_bindings_read_as_they_were() {
        let mut s = state();
        let mut old = Settings::default();
        old.bindings = vec![
            ("drawing".into(), "j".into(), "drawing.section_view".into()),
            ("".into(), "cmd-p".into(), "window.palette".into()),
        ];
        s.take_settings(old);
        assert!(s.settings.bindings.is_empty());
        assert_eq!(s.settings.command_keys.len(), 2);
        let keys = |id: &str| shown_keys(&s.keymap, s.commands.get(id).unwrap());
        assert_eq!(keys("drawing.section_view"), ["j"]);
        assert_eq!(keys("window.palette"), ["cmd-p"]);
        let json = serde_json::to_value(&s.settings).unwrap();
        assert!(json.get("bindings").is_none(), "never written again");
    }

    /// A file with the older names is read whole, and a change saved over
    /// it keeps the rest; what the user typed is left as it is.
    #[test]
    fn a_file_with_the_older_names_is_read_and_saved_whole() {
        let old = serde_json::json!({
            "keys": older::CAD,
            "last_template": format!("{}:u1", older::PDM),
            (format!("{}_list", older::PDM)): 333.0,
            (older::PDM): {
                "enabled": true,
                "server": format!("{}.example:7341", older::PDM),
                "email": "someone@example.com",
            },
            "command_keys": [{
                "context": "",
                "command": format!("{}.commit", older::PDM),
                "keys": ["cmd-j"],
            }],
            "layouts": {
                "saved": [{ "name": older::PDM }],
                "current": older::PDM,
            },
        });
        let dir = std::env::temp_dir().join(format!("cad-settings-older-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, old.to_string()).unwrap();
        let read = || match Settings::load_from(&path) {
            Loaded::Read(s) => s,
            other => panic!("{other:?}"),
        };
        let holds = |s: &Settings| {
            assert_eq!(s.keys, "cad");
            assert_eq!(s.last_template, "pdm:u1");
            assert_eq!(s.pdm_list, 333.0);
            assert!(s.pdm.enabled);
            assert_eq!(s.pdm.server, format!("{}.example:7341", older::PDM));
            assert_eq!(s.command_keys[0].command, "pdm.commit");
            assert_eq!(s.layouts.current.as_deref(), Some(older::PDM));
            assert_eq!(s.layouts.saved[0].name, older::PDM);
        };
        let base = read();
        holds(&base);
        assert_eq!(base.pdm.email, "someone@example.com");
        let mut ours = base.clone();
        ours.pdm.email = "ada@example.com".into();
        Settings::save_merged(&path, &base, &ours).unwrap();
        let after = read();
        holds(&after);
        assert_eq!(after.pdm.email, "ada@example.com");
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(written.get(older::PDM).is_none(), "written as it is now");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Clear Recent asks on the Start page first; Esc
    /// keeps them.
    #[test]
    fn clear_recent_asks_first() {
        let mut s = state();
        s.settings.recent = vec![crate::files::RecentFile {
            path: "/tmp/cad-test/a.vola".into(),
            kind: "part".into(),
            at: 0,
        }];
        s.run("recent.clear", Value::Null);
        assert!(s.files.ask_clear_recent);
        assert!(s.start_page);
        assert_eq!(s.settings.recent.len(), 1);
        assert!(s.file_question_key("escape", "escape"));
        assert!(!s.files.ask_clear_recent);
        assert_eq!(s.settings.recent.len(), 1);
        s.run("recent.clear", Value::Null);
        assert!(s.file_question_key("enter", "enter"));
        assert!(s.settings.recent.is_empty());
        assert!(!s.files.ask_clear_recent);
    }

    /// A folder of its own for a test's files.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cad-settings-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A settings file cut short is not a first run: it is
    /// kept aside as settings.json.bad, a toast says so, Get Started does
    /// not show, and nothing writes over it.
    #[test]
    fn a_corrupt_settings_file_is_kept_aside_and_said() {
        let dir = scratch("corrupt");
        let path = dir.join("settings.json");
        let cut = r#"{"theme": "tokyo-night", "recent": [{"path": "/tmp/a.FCSt"#;
        std::fs::write(&path, cut).unwrap();
        assert!(matches!(Settings::load_from(&path), Loaded::Unreadable(_)));
        let mut s = state();
        s.read_settings(&path, true);
        assert!(!s.get_started, "not a first run");
        assert!(s.settings.started);
        assert!(!path.exists() || std::fs::read_to_string(&path).unwrap() != cut);
        let aside = dir.join("settings.json.bad");
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), cut);
        let toast = s.toasts.last().expect("a toast");
        assert_eq!(toast.title, "Settings could not be read");
        assert!(
            toast
                .detail
                .as_ref()
                .map(ToString::to_string)
                .as_deref()
                .unwrap()
                .contains("settings.json.bad")
        );
        assert_eq!(toast.file.as_deref(), Some(aside.as_path()));
        // a second one goes beside the first
        std::fs::write(&path, "").unwrap();
        let mut s = state();
        s.read_settings(&path, true);
        assert!(dir.join("settings.json.bad.2").exists());
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), cut);
        // the outputs helper reads, never moves
        std::fs::write(&path, cut).unwrap();
        let mut s = state();
        s.read_settings(&path, false);
        assert!(s.toasts.is_empty() && path.exists());
        // none at all is a first run
        let mut s = state();
        s.read_settings(&dir.join("none.json"), true);
        assert!(s.get_started);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A value of the wrong kind loses its own key only: the rest reads,
    /// keys a newer app wrote stay in the file, the file as it was
    /// is copied aside.
    #[test]
    fn a_bad_value_loses_only_its_key() {
        let dir = scratch("partly");
        let path = dir.join("settings.json");
        let text = r#"{"left_pane": "wide", "zoom_step": 12.0, "from_later": [1, 2],
            "pdm": {"server": 7341, "email": "someone@example.com"}}"#;
        std::fs::write(&path, text).unwrap();
        let Loaded::Partly {
            settings, unread, ..
        } = Settings::load_from(&path)
        else {
            panic!("partly read");
        };
        assert_eq!(unread, ["left_pane", "pdm.server"]);
        assert_eq!(settings.zoom_step, 12.0);
        assert_eq!(settings.left_pane, LEFT_PANE.1);
        assert_eq!(settings.pdm.email, "someone@example.com");
        assert_eq!(settings.pdm.server, DEFAULT_PDM_SERVER);
        let mut s = state();
        s.read_settings(&path, true);
        assert_eq!(s.settings.zoom_step, 12.0);
        assert_eq!(
            s.toasts.last().map(|t| t.title.to_string()).as_deref(),
            Some("Some settings could not be read")
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("settings.json.bad")).unwrap(),
            text
        );
        // written back without what did not read, the rest kept
        let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back["from_later"], serde_json::json!([1, 2]));
        assert!(back.get("left_pane").is_none());
        assert!(matches!(Settings::load_from(&path), Loaded::Read(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A save is whole (a file beside it renamed over it)
    /// and writes only what changed here: two Cads saving in turn
    /// keep each other's changes, the recent files of both.
    #[test]
    fn two_cads_saving_keep_each_others_changes() {
        let dir = scratch("merge");
        let path = dir.join("settings.json");
        let recent = |p: &str| crate::files::RecentFile {
            path: p.into(),
            kind: "part".into(),
            at: 0,
        };
        let mut start = Settings::default();
        start.recent = vec![recent("/tmp/old.vola")];
        Settings::save_merged(&path, &Settings::default(), &start).unwrap();
        // both read it
        let (base_a, base_b) = (start.clone(), start.clone());
        let mut a = start.clone();
        a.theme = "tokyo-night".into();
        a.recent.insert(0, recent("/tmp/a.vola"));
        Settings::save_merged(&path, &base_a, &a).unwrap();
        let mut b = start.clone();
        b.left_pane = 400.0;
        b.recent.insert(0, recent("/tmp/b.vola"));
        b.command_keys.push(CommandKeys {
            context: String::new(),
            command: "window.palette".into(),
            keys: vec!["cmd-p".into()],
        });
        Settings::save_merged(&path, &base_b, &b).unwrap();
        let Loaded::Read(both) = Settings::load_from(&path) else {
            panic!("read whole");
        };
        assert_eq!(both.theme, "tokyo-night", "A's, which B did not change");
        assert_eq!(both.left_pane, 400.0);
        assert_eq!(both.command_keys, b.command_keys);
        let paths: Vec<&str> = both.recent.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["/tmp/b.vola", "/tmp/a.vola", "/tmp/old.vola"]);
        // B forgetting one takes it out, A's stays
        let mut b2 = b.clone();
        b2.recent.retain(|r| r.path != "/tmp/old.vola");
        Settings::save_merged(&path, &b, &b2).unwrap();
        let Loaded::Read(after) = Settings::load_from(&path) else {
            panic!("read whole");
        };
        let paths: Vec<&str> = after.recent.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["/tmp/a.vola", "/tmp/b.vola"]);
        // nothing half-written is left beside it
        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A library file from before categories, in the Materials folder,
    /// loads with its own entries and the app's categories and new
    /// built-ins, and saves in the new format.
    #[test]
    fn an_old_library_file_loads_upgraded_and_saves_new() {
        use cad_core::materials::{FORMAT, LookKind};
        let dir = std::env::temp_dir().join(format!(
            "cad-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dir_s = dir.to_string_lossy().to_string();
        std::fs::write(
            library_path(&dir_s),
            r##"{"materials": [
                {"name": "Oak", "look": {"color": "#a87d50", "metallic": 0.0, "roughness": 0.68}, "density": 750.0},
                {"name": "Pearwood", "folder": "Mine", "look": {"color": "#5c4033", "metallic": 0.0, "roughness": 0.6}, "density": 650.0}
              ],
              "finishes": [],
              "folders": [{"kind": "material", "name": "Mine"}]}"##,
        )
        .unwrap();
        let lib = load_library(&dir_s).unwrap();
        assert_eq!(lib.format, FORMAT);
        // its folder is a category now
        let pearwood = lib.material("Pearwood").unwrap();
        assert_eq!(pearwood.folder, None);
        assert_eq!(
            lib.category(&pearwood.categories[0])
                .map(|c| c.name.as_str()),
            Some("Mine")
        );
        assert_eq!(
            lib.categories_of(LookKind::Material, "Oak").unwrap(),
            ["woods"]
        );
        assert_eq!(lib.material("Balsa").unwrap().density, 160.0);
        save_library(&dir_s, &lib).unwrap();
        let text = std::fs::read_to_string(library_path(&dir_s)).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["format"], FORMAT);
        assert!(json["categories"].as_array().is_some_and(|c| !c.is_empty()));
        assert_eq!(load_library(&dir_s).unwrap(), lib);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drawing_defaults_follow_the_standard() {
        let mut s = state();
        s.run(
            "settings.set",
            serde_json::json!({ "key": "standard", "value": "ansi" }),
        );
        assert_eq!(s.settings.projection, Projection::Third);
        assert_eq!(s.drawing_defaults.paper, Paper::Tabloid);
        assert_eq!(s.settings.units, cad_core::units::LengthUnit::In);
        // and inches their .123, a unit's decimals with it
        assert_eq!(s.settings.precision, 3);
        s.run(
            "settings.set",
            serde_json::json!({ "key": "units", "value": "mm" }),
        );
        assert_eq!(s.settings.precision, 1);
        s.run(
            "settings.set",
            serde_json::json!({ "key": "precision", "value": "2" }),
        );
        s.run(
            "settings.set",
            serde_json::json!({ "key": "units", "value": "mm" }),
        );
        assert_eq!(s.settings.precision, 2, "the same unit again keeps them");
    }

    /// A Settings saved before Precision reached a
    /// dimension starts new drawings at its units' decimals; one saved
    /// since keeps its own.
    #[test]
    fn an_older_settings_precision_is_its_units() {
        let old = read_file(r#"{"standard": "ansi", "inches": true, "precision": 1}"#);
        assert_eq!(old.precision, 3);
        let mut now = Settings::default();
        now.units = cad_core::units::LengthUnit::In;
        now.precision = 2;
        let back = read_file(&serde_json::to_string(&now).unwrap());
        assert_eq!(back.precision, 2);
    }

    /// The snap switches are kept in Settings, so the next
    /// launch's sketches snap as they were left; a Settings saved before
    /// them has them all on.
    #[test]
    fn the_snap_switches_are_kept_in_settings() {
        use crate::sketch_edit::Snaps;
        let mut s = state();
        s.settle();
        assert_eq!(s.settings.sketch_snaps, Snaps::default());
        s.run("selection.set", json!({ "object": "XY_Plane" }));
        s.run("sketch.new", Value::Null);
        s.settle();
        s.run("sketch.snap_points", Value::Null);
        s.run("sketch.snap_inference", Value::Null);
        let kept = s.settings.sketch_snaps;
        assert_eq!(
            kept,
            Snaps {
                points: false,
                curves: true,
                inference: false
            }
        );
        let text = serde_json::to_string_pretty(&s.settings).unwrap();
        let back = read_json(&text);
        assert_eq!(back.sketch_snaps, kept);
        // the next launch, and its first sketch
        let mut next = state();
        next.settle();
        next.take_settings(back);
        next.run("selection.set", json!({ "object": "XY_Plane" }));
        next.run("sketch.new", Value::Null);
        next.settle();
        assert_eq!(next.sketch_editor().map(|e| e.snaps), Some(kept));
        // saved before the switches were kept: all on
        let mut raw: Value = serde_json::from_str(&text).unwrap();
        raw.as_object_mut().unwrap().remove("sketch_snaps");
        let older = read_json(&raw.to_string());
        assert_eq!(older.sketch_snaps, Snaps::default());
    }
}
