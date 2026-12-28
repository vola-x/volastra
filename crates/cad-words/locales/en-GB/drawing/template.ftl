### Text of crates/cad-drawing/src/template.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to self
drawing-template-first = First
# in label, passed to self
drawing-template-following = Following
# in words, passed to self
drawing-template-first-sheet = first sheet
# in words, passed to self
drawing-template-following-sheets = following sheets
# in paper_label: a paper of a size of its own. $trim, $trim2: its width and height; $way: landscape or portrait, the message's choice
drawing-template-custom-trim-trim2-way = Custom { $trim } × { $trim2 } { $way ->
    [landscape] landscape
   *[portrait] portrait
}
# in place, passed to self
drawing-template-yours = Yours
# in place, passed to self
drawing-template-your-organisation = Your organisation
# in template_title
drawing-template-none = None
# in sheet_status, passed to Some
drawing-template-no-paper-label-sheet-in-title = No { $paper_label } sheet in { $title }
# in sheet_status
drawing-template-revision-revision-available = Revision { $revision } available
# in sheet_status
drawing-template-newer-version-available = Newer version available
# in sheet_status, passed to Some
drawing-template-template-not-found = Template not found
# in sheet_status
drawing-template-not-checked-signed-out-of-imbrex = Not checked, because { -pdm } is signed out
# in said, passed to n
drawing-template-sheet-sketch-held-to-the-model = sheet sketch linked to the model
# in said, passed to n
drawing-template-sheet-sketches-held-to-the-model = sheet sketches linked to the model
# in said, passed to n
drawing-template-sheet-of-a-paper-another-had = sheet whose size is already used
# in said, passed to n
drawing-template-sheets-of-papers-others-had-taken = sheets whose sizes are already used
# in said
drawing-template-join-and-last = { $join } and { $last }
# in problems, passed to push
drawing-template-the-template-has-no-title = The template does not have a title
# in problems, passed to push
drawing-template-the-template-has-no-sheet = The template does not have a sheet
# in problems, passed to push
drawing-template-two-sheets-are-drawn-for-paper = The template has two { $paper_label } sheets, { $words }. The first is used.
# in problems, passed to push
drawing-template-the-template-names-a-model-a = The template contains a model. Remove it, or every new drawing will show it.
