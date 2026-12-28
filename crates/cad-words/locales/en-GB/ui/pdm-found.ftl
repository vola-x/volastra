### Text of crates/cad-ui/src/pdm_found.rs: parts whose files were added, found again in
### the server by their documents' uids. $place is where the Adds moved files, the folders' names
### on disk: it stays as it is.

# in pdm_moved_found: the status line, parts found; $names: few_names_text
ui-pdm-found-names-found-in-imbrex = { $names } found in { -pdm }
# in pdm_moved_found: a toast's title, a part the server has no item for any more, used from where its Add moved it; $name is the part's
ui-pdm-found-imbrex-no-longer-has-name = { -pdm } no longer has { $name }
# in pdm_moved_found: under it
ui-pdm-found-its-file-is-used-instead-from = The original file is used instead. It was moved to { $place } when it was added. Add it again to keep it in { -pdm }.
# in pdm_moved_found: as above, several parts
ui-pdm-found-imbrex-no-longer-has-count-parts = { $count ->
    [one] { -pdm } no longer has { $count } part
   *[other] { -pdm } no longer has { $count } parts
}
# in pdm_moved_found: under it; $names: few_names_text
ui-pdm-found-names-their-files-are-used-instead = The original files of { $names } are used instead. They were moved to { $place } when they were added. Add them again to keep them in { -pdm }.
# in pdm_say_lost: a toast's title, a drawing whose part was not found; $name is the drawing's
ui-pdm-found-name-a-part-was-not-found = { $name }: a part was not found
# in pdm_say_lost: under it; $said: why each part was not found, joined by app-reasons
ui-pdm-found-said-its-views-wait-for-it = { $said }. Use Locate in the Models tab to show its views.
