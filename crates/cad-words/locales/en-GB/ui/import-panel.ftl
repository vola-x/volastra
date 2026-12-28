### Text of crates/cad-ui/src/import_panel.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in file_section, passed to action_button
ui-import-panel-update-from-file = Update from File
# in file_section, passed to action_button
ui-import-panel-read-the-file-again-from-where = Reads the file again from the same place. Later features keep their references where the geometry has not changed.
# in file_section. $why: "it uses a setting that is not supported"
ui-import-panel-not-editable-because = This feature is not editable, because { $why }
# in file_section, passed to section
ui-import-panel-file = File
# in arguments_section, passed to child
ui-import-panel-not-given = Not set
# in arguments_section, passed to frame
ui-import-panel-part-number = Part number
# in arguments_section, passed to map
ui-import-panel-its-script-fails-at-line-l = The script failed at line { $l }:{" "}
# in arguments_section, passed to section
ui-import-panel-arguments = Arguments
# in make_section, passed to new
ui-import-panel-each-solid = Each solid
# in make_section, passed to tip
ui-import-panel-a-body-of-each-solid-and = A body for each solid and surface in the file
# in make_section, passed to new
ui-import-panel-each-part = Each part
# in make_section, passed to tip
ui-import-panel-a-body-of-each-part-of = A body for each part in the file
# in make_section, passed to section
ui-import-panel-make-a-body-of = Make a body of
# in options_section
ui-import-panel-curves-and-points-are-left-out = Curves and points are not imported.
# in options_section, passed to else
ui-import-panel-and-left-out = { $and } not imported.
# in options_section, passed to switch
ui-import-panel-hidden-parts = Hidden parts
# in options_section, passed to switch
ui-import-panel-the-parts-the-file-hides-are = Also import hidden parts
# in options_section, passed to switch
ui-import-panel-sew-loose-faces-into-solids = Sew loose faces into solids
# in options_section, passed to switch
ui-import-panel-loose-faces-whose-edges-meet-are = Joins loose faces whose edges meet, and makes a solid if they enclose a volume
# in options_section, passed to child
ui-import-panel-in-millimetres-as-the-file-is = The file is in millimetres. { $left }
# in options_section, passed to section
ui-import-panel-options = Options
# in bodies_section, passed to child
ui-import-panel-all = All
# in bodies_section, passed to child
ui-import-panel-or-click-them-in-the-view = or select them in the view
# in bodies_section, passed to child
ui-import-panel-bodies = Bodies
# in body
ui-import-panel-tick-or-untick-a-body = Tick or untick a body
# in body, passed to typed
ui-import-panel-click = Click
ui-import-panel-nothing-to-keep-until-the-file = Wait until the file has been read
# in source_dialog, passed to child
ui-import-panel-import-from = Import from
# in source_dialog, passed to row
ui-import-panel-step-file = STEP File…
# in source_dialog, passed to row
ui-import-panel-bodies-from-another-cad-program = Bodies from another CAD program
# in source_dialog
ui-import-panel-volastra-part = { -app } Part…
# in source_dialog, passed to row
ui-import-panel-a-parts-bodies-as-it-was = The bodies of a saved part, to use as a reference
# in source_dialog
ui-import-panel-imbrex-part = { -pdm } Part…
# in source_dialog
ui-import-panel-a-parts-newest-release-in-imbrex = The newest release of a part in { -pdm }, to use as a reference
# in source_dialog, passed to row
ui-import-panel-algorithmic-part = Algorithmic Part…
# in source_dialog, passed to row
ui-import-panel-a-part-a-script-makes-with = A part made by a script, with arguments you can set
# in source_dialog, passed to Some
ui-import-panel-esc = Esc
