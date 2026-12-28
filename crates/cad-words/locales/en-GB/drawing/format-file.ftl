### Text of crates/cad-drawing/src/format/file.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
drawing-format-file-line-line-column-column-message = Line { $line }, column { $column }: { $message }
# an error's message
drawing-format-file-it-is-not-a-wanted-it = This is not a { $wanted }. The file is marked as { $found }.
# in noun, passed to kind
drawing-format-file-sheet-template = sheet template
# in read_doc
drawing-format-file-nothing-volastra-knows = not a format that { -app } can read
# in read_doc, passed to Kind
drawing-format-file-a-kind = a { $kind }
# in read_doc, passed to Json
drawing-format-file-it-has-no-key = "{ $key }" is missing
# in expecting, passed to write_str
drawing-format-file-an-object = an object
# in located, passed to Json
drawing-format-file-it-could-not-be-read = the file could not be read
# A sheet template saved by a newer version of the app. $version: the template's format version
drawing-format-file-newer = The file is from a newer version of { -app } ({ $version }). Update { -app } to use it.
