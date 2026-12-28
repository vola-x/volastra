### Text of crates/cad-features/src/import.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in read_script, passed to NotStep
features-import-the-parts-copy-of-the-script = The part's copy of the script is not text
# in read_script, passed to Empty
features-import-scripts-cannot-be-run-here = Scripts cannot be run here
# in named, passed to new
features-import-does-not-build = could not be built
# in named, passed to new
features-import-its-file-holds-fewer-bodies = The file contains fewer bodies
# in name_body, passed to new
features-import-its-body-could-not-be-named = The body could not be named
# in shape, passed to ok_or_else
features-import-the-parts-copy-of-its-shape = the part's copy of its shape is missing (hash { $hash })
# in read, passed to NotStep
features-import-the-parts-copy-of-file-name = The part's copy of { $file_name } is missing
# in read, passed to NotStep
features-import-no-file-of-hash-hash = no file of hash { $hash }
# in read_part, passed to NotStep
features-import-file-name-could-not-be-read = { $file_name } could not be read. Invalid format detected.
# in read_part, passed to Empty
features-import-file-name-is-an-assembly-import = { $file_name } is an assembly. Only a part can be imported.
# in read_part, passed to Empty
features-import-file-name-is-a-drawing-import = { $file_name } is a drawing. Only a part can be imported.
# in read_part, passed to not_read
features-import-its-kind-is-other = its type is { $other }
# in read_part, passed to NotStep
features-import-file-name-s-body-base-could = { $file_name }'s body { $base } could not be read
# in read_part, passed to Empty
features-import-file-name-holds-no-bodies-there = { $file_name } could not be imported. It does not contain any bodies.
# in build, passed to new
features-import-name-holds-a-body-it-did = { $name2 } is new in { $name }
# in build, passed to new
features-import-its-bodies-could-not-be-read = The bodies could not be read
