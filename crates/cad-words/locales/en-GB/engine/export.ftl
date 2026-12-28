### Text of crates/cad-engine/src/export.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in step_failed, passed to RpcError
engine-export-the-file-could-not-be-written = The file could not be written.
# in export_assembly, passed to refuse
engine-export-an-assembly-exports-as-step-choose = An assembly can only be exported as STEP
# in export_assembly, passed to refuse
engine-export-the-assembly-has-no-components-to = The assembly does not have any components to export yet
# in export, passed to refuse
engine-export-choose-where-to-export-to = Choose where to export to
# in export, passed to refuse
engine-export-type-a-tolerance-above-0-mm = Type a tolerance of more than 0 mm
# in export, passed to fail
engine-export-a-body-to-export-is-no = A body to export is no longer in the part
# in export, passed to refuse
engine-export-the-part-has-no-bodies-to = The part does not have any bodies to export yet
# in export, passed to refuse
engine-export-none-of-these-is-sheet-metal = None of the selected bodies are sheet metal, so there is no flat pattern to export
# in export, passed to refuse
engine-export-b-does-not-lie-flat-why = { $body } could not be flattened: { $why }
# in export, passed to refuse
engine-export-its-flat-is-not-worked-out = The flat pattern is not ready yet. Try again.
# in export, passed to refuse
engine-export-stl-and-3mf-take-solid-bodies = Unable to export surfaces as STL or 3MF. Export them as STEP.
