//! # cad-ui
//!
//! GPUI views. Rules:
//! - Views are thin. State lives in `AppState`; views read it and dispatch
//!   commands. No kernel calls from a view, no geometry maths in a view.
//! - Colours come from `cad_theme::Theme` through [`theme_bridge`].
//! - The viewport is a GPUI element whose pixels come from
//!   `cad_render` through GPUI CE's shared wgpu device
//!   (`gpui_ce_wgpu::WgpuContextHandle`).
//!
//! The shell is an island layout, the command bar over the viewport. Only
//! the blank part -> sketch flow is built so far.
//!
//! Modules:
//! - [`app_state`]: the one mutable application state (documents, modes,
//!   selection, camera, kernel jobs) and the command handler. No GPUI.
//! - [`viewport_scene`]: what the viewport draws per mode. No GPUI.
//! - [`busy`]: a long kernel task holds the app: which
//!   jobs the app waits on, when the hold shows, what still runs. No GPUI.
//! - [`engine`]: the engine starting behind the window, one that could
//!   not start or keeps stopping, and failures in the app's words. No GPUI.
//! - [`shell`]: the window layout, title bar, status bar, key dispatch.
//! - [`command_bar`], [`feature_tree`], [`properties`]: the islands.
//! - [`viewport`]: the 3D view element and its overlays (labels, prompts,
//!   navigator).
//! - [`kit`], [`assets`], [`theme_bridge`]: icons, fonts, colours, small
//!   building blocks.
//! - [`extension_state`], [`extension_views`]: extensions' tabs:
//!   their state and requests, and their panes, bar and legends drawn from
//!   the views they send. [`extension_motion`], [`extension_motion_views`]:
//!   their motion layers played in the view (the playhead, the camera, the
//!   posed part; the playback bar, the scrubber).
//! - [`pdm_state`] and the `pdm_*` modules: the PDM, the app's
//!   PDM: the connection, what the documents are in it, its
//!   tab, pane and dialogs.
//! - [`harness`]: `--script` / `--screenshot` runner for agents and CI
//!   (`harness` cargo feature); [`targets`], what its
//!   scripts click by name.
//! - [`logging`]: the log file, its level, the panic hook. No GPUI.

