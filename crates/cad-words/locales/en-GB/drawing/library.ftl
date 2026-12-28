### Text of crates/cad-drawing/src/library.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in papers_said
drawing-library-every-paper = every paper
# in roles_said
drawing-library-first-and-following-sheets = first and following sheets
# in roles_said, passed to else
drawing-library-first-sheets = first sheets
# an error's message
drawing-library-there-is-already-one-called-value = { $value } already exists
# an error's message
drawing-library-it-could-not-be-written-value = The file could not be saved: { $value }
# in read_file, passed to Io
drawing-library-it-is-larger-than-8-mb = The file is larger than 8 MB
# in walk, passed to LibraryProblem
drawing-library-the-folder-could-not-be-read = The folder could not be read
# in check_name, passed to BadName
drawing-library-it-needs-a-name = Type a name
# in check_name, passed to BadName
drawing-library-name-cannot-be-a-name-a = { $name } is not a valid name. A folder name is missing.
# in check_name, passed to BadName
drawing-library-name-is-too-long-name-max = { $name } is too long. Use at most { $name_max } characters.
# in check_name, passed to BadName
drawing-library-name-cannot-be-a-name-it = { $name } is not a valid name. Remove { $c }.
# Papers a sheet template fits, by the way they are turned: "A4 and A3 landscape". $names: the papers; $way: landscape or portrait
drawing-library-names-way = { $names } { $way ->
    [landscape] landscape
   *[portrait] portrait
}
# in builtin: what the ISO sheet template that comes with the app draws, under its name in the Library
drawing-library-iso-builtin-description = ISO 5457 and 7200: a filing margin, zones and a title block
# in builtin: as iso-builtin-description, the ANSI one
drawing-library-ansi-builtin-description = ASME Y14.1: a half-inch border, zones and a title block
