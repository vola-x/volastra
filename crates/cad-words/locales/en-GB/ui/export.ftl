### Text of crates/cad-ui/src/export.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in name, passed to self
ui-export-coarse = Coarse
# in name, passed to self
ui-export-standard = Standard
# in name, passed to self
ui-export-fine = Fine
ui-export-an-assembly-exports-as-step-open = An assembly can only be exported as STEP. Open a part to export it as a mesh.
# in export_command, passed to Err
ui-export-open-a-part-to-export-it = Open a part to export it
# in export_command, passed to Err
ui-export-the-assembly-has-no-components-to = The assembly does not have any components to export yet
# in export_command, passed to Err
ui-export-the-part-has-no-bodies-to = The part does not have any bodies to export yet
# in export_command, passed to Err
ui-export-no-export-is-open = Export is not open
# in export_command, passed to Err
ui-export-no-format-f-step-stl-3mf = Unable to export as { $f }. Use step, stl, 3mf or dxf.
# in export_command, passed to Err
ui-export-pick-a-face-of-each-body = Select a face of each body to export first
# in export_command, passed to Err
ui-export-no-quality-q = There is no quality { $q }
# in export_run, passed to Err
ui-export-save-as-needs-a-path-here = Save As needs a path: {"{"}"path": "…"{"}"}
# in export_run, passed to Err
ui-export-the-export-before-is-still-being = Wait for the last export to finish
# in export_run
ui-export-only-imbrex-writes-in-that-folder = Unable to export to this folder. It is reserved for { -pdm }.
# in export_run, passed to Err
ui-export-no-bodies-to-export = No bodies to export
# in export_run, passed to say_status
ui-export-exporting-name = Exporting { $name }…
# in export_asks, passed to say_status
ui-export-exists-is-already-there = { $exists } already exists
# in exported
ui-export-count-files-in-dir = { $count } files in { $dir }
# in exported
ui-export-their-parts-were-not-found = their parts were not found
# in exported
ui-export-surfaces-have-no-inside-to-print = surfaces do not have a volume to print
# in exported, passed to toast
ui-export-exported-shown = Exported { $shown }
# in export_failed, passed to toast
ui-export-export-failed = Export failed
# in exported: what the notice says so far ($said), and what was left out ($join) and why
ui-export-said-join-left-out-why = { $said }. Not included: { $join }, because { $why }.
# An export's count of bodies or components in its notice ($said), and how many triangles its mesh has. $n: how many, a number.
ui-export-said-n-triangles = { $said }, { $n ->
    [one] { $n } triangle
   *[other] { $n } triangles
}
# in exported, passed to else
ui-export-shown-in-dir = { $shown } in { $dir }
# in format_label: the export dialog's format that lays a sheet metal body flat
ui-export-flat-dxf = Flat DXF
