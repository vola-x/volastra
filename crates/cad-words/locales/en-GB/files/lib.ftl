### Text of crates/cad-files/src/lib.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
files-lib-name-could-not-be-written-why = { $name } could not be written: { $why }
# an error's message
files-lib-name-could-not-be-read-why = { $name } could not be read: { $why }
# in stage_file, passed to written_not
files-lib-two-bodies-have-the-name-name = two bodies have the name { $name }
# in to_bytes: a save refused. name is a body's name
files-lib-the-body-name-is-over-2-gb = the body { $name } is over the 2 GB limit. Cut it into smaller bodies, then save again.
# in to_bytes: a save refused. name is one thing in the file, as "document.json"
files-lib-its-name-is-over-2-gb = its { $name } is over the 2 GB limit
# in to_bytes: a save refused
files-lib-it-has-too-many-bodies = it has more bodies than a file can list. Delete some, then save again.
# in read
files-lib-it-is-not-there = the file does not exist
# in read_meta
files-lib-it-is-not-a-volastra-file = it is not a { -app } file, or part of it is missing
# in read_meta
files-lib-it-is-not-a-volastra-file-2 = it is not a { -app } file
# in read_meta, passed to fail
files-lib-its-manifest-is-damaged-e = its { $manifest } is damaged ({ $e })
# in script_text, passed to fail
files-lib-it-is-longer-than-a-script = it is longer than a script may be (256 KB)
# in script_text
files-lib-it-is-not-a-volastra-file-3 = it is not a { -app } file or a script in plain text
# in read_script, passed to fail
files-lib-its-script-is-damaged-not-what = its { $script } is damaged (its contents have changed)
# in read_script, passed to fail
files-lib-its-script-is-not-text = its { $script } is not text
# in read_results, passed to fail
files-lib-it-was-written-by-a-newer = it was saved by a newer version of { -app } (format { $format }, this one reads up to { $format2 })
# in read_results, passed to fail
files-lib-its-bin-is-missing = its { $bin } is missing
# in read_entry, passed to Err
files-lib-its-name-is-damaged-e = its { $name } is damaged ({ $e })
# in read_entry, passed to want
files-lib-its-name-is-damaged-not-what = its { $name } is damaged (its contents have changed)
# in read_entry, passed to want
files-lib-its-name-is-larger-than-any = its { $name } is too large to be a { -app } file
# in from_bytes
files-lib-its-format-is-not-one-volastra = its format is not one that { -app } can read
# in from_bytes, passed to Err
files-lib-its-manifest-is-damaged-it-lists = its { $manifest } is damaged (it lists no entries)
# in from_bytes, passed to Err
files-lib-it-holds-n-which-its-manifest = it contains { $n }, which is not in its list of contents
# in from_bytes, passed to ok_or_else
files-lib-its-n-is-missing = its { $n } is missing
# in from_bytes, passed to Err
files-lib-its-n-is-damaged-not-what = its { $n } is damaged (its contents have changed)
# in from_bytes, passed to Err
files-lib-its-manifest-lists-no-body-body = body { $body } is not in its list of contents
# in from_bytes, passed to ok_or_else
files-lib-its-ids-name-is-missing = its { $ids_name } is missing
# in from_bytes, passed to ok_or
files-lib-its-features-json-is-missing = its features.json is missing
# in from_bytes, passed to Err
files-lib-its-features-bin-is-missing = its features.bin is missing
# in read_configuration, passed to fail
files-lib-it-was-saved-since = it was saved again
# in from_bytes, passed to ok_or
files-lib-it-has-no-document-json = its document.json is missing
# in copy_to, passed to Read: why a file could not be copied out of the cache; $e is the reader's own words
files-lib-its-document-is-damaged-e = its document is damaged ({ $e })
