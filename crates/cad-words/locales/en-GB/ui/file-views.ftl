### Text of crates/cad-ui/src/file_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in pump
ui-file-views-open = Open
# in show, passed to choose_files
ui-file-views-add-model = Add Model
# in show, passed to choose_files
ui-file-views-insert = Insert
# in show, passed to choose_files
ui-file-views-locate = Locate
# in show, passed to choose_files
ui-file-views-update = Update
# in close_question, passed to sketch_open
ui-file-views-it-has-a-sketch-open-exit = A sketch is still open. Exit the sketch, then save, or your unsaved changes will be lost.
# in close_question, passed to else
ui-file-views-your-changes-are-lost-if-you = Your changes will be lost if you do not save them.
# in close_question, passed to child
ui-file-views-names-which-it-uses-have-changes = { $n ->
    [one] { $names }, which it uses, also has unsaved changes. Save will save it too.
   *[other] { $names }, which it uses, also have unsaved changes. Save will save them too.
}
# in close_question, passed to question_title
ui-file-views-running-stop-running2-and-close = { $running }. Stop { $several ->
    [yes] them
   *[no] it
} and close?
# in close_question
ui-file-views-closing-name-closes-its-terminal = Closing { $name } closes its terminal.
# in close_question
ui-file-views-closing-name-stops-running-what-is = Closing { $name } stops { $several ->
    [yes] them
   *[no] it
}. Any results so far will be lost.
# in close_question, passed to Some
ui-file-views-esc = Esc
# in close_question, passed to button
ui-file-views-stop-and-close = Stop and Close
# in close_question, passed to child
ui-file-views-save-changes-to-name-before-closing = Save changes to { $name } before closing?
# in close_question, passed to run_warning
ui-file-views-r-closing-stops-it = { $r }. Closing stops { $several ->
    [yes] them
   *[no] it
}.
# in close_question, passed to button
ui-file-views-dont-save = Don't Save
# in close_question, passed to button
ui-file-views-save = Save
ui-file-views-in-its-terminal = {" "}in its terminal
# in save_parts_dialog
ui-file-views-save-the-changed-part-too = Save the changed part too?
# in save_parts_dialog
ui-file-views-save-the-changed-assembly-too = Save the changed assembly too?
# in save_parts_dialog
ui-file-views-save-the-n-changed-parts-too = Save the { $n } changed parts too?
# in save_parts_dialog
ui-file-views-save-the-n-changed-files-too = Save the { $n } changed files too?
# in save_parts_dialog, passed to child
ui-file-views-name-uses-assemblies-with-changes-not = { $name } uses { $sub ->
    [yes] { $n ->
        [one] an assembly
       *[other] parts and assemblies
    }
   *[no] { $n ->
        [one] a part
       *[other] parts
    }
} with unsaved changes. Save everything to keep the assembly as it is now. If you save only the assembly, its mates will use { $sub ->
    [yes] { $n ->
        [one] it
       *[other] the parts
    }
   *[no] the parts
} as last saved.
# in save_parts_dialog, passed to button
ui-file-views-assembly-only = Assembly Only
# in save_parts_dialog, passed to button
ui-file-views-save-all = Save All
# in ext_close_question, passed to child
ui-file-views-closing-the-tab-stops-running-what = Closing the tab stops { $several ->
    [yes] them
   *[no] it
}, and any results so far will be lost. Finished results stay with the part. Use Evaluate › { $mode } to see them again.
# in ext_delete_dialog
ui-file-views-delete-label = Delete { $label }?
# in ext_delete_dialog, passed to Some
ui-file-views-it-cant-be-undone = This cannot be undone.
# in ext_delete_dialog, passed to btn
ui-file-views-delete = Delete
# in replace_question, passed to button
ui-file-views-replace = Replace
# in replace_question, passed to button
ui-file-views-save-as = Save As…
# in delete_question, passed to lead_switch
ui-file-views-delete-children = Delete children
# in delete_question, passed to child
ui-file-views-fails = Fails
# in delete_question, passed to view
ui-file-views-turn-on-delete-children-to-choose = Turn on Delete children to choose
# in delete_question
ui-file-views-sketches-stay-as-separate-rows-when = { $count ->
    [one] When this is off, { $sketches } is kept as a separate row
   *[other] When this is off, { $sketches } are kept as separate rows
}
# in delete_question, passed to lead_switch
ui-file-views-delete-absorbed-sketches = Delete absorbed sketches
# in discard_question, passed to is_new
ui-file-views-label-is-new-it-goes-with = { $label } has never been saved. It will be discarded with everything in it.
# in discard_question, passed to else
ui-file-views-label-goes-back-to-how-it = { $label } will go back to how it was when you opened it.
# in discard_question, passed to child
ui-file-views-discard-the-changes-to-label = Discard the changes to { $label }?
# in discard_question, passed to button
ui-file-views-discard = Discard
# in quit_dialog
ui-file-views-r-stop-it-or-them-and = { $r }. Stop { $several ->
    [yes] them
   *[no] it
} and quit?
# in quit_dialog
ui-file-views-save-changes-to-unsaved-before-quitting = Save changes to { $unsaved } before quitting?
# in quit_dialog
ui-file-views-save-changes-to-n-documents-before = Save changes to { $n } documents before quitting?
# in quit_dialog: the same where one of them is a material or a finish of the Library's
ui-file-views-save-your-changes-before-quitting = Save { $n } unsaved items before quitting?
# in quit_dialog: beside a material or a finish, where it is
ui-file-views-library = Library
# in quit_dialog, passed to saving
ui-file-views-saving = Saving…
# in quit_dialog
ui-file-views-the-engine-is-not-running-so = The engine is not running, so nothing can be saved now. You can recover the last autosave when you open { -app } again.
# in quit_dialog
ui-file-views-quitting-stops-what-runs-what-is = Quitting stops everything that is running. Any results so far will be lost.
# in quit_dialog, passed to run_warning
ui-file-views-r-quitting-stops-it-or-them = { $r }. Quitting stops { $several ->
    [yes] them
   *[no] it
}.
# in quit_dialog, passed to n
ui-file-views-stop-and-quit = Stop and Quit
# in recovery_dialog, passed to file
ui-file-views-not-saved-yet = Not saved yet
# in recovery_dialog, passed to child
ui-file-views-autosaved-now = autosaved { $now }
# in recovery_dialog
ui-file-views-recover-label = Recover { $label }?
# in recovery_dialog, passed to else
ui-file-views-recover-n-documents = Recover { $n } documents?
# in recovery_dialog
ui-file-views-volastra-stopped-before-this-work-was = { -app } stopped before this work was saved. This is the last autosave. Save it to keep it.
# in recovery_dialog, passed to button
ui-file-views-not-now = Not Now
# in recovery_dialog, passed to button
ui-file-views-recover = Recover
# in engine_dialog, passed to button
ui-file-views-quit = Quit
# in engine_dialog, passed to button
ui-file-views-try-again = Try Again
# in export_dialog, passed to waits
ui-file-views-no-body-here-is-sheet-metal = There are no sheet metal bodies here
# in export_dialog, passed to child
ui-file-views-export-label = Export { $label }
# in export_dialog, passed to row
ui-file-views-format = Format
# in export_dialog, passed to row
ui-file-views-components = Components
# in export_dialog, passed to child
ui-file-views-all-count-where-they-are = All ({ $count }), in their current positions
# in export_dialog, passed to row
ui-file-views-bodies = Bodies
# in export_dialog, passed to new
ui-file-views-all-all = All ({ $all })
# in export_dialog, passed to new
ui-file-views-selected-picked = Selected ({ $picked })
# in export_dialog, passed to tip
ui-file-views-the-bodies-a-face-of-which = Only bodies with a selected face
# in export_dialog, passed to row
ui-file-views-mesh = Mesh
# in export_dialog, passed to switch_row
ui-file-views-a-file-per-body = A file per body
# in export_dialog, passed to Some
ui-file-views-one-stl-per-body-named-after = One STL file for each body, with the body's name
# in export_dialog, passed to format
ui-file-views-bodies-exact-geometry = { $bodies ->
    [one] One body
   *[other] { $bodies } bodies
}, exact geometry
# in export_dialog, passed to format
ui-file-views-bodies-laid-flat-1-1-in = { $bodies ->
    [one] The flat pattern of one sheet metal body
   *[other] The flat patterns of { $bodies } sheet metal bodies
}, 1:1 in mm. Lines, arcs and circles are on CUT, and bends are on BEND_UP and BEND_DOWN.
# in export_dialog
ui-file-views-bodies-as-mesh-facets-within-units = { $bodies ->
    [one] One solid body
   *[other] { $bodies } solid bodies
} as { $mesh }, to within { $units } of the surface
# in export_dialog, passed to ThreeMf
ui-file-views-objects-in-their-materials-colours = objects in the colours of their materials
# in export_dialog
ui-file-views-a-file-each = a file each
# in export_dialog, passed to else
ui-file-views-one-mesh = one mesh
# in export_dialog, passed to child
ui-file-views-what-writes-target-in-home-relative = { $what }. Saves { $target } in { $home_relative }. Use Save As… to choose another folder.
# in export_dialog, passed to child
ui-file-views-written-w = Written: { $w }
# in export_dialog, passed to button
ui-file-views-close = Close
# in export_dialog, passed to busy
ui-file-views-exporting = Exporting…
# in export_dialog, passed to else
ui-file-views-export = Export
# in export_dialog
ui-file-views-components-where-they-are-exact-geometry = { $components ->
    [one] One component
   *[other] { $components } components
} in { $components ->
    [one] its current position
   *[other] their current positions
}, exact geometry
# in export_dialog, passed to push_str
ui-file-views-surface-bodies-are-left-out = . Surface bodies are not included.
# in quit_dialog, passed to child
ui-file-views-in-users = in { $users }
# in the Export dialog's Mesh row: a quality and how close it follows the surface ("Fine 0.005 mm"). $quality: Coarse, Standard or Fine; $tolerance: the distance with its unit
ui-file-views-quality-tolerance = { $quality } { $tolerance }