mod agent_sessions;
pub mod app_bar_custom;
pub mod app_entity_library;
pub mod app_entity_template;
pub mod app_font_list;
pub mod app_icon;
pub mod app_part_templates;
pub mod app_state;
pub mod app_units;
pub mod app_update;
pub mod app_update_views;
pub mod assembly_datums;
pub mod assembly_edit;
pub mod assembly_grab;
pub mod assembly_panels;
pub mod assembly_state;
pub mod assets;
pub mod bar_custom;
pub mod bar_custom_views;
pub mod bar_layout;
pub mod busy;
pub mod clock;
pub mod command_bar;
pub mod configurations_view;
pub mod context_menu;
pub mod controls;
pub mod curves_fit;
pub mod curves_fit_view;
pub mod curves_move;
pub mod curves_move_view;
pub mod display_states_view;
pub mod dock_views;
pub mod docks;
pub mod drawing_assembly;
pub mod drawing_canvas;
pub mod drawing_edit;
pub mod drawing_files;
pub mod drawing_flat;
pub mod drawing_panels;
pub mod drawing_revision_views;
pub mod drawing_revisions;
pub mod drawing_sketch;
pub mod drawing_state;
pub mod drawing_symbol_views;
pub mod drawing_symbols;
#[cfg(test)]
mod edit_round_trip_tests;
pub mod engine;
pub mod engines;
pub mod evaluate;
pub mod evaluate_panels;
pub mod exploded;
pub mod exploded_view;
pub mod export;
pub mod expression_view;
pub mod extension_axis;
pub mod extension_motion;
pub mod extension_motion_views;
pub mod extension_refusal;
pub mod extension_refusal_views;
pub mod extension_sections;
pub mod extension_state;
pub mod extension_views;
pub mod feature_bodyops;
pub mod feature_curve;
pub mod feature_cut;
pub mod feature_draft;
pub mod feature_edit;
pub mod feature_extrude;
pub mod feature_extrude_panel;
pub mod feature_move;
pub mod feature_ops;
pub mod feature_ops_panel;
pub mod feature_overlay;
pub mod feature_patterns;
pub mod feature_refgeom;
pub mod feature_sheet;
mod feature_surface;
pub mod feature_sweep;
pub mod feature_tree;
pub mod field_clipboard;
pub mod field_mouse;
pub mod file_views;
pub mod files;
#[cfg(feature = "harness")]
mod film;
#[cfg(feature = "harness")]
mod film_picture;
pub mod fit_row;
pub mod flexible;
#[cfg(test)]
mod frame_budget_tests;
pub mod free_views;
pub mod freestyle;
#[cfg(test)]
mod gesture_tests;
pub mod get_started_view;
pub mod gizmo_use;
pub mod gizmos;
pub mod harness;
mod harness_pdm;
pub mod icon_look;
pub mod import_edit;
pub mod import_panel;
pub mod in_context_view;
mod in_sight;
pub mod insert_list;
pub mod interface_view;
pub mod interference;
pub mod interference_panel;
pub mod key_layouts;
pub mod key_presets;
pub mod kit;
pub mod library_views;
pub mod load_step;
pub mod logging;
pub(crate) mod look_controls;
pub mod look_edit;
pub(crate) mod look_edit_views;
pub mod look_library;
pub mod look_preview;
pub mod look_tree;
pub(crate) mod mate_reach;
pub mod menus;
pub mod mesh_quality;
pub mod move_preview;
pub mod navigation;
pub mod open_rebuild;
pub mod open_rebuild_view;
pub mod outline_drag;
pub mod palette;
#[cfg(test)]
mod pane_sketch_tests;
pub mod part_panels;
pub mod part_state;
pub mod part_variables;
pub mod path_pick;
pub mod pattern_gizmo;
pub mod pdm_admin;
pub mod pdm_admin_views;
mod pdm_as_it_was;
pub mod pdm_branches;
pub mod pdm_browse;
pub mod pdm_browse_views;
pub mod pdm_cloud;
pub mod pdm_cloud_delete;
pub mod pdm_cloud_delete_views;
pub mod pdm_cloud_views;
pub mod pdm_compare;
pub mod pdm_compare_views;
pub mod pdm_dialogs;
pub mod pdm_diff;
pub mod pdm_diff_assembly;
pub mod pdm_doc_views;
pub mod pdm_docs;
#[cfg(test)]
mod pdm_first_run_tests;
pub mod pdm_found;
pub mod pdm_graph;
pub mod pdm_here;
pub mod pdm_here_views;
pub mod pdm_inspector;
pub mod pdm_interfaces;
pub mod pdm_join;
pub mod pdm_keychain;
pub mod pdm_link;
pub mod pdm_local;
pub mod pdm_marks;
pub mod pdm_merge;
pub(crate) mod pdm_merge_assembly;
mod pdm_merge_configurations;
pub mod pdm_merge_drawing;
pub mod pdm_merge_leave;
mod pdm_merge_looks;
pub(crate) mod pdm_merge_models;
pub mod pdm_merge_rows;
pub mod pdm_merge_script;
mod pdm_merge_sheet;
pub mod pdm_merge_start;
pub mod pdm_merge_view;
pub mod pdm_moved;
pub mod pdm_others;
pub mod pdm_own;
pub mod pdm_own_views;
pub mod pdm_pane;
pub mod pdm_queue;
pub mod pdm_queue_views;
pub mod pdm_recent;
pub mod pdm_refs;
pub mod pdm_refs_views;
pub mod pdm_release;
pub mod pdm_release_views;
pub mod pdm_releases;
pub mod pdm_script_diff;
pub mod pdm_server_job;
pub mod pdm_servers;
pub mod pdm_servers_views;
pub mod pdm_settings_view;
pub mod pdm_state;
pub mod pdm_tab;
#[cfg(test)]
mod pdm_tests;
pub mod pdm_time;
pub mod pdm_transfer_views;
pub mod pdm_transfers;
pub mod pdm_tree;
pub mod pdm_tree_view;
pub mod pdm_trouble;
pub mod pdm_updating;
pub mod pdm_version;
pub mod pdm_view;
pub mod pdm_ways;
pub mod pdm_ways_views;
pub mod pdm_work;
pub mod pdm_worker;
pub mod perf;
pub mod pick_box;
#[cfg(test)]
mod pick_rules_tests;
pub mod picks;
pub mod print_panel;
pub mod process;
pub mod properties;
pub mod properties_panel;
pub(crate) mod quick_views;
pub mod recovery;
pub mod ref_image_view;
pub mod ref_images;
pub mod refgeom_view;
#[cfg(test)]
mod rollback_folder_tests;
pub mod scale_labels;
pub mod section_cut;
pub mod section_views;
#[cfg(test)]
mod select_filter_tests;
pub mod settings;
pub mod settings_view;
pub mod sheet_bends;
pub mod sheet_checks;
pub mod sheet_tables;
pub mod sheet_templates;
pub mod sheet_thumbnail;
pub mod sheet_view;
pub mod shell;
#[cfg(test)]
mod sketch_gesture_tests;
pub mod sub_assembly;
pub mod sub_assembly_view;
mod system_language;
pub mod template_docs;
pub mod template_views;
pub mod templates_view;
pub mod virtual_docs;
// Show Me How: the plan an agent sent, and where the user is in it
pub mod app_algo_args;
pub mod app_component_args;
pub mod app_omarchy;
pub mod app_script_file;
pub mod app_script_run;
pub mod app_script_view;
pub mod arguments_panel;
pub mod component_args_view;
pub mod recent_pictures;
pub mod script_editor;
pub mod show_me;
pub mod show_me_view;
pub mod single_instance;
pub mod sketch_docks;
pub mod sketch_edit;
pub mod sketch_overlay;
pub mod sketch_pane;
pub mod sketch_panel;
pub mod sketch_space;
pub mod start_page;
pub mod start_search;
pub mod style_chips;
pub mod tab_drag;
pub mod tab_order;
pub mod targets;
pub mod terminal_view;
pub mod terminals;
pub mod text_field;
pub mod theme_bridge;
pub mod theme_picker;
pub mod tool_bind;
pub mod tool_lit;
pub mod tool_model;
pub mod tool_panel;
pub mod tool_words;
pub mod transform_frame;
#[cfg(test)]
mod unchanged_tests;
pub mod value_field;
pub mod variable_list;
pub mod variable_list_view;
pub mod variables_panel;
pub mod view_banners;
pub mod viewport;
pub mod viewport_scene;
pub mod window_shell;
pub mod windows;

