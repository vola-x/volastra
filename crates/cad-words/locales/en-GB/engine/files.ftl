### Text of crates/cad-engine/src/files.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in target_of, passed to refuse
engine-files-it-has-no-file-yet-use = This document has not been saved yet. Use Save As… to choose a file.
# in target_of, passed to refuse
engine-files-this-engine-saves-part-assembly-drawing = Files are saved as .{ $part }, .{ $assembly }, .{ $drawing } or .{ $algo }. Name the file { $stem }.{ $extension }.
# in put_in (inside.rs), passed to map_err
engine-files-its-part-could-not-be-written = its part could not be written ({ $error })
# in put_in (inside.rs): a part or sub-assembly the assembly keeps in its own file
engine-files-one-inside-could-not-be-read = a part inside it could not be read ({ $error })
# in take_out (inside.rs): the file is damaged. $uid: what it calls a part kept in it
engine-files-its-name-is-not-one = it contains a part with an invalid name, { $uid }, which { -app } does not use
# in read_features, passed to map_err
engine-files-its-shapes-are-damaged-e = its shapes are damaged ({ $error })
# in read_features, passed to map_err
engine-files-its-index-is-damaged-e = its index is damaged ({ $error })
# in read_features, passed to ok_or_else
engine-files-a-shape-it-names-is-missing = a shape is missing
# in read_features, passed to Err
engine-files-its-index-is-damaged = its index is damaged
# in read_features, passed to ok_or
engine-files-a-reference-plane-axis-or-point = a reference plane, axis or point has no position
# in read_features, passed to ok_or
engine-files-a-body-without-its-id = a body has no id
# in read_features, passed to ok_or
engine-files-a-body-without-its-feature = a body has no feature
# in read_features, passed to ok_or
engine-files-a-piece-it-names-is-missing = part of its geometry is missing
# in from_file, passed to map_err
engine-files-its-part-is-damaged-e = its part is damaged ({ $error })
# in from_file, passed to ok_or
engine-files-it-holds-no-part = it does not contain a part
# in from_file, passed to Err
engine-files-its-shapes-name-an-object-it = its shapes refer to an object that is missing
# in open, passed to refuse
engine-files-name-could-not-be-read-why = { $name } could not be read: { $why }
# in due_refuses, passed to refuse
engine-files-label-must-finish-rebuilding-first = { $label } must finish rebuilding first
# in recover_from, passed to ok_or
engine-files-the-journal-starts-with-no-document = the recovery log has no document
# in recover_from, passed to Err
engine-files-file-was-saved-again-since-its = { $file } was saved again after its recovery log started, so the log cannot be used
