### Text of crates/cad-ui/src/library_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in page_said, passed to kind
ui-library-views-pick-one-in-a-models-properties = Choose one in the Properties panel of a model.
# in page_said, passed to kind
ui-library-views-pick-one-in-a-sheets-sheet = Choose one in Sheet Template… for a sheet, or in New Drawing.
# in page_said, passed to kind
ui-library-views-pick-one-in-a-sheet-metal = Choose one in the Bend Data of a sheet metal part.
# in page_said, passed to kind
ui-library-views-put-one-in-a-sketch-with = Add one to a sketch with Insert Sketch Entity.
# in read_only_said
ui-library-views-only-an-admin-can-change-the = Only an admin can change the organisation's sheet templates. Use Save a Copy to Your Library and change the copy.
# in read_only_said
ui-library-views-only-an-admin-can-change-the-2 = Only an admin can change the organisation's bend tables. Use Save to My Tables and change the copy.
# in read_only_said
ui-library-views-only-an-admin-can-change-the-3 = Only an admin can change the organisation's sketch entity templates. Use Save a Copy to Your Library and change the copy.
# in list, passed to Some
ui-library-views-new-template = New Template…
# in list, passed to Some
ui-library-views-new-sheet-template = New Sheet Template…
# in list, passed to child
ui-library-views-name = Name
# in list, passed to cell
ui-library-views-version = Version
# in list, passed to cell
ui-library-views-rev = Rev
# in list, passed to cell
ui-library-views-saved = Saved
# in list
ui-library-views-organisation = Organisation
# in list
ui-library-views-yours = Yours
# in list
ui-library-views-built-in = Built in
# in empty, passed to unwrap_or
ui-library-views-the-organisation = the organisation
# in empty
ui-library-views-none-yet-share-in-org-from = There are no shared tables yet. Use Share in { $org } from the Bend Data of a sheet metal part.
# in empty
ui-library-views-none-yet-add-to-my-tables = There are no tables yet. Add one to My Tables from the Bend Data of a sheet metal part.
# in empty
ui-library-views-none-yet-share-one-of-yours = Nothing is shared yet. Share one of yours from here.
# in empty
ui-library-views-none-yet-select-curves-in-a = There are no templates yet. Select curves in a sketch, then use Save as Sketch Entity Template….
# in empty
ui-library-views-none-yet = None yet
# in detail, passed to kind
ui-library-views-no-property-templates-yet = No property templates yet
# in detail, passed to kind
ui-library-views-no-sheet-templates-yet = No sheet templates yet
# in detail, passed to kind
ui-library-views-no-bend-tables-yet = No bend tables yet
# in detail, passed to kind
ui-library-views-no-sketch-entity-templates-yet = There are no sketch entity templates yet
# in detail
ui-library-views-version-n = Version { $n }
# in detail
ui-library-views-rev-n = Rev { $n }
# in detail, passed to by
ui-library-views-saved-by-s = Saved by { $s }
# in detail, passed to by
ui-library-views-saved-s = Saved { LOWER($s) }
# in detail, passed to b
ui-library-views-edit = Edit…
# in detail, passed to Organisation
ui-library-views-duplicate-to-my-templates = Duplicate to My templates
# in detail, passed to else
ui-library-views-duplicate = Duplicate
# in detail, passed to b
ui-library-views-open-template = Open Template
# in detail, passed to b
ui-library-views-new-sheet-template-from-this = New Sheet Template from This…
# in detail, passed to b
ui-library-views-save-a-copy-to-yours = Save a Copy to Your Library
# in detail, passed to b
ui-library-views-show-in-finder = Show in { -files-app }
# in detail, passed to b
ui-library-views-save-to-my-tables = Save to My Tables
# in detail, passed to b
ui-library-views-open = Open
# in detail, passed to b
ui-library-views-share-with-organisation = Share with Organisation
# in detail, passed to Some
ui-library-views-delete = Delete…
# in detail, passed to Some
ui-library-views-delete-2 = Delete
# in used_in, passed to return
ui-library-views-not-used-in-the-newest-version = Not used in the newest version of any part. Parts are counted when they are next committed.
# in used_in
ui-library-views-n-noun-all-at-version-r = { $n ->
    [1] { $counted }, at version { $r }
   *[other] { $counted }, all at version { $r }
}
# in used_in, passed to map
ui-library-views-k-at-version-r = { $k } at version { $r }
# in used_in, passed to count
ui-library-views-title-version-revision = { $title } · version { $revision }
# in used_in, passed to count
ui-library-views-title-version-revision-k-copies = { $title } · version { $revision } · { $k } copies
# in entity_shown, passed to sec
ui-library-views-versions = Versions
# in entity_shown, passed to map_or
ui-library-views-by-name = {" "}by { $name }
# in entity_shown, passed to revision
ui-library-views-newest = {" "}· newest
# in entity_shown, passed to line
ui-library-views-version-revision-newest-saved-when-by = Version { $revision }{ $newest } · saved { $when }{ $by }
# in entity_shown, passed to line
ui-library-views-version-revision-newest = Version { $revision } · newest
# in entity_shown, passed to sec
ui-library-views-used-in = Used in
# in entity_shown, passed to sec
ui-library-views-file = File
# in entity_shown, passed to line
ui-library-views-a-file-on-this-computer-has = Files on this computer do not have versions. To share templates with your organisation and keep their versions, turn on { -pdm } in Settings › { -pdm }.
# in property_card, passed to heading
ui-library-views-template-properties = Template properties
# in property_card, passed to heading
ui-library-views-core-properties = Core properties
# in property_card, passed to line
ui-library-views-title = Title
# in property_card, passed to child
ui-library-views-the-models-name = the model's name
# in property_card, passed to else
ui-library-views-not-set = Not set
# in property_card, passed to starts
ui-library-views-yes = Yes
# in property_card, passed to starts
ui-library-views-no = No
# in property_card, passed to sec
ui-library-views-as-a-model-shows-it = How it looks in a model
# in sheet_shown, passed to make_for
ui-library-views-preview = Preview
# in bend_shown, passed to cell
ui-library-views-thickness = Thickness
# in bend_shown
ui-library-views-any = Any
# in bend_shown, passed to one
ui-library-views-one-k-at-any-radius-and = The same K-factor at any radius and thickness.
# in bend_shown
ui-library-views-linear-in-r-t-between-rows = K is interpolated along r/t between rows. Before the first row and after the last, their own K is used.
# in bend_shown
ui-library-views-linear-in-lg-r-t-between = K is interpolated along lg(r/t) between rows, as in DIN 6935. Before the first row and after the last, their own K is used.
# in bend_shown
ui-library-views-no-source-given = No source given.
# in bend_shown
ui-library-views-from-s = From { $s }
# a bend table's page: a published table with a figure changed since; $said names the
# publication
ui-library-views-changed-by-hand-from = Values were changed by hand. Original source: { $said }
# in bend_shown, passed to Organisation
ui-library-views-to-change-it-edit-it-in = To change this table, edit it in the Bend Data of a sheet metal part, then use Save as Revision.
# in bend_shown, passed to else
ui-library-views-to-change-it-edit-it-in-2 = To change this table, edit it in the Bend Data of a sheet metal part, then use Save to My Tables.
# in whose_dialog, passed to unwrap_or
ui-library-views-the-organisation-2 = The organisation
# in whose_dialog, passed to child
ui-library-views-new-template-2 = New Template
# in whose_dialog, passed to child
ui-library-views-whose-is-it = No owner was given
# in whose_dialog, passed to row
ui-library-views-only-on-this-computer = Only on this computer
# in whose_dialog: whose a template is, the organisation's. $org: the organisation's name
ui-library-views-org-s = { $org }'s
# in whose_dialog, passed to row
ui-library-views-everyone-in-the-organisation-can-use = Everyone in the organisation can use it
# in whose_dialog, passed to Some
ui-library-views-esc = Esc
# in tab, passed to heading
ui-library-views-library = Library
# in tab
ui-library-views-to-see-your-organisations-too-turn = To see your organisation's as well, turn on { -pdm } in Settings › { -pdm }.
# in bend_shown, passed to sec
ui-library-views-k-factors = K-factors
# How many documents use a template, by their kind ($kind: drawing, part, or document where both). $n: how many
ui-library-views-n-documents = { $kind ->
    [drawing] { $n ->
        [one] { $n } drawing
       *[other] { $n } drawings
    }
    [part] { $n ->
        [one] { $n } part
       *[other] { $n } parts
    }
   *[document] { $n ->
        [one] { $n } document
       *[other] { $n } documents
    }
}
# Documents using a template at several versions: "3 parts: 2 at version 4, 1 at version 2". $counted: n-documents; $versions: each version's
ui-library-views-counted-versions = { $counted }: { $versions }
# A paper a sheet template fits: "A3 landscape, first". $way: landscape or portrait; $role: first or following
ui-library-views-paper-way-role = { $paper } { $way ->
    [landscape] landscape
   *[portrait] portrait
}, { $role ->
    [first] first
   *[following] following
}
# in page_said: the page of materials and finishes
ui-library-views-apply-one-from-a-parts-materials = Apply one from the Materials or Finishes panel of a part.
# in read_only_said
ui-library-views-only-an-admin-can-change-the-4 = Only an admin can change the organisation's materials and finishes. Use Save a Copy to Your Library and change the copy.
# in empty: no material or finish of the user's, or the organisation's
ui-library-views-none-yet-save-one-from-a-part = There are no materials or finishes yet. Use New Material or New Finish, or save one from a part's Materials panel.
# in detail
ui-library-views-no-materials-yet = There are no materials or finishes yet
# in list, in the empty search field over the materials and finishes
ui-library-views-search-materials-and-finishes = Search materials and finishes
# in list, where the list would be: nothing has what was typed in its name or its category's
ui-library-views-no-materials-match = No materials or finishes match “{ $query }”
# in look_edit_views: the material a version is of, PLA
ui-library-views-version-of = Version of
# in look_edit_views
ui-library-views-density = Density
# in look_edit_views, after Density: a version that fills part of the body
ui-library-views-percent-of-solid = { $percent }% of solid
# in look_edit_views: the density of a material's version before what is empty in it
ui-library-views-solid-density = Solid density
# in look_edit_views: a print's walls, "2 × 0.42 mm"
ui-library-views-walls = Walls
# in look_edit_views
ui-library-views-infill = Infill
# in look_edit_views
ui-library-views-top-layers = Top layers
# in look_edit_views
ui-library-views-bottom-layers = Bottom layers
# in look_edit_views
ui-library-views-layer-height = Layer height
# a button on the page of materials and finishes
ui-library-views-new-material = New Material
# a button on the page of materials and finishes
ui-library-views-new-finish = New Finish