use gpui::{App, AppContext, px, size};
use gpui_platform::application;

/// Launch options from the command line.
#[derive(Clone, Debug, Default)]
pub struct LaunchOptions {
    /// Theme id from `cad_theme::builtin`.
    pub theme: Option<String>,
    /// Use the in-process mock kernel instead of the engine.
    pub mock_kernel: bool,
    /// Document to open at startup.
    pub open: Option<std::path::PathBuf>,
    /// Put the window far off-screen (still rendered; nothing flashes).
    pub offscreen: bool,
    /// Window size in points; default 1400x900.
    pub window_size: Option<(f32, f32)>,
    /// Script/screenshot harness; needs the `harness` cargo feature.
    pub harness: Option<harness::HarnessOptions>,
    /// The outputs helper (`cad --outputs`): no window, makes the
    /// release outputs this computer owes and stops (`pdm_queue`).
    pub outputs: bool,
}

/// The outputs helper (`cad --outputs`): makes
/// the release outputs this computer owes with an engine of its own and no
/// window, and returns once none is left (or the PDM is off, or it was
/// without the server, or its list, for a while). The exit code.
pub fn run_outputs(options: LaunchOptions) -> i32 {
    use std::time::{Duration, Instant};
    let options = LaunchOptions {
        outputs: true,
        ..options
    };
    let mut s = match app_state::AppState::new(&options) {
        Ok(s) => s,
        Err(e) => {
            log::error!("cad --outputs: {e:#}");
            return 1;
        }
    };
    s.pdm_become_maker();
    let mut away_since: Option<Instant> = None;
    loop {
        let now = Instant::now();
        s.tick(now);
        // the engine starts behind the helper too
        if let app_state::KernelStatus::Down(down) = &s.kernel_status {
            log::error!(
                "cad --outputs: {}: {} {}",
                engine::COULD_NOT_START,
                down.reason.english(),
                down.details
            );
            return 1;
        }
        if s.pdm.queue.finished || !s.pdm.on() {
            break;
        }
        // online without its list, it makes nothing, and the lock it holds
        // keeps every other helper out
        if s.pdm.online() && s.pdm.queue.loaded {
            away_since = None;
        } else if now.duration_since(*away_since.get_or_insert(now)) > Duration::from_secs(600) {
            log::warn!(
                "cad --outputs: ten minutes without {}; stopping",
                if s.pdm.online() {
                    "the release queue"
                } else {
                    "the server"
                }
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    s.pdm_queue_helper_done();
    0
}

/// Runs the application. Never returns.
pub fn run(options: LaunchOptions) {
    #[cfg(not(feature = "harness"))]
    if options.harness.is_some() {
        eprintln!("cad: --script/--screenshot need a build with `--features harness`");
        std::process::exit(2);
    }
    // extensions' icons are assets too: GPUI lists them once, now
    let extensions = cad_extension::discovery::manifests(&cad_extension::host::default_dirs());
    for m in &extensions {
        log::info!("extension {}: {}", m.id, m.dir.display());
    }
    assets::set_extension_dirs(extensions.into_iter().map(|m| (m.id, m.dir)).collect());
    let windowed = !options.offscreen && options.harness.is_none();
    // asked to quit from outside: as Quit, unsaved work asked about; off screen
    // nobody can answer, and such copies stayed running
    if windowed {
        files::quit_on_term();
    }
    let app = application().with_assets(assets::Assets);
    // Off-screen runs (the harness, the visual tests) must not take the
    // keyboard or the mouse from whoever is at the machine: no Dock icon,
    // never the active app, and the window opens unfocused. The harness
    // delivers input to the window directly, so it does not need focus.
    // (macOS's alone: elsewhere an off-screen window takes no focus anyway)
    #[cfg(target_os = "macos")]
    let app = if options.offscreen {
        app.with_activation_policy(gpui::MacActivationPolicy::Accessory)
    } else {
        app
    };
    // an invitation's link (`<app id>://join?…`), opened from its page
    app.on_open_urls(pdm_join::opened);
    app.run(move |cx: &mut App| {
        // a downloaded update first, where the person chose that: nothing is
        // open yet. macOS has handed over the files it was opened with by now
        if options.harness.is_none() && app_update::install_at_start(options.open.as_deref()) {
            std::process::exit(0);
        }
        // a quit macOS asks for, as Quit
        #[cfg(target_os = "macos")]
        if windowed {
            files::ask_before_terminating();
        }
        let fonts = assets::FONTS
            .iter()
            .map(|bytes| std::borrow::Cow::Borrowed(*bytes))
            .collect();
        if let Err(error) = cx.text_system().add_fonts(fonts) {
            log::warn!("could not load the bundled fonts: {error:#}");
        }
        // gpui-ce's gpui-component, for the Script panel's code editor: its theme and its controls' keys, each bound
        // in its own key context
        gpui_component::init(cx);
        // an engine that cannot start is no reason to stop: the window
        // opens and says why
        let state = match app_state::AppState::new(&options) {
            Ok(state) => state,
            Err(e) => {
                log::error!("cad: {e:#}");
                std::process::exit(1);
            }
        };
        let state = cx.new(|_| state);
        let (w, h) = options.window_size.unwrap_or((1400.0, 900.0));
        let window_size = size(px(w), px(h));
        window_shell::set_offscreen(options.offscreen);
        let bounds = window_shell::bounds(window_size, cx);
        let window = cx
            .open_window(
                window_shell::options(bounds, !options.offscreen),
                |window, cx| {
                    cx.new(|cx| {
                        shell::Workspace::new(state.clone(), windows::WinId::PRIMARY, window, cx)
                    })
                },
            )
            .expect("open main window");
        window_shell::register(windows::WinId::PRIMARY, window, cx);
        #[cfg(target_os = "macos")]
        window_shell::hold_offscreen_size(windows::WinId::PRIMARY, window_size);
        // `activate(false)` still activates (it only means "politely");
        // an off-screen run must not activate at all. It has no Dock icon
        // either, so only a run on screen sets the app's.
        if !options.offscreen {
            app_icon::set();
            cx.activate(true);
        }
        #[cfg(feature = "harness")]
        if let Some(harness) = options.harness.clone() {
            harness::runner::schedule(cx, window, state, harness);
        }
        #[cfg(not(feature = "harness"))]
        let _ = window;
    });
}
