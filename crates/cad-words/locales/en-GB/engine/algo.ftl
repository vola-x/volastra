### Text of crates/cad-engine/src/algo.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in build_to, passed to refuse
engine-algo-the-script-does-not-build-run = The script has an error. Run it and fix the error first.
# in build_to, passed to refuse
engine-algo-the-script-makes-nothing-yet = The script makes nothing yet
# in query_of, passed to refuse
engine-algo-click-a-face-an-edge-or = Select a face, an edge or a vertex
# in query_of, passed to refuse
engine-algo-a-query-finds-one-kind-click = Select only faces, only edges or only vertices
# in query_of, passed to refuse
engine-algo-that-is-not-on-the-part = That geometry no longer exists. Select it again.
# in query_of, passed to refuse
engine-algo-no-query-finds-those-alone = A query could not be made that selects only those
# in algo_doc, passed to refuse
engine-algo-this-is-not-an-algorithmic-part = This is not an algorithmic part
# in set_script, passed to refuse
engine-algo-the-script-is-longer-than-256 = The script is longer than 256 KB
# in set_arguments, passed to refuse
engine-algo-this-part-has-no-argument-name = This part does not have an argument called { $name }
# in declared, passed to refuse
engine-algo-give-the-document-or-the-file = Give either the document or the file
# in set_failed, passed to line
engine-algo-line-l-message = line { $line }: { $message }
# in bake, passed to RpcError
engine-algo-the-set-could-not-be-written = The set of arguments could not be saved
# in check, passed to Refused
engine-algo-with-its-defaults-it-fails-trim = The script fails with its default arguments: { $why }
# in script_found, passed to line
engine-algo-its-script-fails-at-line-l = The script fails at line { $line }: { $why }
# in script_found, passed to line
engine-algo-its-script-fails-trim-end-matches = The script failed: { $why }
# in script_found, passed to Empty
engine-algo-its-script-makes-no-bodies-there = The script makes no bodies, so there is nothing to import
# in refused
engine-algo-its-script-makes-this-parts-features = This part's features come from its script. Change the script instead.
# in refused
engine-algo-its-script-makes-this-parts-features-2 = This part's features come from its script. Remove the call from the script instead.
# in refused
engine-algo-its-script-draws-this-parts-sketches = This part's sketches come from its script. Change the script instead.
# in refused
engine-algo-an-algorithmic-part-has-arguments-not = An algorithmic part uses arguments instead of variables. Add one to the script with arg.
# in refused
engine-algo-an-algorithmic-part-has-arguments-not-2 = An algorithmic part uses arguments instead of configurations. Add one to the script with arg.
# in refused
engine-algo-its-script-gives-this-parts-part = This part's part number and description come from its script. Change the script instead.
# in refused
engine-algo-its-script-names-this-parts-bodies = This part's body names, materials and finishes come from its script. Use body in the script.
# in refused
engine-algo-an-algorithmic-part-has-no-freeform = Freeform does not work on an algorithmic part. Its script makes its features.
# in script_at, passed to refuse
engine-algo-this-file-is-not-an-algorithmic = This file is not an algorithmic part
# in reload, passed to refuse
engine-algo-this-part-has-no-file-yet = Save this part first
# in reload, passed to refuse
engine-algo-its-file-no-longer-holds-a = The file no longer contains a script
# in reload, passed to refuse
engine-algo-the-script-was-changed-by-another = The script was changed by another program, and this tab has unsaved changes
