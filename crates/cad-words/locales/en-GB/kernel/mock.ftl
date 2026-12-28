### Text of crates/cad-kernel/src/mock.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in saves_not
kernel-mock-this-engine-saves-part-ext-assembly = This engine saves .{ $part_ext }, .{ $assembly_ext } and .{ $drawing_ext } files. Name the file { $to_string_lossy }.{ $ext }.
# in opens_not
kernel-mock-to-string-lossy-could-not-be = { $to_string_lossy } could not be read. It is not a { -app } file, or part of it is missing.
# in refuse_if_open, passed to verbatim
kernel-mock-finish-what-you-are-doing-first = Finish what you are doing first
# in gone_status, passed to verbatim
kernel-mock-something-it-was-given-is-gone = A selected face or edge no longer exists.
# in gone_status, passed to verbatim
kernel-mock-missing-geometry = missing geometry
# in err, passed to verbatim
kernel-mock-something-it-uses-is-no-longer = That item no longer exists
# in handle, passed to verbatim
kernel-mock-expected-a-request = expected a request
# in dispatch, passed to verbatim
kernel-mock-a-sketch-entity-template-needs-a = Sketch entity templates need the modelling engine. The test engine cannot save them.
# in dispatch, passed to verbatim
kernel-mock-name-is-an-algorithmic-part-no = { $name } is an algorithmic part. { $no_scripts }
# in dispatch, passed to verbatim
kernel-mock-name-could-not-be-read = { $name } could not be read
# in dispatch, passed to verbatim
kernel-mock-it-has-no-file-yet-use = This document has not been saved yet. Use Save As… to choose a file.
# in dispatch, passed to verbatim
kernel-mock-the-mock-kernel-builds-no-sheet = the test engine cannot make sheet metal
# in dispatch, passed to verbatim
kernel-mock-the-mock-kernel-builds-no-solids = the test engine does not make solids to export
# in dispatch, passed to verbatim
kernel-mock-path-is-not-there = { $path } does not exist
# in dispatch, passed to verbatim
kernel-mock-no-transaction-is-open = No transaction is open
# in dispatch, passed to verbatim
kernel-mock-edit-remakes-a-body-in-freeform = Edit remakes a body in Freeform
# in dispatch, passed to verbatim
kernel-mock-edit-opens-in-a-transaction-begin = Edit needs a change to be in progress. Begin one first.
# in dispatch, passed to verbatim
kernel-mock-there-is-no-such-body = That body does not exist
# in dispatch, passed to verbatim
kernel-mock-label-keeps-no-note-of-how = { $label } cannot be edited. It has no history.
# in dispatch, passed to verbatim
kernel-mock-nothing-to-delete = nothing to delete
# in dispatch, passed to verbatim
kernel-mock-only-a-material-goes-on-the = Only a material can be applied to the part
# in dispatch, passed to verbatim
kernel-mock-no-part = no part
# in dispatch, passed to verbatim
kernel-mock-the-document-has-no-part = the document has no part
# in dispatch, passed to verbatim
kernel-mock-a-mesh-needs-a-deflection-over = The mesh tolerance must be more than 0
# in dispatch, passed to verbatim
kernel-mock-an-assembly-builds-nothing-its-parts-2 = Assemblies do not have bodies of their own. Only the configurations of parts can be built in advance.
# in dispatch, passed to verbatim
kernel-mock-that-configuration-is-no-longer-in = That configuration is no longer in the document
# in dispatch, passed to verbatim
kernel-mock-that-is-made-after-label-pick = That is made after { $label }. Select a plane or a face made before it.
# in dispatch, passed to verbatim
kernel-mock-measuring-needs-a-real-engine-the = Measuring needs the modelling engine. The test engine does not make solids.
# in dispatch, passed to verbatim
kernel-mock-reading-a-sketch-entity-template-needs = Sketch entity templates need the modelling engine. The test engine cannot open them.
# in dispatch, passed to verbatim
kernel-mock-templates-kept-in-a-part-need = Templates saved in a part need the modelling engine
# in dispatch, passed to verbatim
kernel-mock-saving-a-sketch-entity-template-needs = Sketch entity templates need the modelling engine. The test engine cannot save them.
# in dispatch, passed to verbatim
kernel-mock-the-mock-kernel-has-no-solids = The test engine does not make solids, so it cannot find tangent edges
# in dispatch, passed to verbatim
kernel-mock-pick-the-file-to-import = Choose the file to import
# in dispatch, passed to verbatim
kernel-mock-before-which-feature = no feature was given
# in dispatch, passed to verbatim
kernel-mock-which-features = No features were given
# in dispatch, passed to verbatim
kernel-mock-n-is-no-feature-of-the = { $n } is not a feature that can be suppressed
# in dispatch, passed to verbatim
kernel-mock-the-mock-kernel-lays-no-sheet = Flat patterns need the modelling engine. The test engine cannot flatten sheet metal.
# in dispatch, passed to verbatim
kernel-mock-a-holder-needs-a-name = a holder needs a name
# in dispatch, passed to verbatim
kernel-mock-that-is-no-longer-on-the = { $that } is no longer on the part. Select it again.
# in dispatch, passed to verbatim
kernel-mock-that-reference-is-gone-attach-it = That reference no longer exists. Attach it again.
# in dispatch, passed to verbatim
kernel-mock-the-mock-kernel-builds-no-geometry = The test engine does not make any geometry to compare
# in dispatch, passed to verbatim
kernel-mock-the-mock-kernel-has-no-solids-2 = The test engine does not make solids to compare
# in tessellate, passed to verbatim
kernel-mock-object-takes-nothing-away = { $object } does not remove anything
# in drawing_holds, passed to verbatim
kernel-mock-that-part-has-not-reached-the = That part has not reached the drawing yet
# in that, passed to kind
kernel-mock-that-face = That face
# in that, passed to kind
kernel-mock-that-edge = That edge
# in that, passed to kind
kernel-mock-that-vertex = That vertex
# in that, passed to kind
kernel-mock-that = That
kernel-mock-an-algorithmic-part-needs-a-real = Algorithmic parts need the modelling engine. The test engine cannot run scripts.
# in locate, passed to none
kernel-mock-there-is-no-part = There is no open part
# in locate, passed to none
kernel-mock-where-an-element-is-needs-a = Finding an element's position needs the modelling engine. The test engine does not make solids.
# in locate, passed to none
kernel-mock-object-is-neither-a-line-nor = { $object } is neither a line nor a point
# in no_solids, passed to verbatim
kernel-mock-solid-features-need-a-real-engine = Solid features need the modelling engine. The test engine cannot build solids.
# in refuse_links, passed to verbatim
kernel-mock-sketch-solve-state-takes-external-geometry = sketch.solve_state accepts external geometry in the state only, not as links to the model
# in apply_op, passed to verbatim
kernel-mock-linking-the-model-needs-a-real = Linking to the model needs the modelling engine. The test engine does not have a model.
