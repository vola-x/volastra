### Text of crates/cad-engine/src/published.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in kept_bodies, passed to ok_or
engine-published-a-body-it-lists-is-missing = a body it lists is missing
# in body_of, passed to map_err
engine-published-its-shape-is-damaged-e = its shape is damaged ({ $error })
# in of_file, passed to Why
engine-published-name-is-not-a-part = { $name } is not a part
# in of_file, passed to Why
engine-published-file-could-not-be-read = { $file } could not be read: { $why }
# in answer, passed to RpcError
engine-published-the-parts-result-could-not-be = The part's result could not be written
# in from_wire, passed to fail
engine-published-a-parts-result-why = A part's result { $why }
# in from_wire, passed to damaged
engine-published-came-without-its-bytes = is missing its geometry
# in from_wire, passed to ok_or_else
engine-published-names-version-that-is-not-held = refers to { $version }, which the file does not contain
# in kept_shapes: why a configuration's bodies kept in a file were not read
engine-published-it-was-saved-since = it was saved again
