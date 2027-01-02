//! The initial command vocabulary. Titles use the common CAD words; key
//! defaults lean on single-letter sketch shortcuts.
//!
//! A command's title is in the catalogue, by its id:
//! `cad-words/locales/en-GB/commands.ftl`, or `commands-internal.ftl`
//! for an internal or debug command (`cmd-` and the id, its dots as dashes:
//! `cmd-file-new = New Part`). A command added here adds its title there; a
//! test checks that every command has a title and every title a command.

use crate::command::{Category, CommandId, CommandSpec, DrawingTool as Tool, When};

/// A command of Volastra's own: its title and the keywords the palette
/// finds it by are the catalogue's, by its id (`commands.ftl`).
const fn cmd(
    id: &'static str,
    category: Category,
    default_keys: &'static [&'static str],
    when: When,
) -> CommandSpec {
    CommandSpec {
        id: CommandId(id),
        extension_title: None,
        category,
        extension_keywords: &[],
        default_keys,
        when,
    }
}

pub fn all() -> Vec<CommandSpec> {
    use Category::*;
    use When::*;
    vec![
        // --- file
        cmd("file.new", File, &["cmd-n"], Always),
        cmd("file.showcase", File, &[], Always),
        cmd("file.surface_showcase", File, &[], Always),
        // rows of surfaces Velarium joins and fills
        cmd("file.velarium_showcase", File, &[], Always),
        // a part written as a script: only where the
        // engine has them (`algo::CAPABILITY`)
        cmd("file.new_algo", File, &[], Always),
        // the script as the editor has it, run (on a key, never on its own)
        cmd("algo.run", Edit, &["cmd-r"], AlgoActive),
        // the run under way stopped where it is: what it built so far
        // shows, as for a script that fails
        cmd("algo.stop", Edit, &["escape"], AlgoRunning),
        // the part as the script made it up to the cursor's line, and
        // whole again
        cmd("algo.build_to_here", Edit, &[], AlgoActive),
        cmd("algo.build_all", Edit, &[], AlgoActive),
        // {object, element}: a double-click on a face, the line that made it
        cmd("algo.go_to_line", Internal, &[], AlgoActive),
        // {element}: a click in the view while the editor has the focus, its
        // query written where the cursor is
        cmd("algo.write_query", Internal, &[], AlgoActive),
        // {element}: a double-click whose first click wrote the face's query
        cmd("algo.take_back_query", Internal, &[], AlgoActive),
        // an algorithmic part's arguments: the part as another set
        // makes them, what shows, never a change
        cmd("algo.reset_arguments", Edit, &[], AlgoActive),
        // {name, value}: a switch, a segment or a menu's choice
        cmd("algo.set_argument", Internal, &[], AlgoActive),
        // {name}: its field opened to type in
        cmd("algo.edit_argument", Internal, &[], AlgoActive),
        // an algorithmic part's use in an assembly:
        // {component, at} opens its arguments' popover, {close} closes it
        cmd("assembly.arguments", Internal, &[], AssemblyActive),
        // {component, name}: its field opened
        cmd("assembly.edit_argument", Internal, &[], AssemblyActive),
        // {component, name, value}: a switch, a segment or a choice
        cmd("assembly.set_argument", Internal, &[], AssemblyActive),
        // {component}: every argument its default
        cmd("assembly.reset_arguments", Internal, &[], AssemblyActive),
        // {component, name}: an argument that follows a variable follows
        // nothing, keeping its value
        cmd("assembly.unlink_argument", Internal, &[], AssemblyActive),
        // {component, name}: an argument varies by configuration, the table
        // opening at it
        cmd("configuration.vary_argument", Internal, &[], AssemblyActive),
        // an assembly of parts
        cmd("file.new_assembly", File, &[], Always),
        cmd("file.assembly_showcase", File, &[], Always),
        // parts, drawings and assemblies; a STEP file opens as a new part
        // made from it
        cmd("file.open", File, &["cmd-o"], Always),
        cmd("file.save", File, &["cmd-s"], DocumentOpen),
        cmd("file.save_as", File, &["cmd-shift-s"], DocumentOpen),
        // {"why"}: a Save panel macOS could not show,
        // said in the status bar; the panel's views run it
        cmd("file.panel_failed", Internal, &[], Always),
        cmd("file.close", File, &["cmd-w"], Always),
        cmd("file.quit", File, &["cmd-q"], Always),
        // STEP, STL or 3MF of the part's bodies: the
        // dialog; its controls run the internal part.export_*
        cmd("file.export_part", File, &["cmd-e"], PartModel),
        // an assembly's components as STEP: the same dialog, its meshes
        // greyed saying why
        cmd("file.export_assembly", File, &["cmd-e"], AssemblyActive),
        // the question before writing over a file:
        // {"answer": "replace"|"save_as"|"cancel"}
        cmd("file.replace_answer", Internal, &[], Always),
        // {"format": "step"|"stl"|"3mf", "bodies": "all"|"selected",
        // "quality": "coarse"|"standard"|"fine", "per_body": bool}
        cmd("part.export_option", Internal, &[], PartOpen),
        // {"path"} or none (next to the part), {"save_as": true}: the
        // native Save panel first; a file there already is asked about
        // unless {"replace": true} or {"panel": true} (the panel asked)
        cmd("part.export_run", Internal, &[], PartOpen),
        cmd("part.export_close", Internal, &[], PartOpen),
        // {"path"}: that file; without, the recent files (start page)
        cmd("file.open_recent", File, &[], Always),
        // {"which": "all" | "computer" | "pdm"}: the start page's
        // Recent, all its rows or one side's
        cmd("recent.show", Internal, &[], Always),
        // {"path"} or {"item"}: a recent file's or the PDM item's row action
        cmd("recent.remove", Internal, &[], Always),
        // {"model", "path"?}: a drawing's model pointed at its part's
        // file (the Models tab's Locate…)
        cmd("drawing.locate_model", Internal, &[], DrawingActive),
        // {"view"?}: the part or assembly a drawing's view shows, its tab
        // (opened from its file when closed); the view's right-click menu
        cmd("drawing.open_model", Internal, &[], DrawingActive),
        // {} opens the autosaves of a session that stopped; {"discard":
        // true} throws them away; {"later": true} asks next launch. The
        // recovery offer's buttons: never in the palette, where it had
        // nothing to recover
        cmd("file.recover", Internal, &[], Always),
        // recovery for scripts and tests: where it lives, a copy now, a
        // kernel stopped as a crash would stop it
        cmd("debug.recovery_root", Debug, &[], Always),
        cmd("debug.autosave", Debug, &[], Always),
        // a PDM server of the script's own (harness builds): a
        // throwaway Postgres, a made-up organisation, signed out
        cmd("debug.pdm_server", Debug, &[], Always),
        // the script's server heard as speaking another version of the API
        // transfers mid-way, as the client would tell them (scripts)
        cmd("debug.pdm_transfers", Debug, &[], Always),
        // a release's outputs part way through, as a maker leaves them
        // (scripts)
        cmd("debug.pdm_queue", Debug, &[], Always),
        cmd("debug.pdm_mismatch", Debug, &[], Always),
        // the projects dropped while green, as a reconnect's dropped reads
        // left them: the app asks for them again
        cmd("debug.pdm_drop_projects", Debug, &[], Always),
        // a release of an item's newest version asked of the server as it
        // is, the app's own refusals before it left out
        cmd("debug.pdm_release_newest", Debug, &[], Always),
        // this computer's PDM files heard as open in another copy of the app
        cmd("debug.pdm_busy", Debug, &[], Always),
        // the clipboard a script pastes from and copies to, never the
        // user's
        cmd("debug.clipboard", Debug, &[], Always),
        // a toast of each kind, to see how long each stays
        cmd("debug.toast", Debug, &[], Always),
        // a stand-in for who an invitation is for: Join's second screen
        // without an admin's link to paste
        cmd("debug.pdm_invited", Debug, &[], Always),
        // the server's address answered by another organisation's server
        cmd("debug.pdm_elsewhere", Debug, &[], Always),
        // stand-ins for the PDM servers running on this computer
        cmd("debug.pdm_servers", Debug, &[], Always),
        // the PDM's next start refused, as its runtime failing would
        cmd("debug.pdm_no_start", Debug, &[], Always),
        // an address where something listens and never answers
        cmd("debug.pdm_silent", Debug, &[], Always),
        // a scratch file written by "another program":
        // {"path"}, its time moved on
        cmd("debug.touch_file", Debug, &[], Always),
        cmd("debug.update", Debug, &[], Always),
        // {"frames"?, "window"?}: how long the open model takes to draw,
        // turned once round in so many frames, or the whole window with it
        cmd("debug.frame_times", Debug, &[], Always),
        // {"path"}: the open sketch's state written as JSON, for a
        // script to read its numbers
        cmd("debug.sketch_state", Debug, &[], SketchActive),
        // {"ops"}: sketch ops applied as they are, one undo step, for a
        // script to make what no tool makes (a text whose font is not on
        // this computer)
        cmd("debug.sketch_apply", Debug, &[], SketchActive),
        // {"id"}: a sketch dimension's field opened, as a double-click
        // opens it, for a script to type into
        cmd("debug.edit_dimension", Debug, &[], SketchActive),
        // a scratch folder emptied for a script (Set Up on This Computer's)
        cmd("debug.fresh_dir", Debug, &[], Always),
        // {"action", "args", "doc"?}: asked as a script asks over the
        // socket, its answer logged if refused: a harness script shows a
        // Show Me How plan
        cmd("debug.script", Debug, &[], Always),
        cmd("debug.kill_kernel", Debug, &[], Always),
        // the app panics, as a bug would ({"abort": true}: aborts with no
        // panic, as an Objective-C exception would), to try the log's
        // panic hook and signal handler
        cmd("debug.catch_panics", Debug, &[], Always),
        cmd("debug.panic", Debug, &[], Always),
        // an engine that is not running: one that could not start
        // or kept stopping starts again, the parts opened
        // again; the engine card's Try Again and the toast's Restart
        cmd("engine.restart", Window, &[], Always),
        // the engine card's Details: what the engine said
        cmd("engine.details", Internal, &[], Always),
        // {"fail": kind} or {"start": "held"|"release"}: the engine
        // started again as a script poses it
        cmd("debug.engine", Debug, &[], Always),
        // the hold's Stop: a task that has held the app for
        // a while ends with the engine, which starts again
        cmd("task.stop", Internal, &[], Always),
        cmd("recent.clear", File, &[], Always),
        // --- edit
        cmd("edit.undo", Edit, &["cmd-z"], DocumentOpen),
        // a sketch's curves (a part's or a drawing's), a drawing's items
        // and an assembly's components, the keys global
        // to reach them all; components are never cut
        cmd("edit.copy", Edit, &["cmd-c"], Clipboard),
        cmd("edit.cut", Edit, &["cmd-x"], Cuttable),
        cmd("edit.paste", Edit, &["cmd-v"], Clipboard),
        // a value shown (an area, a length, a mass) onto the clipboard, a
        // click on it in the properties pane or Measure and Mass
        // Properties: {"text", "key"?: the row that says
        // Copied}
        cmd("edit.copy_value", Internal, &[], Always),
        cmd("edit.duplicate", Edit, &["cmd-d"], Clipboard),
        cmd("edit.redo", Edit, &["cmd-shift-z"], DocumentOpen),
        cmd(
            "edit.delete",
            Edit,
            // X, everywhere, and the Mac's Delete and forward delete
            // beside it; hints show X (`Keymap::keys_for`)
            &["x", "backspace", "delete"],
            DocumentOpen,
        ),
        // Confirm Delete, the question a
        // delete that breaks features asks: {"answer": "delete" (what is
        // ticked) | "all" | "only" | "cancel"}, and {"sketches": bool},
        // whether the absorbed sketches go too, {"children": bool}, Delete
        // children, {"object", "delete": bool}, one child ticked or not
        cmd("edit.delete_answer", Internal, &[], PartOpen),
        cmd("edit.delete_option", Internal, &[], PartOpen),
        cmd(
            "edit.rebuild",
            Edit,
            &["cmd-b", "cmd-r"],
            // not in a sketch, a drawing or an extension's tab, where it
            // refused: greyed there with why
            Modelling,
        ),
        // --- view
        cmd("view.fit", View, &["f"], DocumentOpen),
        cmd("view.fit_selection", View, &["shift-f"], ZoomableSelection),
        // the view moves to a sketch a feature being edited uses: {sketch}
        cmd("view.go_to_sketch", Internal, &[], PartModel),
        cmd("view.isometric", View, &["home"], View3d),
        cmd("view.front", View, &["ctrl-1"], View3d),
        cmd("view.back", View, &["ctrl-2"], View3d),
        cmd("view.left", View, &["ctrl-3"], View3d),
        cmd("view.right", View, &["ctrl-4"], View3d),
        cmd("view.top", View, &["ctrl-5"], View3d),
        cmd("view.bottom", View, &["ctrl-6"], View3d),
        cmd(
            "view.normal_to",
            View,
            // Space too: a plane or
            // flat face selected is then what a 3D sketch and Freeform's Curves
            // draw on, while the view stays normal to it
            &["ctrl-8", "space"],
            View3d,
        ),
        // The arrow keys turn the view:
        // 15 degrees, 90 with Shift, and Alt rolls it about the line of
        // sight; as a drag turns it, so Left turns the model left. In a
        // part and an assembly (keys global, as Rebuild's), never over
        // a sketch, a drawing or an extension's tree, whose arrows are
        // their own.
        cmd("view.rotate_left", View, &["left"], Modelling),
        cmd("view.rotate_right", View, &["right"], Modelling),
        cmd("view.rotate_up", View, &["up"], Modelling),
        cmd("view.rotate_down", View, &["down"], Modelling),
        cmd("view.rotate_left_90", View, &["shift-left"], Modelling),
        cmd("view.rotate_right_90", View, &["shift-right"], Modelling),
        cmd("view.rotate_up_90", View, &["shift-up"], Modelling),
        cmd("view.rotate_down_90", View, &["shift-down"], Modelling),
        cmd("view.roll_left", View, &["alt-left"], Modelling),
        cmd("view.roll_right", View, &["alt-right"], Modelling),
        cmd("view.toggle_perspective", View, &[], View3d),
        cmd("view.toggle_edges", View, &[], View3d),
        // every sketch, and Freeform's Curves, hidden from the view at once,
        // as Edges hides the edges (View Sketches); Freeform's
        // alone, Features mode
        // showing each sketch by its own Hide and Show
        cmd("view.toggle_sketches", View, &[], FreePart),
        // every plane, sketch, axis, point, curve and reference image hidden
        // from the view at once, the bodies alone left (Hide All Types): a
        // view of the part, each one's own Hide and Show left as they are
        cmd("view.toggle_references", View, &[], View3d),
        // folded or flat is a view of the part, never a change to it
        cmd("view.toggle_flat_pattern", View, &[], View3d),
        cmd("view.toggle_render", View, &[], View3d),
        // View Settings, Shadows in Shaded Mode
        // and Ambient Occlusion
        cmd("view.toggle_shadows", View, &[], View3d),
        // a floor under the part catching its shadows and occlusion
        cmd("view.toggle_ground", View, &[], View3d),
        cmd("view.toggle_occlusion", View, &[], View3d),
        // {"environment": an id | null (the studio)}: the Render look lit
        // by it; without, the view's menu of them opens
        cmd("view.environment", View, &[], View3d),
        cmd("view.matcap", View, &[], View3d),
        // zebra stripes on, and back to the look before them
        cmd("view.toggle_zebra", View, &[], View3d),
        cmd("view.toggle_planes", View, &["p"], ModelMode),
        // the origin's dot hidden or shown: a part's (its Origin row's Hide
        // and Show) or an assembly's own
        cmd("view.toggle_origin", View, &[], ModelMode),
        // the sketch's grid, drawn face-on: in a sketch only, where it
        // shows; the model has no grid
        cmd("view.toggle_grid", View, &[], SketchActive),
        // --- selection
        cmd("selection.clear", Selection, &["escape"], DocumentOpen),
        // The selection filter (the selection modes): what a click, the
        // hover and a box take in the model, no tool running. A number
        // takes that kind only, Shift with it turns it on or off beside
        // the others, 5 every kind (it was Tab). In Features mode as in
        // Freeform (Freeform's alone).
        cmd("selection.points_only", Selection, &["1"], SelectFilter),
        cmd("selection.edges_only", Selection, &["2"], SelectFilter),
        cmd("selection.faces_only", Selection, &["3"], SelectFilter),
        cmd("selection.bodies_only", Selection, &["4"], SelectFilter),
        cmd(
            "selection.toggle_points",
            Selection,
            &["shift-1"],
            SelectFilter,
        ),
        cmd(
            "selection.toggle_edges",
            Selection,
            &["shift-2"],
            SelectFilter,
        ),
        cmd(
            "selection.toggle_faces",
            Selection,
            &["shift-3"],
            SelectFilter,
        ),
        cmd(
            "selection.toggle_bodies",
            Selection,
            &["shift-4"],
            SelectFilter,
        ),
        cmd("selection.every_kind", Selection, &["5"], SelectFilter),
        // Groups: 6 takes what is grouped by the lowest group it is in,
        // with every group below that; Shift with it turns that on or off
        // beside the kinds, an item in no group then taken as itself.
        cmd("selection.groups_only", Selection, &["6"], SelectFilter),
        cmd(
            "selection.toggle_groups",
            Selection,
            &["shift-6"],
            SelectFilter,
        ),
        // The selection changed to another kind: each
        // face, edge or vertex selected becomes those of the kind it
        // touches on its body, the bodies whole for Bodies (Alt and the
        // filter's number; Ctrl and a number are the standard views).
        cmd("selection.to_points", Selection, &["alt-1"], SelectFilter),
        cmd("selection.to_edges", Selection, &["alt-2"], SelectFilter),
        cmd("selection.to_faces", Selection, &["alt-3"], SelectFilter),
        cmd("selection.to_bodies", Selection, &["alt-4"], SelectFilter),
        // A body's row dragged in the Outliner, {"drag",
        // "target", "at"} or null; let go, {"body"}
        cmd("body.drag_over", Internal, &[], PartModel),
        cmd("body.drop_row", Internal, &[], PartModel),
        // what is selected made a group, in the lowest group holding it
        // all; a group all of whose items are selected goes in whole
        cmd("group.make", Edit, &["cmd-g"], PartModel),
        // {"group"?}: the group goes, what it held to its parent; none,
        // the lowest groups of what is selected
        cmd("group.ungroup", Edit, &["cmd-shift-g"], PartModel),
        // what is selected taken out of its groups
        cmd("group.remove", Edit, &[], PartModel),
        // a group's Select All: {"group", "extend"?} selects everything in
        // it and below it; rename it in its row {"group"}
        cmd("group.select", Internal, &[], PartModel),
        // a click on a group's row: {"group"}, the group itself selected, what F2 renames
        cmd("group.select_row", Internal, &[], PartModel),
        cmd("group.rename", Internal, &[], PartModel),
        // Move, Rotate and Duplicate on what is selected: bodies through Move/Copy Bodies, started
        // on them at once as Translate, Rotate or Copy; Scale is Scale's own. G is Move's. the
        // last tool started in this part, again, on the selection; no key of its own since Space
        // went to Normal To (never asked for), the Plasticity preset's Shift+R
        cmd("tool.repeat", Feature, &[], PartModel),
        cmd("transform.move", Feature, &["g"], PartModel),
        cmd("transform.rotate", Feature, &[], PartModel),
        // ⌘D in the model, either mode: a copy of
        // what is selected, bodies or the Curves' curves, moving at once;
        // with a material's panel open ⌘D is Duplicate Material's
        cmd("transform.duplicate", Feature, &["cmd-d"], PartModel),
        // Freestyle: by points clicked; F
        // inside a transform is `transform.freestyle`
        cmd("transform.freestyle_move", Feature, &[], PartModel),
        cmd("transform.freestyle_rotate", Feature, &[], PartModel),
        cmd("transform.freestyle_scale", Feature, &[], PartModel),
        // Clicks in the view, the tree and the panel lists. Args:
        // {"object": "<name>"} (absent or null clears), "extend": bool;
        // or a box's picks: {"items": [{"object",
        // "element"?}, ...], "extend": bool}.
        cmd("selection.set", Selection, &[], DocumentOpen),
        cmd("selection.all", Selection, &["cmd-a"], DocumentOpen),
        cmd("selection.hide", Selection, &["h"], PartOpen),
        cmd("selection.show", Selection, &[], PartOpen),
        cmd("selection.show_all", Selection, &["alt-h"], ModelMode),
        // a part's Isolate: only what is
        // selected shows, inside what is isolated already; with nothing
        // selected, one level out. Its "." is the model's: in a sketch "."
        // is still Point's
        cmd("selection.isolate", Selection, &["."], PartModel),
        cmd("selection.exit_isolate", Selection, &[], PartModel),
        // a plane's corner handle dragged in the view:
        // {"plane", "rect": [x0, y0, x1, y1] mm in its axes | null (back
        // to suit the part), "live"?: a drag's move, the step at its last}
        cmd("plane.resize", Internal, &[], ModelMode),
        // --- sketch (mode)
        cmd("sketch.new", Sketch, &["s"], FeaturesPart),
        // On no plane: nothing to pick first.
        cmd("sketch.new_3d", Sketch, &[], FeaturesPart),
        // The selected sketch, or {"sketch": "<name>"} (double-click in the tree).
        cmd("sketch.edit", Sketch, &[], FeaturesPart),
        // The sketch named ({"sketch": "<name>"}, its menu) or selected:
        // the plane or flat face picked next is where it goes.
        cmd("sketch.edit_plane", Sketch, &[], FeaturesPart),
        // No key: leaving a
        // sketch is its button, the palette, or the first row of the menu
        // a right-click with nothing armed opens. Enter
        // still applies what is typed and ends a chain; it no longer
        // exits, nor does ⌘↵.
        cmd("sketch.exit", Sketch, &[], SketchActive),
        // asks first when the session changed something: {"force": true}
        // discards without asking, {"cancel": true} keeps the sketch
        // open. Esc never discards: ⌘Esc does.
        cmd("sketch.discard", Sketch, &["cmd-escape"], SketchActive),
        // Clicks on sketch entities, relations and dimensions. Args:
        // {"items": [SketchItem JSON], "extend": bool}; an empty list clears.
        // Freeform's Curves too: a click on a relation's glyph there was
        // refused, so it selected nothing.
        cmd("sketch.select", Sketch, &[], SketchOrCurves),
        cmd("sketch.cancel", Sketch, &["escape"], SketchOrCurves),
        // --- sketch (tools). Outside a sketch a drawing tool behaves like
        // New Sketch and is active once the sketch opens, hence SketchTool rather than SketchActive: a part
        // or a drawing, never an assembly.
        cmd("sketch.line", Sketch, &["shift-l"], CurveTool),
        cmd("sketch.rectangle", Sketch, &["r"], SketchTool),
        cmd("sketch.rectangle_center", Sketch, &["shift-r"], SketchTool),
        cmd(
            "sketch.circle",
            Sketch,
            &["shift-o"],
            // in a 3D sketch too, kept as two arcs
            CurveTool,
        ),
        cmd("sketch.arc_three_point", Sketch, &["a"], CurveTool),
        cmd("sketch.arc_center", Sketch, &["shift-a"], CurveTool),
        cmd("sketch.slot", Sketch, &[], SketchTool),
        cmd("sketch.polygon", Sketch, &[], SketchTool),
        // lettering, to extrude or cut
        cmd("sketch.text", Sketch, &[], SketchTool),
        cmd("sketch.spline", Sketch, &["c"], CurveTool),
        cmd("sketch.bezier", Sketch, &["alt-c"], CurveTool),
        // a 3D sketch's curve held to what it bridges (Bridge Curve, the feature retired for it)
        cmd("sketch.bridge", Sketch, &["alt-b"], CurveTool),
        cmd("sketch.point", Sketch, &["."], CurveTool),
        // Centre, major axis, minor radius (then, partial,
        // the arc's start and end)
        cmd("sketch.ellipse", Sketch, &[], SketchTool),
        cmd("sketch.partial_ellipse", Sketch, &[], SketchTool),
        cmd("sketch.fillet", Sketch, &[], SketchOrDrawing),
        // A sketch entity template put down, its values typed per
        // copy.
        cmd(
            "sketch.insert_entity",
            Sketch,
            &[],
            // a drawing's sketch starts where it is put down
            SketchOrDrawing,
        ),
        // {"path"}: the template there read for Insert Sketch Entity;
        // {"browse": true} asks for a file first
        cmd("sketch.insert_pick", Internal, &[], SketchActive),
        // the Insert pane's search typed in
        cmd("sketch.entity_search", Internal, &[], SketchActive),
        // The curves selected saved as a sketch entity template, a file in
        // the templates folder.
        cmd("sketch.save_template", Sketch, &[], SketchActive),
        // The templates the part keeps itself, each by its
        // identity {"uid"}: a click on its row, Insert Sketch Entity started
        // with it, its name typed in its row, deleted (refused while used),
        // written as a file ({"path"}, else asked for)
        cmd("part_template.select", Internal, &[], DocumentOpen),
        cmd("part_template.insert", Internal, &[], SketchActive),
        // {"uid"?}, else the selected copy's: opened in a tab of its own, kept into the part from there, or left
        // every copy in the part to the newest, and the part's own saved to
        // Imbrex
        cmd("part_template.update", Internal, &[], DocumentOpen),
        cmd("part_template.share", Internal, &[], DocumentOpen),
        cmd("part_template.new_name", Internal, &[], DocumentOpen),
        cmd("part_template.edit", Internal, &[], DocumentOpen),
        cmd("part_template.ok", Internal, &[], DocumentOpen),
        cmd("part_template.discard", Internal, &[], DocumentOpen),
        cmd("part_template.rename", Internal, &[], DocumentOpen),
        cmd("part_template.delete", Internal, &[], DocumentOpen),
        cmd("part_template.write", Internal, &[], DocumentOpen),
        // the selected copy's template kept in the part, the copy one of it
        cmd("part_template.local", Internal, &[], SketchActive),
        // A text or a template put down, its curves made the sketch's own
        // (Explode Block).
        cmd("sketch.explode_entities", Sketch, &[], SketchActive),
        // A spline's poles as handles to drag (Show Spline
        // Control Polygon), as the Bezier tool leaves them.
        cmd("sketch.show_control_points", Sketch, &[], SketchActive),
        // A curve by its control points edited: a
        // control point added on the polygon or the curve, the selected
        // ones deleted (Delete does it too), the degree of the selected
        // curves a step up (exact) or down (approximate), or set
        // (`{"degree": n}`, the sketch panel's).
        cmd("sketch.insert_control_point", Sketch, &[], SketchActive),
        cmd("sketch.delete_control_point", Sketch, &[], SketchActive),
        cmd("sketch.raise_degree", Sketch, &[], SketchActive),
        cmd("sketch.lower_degree", Sketch, &[], SketchActive),
        cmd("sketch.curve_degree", Sketch, &[], SketchActive),
        // Show Curvature Combs on the selected curves; its scale and density (`{"value": 0..1}`) are
        // the sketch panel's sliders.
        cmd("sketch.curvature_comb", Sketch, &[], SketchActive),
        cmd("sketch.comb_scale", Sketch, &[], SketchActive),
        cmd("sketch.comb_density", Sketch, &[], SketchActive),
        // Select Chain: a double-click on a curve, or on
        // what is selected.
        cmd("sketch.select_chain", Sketch, &[], SketchOrCurves),
        // Trim's four modes, each a tool of its own in
        // Trim's group of the sketch's dock, Power Trim
        // Trim's own and T
        cmd(
            "sketch.trim",
            Sketch,
            &["t"],
            // the Curves' too, as the view sees them, and a
            // drawing's with nothing at work: every tool its dock shows
            // starts there, as Line does, and works on the sketch pointed at
            CurveRelation,
        ),
        cmd("sketch.trim_corner", Sketch, &[], SketchOrDrawing),
        cmd("sketch.trim_inside", Sketch, &[], SketchOrDrawing),
        cmd("sketch.trim_outside", Sketch, &[], SketchOrDrawing),
        cmd("sketch.extend", Sketch, &[], SketchOrDrawing),
        // A curve cut in two where clicked; Trim's mode
        // (`{"mode": "power" | "corner" | "inside" | "outside"}`) starts
        // that one's tool, as its own command does: scripts' (Internal)
        cmd("sketch.split", Sketch, &[], SketchOrDrawing),
        // The sketch's tool dock: a group's tools open beside its button
        // (`{"group": "trim"}`, `{}` closes them), as a
        // right-click or a press held on it does
        cmd("sketch.tool_group", Internal, &[], Always),
        cmd("sketch.trim_mode", Internal, &[], SketchActive),
        cmd("sketch.chamfer", Sketch, &[], SketchOrDrawing),
        // Move, Copy, Rotate and Scale Entities: on what
        // is selected, or picked once they run.
        cmd("sketch.move", Sketch, &[], SketchActive),
        cmd("sketch.copy", Sketch, &[], SketchActive),
        cmd("sketch.rotate", Sketch, &[], SketchActive),
        cmd("sketch.scale", Sketch, &[], SketchActive),
        cmd("sketch.linear_pattern", Sketch, &[], SketchActive),
        cmd("sketch.circular_pattern", Sketch, &[], SketchActive),
        // Less-used sketch tools, on the Sketch tab: Check Sketch,
        // Find Intersections. What the model lost: the verdict's
        // details, and unlinking what a sketch held to; selecting what
        // holds to one reference is the details' row.
        cmd(
            "sketch.details",
            Sketch,
            &[],
            // the Curves' in Freeform too
            SketchOrCurves,
        ),
        // What cannot hold, gone in one step: the
        // relations the solver cannot read (they hold nothing), else the
        // newest that conflicts (a dimension made driven)
        cmd("sketch.delete_failing", Sketch, &[], SketchOrCurves),
        cmd("sketch.unlink_missing", Sketch, &[], SketchActive),
        cmd("sketch.select_held", Internal, &[], SketchActive),
        cmd("sketch.check", Sketch, &[], SketchTool),
        cmd("sketch.find_intersections", Sketch, &[], SketchTool),
        cmd("sketch.offset", Sketch, &["o"], SketchOrDrawing),
        cmd("sketch.mirror", Sketch, &["m"], SketchOrDrawing),
        // a sketch tool's pane: {"name", "value"} as the
        // tool takes them (a box, an entry's ×, a switch)
        cmd("sketch.tool_option", Internal, &[], SketchOrCurves),
        // {"field"}: a field of the pane clicked, typed next; "words", the
        // Text tool's words
        cmd("sketch.type_field", Internal, &[], SketchOrCurves),
        // the pane's OK, as Enter or a right-click
        cmd("sketch.tool_ok", Internal, &[], SketchOrCurves),
        // {"open"?}: the Text pane's list of this computer's fonts opened or
        // closed
        cmd("sketch.font_list", Internal, &[], SketchActive),
        // {"text"?}: its search set, or typed in
        cmd("sketch.font_search", Internal, &[], SketchActive),
        // a sketch pattern opened in its pane again: {"step"} or
        // {"constraint"} (its glyph double-clicked)
        cmd("sketch.edit_pattern", Internal, &[], SketchActive),
        cmd("sketch.edit_bridge", Sketch, &[], SketchActive),
        // a pattern's copies let go of their original, each a copy of
        // its own
        cmd("sketch.break_pattern", Sketch, &[], SketchActive),
        // a drawing tool whose shapes are construction geometry, and only
        // its own: the next tool draws as before (Toggle Construction stays
        // on until it is turned off)
        cmd("sketch.construction_line", Sketch, &[], SketchActive),
        cmd("sketch.construction_rectangle", Sketch, &[], SketchActive),
        cmd(
            "sketch.construction_rectangle_center",
            Sketch,
            &[],
            SketchActive,
        ),
        cmd("sketch.construction_arc", Sketch, &[], SketchActive),
        cmd("sketch.construction_circle", Sketch, &[], SketchActive),
        cmd(
            "sketch.construction",
            Sketch,
            // X deletes
            &["shift-x"],
            // Freeform's Curves too, whose key is the
            // model's Delete Face there
            SketchOrCurves,
        ),
        // "Project Geometry": references linked to the model. Convert
        // Entities is the nearest name, so it finds it too.
        cmd("sketch.project", Sketch, &[], SketchActive),
        // Snapping, the dock at the top of the view in a sketch. Held Cmd
        // still turns every snap off for one gesture.
        cmd("sketch.snap_points", Sketch, &[], SketchOrCurves),
        cmd("sketch.snap_curves", Sketch, &[], SketchOrCurves),
        cmd("sketch.snap_inference", Sketch, &[], SketchOrCurves),
        // --- constraints ("relations" in the UI)
        cmd(
            "constraint.coincident",
            Constraint,
            &["shift-c"],
            CurveRelation,
        ),
        cmd(
            "constraint.horizontal",
            Constraint,
            &["shift-h"],
            CurveRelation,
        ),
        cmd(
            "constraint.vertical",
            Constraint,
            &["shift-v"],
            CurveRelation,
        ),
        cmd("constraint.parallel", Constraint, &[], SketchOrDrawing),
        cmd("constraint.perpendicular", Constraint, &[], CurveRelation),
        cmd(
            "constraint.tangent",
            Constraint,
            &["shift-t"],
            CurveRelation,
        ),
        cmd("constraint.equal", Constraint, &["="], SketchOrDrawing),
        cmd("constraint.collinear", Constraint, &[], SketchOrDrawing),
        cmd("constraint.midpoint", Constraint, &[], SketchOrDrawing),
        cmd("constraint.symmetric", Constraint, &[], SketchOrDrawing),
        cmd("constraint.concentric", Constraint, &[], SketchOrDrawing),
        cmd(
            "constraint.point_on_object",
            Constraint,
            &[],
            SketchOrCurves,
        ),
        cmd("constraint.fix", Constraint, &[], SketchOrDrawing),
        cmd("constraint.pierce", Constraint, &[], SketchOrDrawing),
        // G2 where a spline meets a curve end to end
        cmd("constraint.curvature", Constraint, &[], CurveRelation),
        // G3 in a 3D sketch
        cmd("constraint.flow", Constraint, &[], SketchOrCurves),
        // On Plane in a 3D sketch and the Curves: what is selected held on the plane
        // or flat face selected with it
        cmd("constraint.on_plane", Constraint, &[], SketchOrCurves),
        cmd("sketch.intersection_curve", Sketch, &[], SketchActive),
        cmd("constraint.dimension", Constraint, &["d"], SketchOrCurves),
        cmd(
            "constraint.toggle_driving",
            Constraint,
            &[],
            SketchSelection,
        ),
        // A circle's or arc's dimension shown as its
        // diameter or its radius (Display as Radius); {"to":
        // "radius" | "diameter"} sets, nothing switches
        cmd(
            "constraint.diameter_radius",
            Constraint,
            &[],
            SketchSelection,
        ),
        // a distance to an arc or circle from its centre or its rim
        // (the arc condition, Centre or Min); {"to": "centre" |
        // "min"} sets, nothing switches
        cmd("constraint.arc_condition", Constraint, &[], SketchSelection),
        // --- features
        cmd("feature.extrude", Feature, &["e"], PartModel),
        cmd("feature.cut", Feature, &["shift-e"], PartModel),
        cmd("feature.fillet", Feature, &["b"], PartModel),
        cmd("feature.chamfer", Feature, &[], PartModel),
        // Surfaces.
        cmd("feature.surface_extrude", Feature, &[], PartModel),
        cmd("feature.loft", Feature, &["l"], PartModel),
        cmd("feature.cut_loft", Feature, &[], PartModel),
        cmd("feature.surface_loft", Feature, &[], PartModel),
        cmd("feature.boundary", Feature, &["shift-v"], PartModel),
        // one fill, Velarium's, what fills a hole and joins two chains of
        // edges alike
        cmd("feature.velar", Feature, &["v"], PartModel),
        cmd("feature.knit", Feature, &["j"], PartModel),
        cmd("feature.plane", Feature, &[], PartModel),
        // A picture laid on a plane to model over: kept in
        // the Outliner, not the timeline; its panel's commands and its rows'
        cmd("ref_image.new", Feature, &[], PartModel),
        cmd("ref_image.edit", Internal, &[], PartModel),
        cmd("ref_image.choose", Internal, &[], PartModel),
        cmd("ref_image.file", Internal, &[], PartModel),
        cmd("ref_image.plane", Internal, &[], PartModel),
        cmd("ref_image.box", Internal, &[], PartModel),
        cmd("ref_image.unpick", Internal, &[], PartModel),
        cmd("ref_image.type", Internal, &[], PartModel),
        cmd("ref_image.aspect", Internal, &[], PartModel),
        cmd("ref_image.rect", Internal, &[], PartModel),
        cmd("ref_image.accept", Internal, &[], PartModel),
        cmd("ref_image.cancel", Internal, &[], PartModel),
        cmd("ref_image.toggle_visible", Internal, &[], PartOpen),
        cmd("ref_image.delete", Internal, &[], PartModel),
        // The modelling features.
        cmd("feature.revolve", Feature, &["shift-r"], PartModel),
        cmd("feature.cut_revolve", Feature, &[], PartModel),
        cmd("feature.sweep", Feature, &["shift-p"], PartModel),
        cmd("feature.cut_sweep", Feature, &[], PartModel),
        // what starts a sheet metal body
        cmd("feature.base_flange", Feature, &[], FeaturesPart),
        // a bend and a wall on a sheet's edge
        cmd("feature.edge_flange", Feature, &[], FeaturesPart),
        // an edge folded back on itself
        cmd("feature.hem", Feature, &[], FeaturesPart),
        // a sheet's corner taken off, a relief where bends meet
        cmd("feature.break_corner", Feature, &[], FeaturesPart),
        cmd("feature.corner_relief", Feature, &[], FeaturesPart),
        // a V where each bend's line meets the flat's edge, for the brake
        cmd("feature.bend_notch", Feature, &[], FeaturesPart),
        // an outline that lies flat as drawn, cut round bends
        cmd("feature.normal_cut", Feature, &[], FeaturesPart),
        // a panel bent along a line drawn on it, and stepped
        cmd("feature.sketched_bend", Feature, &[], FeaturesPart),
        cmd("feature.jog", Feature, &[], FeaturesPart),
        // an outline added to a panel, flanges made to meet
        cmd("feature.tab", Feature, &[], FeaturesPart),
        cmd("feature.closed_corner", Feature, &[], FeaturesPart),
        // Bridge Curve, retired for the 3D Sketch's Bridge: off the bar and out of the
        // palette (Internal), so none are made new; those made before build
        // and edit as they did, through `feature.edit`, its contract's id
        // still this command's.
        cmd("feature.bridge_curve", Internal, &[], PartModel),
        // Projected Curve, Sketch on Sketch
        cmd("feature.projected_curve", Feature, &[], FeaturesPart),
        cmd("feature.axis", Feature, &[], PartModel),
        cmd("feature.point", Feature, &[], PartModel),
        cmd("feature.combine", Feature, &["shift-j"], PartModel),
        // Cut (it replaced Split): not `feature.cut`, which
        // is Extruded Cut's
        cmd("feature.cut_bodies", Feature, &["k"], PartModel),
        // The surface tools after Cut: each
        // from what is selected, else waiting for it
        cmd("feature.thicken", Feature, &["t"], PartModel),
        cmd("feature.offset_surface", Feature, &["o"], PartModel),
        cmd("feature.delete_face", Feature, &["shift-x"], PartModel),
        cmd("feature.extend_surface", Feature, &["alt-e"], PartModel),
        // Repair Surface: the cuts an edge of each bounds put
        // back, in any number of surfaces; Freeform's X on a cut's edges
        // runs the same tool at once
        cmd("feature.repair_surface", Feature, &[], FeaturesPart),
        cmd("feature.split_surface", Feature, &[], FeaturesPart),
        cmd("feature.move_bodies", Feature, &[], PartModel),
        // Scale: bodies scaled about their
        // centroids, the origin or a point, uniformly or by axis;
        // {"faces": true} starts it on the faces selected in either mode
        // (Freestyle Scale's)
        cmd("feature.scale", Feature, &[], PartModel),
        // Delete/Keep Body: the selected
        // bodies, else picked; {"bodies": [id]} names them. X in the
        // Outliner runs it through edit.delete (X is Delete's everywhere)
        cmd("feature.delete_body", Feature, &[], PartModel),
        // Import: a STEP file's bodies, one feature. Args:
        // {"path"}; without it, the file browser
        cmd("feature.import", Feature, &[], PartModel),
        // Update from File: the Import's file read anew.
        // Args: {"feature"} (else the Import open, selected or the only
        // one), {"path"} (the file found elsewhere)
        cmd("import.update_from_file", Feature, &[], PartModel),
        // Import's panel: a body ticked or unticked ({"body"}), All
        // ({"on"}), what it makes a body of ({"make": "solid" | "part"}),
        // its options ({"hidden"}, {"sew"})
        cmd("import.toggle", Internal, &[], PartModel),
        cmd("import.all", Internal, &[], PartModel),
        cmd("import.make", Internal, &[], PartModel),
        cmd("import.option", Internal, &[], PartModel),
        // an algorithmic part's arguments in the Import's panel: {name} opens its field, {name, value} sets it
        cmd("import.edit_argument", Internal, &[], PartModel),
        cmd("import.set_argument", Internal, &[], PartModel),
        cmd("feature.draft", Feature, &[], PartModel),
        cmd("feature.shell", Feature, &[], PartModel),
        cmd("feature.hole", Feature, &[], PartModel),
        cmd("feature.linear_pattern", Feature, &[], PartModel),
        cmd("feature.circular_pattern", Feature, &[], PartModel),
        cmd("feature.mirror", Feature, &["m"], PartModel),
        cmd("feature.surface_revolve", Feature, &[], PartModel),
        cmd("feature.surface_sweep", Feature, &[], PartModel),
        // A running tool's option, as its panel sets it. Args: surface,
        // ruled, closed, solid (bools), fill, contact (a fill's every edge,
        // or with edge, its index, one); a fill's pick (edges | guides:
        // the box clicks go into) and remove_guide (its index).
        cmd("feature.option", Feature, &[], PartModel),
        // A tool on its contract: a row of a box
        // selected, lit apart in the view, {input, index};
        // dragged to another place where the order is the build's, {input, from, to}; its × {input, index}; a box
        // clicked to take the clicks, {input}. Its panel's, as
        // feature.option is.
        cmd("feature.select_pick", Internal, &[], PartModel),
        cmd("feature.move_pick", Internal, &[], PartModel),
        cmd("feature.remove_pick", Internal, &[], PartModel),
        // a row of a surface tool's box and the row above it one curve, or
        // two, {input, index, joined}
        cmd("feature.pick_join", Internal, &[], PartModel),
        // a solid's edge: the other face beside it to be tangent to, {input, index}
        cmd("feature.pick_other_face", Internal, &[], PartModel),
        // each pick's own choice (how a boundary's model edge meets the
        // face beside it), {input, index, value}
        cmd("feature.pick_option", Internal, &[], PartModel),
        cmd("feature.pick_box", Internal, &[], PartModel),
        cmd("feature.type_value", Feature, &[], PartModel),
        // The running tool's OK and Cancel, as the command bar's actions
        // show them; a right-click reaches the same code. Their keys are
        // the tool's (`model.tool`): a value being typed
        // takes Enter and Esc first.
        cmd("feature.accept", Feature, &["enter"], FeatureTool),
        cmd("feature.cancel", Feature, &["escape"], FeatureTool),
        // A running tool's options by key: commands, so
        // they remap in Settings and every hint reads them from the
        // keymap. Each does what it means for the tool running and
        // nothing where it means nothing (`ToolOption`).
        cmd("feature.option_add", Feature, &["q"], FeatureTool),
        cmd("feature.option_cut", Feature, &["w"], FeatureTool),
        cmd("feature.option_surface", Feature, &["u"], FeatureTool),
        cmd("feature.option_reverse", Feature, &["r"], FeatureTool),
        cmd("feature.option_through_all", Feature, &["t"], FeatureTool),
        cmd("feature.option_mid_plane", Feature, &["m"], FeatureTool),
        cmd("feature.option_up_to_next", Feature, &["n"], FeatureTool),
        cmd(
            "feature.option_two_directions",
            Feature,
            &["d"],
            FeatureTool,
        ),
        cmd("feature.option_smaller", Feature, &["["], FeatureTool),
        cmd("feature.option_larger", Feature, &["]"], FeatureTool),
        cmd("feature.show_final", Feature, &[], PartModel),
        cmd("feature.why", Feature, &[], PartModel),
        // its card's Details, or a tool panel's failure's: what the engine
        // said, opened or closed
        cmd("feature.why_details", Internal, &[], PartModel),
        // the status bar's: what the engine said of the failure it says,
        // in a sketch as in the model
        cmd("window.status_details", Internal, &[], Always),
        // the feature that copied the face a pane was opened from: {feature, copied_by, copy}
        cmd("feature.edit_copier", Internal, &[], PartModel),
        // a dimension of a sketch the feature being edited uses: {sketch, constraint}
        cmd("feature.edit_dimension", Internal, &[], PartModel),
        cmd("feature.edit", Feature, &["enter"], ModelSelection),
        cmd("feature.rollback_to", Feature, &[], FeaturesPart),
        // Suppress and Unsuppress: the rows
        // {"features": [...]}, else what is selected (a face, its feature)
        cmd("feature.suppress", Feature, &[], FeaturesPart),
        cmd("feature.unsuppress", Feature, &[], FeaturesPart),
        // a feature's row dragged in the tree (reorder): {"feature", "slot"} (the place before features[slot])
        // or {"feature", "after": name | null}
        cmd("feature.move", Internal, &[], FeaturesPart),
        cmd("feature.rollback_end", Feature, &[], PartModel),
        // A body in the tree: its faces. Args: {"body": "<Body::name>"}.
        cmd("selection.body", Feature, &[], DocumentOpen),
        // The part's left pane: {"tab": "features" | "outliner" | "materials"}.
        cmd("part.left_tab", Internal, &[], PartOpen),
        // Freeform: in the Features panel's ⋯
        // menu. Convert to Freeform… asks first (its dialog's Convert runs
        // part.convert_answer {"answer": "convert"}, Cancel "cancel"), then
        // folds every feature into the bodies and switches, one undo step;
        // Convert to Features goes back with nothing to ask.
        cmd("part.convert_free", Feature, &[], FeaturesPart),
        cmd("part.convert_answer", Internal, &[], PartOpen),
        cmd("part.convert_features", Feature, &[], FreePart),
        // Folders in the Features tree and an assembly's tree;
        // {"rows"?}: those (by name), else what is selected, next to each
        // other, in a new folder
        cmd("tree.new_folder", Edit, &[], DocumentOpen),
        // {"rows"?}: out of their folders
        cmd("tree.remove_from_folder", Edit, &[], DocumentOpen),
        // {"folder"}: the folder goes, what it held stays
        cmd("tree.delete_folder", Internal, &[], DocumentOpen),
        // {"folder"}: its name typed in its row
        cmd("tree.rename_folder", Internal, &[], DocumentOpen),
        // a click on a folder's row: {"folder"}, the folder itself selected, what F2 renames
        cmd("tree.select_folder", Internal, &[], DocumentOpen),
        // a folder's Select All: {"folder", "extend"?}, what it holds
        // selected
        cmd("tree.select_in_folder", Internal, &[], DocumentOpen),
        // A click on the model scrolls the Features tree to
        // the feature behind it, in its middle; on and off (the Features
        // panel's ⋯, a check beside it), kept in Settings
        cmd("tree.follow_view", View, &[], PartOpen),
        // A tree row's chevron. Args: {"object": "<name>"}.
        cmd("tree.toggle", View, &[], DocumentOpen),
        // F2: what is selected, in its row (a feature, a body in the
        // Outliner, a material). Args, or none: {"feature"}, {"body": id},
        // {"kind", "name"}, {"category": id}.
        cmd("part.rename", Feature, &["f2"], PartModel),
        // The part's row at the top of the Outliner: the
        // part picked, what Apply then gives a material to.
        cmd("part.select", Internal, &[], PartModel),
        // What a click takes while Apply waits for clicks: {"level": "face"
        // | "body" | "part"}.
        cmd("look.apply_level", Internal, &[], ModelMode),
        // A face's own finish taken off, {"face": its lasting id}; a lost
        // one's Re-attach, the next face clicked taking it.
        cmd("look.remove_face_finish", Internal, &[], ModelMode),
        cmd("look.reattach", Internal, &[], ModelMode),
        // A panel's field clicked: {"field": "look_color" | "density" |
        // "look_name", "kind", "name"}.
        cmd("part.edit", Internal, &[], PartOpen),
        // The Materials tab (a tree of categories now): {"kind": "material" | "finish", "name", "under"?:
        // the category id (or "none") of the row clicked; without it the
        // tree opens to show it}; select null closes the panel.
        cmd("look.select", Internal, &[], PartOpen),
        // {"kind"?}: one of the part's own, named in its
        // row straight away.
        cmd("look.new", Feature, &[], PartOpen),
        cmd("look.duplicate", Feature, &["cmd-d"], LookSelected),
        cmd("look.delete", Internal, &[], PartOpen),
        // the question a delete of a material bodies use asks: {"answer": "delete"|"cancel"}
        cmd("look.delete_answer", Internal, &[], PartOpen),
        // {"kind", "name": name | null, "bodies"?: [id]}: onto the selected
        // bodies (null: no material, or Raw).
        // what a script changes in the part, one step:
        // {"do": an action's id, "args"}
        cmd("model.change", Internal, &[], DocumentOpen),
        // the same, of an action that changes only what shows
        cmd("model.show", Internal, &[], DocumentOpen),
        cmd("look.apply", Internal, &[], PartOpen),
        // {"kind", "name", "prop": "color" | "metallic" | "roughness" |
        // "clear" | "coat" | "density", "value", "preview"?: bool}
        cmd("look.set", Internal, &[], PartOpen),
        // {"name", "fill": "printed" | "share"}: a version of a material
        // under it, 3D printed or lighter; `look.set` takes
        // its "walls", "line", "top", "bottom", "layer", "infill", "share"
        // {"kind", "name", "to"?: "mine" | "organisation"}: a part's own into
        // the user's library, or the organisation's in Imbrex
        cmd("look.save_to_library", Internal, &[], PartOpen),
        // {"at": [x, y]}: the bodies that use the one selected, listed there;
        // {"close": true}
        // {"kind", "name", "make"?, "like"?, "rename"?, "color"?, "metal"?,
        // "roughness"?, "clear"?, "coat"?, "density"?}: one made or changed
        // whole, one step
        cmd("look.define", Internal, &[], PartOpen),
        // The tab's Materials | Finishes: {"kind"}.
        cmd("look.section", Internal, &[], PartOpen),
        // A category's chevron: {"kind"?, "category": id | "none"}.
        cmd("look.toggle_category", Internal, &[], PartOpen),
        // The tab's search: {"text"} ("" clears it).
        cmd("look.search", Internal, &[], PartOpen),
        // types in the search, from what is there: {"kind"}
        cmd("look.edit_search", Internal, &[], PartOpen),
        // A row dragged over another: {"kind", "target": row key, "at":
        // "before" | "into" | "after"}; null: over nothing.
        cmd("look.drag_over", Internal, &[], PartOpen),
        // The dragged row let go: {"kind", "entry": name} or {"kind",
        // "category": id}; it lands where look.drag_over said.
        cmd("look.drop", Internal, &[], PartOpen),
        // Categories: what a material or finish is, or what
        // it is for, a tree a section, an entry in any number of them;
        // each edit one step of the part's Undo. The tab shows them. {"kind"?: the section showing, "name"?: none
        // names it in its row, "parent"?: id, "with"?: an entry to put in}
        // The library is not changed from the Materials tab: kept for a screen of the
        // library's own, out of the palette until then.
        cmd("look.new_category", Internal, &[], PartOpen),
        // {"category": id, "name"}
        cmd("look.rename_category", Internal, &[], PartOpen),
        // {"category": id, "parent": id | null, "before"?: id, "by_use"?:
        // bool, at the top: below the line (what entries are for) or above}
        cmd("look.move_category", Internal, &[], PartOpen),
        // {"category": id}: what was in it, and its subcategories, go up
        // to its parent
        cmd("look.delete_category", Internal, &[], PartOpen),
        // {"category": id, "name", "kind"?}: a material or finish in or out
        cmd("look.add_to_category", Internal, &[], PartOpen),
        cmd("look.remove_from_category", Internal, &[], PartOpen),
        // Freeform's Edit of a body a tool made, while it keeps the note of
        // how: {"body": id}, else the body selected; ↵
        // (Edit Feature) on it does the same
        cmd("body.edit", Feature, &[], FreePart),
        // The Outliner's eye: {"body": id}.
        cmd("body.toggle_visible", Internal, &[], PartOpen),
        // --- display states: a part's or an assembly's, modelling. Which shows, and Revert, are
        // display-only; the rest change the document.
        cmd("display_state.new", View, &[], Modelling),
        cmd("display_state.update", View, &[], Modelling),
        cmd("display_state.revert", View, &[], Modelling),
        // a state's row or menu: {"state": id}, none the one showing
        cmd("display_state.show", Internal, &[], PartOpen),
        cmd("display_state.rename", Internal, &[], PartOpen),
        cmd("display_state.duplicate", Internal, &[], PartOpen),
        cmd("display_state.delete", Internal, &[], PartOpen),
        cmd("display_state.make_default", Internal, &[], PartOpen),
        // the Outliner's section headings: {"section": "bodies" | "states"}
        cmd("display_state.fold", Internal, &[], PartOpen),
        // --- evaluate: looking at the part, changing nothing
        cmd(
            "evaluate.measure",
            View,
            &[],
            // an assembly's too, its components' elements
            ModelMode,
        ),
        // {"open": true}: opens it, never closes it (the Properties panel's
        // Edit Mass Properties)
        // an assembly's too, its components
        cmd("evaluate.mass_properties", View, &[], ModelMode),
        // The bodies' edges alone, those hidden faint
        cmd("evaluate.wireframe", View, &[], View3d),
        cmd("evaluate.section_view", View, &[], ModelMode),
        // Faces coloured by their draft against a pull
        cmd("evaluate.draft_analysis", View, &[], PartModel),
        // Every bend of a sheet, and what says how long it is
        cmd("evaluate.bends", View, &[], PartModel),
        cmd("evaluate.bend_select", Internal, &[], PartModel),
        cmd("evaluate.bend_rule", Internal, &[], PartModel),
        cmd("evaluate.bend_value", Internal, &[], PartModel),
        cmd("evaluate.sheet_rule", Internal, &[], PartModel),
        cmd("evaluate.sheet_value", Internal, &[], PartModel),
        cmd("evaluate.sheet_table", Internal, &[], PartModel),
        cmd("evaluate.sheet_checks", View, &[], PartModel),
        cmd("evaluate.interference", View, &[], ModelMode),
        // What the part costs to rebuild and to draw
        cmd("evaluate.part_performance", View, &[], ModelMode),
        cmd("evaluate.time_rebuild", View, &[], AnyPart),
        cmd("evaluate.performance_all", Internal, &[], AnyPart),
        cmd("evaluate.interference_run", Internal, &[], ModelMode),
        cmd("evaluate.interference_stop", Internal, &[], ModelMode),
        cmd("evaluate.interference_select", Internal, &[], ModelMode),
        cmd("evaluate.interference_zoom", Internal, &[], ModelMode),
        cmd("evaluate.interference_pick", Internal, &[], ModelMode),
        cmd("evaluate.interference_near", Internal, &[], ModelMode),
        cmd("evaluate.interference_near_clear", Internal, &[], ModelMode),
        cmd("evaluate.check_select", Internal, &[], PartModel),
        cmd("evaluate.sheet_limit", Internal, &[], PartModel),
        cmd("evaluate.sheet_limit_clear", Internal, &[], PartModel),
        cmd("evaluate.table_cell", Internal, &[], PartModel),
        cmd("evaluate.table_add_row", Internal, &[], PartModel),
        cmd("evaluate.table_remove_row", Internal, &[], PartModel),
        cmd("evaluate.table_name", Internal, &[], PartModel),
        cmd("evaluate.table_source", Internal, &[], PartModel),
        cmd("evaluate.table_keep", Internal, &[], PartModel),
        cmd("evaluate.table_share", Internal, &[], PartModel),
        cmd("evaluate.table_forget", Internal, &[], PartModel),
        // What the evaluation panels run. Args: plane, or object and
        // element (section_plane).
        cmd("evaluate.close", Internal, &[], ModelMode),
        // Measure's way of picking, and Point to Point's points put on the
        // model and dragged
        cmd("evaluate.measure_mode", Internal, &[], ModelMode),
        cmd("evaluate.measure_point", Internal, &[], ModelMode),
        cmd("evaluate.section_flip", Internal, &[], ModelMode),
        cmd("evaluate.section_plane", Internal, &[], ModelMode),
        cmd("evaluate.section_offset", Internal, &[], ModelMode),
        // Its Tilt or Turn typed. Args: which (0 Tilt, 1 Turn).
        cmd("evaluate.section_tilt", Internal, &[], ModelMode),
        // The Section tool's OK and Cancel, Fast or Precise ({"mode"}), its
        // plane's ×; the pill's Exit and Save; a kept
        // section's Activate, Edit, Rename and Delete ({"section"}).
        cmd("evaluate.section_accept", Internal, &[], ModelMode),
        cmd("evaluate.section_cancel", Internal, &[], ModelMode),
        cmd("evaluate.section_mode", Internal, &[], ModelMode),
        cmd("evaluate.section_unpick", Internal, &[], ModelMode),
        cmd("evaluate.section_exit", View, &[], ModelMode),
        cmd("evaluate.section_save", View, &[], ModelMode),
        cmd("evaluate.section_activate", Internal, &[], ModelMode),
        cmd("evaluate.section_edit", Internal, &[], ModelMode),
        cmd("evaluate.section_rename", Internal, &[], ModelMode),
        cmd("evaluate.section_delete", Internal, &[], ModelMode),
        // Draft Analysis's panel: its pull along a plane ({"plane"}), a
        // flat face or a straight edge ({"object", "element"}); the pull
        // the other way; its angle typed.
        cmd("evaluate.draft_pull", Internal, &[], PartModel),
        cmd("evaluate.draft_reverse", Internal, &[], PartModel),
        cmd("evaluate.draft_angle", Internal, &[], PartModel),
        // A body's mass and centre typed over its material's in Mass
        // Properties. Args: body (a lasting id); axis (0, 1,
        // 2) for the centre; open (true, false) for the details, else they
        // toggle. Each opens Mass Properties if it is closed.
        cmd("evaluate.body_mass", Internal, &[], PartModel),
        cmd("evaluate.body_centre", Internal, &[], PartModel),
        cmd("evaluate.body_details", Internal, &[], PartModel),
        // {"body": id, "axis": "x" | "y" | "z"}: a printed body's way up
        cmd("evaluate.body_print", Internal, &[], PartModel),
        // The part's variables: the Variables tab, as
        // Global Variables, Change Parameters.
        cmd("variable.show", Feature, &[], PartOpen),
        cmd("variable.new", Feature, &[], PartOpen),
        // {"name"}; {"name", "field": "name" | "value" | "comment"};
        // {"name", "expression"?, "comment"?}; {"from", "to"}; {"name"?}
        cmd("variable.select", Internal, &[], PartOpen),
        cmd("variable.edit", Internal, &[], PartOpen),
        cmd("variable.set", Internal, &[], PartOpen),
        cmd("variable.rename", Internal, &[], PartOpen),
        cmd("variable.delete", Internal, &[], PartOpen),
        // Configurations: a flat list per part, the one
        // showing, and the one table of what varies.
        cmd("configuration.new", Feature, &[], PartOpen),
        cmd("configuration.table", Feature, &[], PartOpen),
        cmd("configuration.vary_material", Internal, &[], PartOpen),
        cmd("configuration.set_material", Internal, &[], PartOpen),
        cmd("configuration.rebuild_all", Feature, &[], PartOpen),
        cmd("configuration.stop_builds", Internal, &[], PartOpen),
        // a row's: {"id"?}, none the one showing
        cmd("configuration.show", Internal, &[], PartOpen),
        cmd("configuration.rename", Internal, &[], PartOpen),
        cmd("configuration.delete", Internal, &[], PartOpen),
        cmd("configuration.make_default", Internal, &[], PartOpen),
        // {"id", "display_only"?}: made to show
        // something, not a product
        cmd("configuration.set_display_only", Internal, &[], PartOpen),
        // {"variable", "varies"}; {"id", "variable"}; {"id", "variable",
        // "expression"}; {"id"?, "features", "left_out"}; {"across"}
        cmd("configuration.vary", Internal, &[], PartOpen),
        cmd("configuration.edit_value", Internal, &[], PartOpen),
        cmd("configuration.set_value", Internal, &[], PartOpen),
        cmd("configuration.leave_out", Internal, &[], PartOpen),
        // a running tool's field: {"field"?}; {"name"?}; {"field"?}
        cmd("configuration.vary_field", Internal, &[], PartOpen),
        cmd("variable.show_bound", Internal, &[], PartOpen),
        cmd("variable.unlink_field", Internal, &[], PartOpen),
        cmd("configuration.table_show", Internal, &[], PartOpen),
        cmd("property.missing_table", Internal, &[], PartOpen),
        cmd("configuration.table_side", Internal, &[], PartOpen),
        cmd("configuration.table_layout", Internal, &[], PartOpen),
        // an assembly's: which configuration of its part a component uses
        cmd("configuration.use", Internal, &[], PartOpen),
        cmd("configuration.edit_property", Internal, &[], PartOpen),
        cmd("configuration.set_property", Internal, &[], PartOpen),
        cmd("configuration.search", Internal, &[], PartOpen),
        // A model's properties: the Properties panel.
        // Args
        // (cad-ui app_properties.rs): {"key"} each; set {"key",
        // "value"}; required {"key", "required"?}; kind {"key", "kind":
        // "text" | "number" | "choice" | "yes_no"}; move {"key", "by"}.
        cmd("property.show", Feature, &[], PartOpen),
        cmd("property.new", Feature, &[], PartOpen),
        cmd("property.edit", Internal, &[], PartOpen),
        cmd("property.set", Internal, &[], PartOpen),
        // Each solid body's part number and description:
        // the part's rule in the Properties panel, a body's own or one
        // configuration's in the Configuration table. Args (cad-ui
        // app_body_numbers.rs): {"field": "part_number" | "description"};
        // set_body_rule {"field", "text"}; edit_body {"body", "field",
        // "id"?}; set_body {"body", "field", "id"?, "text"}.
        cmd("property.edit_body_rule", Internal, &[], PartOpen),
        cmd("property.set_body_rule", Internal, &[], PartOpen),
        // {"bodies"?, "role"}: a piece of the part, its own part or a
        // modelling helper
        cmd("property.set_body_role", Internal, &[], PartOpen),
        cmd("property.body_table", Internal, &[], PartOpen),
        cmd("configuration.edit_body", Internal, &[], PartOpen),
        cmd("configuration.set_body", Internal, &[], PartOpen),
        cmd("property.toggle", Internal, &[], PartOpen),
        cmd("property.rename", Internal, &[], PartOpen),
        cmd("property.required", Internal, &[], PartOpen),
        cmd("property.kind", Internal, &[], PartOpen),
        cmd("property.move", Internal, &[], PartOpen),
        cmd("property.delete", Internal, &[], PartOpen),
        // property templates: {"id"} a library one's;
        // the dialog's own as template.*
        cmd("property.templates", Feature, &[], Always),
        cmd("property.use_template", Internal, &[], PartOpen),
        cmd("property.update_template", Internal, &[], PartOpen),
        cmd("property.remove_template", Internal, &[], PartOpen),
        cmd("property_template.select", Internal, &[], Always),
        cmd("property_template.new", Internal, &[], Always),
        cmd("property_template.delete", Internal, &[], Always),
        cmd("property_template.edit", Internal, &[], Always),
        cmd("property_template.required", Internal, &[], Always),
        cmd("property_template.kind", Internal, &[], Always),
        cmd("property_template.add_property", Internal, &[], Always),
        cmd("property_template.move", Internal, &[], Always),
        cmd("property_template.delete_property", Internal, &[], Always),
        // the dialog redesigned: a row picked for the
        // inspector, a template duplicated, a row dragged, a Choice's list
        // an entry at a time, a start picked
        cmd("property_template.pick", Internal, &[], Always),
        cmd("property_template.duplicate", Internal, &[], Always),
        cmd("property_template.drop", Internal, &[], Always),
        cmd("property_template.add_choice", Internal, &[], Always),
        cmd("property_template.remove_choice", Internal, &[], Always),
        cmd("property_template.starts", Internal, &[], Always),
        cmd("property_template.save", Internal, &[], Always),
        cmd("property_template.cancel", Internal, &[], Always),
        cmd("property.table", Internal, &[], PartOpen),
        // --- window
        cmd("window.palette", Window, &["cmd-shift-p", "cmd-k"], Always),
        cmd("window.theme", Window, &[], Always),
        // the tab bar's +: New Part, New Drawing, settings
        cmd("window.start_page", Window, &["cmd-t"], Always),
        cmd("window.close_start", Internal, &[], Always),
        cmd(
            "window.toggle_tree",
            Window,
            // ⌘[ (⌘1 before): Ctrl+1 is the Front view on a PC, as the Mac's
            // ⌃1 is
            &["cmd-["],
            Always,
        ),
        // the docks and their layouts
        cmd("window.toggle_bottom", Window, &[], DocumentOpen),
        // the Terminal panel
        cmd("terminal.toggle", Window, &["ctrl-`"], DocumentOpen),
        // {"folder"?}: a terminal of its own in the document's folder
        cmd("terminal.new", Window, &[], DocumentOpen),
        // {"agent"?}: an AI agent in a terminal of its own, with the skill
        // that says how to drive the app
        cmd("terminal.agent", Window, &[], DocumentOpen),
        // {"id"}: shows it; {"id"?, "anyway"?}: closes it, asking first
        // while a program runs in it; what the panel asks or says let go
        cmd("terminal.select", Internal, &[], Always),
        cmd("terminal.close", Internal, &[], Always),
        cmd("terminal.dismiss", Internal, &[], Always),
        // {"key"} (a key, as gpui names it), {"text"} or {"paste"}: typed
        // into it
        cmd("terminal.type", Internal, &[], Always),
        cmd("terminal.copy", Internal, &[], Always),
        // Show Me How's card: an agent's guide in the view
        cmd("guide.end", Internal, &[], Always),
        cmd("guide.do_step", Internal, &[], Always),
        cmd("guide.next", Internal, &[], Always),
        cmd("guide.back", Internal, &[], Always),
        cmd("guide.ask", Internal, &[], Always),
        // {"view": "step" | "list"}
        cmd("guide.view", Internal, &[], Always),
        cmd("guide.show_target", Internal, &[], Always),
        // {"entry": "features" | "group:3"}: an icon or a tab clicked; the
        // panel or group shows in its dock, or its dock hides if it showed
        cmd("dock.toggle", Internal, &[], DocumentOpen),
        // {"panel": "outliner"}: the panel shows in whichever dock holds it
        cmd("dock.show", Internal, &[], DocumentOpen),
        // {"what": "features" | "group:3" | "section:outliner", "to":
        // {"before" | "after": entry} | {"into": group} | {"merge": panel,
        // a stack under it} | {"before_section" | "after_section": panel} |
        // {"end": side}}: a drop
        cmd("dock.move", Internal, &[], DocumentOpen),
        // {"what"}: a drag begun; {"to"}: where it would land; none: ended
        cmd("dock.drag", Internal, &[], DocumentOpen),
        // {"side"}: the group popover, to make one there
        cmd("dock.new_group", Window, &[], DocumentOpen),
        // {"id"}: the group popover, to edit that group
        cmd("dock.edit_group", Internal, &[], DocumentOpen),
        // {"name", "icon"}: the popover's Create or OK; {"icon"} alone
        // picks its icon; {"close": true} closes it
        cmd("dock.group_popover", Internal, &[], DocumentOpen),
        // {"id"}: its panels back on the bar, each with its own icon
        cmd("dock.delete_group", Internal, &[], DocumentOpen),
        // {"side", "size"?, "done"?}: a dock's edge dragged; {"reset": true}
        // its default
        cmd("dock.size", Internal, &[], DocumentOpen),
        // {"a", "b", "wa", "wb"}: a sash between two of a group's panels;
        // {"a", "b", "even": true} shares them evenly
        cmd("dock.shares", Internal, &[], DocumentOpen),
        // {"panel"}: a group's section folded or unfolded
        cmd("dock.fold", Internal, &[], DocumentOpen),
        // {"one": bool}: a group's panels in one island, or an island each
        cmd("dock.group_islands", Internal, &[], Always),
        cmd("dock.toggle_icon_bars", Window, &[], Always),
        // {"open": bool}, or the other way: the Layout menu
        cmd("layout.menu", Internal, &[], Always),
        // the app's mark at the title bar's left: its menu (New, Open,
        // Save, Export, Close, Settings, Quit), where a File menu would be
        cmd("window.app_menu", Internal, &[], Always),
        // {"name"}: that layout shows
        cmd("layout.switch", Internal, &[], Always),
        // {"name"}: a copy of the layout showing; without, the menu's
        // field to name it
        cmd("layout.save_as", Window, &[], Always),
        // {"name"}, or the menu's field: the layout showing renamed
        cmd("layout.rename", Window, &[], Always),
        // the app's layout back as it comes: asks first ({"confirm": true}
        // answers, {"cancel": true} closes the question)
        cmd("layout.reset", Window, &[], Always),
        cmd("layout.delete", Window, &[], Always),
        cmd("layout.cad", Window, &[], Always),
        // Settings' edges dragged
        cmd("window.settings_size", Internal, &[], Always),
        // the left pane's edge dragged (shared by parts and drawings)
        cmd("window.left_pane_width", Internal, &[], Always),
        // the right pane's edge dragged (properties and the PDM's pane)
        cmd("window.right_pane_width", Internal, &[], Always),
        // {"width"?, "done"?}: the merge panel's
        cmd("window.merge_models_height", Internal, &[], Always),
        // the same, of a material's picture in the Library
        cmd("window.look_preview_height", Internal, &[], Always),
        // a floating tool panel's right edge dragged:
        // {"panel": "part" | "evaluate" | "extension" | "drawing",
        // "width"?, "done"?}
        cmd("window.tool_panel_width", Internal, &[], Always),
        // an extension's report pane's edge dragged
        cmd("window.report_pane_width", Internal, &[], Always),
        // the PDM tab's middle island's edge dragged
        cmd("window.pdm_list_width", Internal, &[], Always),
        cmd(
            "window.toggle_properties",
            Window,
            // ⌘] (⌘2 before), beside ⌘['s left dock
            &["cmd-]"],
            Always,
        ),
        cmd("window.settings", Window, &["cmd-,"], Always),
        // the app's log in the Finder: Settings ›
        // General › Diagnostics, the palette
        cmd("log.show", Window, &[], Always),
        // The open-source software the app carries, under which licences,
        // with their texts: Settings › About, the palette
        cmd("window.licences", Window, &[], Always),
        // the app's own updates
        cmd("app.check_updates", Window, &[], Always),
        cmd("app.update", Window, &[], Always),
        // in this version, or {"offered": true} in the one offered
        cmd("app.whats_new", Window, &[], Always),
        // their dialogs' buttons: {"what": "close" | "retry" | "page" | "fixes"}
        cmd("app.update_ui", Internal, &[], Always),
        // The command bar's buttons, large (icon over label) or small
        // (icon only), per tab: {"tab": "solids",
        // "command": "feature.shell"}, the tab the one showing when not
        // named; with no command the bar waits for a click on a button.
        cmd("command_bar.large_button", Window, &[], DocumentOpen),
        cmd("command_bar.small_button", Window, &[], DocumentOpen),
        // {"tab": ...}: the tab as the app lays it out; asks first
        // ({"confirm": true} resets, {"cancel": true} keeps it)
        cmd("command_bar.reset_tab", Window, &[], DocumentOpen),
        // Customising the command bar: a mode with OK and Cancel,
        // every change below a command a drag, a menu or the palette
        // runs
        cmd("command_bar.customise", Window, &[], DocumentOpen),
        cmd("command_bar.done", Internal, &[], DocumentOpen),
        cmd("command_bar.cancel", Internal, &[], DocumentOpen),
        // {"what": …} starts a drag, {"to": …, "copy": bool} says where a
        // release lands, {} ends it; command_bar.drop releases it
        cmd("command_bar.drag", Internal, &[], DocumentOpen),
        cmd("command_bar.drop", Internal, &[], DocumentOpen),
        // {"tab", "command", "size"?, "group" and "index" | "new_group",
        // "from"?, "copy"?}: the tab's end with no place named
        cmd("command_bar.place", Internal, &[], DocumentOpen),
        cmd("command_bar.remove", Internal, &[], DocumentOpen),
        cmd("command_bar.split_group", Internal, &[], DocumentOpen),
        cmd("command_bar.join_groups", Internal, &[], DocumentOpen),
        cmd("command_bar.move_group", Internal, &[], DocumentOpen),
        cmd("command_bar.set_heading", Internal, &[], DocumentOpen),
        cmd("command_bar.new_tab", Window, &[], DocumentOpen),
        cmd("command_bar.rename_tab", Internal, &[], DocumentOpen),
        cmd("command_bar.duplicate_tab", Internal, &[], DocumentOpen),
        cmd("command_bar.move_tab", Internal, &[], DocumentOpen),
        cmd("command_bar.hide_tab", Internal, &[], DocumentOpen),
        cmd("command_bar.show_tab", Internal, &[], DocumentOpen),
        cmd("command_bar.delete_tab", Internal, &[], DocumentOpen),
        cmd("command_bar.list_height", Internal, &[], Always),
        cmd("command_bar.category", Internal, &[], DocumentOpen),
        cmd("command_bar.search", Internal, &[], DocumentOpen),
        // {"tab": "solids" | "surfaces" | ... | "drawing.views" | ...}: the
        // tab a click on it shows
        cmd("command_bar.tab", Internal, &[], DocumentOpen),
        // {"open": bool}, or the other way: the list of tools that did not
        // fit
        cmd("command_bar.more", Internal, &[], DocumentOpen),
        // --- drawings. Keys are provisional until the keymap
        // study; they live in the `drawing` context, so a
        // part keeps its own.
        cmd("drawing.new", Drawing, &[], Always),
        // --- assemblies
        // {"part": <open part's tab index>} or {"path"}: straight in; none
        // opens the Insert Components list
        cmd("assembly.insert", Assembly, &["i"], AssemblyActive),
        cmd("assembly.insert_browse", Assembly, &[], AssemblyActive),
        // {"component", "item"}: the eye of a row inside a component
        cmd("assembly.toggle_inner", Internal, &[], AssemblyActive),
        // {"component", "item", "extend"?}: a click on a row inside a component
        cmd("assembly.pick_inner", Internal, &[], AssemblyActive),
        // A component's row dragged in the tree,
        // {"drag", "target", "at"} or null; let go, {"component"}; and
        // {"components", "after"?}
        cmd("assembly.drag_over", Internal, &[], AssemblyActive),
        cmd("assembly.drop_row", Internal, &[], AssemblyActive),
        cmd("assembly.reorder", Internal, &[], AssemblyActive),
        // A mate's row dragged in the Mates folder, {"drag",
        // "target", "at"} or null; let go, {"mate"}
        cmd("assembly.mate_drag_over", Internal, &[], AssemblyActive),
        cmd("assembly.mate_drop_row", Internal, &[], AssemblyActive),
        // {"component"}: a row's eye
        cmd("assembly.toggle_visible", Internal, &[], AssemblyActive),
        // How finely components are drawn
        cmd("assembly.mesh_level", Internal, &[], AssemblyActive),
        cmd("assembly.insert_close", Internal, &[], AssemblyActive),
        // Split parts on the placing card: {"on"};
        // a body ticked or unticked: {"body"}
        cmd("assembly.insert_split", Internal, &[], AssemblyActive),
        cmd("assembly.insert_tick", Internal, &[], AssemblyActive),
        // Split Part…: a whole component's bodies each a
        // component of its own; {"component"?}; split_tick {"body"}, or {"all"} on or off
        cmd("assembly.split_part", Internal, &[], AssemblyActive),
        cmd("assembly.split_tick", Internal, &[], AssemblyActive),
        cmd("assembly.split_accept", Internal, &[], AssemblyActive),
        cmd("assembly.split_cancel", Internal, &[], AssemblyActive),
        // with two entities selected it mates them at once; else it waits
        // for them (FeatureTool::waiting's way)
        cmd("assembly.mate", Assembly, &["m"], AssemblyActive),
        // Linear and Circular Component Pattern: what is selected goes in its boxes, else it
        // waits for them
        cmd("assembly.linear_pattern", Assembly, &[], AssemblyActive),
        cmd("assembly.circular_pattern", Assembly, &[], AssemblyActive),
        // {"component"?}, else what is selected goes in the
        // box; the panel's own: {"component"} out of the box, the name typed,
        // {"component"} fixed inside, {"folder"?} its file goes in
        // virtual parts, kept in the assembly's own file
        cmd("assembly.new_part", Assembly, &[], AssemblyActive),
        // {"component"?, "path"?}
        cmd(
            "assembly.save_out",
            Assembly,
            &[],
            AssemblySelectionOrVirtual,
        ),
        // {"component"?}
        cmd("assembly.make_virtual", Assembly, &[], AssemblySelection),
        cmd("assembly.make_sub_assembly", Assembly, &[], AssemblyActive),
        cmd(
            "assembly.dissolve_sub_assembly",
            Assembly,
            &[],
            AssemblyActive,
        ),
        // {"view"?} edits that one, else a new one; its steps
        // worked out; the assembly together again
        cmd("assembly.exploded_view", Assembly, &[], AssemblyActive),
        cmd("assembly.auto_explode", Assembly, &[], AssemblyActive),
        cmd("assembly.collapse", Assembly, &[], AssemblyActive),
        // the list's and the pill's: {"view"}; {"out"} 0 to 1
        cmd("assembly.exploded_show", Internal, &[], AssemblyActive),
        cmd("assembly.exploded_out", Internal, &[], AssemblyActive),
        cmd("assembly.exploded_rename", Internal, &[], AssemblyActive),
        cmd("assembly.exploded_duplicate", Internal, &[], AssemblyActive),
        cmd("assembly.exploded_delete", Internal, &[], AssemblyActive),
        // the tool's: {"step"}, {"component"}, {"index"}
        cmd("assembly.explode_step", Internal, &[], AssemblyActive),
        cmd("assembly.explode_drop", Internal, &[], AssemblyActive),
        cmd("assembly.explode_suppress", Internal, &[], AssemblyActive),
        cmd("assembly.explode_unpick", Internal, &[], AssemblyActive),
        cmd("assembly.explode_box", Internal, &[], AssemblyActive),
        cmd("assembly.explode_flip", Internal, &[], AssemblyActive),
        cmd("assembly.explode_lines", Internal, &[], AssemblyActive),
        cmd("assembly.explode_name", Internal, &[], AssemblyActive),
        cmd("assembly.explode_distance", Internal, &[], AssemblyActive),
        cmd("assembly.explode_accept", Internal, &[], AssemblyActive),
        cmd("assembly.explode_cancel", Internal, &[], AssemblyActive),
        cmd("assembly.sub_unpick", Internal, &[], AssemblyActive),
        cmd("assembly.sub_name", Internal, &[], AssemblyActive),
        cmd("assembly.sub_fixed", Internal, &[], AssemblyActive),
        cmd("assembly.sub_accept", Internal, &[], AssemblyActive),
        cmd("assembly.sub_cancel", Internal, &[], AssemblyActive),
        // {"pattern"}: a component pattern opened in its tool
        cmd("assembly.edit_pattern", Assembly, &[], AssemblyActive),
        // {"field": "count" | "gap"}: a component pattern's value varies by
        // configuration, the table opening at it
        cmd("configuration.vary_pattern", Internal, &[], AssemblyActive),
        // {"component"}: a pattern's copy left out, by its place, for every
        // seed; none, the copy selected
        cmd("assembly.skip_instance", Assembly, &[], AssemblyActive),
        // the pattern tool's boxes ({"index"}, {"box", "index"} to take
        // one out), its options, a field typed in ({"field"}), OK and
        // Cancel; its keys are its own while it runs (Enter, Esc, Tab)
        cmd("pattern.box", Internal, &[], AssemblyActive),
        cmd("pattern.next_box", Internal, &[], AssemblyActive),
        cmd("pattern.unpick", Internal, &[], AssemblyActive),
        cmd("pattern.flip", Internal, &[], AssemblyActive),
        cmd("pattern.second", Internal, &[], AssemblyActive),
        cmd("pattern.equal", Internal, &[], AssemblyActive),
        cmd("pattern.type", Internal, &[], AssemblyActive),
        cmd("pattern.accept", Internal, &[], AssemblyActive),
        cmd("pattern.cancel", Internal, &[], AssemblyActive),
        // P in an assembly: every component's planes and the assembly's
        // drawn, and picked in the view; the model's P is
        // the part's planes
        cmd("assembly.toggle_planes", Assembly, &["p"], AssemblyActive),
        // {"component", "datum", "extend"?}: a component's plane, axis or
        // origin, or the assembly's own (`component` its name), from its
        // tree row or the view: the Mate tool takes it, else it is picked
        cmd("assembly.pick_datum", Internal, &[], AssemblyActive),
        // {"mate"}: opens a mate in the Mate tool
        cmd("assembly.edit_mate", Assembly, &[], AssemblyActive),
        cmd("assembly.suppress_mate", Assembly, &[], AssemblySelection),
        // {"components"?}: the assembly's own components
        // suppressed, or brought back where all are; none, those selected
        cmd("assembly.suppress_component", Assembly, &[], AssemblyActive),
        // dragging moves (or turns) the components under the pointer
        cmd("assembly.move_component", Assembly, &[], AssemblyActive),
        cmd("assembly.rotate_component", Assembly, &[], AssemblyActive),
        // Move or Rotate Component's OK, Cancel and value (the gizmo's prototype): Enter, Esc and digits while it runs
        // a component going in where the user clicks
        cmd("assembly.place_accept", Internal, &[], AssemblyActive),
        cmd("assembly.place_cancel", Internal, &[], AssemblyActive),
        // Fit Curve: the Curves'
        // curves selected that run end to end made one control point curve
        // within a tolerance; its card's OK, Cancel, degree and tolerance
        cmd("curves.fit", Sketch, &[], FreePart),
        // Join and Unjoin: the
        // Curves' curves selected made one for selection, and parted
        cmd("curves.join", Sketch, &[], FreePart),
        cmd("curves.unjoin", Sketch, &[], FreePart),
        cmd("curves.fit_accept", Internal, &[], FreePart),
        cmd("curves.fit_cancel", Internal, &[], FreePart),
        cmd("curves.fit_degree", Internal, &[], FreePart),
        cmd("curves.fit_type", Internal, &[], FreePart),
        // Freeform's Move, Rotate, Scale and Duplicate of the Curves: its OK, Cancel and value field
        cmd("curves.transform_accept", Internal, &[], PartModel),
        cmd("curves.transform_cancel", Internal, &[], PartModel),
        cmd("curves.transform_type", Internal, &[], PartModel),
        cmd("curves.transform_axis", Internal, &[], PartModel),
        cmd("curves.transform_uniform", Internal, &[], PartModel),
        // Orientation and Pivot while Move, Rotate, Scale or
        // Duplicate runs: its own keys
        cmd("transform.orientation", Feature, &["w"], Transform),
        cmd("transform.pivot", Feature, &[], Transform),
        cmd("transform.place_pivot", Feature, &["v"], Transform),
        cmd("transform.clear_pivot", Feature, &["alt-v"], Transform),
        // Freeform's Extrude: the way it goes along the part's axis, then
        // dragged; the same key
        // again goes back to the way the profile goes of itself
        cmd("feature.direction_x", Feature, &["x"], FreeDirection),
        cmd("feature.direction_y", Feature, &["y"], FreeDirection),
        cmd("feature.direction_z", Feature, &["z"], FreeDirection),
        // The pointer drives the gizmo along an axis, in a
        // plane or freely, no button held
        cmd("transform.drive_x", Feature, &["x"], Transform),
        cmd("transform.drive_y", Feature, &["y"], Transform),
        cmd("transform.drive_z", Feature, &["z"], Transform),
        cmd("transform.drive_yz", Feature, &["shift-x"], Transform),
        cmd("transform.drive_xz", Feature, &["shift-y"], Transform),
        cmd("transform.drive_xy", Feature, &["shift-z"], Transform),
        cmd("transform.drive_free", Feature, &["g"], Transform),
        cmd("transform.drive_uniform", Feature, &["s"], Transform),
        cmd("transform.freestyle", Feature, &["f"], Transform),
        cmd("transform.freestyle_by", Internal, &[], Transform),
        cmd("assembly.transform_accept", Internal, &[], AssemblyActive),
        // G and R on the components selected, lighter than Move
        // and Rotate Component
        cmd("assembly.grab_move", Assembly, &["g"], AssemblySelection),
        cmd("assembly.grab_rotate", Assembly, &["r"], AssemblySelection),
        cmd("assembly.grab_accept", Internal, &[], AssemblyActive),
        cmd("assembly.grab_cancel", Internal, &[], AssemblyActive),
        cmd("assembly.transform_cancel", Internal, &[], AssemblyActive),
        cmd("assembly.transform_type", Internal, &[], AssemblyActive),
        cmd("assembly.fix", Assembly, &[], AssemblySelection),
        cmd("assembly.float", Assembly, &[], AssemblySelection),
        // a sub-assembly's insides moving in this assembly, or as it has them
        cmd("assembly.make_flexible", Assembly, &[], AssemblySelection),
        cmd("assembly.make_rigid", Assembly, &[], AssemblySelection),
        // H on what shows hides it, on what is hidden shows it
        cmd("assembly.hide", Assembly, &["h"], AssemblyActive),
        // a component's menu: which of its part's display states it shows,
        // and a finish over its part's, in the state showing
        cmd("assembly.component_state", Internal, &[], AssemblyActive),
        cmd("assembly.component_finish", Internal, &[], AssemblyActive),
        cmd("assembly.show_all", Assembly, &["shift-h"], AssemblyActive),
        // only the components selected show,
        // inside what is isolated already; with nothing selected, one level
        // out
        cmd("assembly.isolate", Assembly, &["."], AssemblyActive),
        // for modelling, not looks: the components selected
        // see-through, clicks going through them to what is behind or
        // inside; on ones already transparent, opaque again
        cmd("assembly.transparent", Assembly, &[], AssemblySelection),
        // one level out
        cmd("assembly.exit_isolate", Assembly, &[], AssemblyActive),
        cmd("assembly.open_part", Assembly, &["o"], AssemblySelection),
        // the component's part in Part mode, or a sub-assembly in its tab, or
        // a part or sub-assembly inside one; the rest of the assembly drawn
        // faint around it and never picked
        cmd("assembly.edit_in_context", Assembly, &[], AssemblySelection),
        // back from a part edited in context, the view as it was left
        cmd("part.return_to_assembly", Assembly, &[], PartOpen),
        // the assembly drawn around a part edited in context, or not
        cmd("part.show_context", Assembly, &[], PartOpen),
        // what the other parts offer drawn, or not
        cmd("part.show_interfaces", Assembly, &[], PartOpen),
        // a sketch, plane, axis or point offered to other parts, or no longer
        cmd("interface.add", Feature, &[], PartModel),
        cmd("interface.remove", Feature, &[], PartModel),
        // {"item"}: what another part of the assembly offers, copied into
        // the part edited in it, a sketch or a tool open or not
        cmd("interface.use", Internal, &[], PartOpen),
        // {"object"?}: a copy as the part it is from has it now
        cmd("interface.update", Feature, &[], PartModel),
        cmd("interface.break_link", Feature, &[], PartModel),
        // {"update"?}: the parts of the assembly with copies of what has moved
        // in it listed, then updated or left
        cmd("interface.update_moved", Assembly, &[], AssemblyActive),
        // F2: the selected component's or mate's name typed in its row;
        // {"object"} names it, {"label"} sets it
        cmd("assembly.rename", Assembly, &["f2"], AssemblyActive),
        // {"component", "path"?}: a component whose part was not found
        // pointed at its file, with every other of the same part (the
        // tree's Locate…, as a drawing's model's)
        cmd("assembly.locate_part", Internal, &[], AssemblyActive),
        // {"tab": "assembly"|"variables"}
        cmd("assembly.left_tab", Internal, &[], AssemblyActive),
        // the Mate tool: {"kind"}, alignment, the value, OK and Cancel
        cmd("mate.kind", Internal, &[], MateTool),
        cmd("mate.align", Assembly, &["a"], MateTool),
        cmd("mate.flip", Assembly, &["f"], MateTool),
        // {"on"?}: a Distance or an Angle that moves between two ends
        cmd("mate.limits", Assembly, &[], MateTool),
        // Two origins, Coincident, their axes lined up too
        cmd("mate.align_axes", Assembly, &[], MateTool),
        cmd("mate.type_value", Internal, &[], MateTool),
        // {"index"}: forgets a picked entity
        cmd("mate.unpick", Internal, &[], MateTool),
        cmd("mate.accept", Assembly, &["enter"], MateTool),
        cmd("mate.cancel", Assembly, &["escape"], MateTool),
        cmd("drawing.new_from_part", Drawing, &[], ModelOrStart),
        cmd("drawing.model_view", Drawing, &["m"], DrawingNotTemplate),
        cmd("drawing.standard_3_view", Drawing, &[], DrawingNotTemplate),
        cmd(
            "drawing.projected_view",
            Drawing,
            &["p"],
            DrawingNotTemplate,
        ),
        cmd("drawing.section_view", Drawing, &["s"], DrawingNotTemplate),
        cmd("drawing.detail_view", Drawing, &["e"], DrawingNotTemplate),
        // a greyed stub on the Views tab, "Not built yet"; out of the
        // palette (decision 3)
        cmd("drawing.break", Internal, &[], DrawingNotTemplate),
        // a sheet metal body laid flat, as a view ({"body"}: that one)
        cmd("drawing.flat_view", Drawing, &[], DrawingNotTemplate),
        cmd(
            "drawing.toggle_hidden_lines",
            Drawing,
            &["h"],
            DrawingNotTemplate,
        ),
        // Shift+H: an assembly view's hidden components as ghosts, to be
        // picked and shown again ({"view"}: that one)
        cmd(
            "drawing.toggle_ghosts",
            Drawing,
            &["shift-h"],
            DrawingNotTemplate,
        ),
        // {"view", "component"}: one hidden in a view shown again
        cmd("drawing.show_part", Internal, &[], DrawingActive),
        // a section of an assembly leaving components whole, a
        // section scope: the selection's, or
        // {"view", "component", "cut"} that one
        cmd("drawing.exclude_from_section", Drawing, &[], DrawingActive),
        // {"view", "component", "name"?}: a component's own hatch in a
        // section, or the view's again
        cmd("drawing.set_part_hatch", Internal, &[], DrawingActive),
        cmd(
            "drawing.toggle_tangent_edges",
            Drawing,
            &[],
            DrawingNotTemplate,
        ),
        cmd("drawing.break_alignment", Drawing, &[], DrawingNotTemplate),
        // what is selected, else what the pointer is on
        cmd("drawing.grab", Drawing, &["g"], DrawingActive),
        // the arrows nudge what is selected a millimetre on the paper,
        // Shift ten
        cmd("drawing.nudge_left", Drawing, &["left"], DrawingSelection),
        cmd("drawing.nudge_right", Drawing, &["right"], DrawingSelection),
        cmd("drawing.nudge_up", Drawing, &["up"], DrawingSelection),
        cmd("drawing.nudge_down", Drawing, &["down"], DrawingSelection),
        cmd(
            "drawing.nudge_left_far",
            Drawing,
            &["shift-left"],
            DrawingSelection,
        ),
        cmd(
            "drawing.nudge_right_far",
            Drawing,
            &["shift-right"],
            DrawingSelection,
        ),
        cmd(
            "drawing.nudge_up_far",
            Drawing,
            &["shift-up"],
            DrawingSelection,
        ),
        cmd(
            "drawing.nudge_down_far",
            Drawing,
            &["shift-down"],
            DrawingSelection,
        ),
        // a drawing tool's pick box: {"input", "index"}
        // takes that pick out; {"input"} sends clicks into that box again
        cmd("drawing.tool_unpick", Internal, &[], DrawingActive),
        cmd("drawing.tool_input", Internal, &[], DrawingActive),
        cmd(
            "drawing.done",
            Drawing,
            // Enter and right-click are OK (decision 2)
            &["enter"],
            DrawingActive,
        ),
        cmd("drawing.cancel", Drawing, &["escape"], DrawingActive),
        cmd("drawing.line", Internal, &["l"], DrawingActive),
        cmd("drawing.rectangle", Internal, &["r"], DrawingActive),
        cmd("drawing.circle", Internal, &["c"], DrawingActive),
        cmd("drawing.arc", Internal, &["a"], DrawingActive),
        cmd("drawing.spline", Internal, &["b"], DrawingActive),
        cmd("drawing.point", Internal, &[], DrawingActive),
        cmd("annotate.smart_dimension", Annotate, &["d"], DrawingActive),
        cmd("annotate.aligned", Annotate, &[], DrawingActive),
        cmd("annotate.radius", Annotate, &[], DrawingActive),
        cmd("annotate.diameter", Annotate, &[], DrawingActive),
        cmd("annotate.angle", Annotate, &[], DrawingActive),
        cmd("annotate.note", Annotate, &["n"], DrawingActive),
        cmd("annotate.hole_callout", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.centre_mark", Annotate, &[], DrawingNotTemplate),
        cmd(
            "annotate.intersection",
            Annotate,
            &["shift-q"],
            DrawingActive,
        ),
        cmd("annotate.centreline", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.balloon", Annotate, &[], DrawingNotTemplate),
        // a balloon for every part the view shows
        cmd("annotate.auto_balloon", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.bom", Annotate, &[], DrawingNotTemplate),
        // {"ann", "part"}: a part of several bodies in a
        // BOM listed with its bodies under it, or not
        cmd("drawing.bom_expand", Internal, &[], DrawingNotTemplate),
        cmd("drawing.bom_column", Internal, &[], DrawingNotTemplate),
        // a flat pattern view's bends in a table
        cmd("annotate.bend_table", Annotate, &[], DrawingNotTemplate),
        // a drawing's revisions
        cmd("annotate.revision_table", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.new_revision", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.revision_cloud", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.revision_mark", Annotate, &[], DrawingNotTemplate),
        cmd(
            "annotate.geometric_tolerance",
            Annotate,
            &[],
            DrawingNotTemplate,
        ),
        cmd("annotate.datum_feature", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.weld_symbol", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.surface_finish", Annotate, &[], DrawingNotTemplate),
        cmd("annotate.reattach", Annotate, &[], DrawingNotTemplate),
        cmd("sheet.add", Drawing, &[], DrawingActive),
        // sheet templates: a sheet's template, picked,
        // reloaded; a template's own tab; the library
        cmd("sheet.template", Drawing, &[], DrawingNotTemplate),
        cmd("sheet.reload_template", Drawing, &[], DrawingNotTemplate),
        cmd("sheet.template_dialog", Internal, &[], DrawingActive),
        cmd("sheet.use_template", Internal, &[], DrawingActive),
        cmd("sheet.locate_template", Internal, &[], DrawingActive),
        cmd("template.new", File, &[], Always),
        cmd("template.save_as_new", File, &[], DrawingNotTemplate),
        cmd("template.open", Internal, &[], Always),
        cmd("template.new_dialog", Internal, &[], Always),
        cmd("template.create", Internal, &[], Always),
        cmd("template.share_ok", Internal, &[], DrawingActive),
        cmd("template.field", Annotate, &[], TemplateActive),
        cmd("template.picture", Annotate, &[], TemplateActive),
        cmd("template.symbol", Annotate, &[], TemplateActive),
        // New Sheet in a template's tab (its bar's; the palette's New Sheet
        // asks the same there)
        cmd("template.add_sheet", Internal, &[], DrawingActive),
        cmd("template.new_sheet_dialog", Internal, &[], DrawingActive),
        cmd("template.new_sheet_ok", Internal, &[], DrawingActive),
        cmd("template.set_sheet", Internal, &[], DrawingActive),
        cmd("template.set", Internal, &[], DrawingActive),
        cmd("template.properties", Drawing, &[], TemplateActive),
        cmd("template.reveal", Internal, &[], Always),
        // the Library: its pages' rows and what they do,
        // each by {"kind", "key"}
        cmd("library.show", Window, &[], Always),
        cmd("library.pick", Internal, &[], Always),
        cmd("library.sheet", Internal, &[], Always),
        cmd("library.open", Internal, &[], Always),
        cmd("library.duplicate", Internal, &[], Always),
        cmd("library.shape", Internal, &[], Always),
        cmd("library.delete", Internal, &[], Always),
        cmd("library.new", Internal, &[], Always),
        // a material or finish changed on its page: a version
        // of it started, a property set, and how it ends
        cmd("library.version", Internal, &[], Always),
        cmd("library.set", Internal, &[], Always),
        cmd("library.save", Internal, &[], Always),
        cmd("library.cancel", Internal, &[], Always),
        cmd("template.copy_to_mine", Internal, &[], Always),
        cmd("template.delete_shared", Internal, &[], Always),
        cmd("templates.read", File, &[], Always),
        cmd("templates.show_folder", File, &[], Always),
        cmd("sheet.properties", Drawing, &[], DrawingActive),
        cmd("sheet.next", Drawing, &["cmd-down"], DrawingActive),
        cmd("sheet.previous", Drawing, &["cmd-up"], DrawingActive),
        cmd("drawing.properties", Drawing, &[], DrawingActive),
        cmd("drawing.add_model", Drawing, &[], DrawingNotTemplate),
        cmd("file.export_drawing", File, &["cmd-e"], DrawingActive),
        // the system's print panel with the whole set of sheets, drawn
        // by the PDF export's renderer (the set by default), its page
        // range the way to print fewer; Print Sheet… the sheet showing
        // alone
        cmd("file.print", File, &["cmd-p"], DrawingActive),
        cmd("file.print_sheet", File, &[], DrawingActive),
        cmd("style.new", Drawing, &[], DrawingActive),
        cmd("style.new_folder", Drawing, &[], DrawingActive),
        cmd("style.duplicate", Drawing, &[], DrawingActive),
        cmd("drawing.rename", Drawing, &["f2"], DrawingActive),
        cmd("style.delete", Drawing, &[], DrawingActive),
        // What the drawing's panels and dialogs do, as commands (one path
        // for clicks, scripts and tests).
        cmd("drawing.create", Internal, &[], Always),
        cmd("drawing.new_dialog", Internal, &[], Always),
        cmd("window.show_tab", Internal, &[], Always),
        // windows: a tab into another window's strip or
        // along its own, {"tab": "part:3", "window"?, "index"?}
        cmd("window.move_tab", Internal, &[], Always),
        // the tab showing (or {"tab"}) into a window of its own
        cmd("window.new_window", Window, &[], Always),
        // the window with its tabs; the primary's is Quit
        cmd("window.close", Window, &["cmd-shift-w"], Always),
        // the tab shown before, and on through the tabs most recently shown
        // first while Ctrl is held; Ctrl let go ends it
        cmd("window.next_tab", Window, &["ctrl-tab"], Always),
        cmd("window.previous_tab", Window, &["ctrl-shift-tab"], Always),
        cmd("window.end_tab_cycle", Internal, &[], Always),
        // {"window"}: to the front
        cmd("window.focus", Internal, &[], Always),
        cmd("drawing.select", Internal, &[], DrawingActive),
        cmd("drawing.hover", Internal, &[], DrawingActive),
        cmd("drawing.left_tab", Internal, &[], DrawingActive),
        cmd("drawing.orientation", Internal, &[], DrawingActive),
        cmd("drawing.edit", Internal, &[], DrawingActive),
        // what a script changes in the drawing, one step:
        // {"do": an action's id, "args"}
        cmd("drawing.change", Internal, &[], DrawingActive),
        cmd("drawing.set", Internal, &[], DrawingActive),
        cmd("drawing.close_dialog", Internal, &[], DrawingActive),
        cmd("drawing.export_option", Internal, &[], DrawingActive),
        cmd("drawing.export_run", Internal, &[], DrawingActive),
        cmd("drawing.show_lost", Annotate, &[], DrawingNotTemplate),
        cmd("style.select", Internal, &[], DrawingActive),
        cmd("style.delete_folder", Internal, &[], DrawingActive),
        cmd("style.toggle_folder", Internal, &[], DrawingActive),
        cmd("style.drag_over", Internal, &[], DrawingActive),
        cmd("style.move", Internal, &[], DrawingActive),
        cmd("style.apply", Internal, &[], DrawingActive),
        cmd("drawing.field_value", Internal, &[], DrawingActive),
        cmd("outline.select", Internal, &[], DrawingActive),
        cmd("outline.hide", Internal, &[], DrawingActive),
        cmd("drawing.cancel_projection", Internal, &[], DrawingActive),
        cmd("outline.lock", Internal, &[], DrawingActive),
        cmd("outline.toggle", Internal, &[], DrawingActive),
        cmd("outline.drag_over", Internal, &[], DrawingActive),
        cmd("outline.move", Internal, &[], DrawingActive),
        cmd("outline.filter", Internal, &[], DrawingActive),
        cmd("outline.frame", Internal, &[], DrawingActive),
        cmd("model.select", Internal, &[], DrawingActive),
        // {"view": n} (it and the views hanging from it, else those
        // selected) or {"model": n} (every view of it), {"configuration":
        // id} or null for the part's default: which of its part's
        // configurations a drawing's views show
        cmd("drawing.view_configuration", Internal, &[], DrawingActive),
        cmd("toast.dismiss", Internal, &[], Always),
        // {"id"}: a toast's Details, open or closed: what the engine or the
        // system said of the failure it tells
        cmd("toast.details", Internal, &[], Always),
        cmd("window.get_started", Window, &[], Always),
        cmd("settings.page", Internal, &[], Always),
        cmd("settings.key_context", Internal, &[], Always),
        cmd("settings.capture", Internal, &[], Always),
        cmd("settings.reassign", Internal, &[], Always),
        cmd("library.share", Internal, &[], Always),
        cmd("library.reveal", Internal, &[], Always),
        // another version of the selected copy of a template
        cmd("sketch.template_version", Internal, &[], SketchActive),
        cmd("settings.edit", Internal, &[], Always),
        cmd("settings.step", Internal, &[], Always),
        cmd("settings.search", Internal, &[], Always),
        cmd("settings.reset_key", Internal, &[], Always),
        cmd("settings.reset_keys", Window, &[], Always),
        cmd("settings.set", Internal, &[], Always),
        // the camera's mouse gestures (Settings › General › Camera)
        cmd("settings.camera_capture", Internal, &[], Always),
        cmd("settings.camera_set", Internal, &[], Always),
        cmd("settings.camera_remove", Internal, &[], Always),
        cmd("settings.camera_menu", Internal, &[], Always),
        cmd("document.units", Internal, &[], Always),
        cmd("document.units_menu", Internal, &[], Always),
        cmd("settings.keys_menu", Internal, &[], Always),
        cmd("settings.paper_menu", Internal, &[], Always),
        cmd("settings.get_started_step", Internal, &[], Always),
        cmd("settings.get_started_done", Internal, &[], Always),
        // Tool modifiers: commands, so they remap and the tool's key row
        // reads them from the keymap.
        cmd(
            "dimension.measure_horizontal",
            Annotate,
            &["h"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.measure_vertical",
            Annotate,
            &["v"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.measure_aligned",
            Annotate,
            &["a"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.measure_smart",
            Annotate,
            &["d"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.cycle_text",
            Annotate,
            &["t"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.toggle_text_place",
            Annotate,
            &["i"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.flip_arrows",
            Annotate,
            &["f"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.toggle_diameter",
            Annotate,
            &["m"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.far_side",
            Annotate,
            &["w"],
            DrawingTool(Tool::Dimension),
        ),
        cmd(
            "dimension.reflex",
            Annotate,
            &["r"],
            DrawingTool(Tool::Dimension),
        ),
        cmd("section.flip", Drawing, &["f"], DrawingTool(Tool::Section)),
        cmd(
            "section.toggle_alignment",
            Drawing,
            &["a"],
            DrawingTool(Tool::Section),
        ),
        cmd(
            "projected.toggle_alignment",
            Drawing,
            &["a"],
            DrawingTool(Tool::Projected),
        ),
        cmd(
            "model_view.next_orientation",
            Drawing,
            &["tab"],
            DrawingTool(Tool::ModelView),
        ),
        // Re-attach's candidates: the next one lit
        cmd(
            "reattach.next_candidate",
            Drawing,
            &["tab"],
            DrawingTool(Tool::Reattach),
        ),
        cmd(
            "note.toggle_placement",
            Drawing,
            &["tab"],
            DrawingTool(Tool::Note),
        ),
        cmd("note.add_leader", Drawing, &[], DrawingSelection),
        // --- debug: in debug builds and the harness only (the app drops
        // them elsewhere)
        // {"language": "en-GB" | "accented" | "ids"}: the language the app's
        // text shows in, a test language too; with none, the next of them
        // (English is the only real one yet)
        cmd("debug.language", Debug, &[], Always),
        cmd("debug.screenshot", Debug, &[], Always),
        // {"state": "filled" | "refused" | "lost"}: the running tool's boxes
        // filled from its contract's examples, nothing built, an entry
        // refused or lost: the harness's generated tool shots
        cmd("debug.tool_state", Debug, &[], FeatureTool),
        // the Script panel's editor with a script, its marks, its cursor
        cmd("debug.script_editor", Debug, &[], Always),
        // an algorithmic part's script as its file has it, over the tab's
        // changes
        cmd("algo.reload_file", File, &[], AlgoActive),
        // Extensions: what their panels run. Each extension's
        // own commands come from its manifest, registered at startup.
        cmd("extension.action", Internal, &[], ExtensionActive),
        cmd("extension.input", Internal, &[], ExtensionActive),
        cmd("extension.edit", Internal, &[], ExtensionActive),
        cmd("extension.pick", Internal, &[], ExtensionActive),
        // An axis picked in the view: {"id", "node"}
        // picks for that row (a click on it); `extension.pick` with
        // {"edge"} or {"axis"} takes one for it; Esc stops.
        cmd("extension.pick_axis", Internal, &[], ExtensionActive),
        cmd(
            "extension.cancel_pick",
            Internal,
            &["escape"],
            ExtensionActive,
        ),
        // A refusal's ×: what was asked cannot be done,
        // said beside the control that asked; Esc and a click anywhere
        // close it too.
        cmd("extension.dismiss", Internal, &[], ExtensionActive),
        // The tree of an extension's tab (protocol 2): {"node": id}; the
        // verbs take the selected node when none is named.
        cmd("extension.select", Internal, &[], ExtensionActive),
        cmd(
            "extension.select_next",
            Internal,
            &["down"],
            ExtensionActive,
        ),
        cmd(
            "extension.select_previous",
            Internal,
            &["up"],
            ExtensionActive,
        ),
        cmd("extension.expand", Internal, &["right"], ExtensionActive),
        cmd("extension.collapse", Internal, &["left"], ExtensionActive),
        cmd("extension.run", Internal, &[], ExtensionActive),
        cmd("extension.stop", Internal, &[], ExtensionActive),
        // {"kind"}: New makes a top-level node of it, Add one in the
        // selection (an analysis in a simulation).
        cmd("extension.new", Internal, &[], ExtensionActive),
        cmd("extension.add", Internal, &[], ExtensionActive),
        // F2: the selected node's name typed in its row; {"label"} sets it
        cmd("extension.rename", Extension, &["f2"], ExtensionActive),
        cmd(
            "extension.delete",
            Extension,
            &["delete", "backspace"],
            ExtensionActive,
        ),
        // the settings' level: {"level": "simple" | "advanced"}
        cmd("extension.detail", Internal, &[], ExtensionActive),
        // a command-bar tab: {"tab"}, the extension's or "view" (the app's
        // View tab)
        cmd("extension.bar_tab", Internal, &[], ExtensionActive),
        cmd("extension.restart", Extension, &[], ExtensionActive),
        // the stopped card's Details: what the extension or the system said
        cmd("extension.why_details", Internal, &[], ExtensionActive),
        // tests: hold a recorded run at a fraction
        cmd("extension.replay", Internal, &[], Always),
        // An extension's motion layer played in its view: the playhead is the host's, as
        // folding the tree is; the playback bar's buttons run these.
        // Space: only while a motion shows; with none it does nothing,
        // silently (it put "Nothing is playing" in red)
        cmd("playback.toggle", Extension, &["space"], MotionShowing),
        cmd("playback.play", Internal, &[], ExtensionActive),
        cmd("playback.pause", Internal, &[], ExtensionActive),
        // back to the start and playing, whether it played, waited or
        // ended
        cmd("playback.restart", Extension, &[], ExtensionActive),
        // {"rate"}: one of the motion's playback rates (½×, 1×, 2×)
        cmd("playback.rate", Internal, &[], ExtensionActive),
        // {"at", "layer"?, "done"?}: the playhead to a place on the axis
        // (seconds, or m/s on a speed scrubber); `done` lets go of a drag
        cmd("playback.scrub", Internal, &[], ExtensionActive),
        // {"factor"}: Exaggeration ×1, or ×N where the motion has it
        cmd("playback.motion", Internal, &[], ExtensionActive),
        cmd("playback.close", Extension, &[], ExtensionActive),
        // --- the PDM: shown only while it is on
        cmd("pdm.find", Pdm, &["cmd-shift-o"], PdmOn),
        cmd("pdm.open_item", Pdm, &[], PdmOn),
        cmd("pdm.open_version", Pdm, &[], PdmOn),
        cmd("pdm.open_local", Pdm, &[], PdmOn),
        cmd("pdm.open_branch_head", Pdm, &[], PdmOn),
        cmd("pdm.lock", Pdm, &[], PdmOn),
        cmd("pdm.unlock", Pdm, &[], PdmOn),
        cmd("pdm.delete_branch", Pdm, &[], PdmOn),
        cmd("pdm.ask_unlock", Pdm, &[], PdmOn),
        cmd("pdm.wait_unlock", Pdm, &[], PdmOn),
        cmd("pdm.ask_commit", Pdm, &[], PdmOn),
        cmd("pdm.branch", Pdm, &[], PdmOn),
        // a branch merged into another: {"doc"?, "item"?, "into"?: a
        // branch, "from"?: a version or a branch}
        cmd("pdm.merge", Pdm, &[], PdmOn),
        // {"key", "answer": "ours"|"theirs"|"both"|"none"}, or
        // {"key", "unit", "side": "ours"|"theirs"|"none"}
        cmd("pdm.merge_answer", Internal, &[], PdmOn),
        // {"by": 1|-1} or {"key"}: a conflict; {"by", "changes": true}: any change
        cmd("pdm.merge_step", Internal, &[], PdmOn),
        cmd("pdm.merge_before", Internal, &[], PdmOn),
        cmd("pdm.merge_fold", Internal, &[], PdmOn),
        // {"id"}: a configuration's tab over the merge
        cmd("pdm.merge_configuration", Internal, &[], PdmOn),
        cmd("pdm.merge_swap", Internal, &[], PdmOn),
        cmd("pdm.merge_cancel", Internal, &[], PdmOn),
        cmd("pdm.merge_finish", Internal, &[], PdmOn),
        cmd("pdm.merge_back", Internal, &[], PdmOn),
        cmd("pdm.compare_versions", Pdm, &[], PdmOn),
        cmd("pdm.copy_as_new", Pdm, &[], PdmOn),
        cmd("pdm.commit", Pdm, &["cmd-alt-s"], PdmOn),
        cmd("pdm.commit_all", Pdm, &[], PdmOn),
        cmd("pdm.release", Pdm, &[], PdmOn),
        cmd("pdm.submit_for_review", Internal, &[], PdmOn),
        cmd("pdm.release_with", Internal, &[], PdmOn),
        cmd("pdm.replace_component", Internal, &[], PdmOn),
        cmd("pdm.make_obsolete", Pdm, &[], PdmOn),
        cmd("pdm.reviews", Pdm, &[], PdmOn),
        cmd("pdm.open_review", Pdm, &[], PdmOn),
        cmd("pdm.compare_previous", Pdm, &[], PdmOn),
        cmd("pdm.review_next", Pdm, &[], PdmOn),
        cmd("pdm.review_previous", Pdm, &[], PdmOn),
        cmd("pdm.approve", Pdm, &[], PdmOn),
        cmd("pdm.reject", Pdm, &[], PdmOn),
        cmd("pdm.queue", Pdm, &[], PdmOn),
        cmd("pdm.retry_output", Pdm, &[], PdmOn),
        cmd("pdm.save_output", Pdm, &[], PdmOn),
        cmd("pdm.reference_follow", Pdm, &[], PdmOn),
        cmd("pdm.reference_pin", Pdm, &[], PdmOn),
        cmd("pdm.reference_pin_version", Pdm, &[], PdmOn),
        cmd("pdm.reference_move_to_release", Pdm, &[], PdmOn),
        // {"item", "place"?, "drop"?}: that item in; none: the dialog to
        // pick one from
        cmd("pdm.insert", Pdm, &[], PdmOn),
        // {"item", "doc"?}: that part's bodies into the part as an Import;
        // none: the dialog to pick one from (Import… asks first)
        cmd("pdm.import", Internal, &[], PdmOn),
        cmd("pdm.newer_releases", Pdm, &[], PdmOn),
        cmd("pdm.check_server", Pdm, &[], PdmOn),
        cmd(
            "pdm.sign_in",
            Pdm,
            &[],
            // Sign In to Imbrex's dialog, a way in
            Always,
        ),
        cmd("pdm.sign_out", Pdm, &[], PdmOn),
        cmd("pdm.set_up", Pdm, &[], Always),
        cmd("pdm.connect", Pdm, &[], Always),
        cmd("pdm.disconnect", Pdm, &[], PdmOn),
        // Settings › Imbrex, the server out of date, a member
        cmd("pdm.copy_mismatch", Pdm, &[], PdmOn),
        // the local Imbrex server's, the Server page's Warning Zone
        cmd("pdm.stop_local", Pdm, &[], PdmOn),
        cmd("pdm.delete_local", Pdm, &[], PdmOn),
        // Settings › Imbrex › This computer's Show Folder
        cmd("pdm.show_cache", Pdm, &[], PdmOn),
        // its Clear…: everything of the server's on this computer deleted
        cmd("pdm.clear_cache", Pdm, &[], PdmOn),
        cmd("pdm.set_up_cloud", Pdm, &[], Always),
        cmd("pdm.cloud", Internal, &[], Always),
        cmd("pdm.cloud_delete", Internal, &[], Always),
        // Set Up on a Linux Server: the dialog, and
        // its buttons' actions
        cmd("pdm.own_server", Pdm, &[], Always),
        cmd("pdm.own", Internal, &[], Always),
        cmd("debug.pdm_here", Debug, &[], Always),
        cmd("debug.pdm_cloud", Debug, &[], Always),
        cmd("pdm.local_server", Pdm, &[], PdmOn),
        // the server in use moved to this app's version of it (Admins)
        cmd("pdm.update_server", Pdm, &[], PdmOn),
        // Update Server's dialog: Show Progress, Close, Retry, and its
        // question's Update Server
        cmd("pdm.server_job", Internal, &[], Always),
        // other Cads holding this computer's PDM files, windowless
        // ones too, quit so this one connects
        cmd("pdm.quit_others", Pdm, &[], PdmOn),
        // the PDM servers running on this computer, all but the one in
        // use stopped
        cmd("pdm.servers", Pdm, &[], PdmOn),
        cmd("pdm.org_settings", Pdm, &[], PdmOn),
        cmd("pdm.project_settings", Pdm, &[], PdmOn),
        cmd("pdm.transfers", Pdm, &[], PdmOn),
        cmd(
            "pdm.join",
            Pdm,
            &[],
            // a way in: it turns Imbrex on as it begins
            Always,
        ),
        cmd("pdm.join_go", Internal, &[], PdmOn),
        cmd("pdm.join_cancel", Internal, &[], PdmOn),
        cmd("pdm.invite", Pdm, &[], PdmOn),
        cmd("pdm.set_role", Internal, &[], PdmOn),
        cmd("pdm.new_project", Pdm, &[], PdmOn),
        cmd("pdm.set_level", Internal, &[], PdmOn),
        cmd("pdm.override", Internal, &[], PdmOn),
        cmd("pdm.reset_override", Internal, &[], PdmOn),
        cmd("pdm.show", Internal, &[], PdmOn),
        cmd("pdm.ui", Internal, &[], Always),
        // bookmarks in place of folders: an item linked
        // into any number of them, nested under each project
        cmd("pdm.bookmark", Pdm, &[], PdmOn),
        cmd("pdm.bookmark_new", Pdm, &[], PdmOn),
        cmd("pdm.bookmark_rename", Internal, &[], PdmOn),
        cmd("pdm.bookmark_delete", Internal, &[], PdmOn),
        cmd("pdm.bookmark_move", Internal, &[], PdmOn),
        // the Search page across every project, and Smart Bookmarks
        cmd("pdm.search", Internal, &[], PdmOn),
        cmd("pdm.search_save", Pdm, &[], PdmOn),
        // an assembly's bill of materials in the middle island
        cmd("pdm.bom", Pdm, &[], PdmOn),
        cmd("pdm.bom_back", Internal, &[], PdmOn),
        cmd("pdm.edit", Internal, &[], Always),
        cmd("pdm.dialog", Internal, &[], Always),
        cmd("pdm.add", Internal, &[], PdmOn),
        cmd("pdm.dismiss", Internal, &[], Always),
    ]
}
