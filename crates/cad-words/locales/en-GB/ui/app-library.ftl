### Text of crates/cad-ui/src/app_library.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in title, passed to self
ui-app-library-property-templates = Property templates
# in title, passed to self
ui-app-library-sheet-templates = Sheet templates
# in title, passed to self
ui-app-library-bend-tables = Bend tables
# in title, passed to self
ui-app-library-sketch-entity-templates = Sketch entity templates
# in table_said
ui-app-library-one-k-at-any-radius = the same K-factor at any radius
# in table_said
ui-app-library-any-thickness = any thickness
# in table_said
ui-app-library-count-thicknesses = { $count } thicknesses
# in table_said, passed to String
ui-app-library-thickness-r-t-lo-to-hi = { $thickness } · r/t { $lo } to { $hi }
# in library_rows, passed to LibraryRow
ui-app-library-file-on-this-computer = { $file } · on this computer
# in library_command, passed to ok_or_else
ui-app-library-which-page-of-the-library = The Library does not have a page with that name
# in library_command, passed to ok_or_else
ui-app-library-which-one = No item was given
# in library_command, passed to ok_or
ui-app-library-only-a-file-of-yours-is = Only your own files can be shared
# in library_command, passed to ok_or
ui-app-library-that-is-not-a-file = This item is not stored as a file
# in library_command, passed to Err
ui-app-library-which-sheet = No sheet was given
# in library_command, passed to Err
ui-app-library-a-bend-table-is-changed-in = Bend tables can only be changed in a part's Bend Data
# in library_command, passed to Err
ui-app-library-save-a-copy-to-yours-to = Save a copy to your own files and change that, then share it again
# in library_command, passed to ok_or
ui-app-library-only-the-organisations-are-saved-to = Only the organisation's items can be copied to yours
# in library_command, passed to Err
ui-app-library-only-an-admin-deletes-the-organisations = Only an admin can delete the organisation's bend tables
# in library_command, passed to ok_or_else
ui-app-library-no-bend-table-key = There is no bend table { $key }
# in library_command, passed to ok_or
ui-app-library-a-file-of-yours-is-deleted = To delete one of your own files, delete it in its folder. Use Show in { -files-app }.
# in library_command, passed to Err
ui-app-library-only-an-admin-deletes-the-organisations-2 = Only an admin can delete the organisation's sketch entity templates
# in library_command, passed to ok_or_else
ui-app-library-no-sketch-entity-template-key = There is no sketch entity template called { $key }
# in library_command, passed to Err
ui-app-library-a-bend-table-is-made-in = Bend tables can only be made in a part's Bend Data
# in library_keep_table, passed to ok_or
ui-app-library-only-the-organisations-are-saved-to-2 = Only the organisation's tables can be copied to My Tables
# in library_keep_table
ui-app-library-base-copy = { $base } copy
# in library_keep_table, passed to else
ui-app-library-base-copy-k = { $base } copy { $k }
# in library_keep_table, passed to say_status
ui-app-library-name-is-in-my-tables = { $name } is in My Tables
# in template_said, passed to push_str
ui-app-library-required-required = , { $required } required
# A property template in the Library. $n: how many properties it has, a number.
ui-app-library-n-properties = { $n ->
    [one] { $n } property
   *[other] { $n } properties
}
# in title: the Library's page of materials and finishes
ui-app-library-materials-and-finishes = Materials and finishes
# in look_said: what a row that is no material is
ui-app-library-finish = Finish
# in look_said: a 3D printed material, whose weight depends on the part's shape. $density: its plastic's
ui-app-library-printed-in-3d-solid = 3D printed, { $density } solid
# in library_command, passed to Err
ui-app-library-only-an-admin-deletes-the-organisations-3 = Only an admin can delete the organisation's materials and finishes
