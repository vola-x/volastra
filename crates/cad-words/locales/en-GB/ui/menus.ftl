### Text of crates/cad-ui/src/menus.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in hide_selection, passed to new
ui-menus-show = Show
# in visibility, passed to hide_selection
ui-menus-hide = Hide
# in inner_row, passed to opens_assembly
ui-menus-open-assembly = Open Assembly
# in inner_row, passed to else
ui-menus-open-part = Open Part
# in inner_row, passed to new
ui-menus-edit-in-context = Edit in Context
# in inner_row, passed to submenu
ui-menus-finish = Finish
# in component_face_looks, passed to submenu
ui-menus-finish-of-this-face = Finish of This Face
# in component_face_looks, passed to submenu
ui-menus-finish-of-label = Finish of { $label }
# in component_face_looks, passed to new
ui-menus-remove-face-finish = Remove Face Finish
# in drawing_item, passed to new
ui-menus-rename = Rename
# in drawing_item, passed to locked
ui-menus-unlock = Unlock
# in drawing_item, passed to else
ui-menus-lock = Lock
# in drawing_item, passed to new
ui-menus-delete = Delete
# in drawing_item, passed to new
ui-menus-sheet-properties = Sheet Properties
# beside a sheet's greyed Delete, short
ui-menus-only-sheet = The only sheet
# in drawing_item, passed to new
ui-menus-sheet-template = Sheet Template…
# in drawing_item, passed to new
ui-menus-open = Open
# in drawing_item, passed to new
ui-menus-move = Move
# in drawing_item, passed to lines_removed
ui-menus-show-hidden-lines = Show Hidden Lines
# in drawing_item, passed to else
ui-menus-remove-hidden-lines = Remove Hidden Lines
# in drawing_item, passed to tangent_removed
ui-menus-show-tangent-edges = Show Tangent Edges
# in drawing_item, passed to else
ui-menus-remove-tangent-edges = Remove Tangent Edges
# in drawing_item, passed to submenu
ui-menus-configuration = Configuration
# in drawing_item, passed to new
ui-menus-break-alignment = Break Alignment
# in assembly_row, passed to new
ui-menus-edit-pattern = Edit Pattern
# in assembly_row, passed to new
ui-menus-locate = Locate…
# in assembly_row, passed to new
ui-menus-skip-instance = Skip Instance
# in assembly_row, passed to new
ui-menus-float = Float
# a sub-assembly's menu: its parts then move in this assembly as its own mates leave them free
ui-menus-make-flexible = Make Flexible
# a flexible sub-assembly's menu: its parts go back to where the sub-assembly's own file has them
ui-menus-make-rigid = Make Rigid
# in assembly_row, passed to new
ui-menus-fix = Fix
# in assembly_row, passed to new
ui-menus-isolate = Isolate
# in assembly_row, passed to see_through
ui-menus-make-opaque = Make Opaque
# in assembly_row, passed to else
ui-menus-make-transparent = Make Transparent
# in assembly_row, passed to out_now
ui-menus-unsuppress = Unsuppress
# in assembly_row, passed to else
ui-menus-suppress = Suppress
# in assembly_row, passed to new
ui-menus-mate = Mate
# in assembly_row, passed to new
ui-menus-split-part = Split Part…
# in assembly_row, passed to new
ui-menus-copy = Copy
# in assembly_row, passed to new
ui-menus-duplicate = Duplicate
# in assembly_row, passed to Some
ui-menus-it-waits-for-c-which-is = Suppressed because it depends on { $c }. Unsuppress { $c } first.
# in assembly_row, passed to else
ui-menus-edit-mate = Edit Mate
# in component_use
ui-menus-the-part-no-longer-has-name = The part no longer has the configuration { $name }, so the default is used
# in component_use
ui-menus-the-part-no-longer-has-the = The part no longer has the configuration that was used here, so the default is used
# in component_use, passed to item
ui-menus-the-parts-default = The Part's Default
# in component_configuration
ui-menus-count-components = { $count } components
# in drawing_configurations: the menu's heading over a model's configurations, whose they are. $label: the model's name
ui-menus-label-s = { $label }'s
# in drawing_configurations. $what: assembly or part, the message's choice
ui-menus-the-what-no-longer-has-name = The { $what ->
    [assembly] assembly
   *[part] part
} no longer has the configuration { $name }, so the default is used
# in drawing_configurations. $what: assembly or part, the message's choice
ui-menus-the-what-no-longer-has-the = The { $what ->
    [assembly] assembly
   *[part] part
} no longer has the configuration that was used here, so the default is used
# in drawing_configurations, passed to assembly
ui-menus-the-assemblys-default = The Assembly's Default
# in component_material
ui-menus-material-of-label = Material of { $label }
# in component_material
ui-menus-material-of-count-parts = Material of { $count } Parts
# in component_mesh, passed to new
ui-menus-name-for-all-uses-label = { $name } for All { $uses } Uses of { $label }
# in component_mesh, passed to submenu
ui-menus-mesh-quality = Mesh Quality
# in performance_use
ui-menus-mesh-quality-of-display-name = Mesh Quality of { $display_name }
# in performance_use
ui-menus-mesh-quality-of-n-label = Mesh Quality of { $n } Uses of { $label }
# in component_state, passed to heading_item
ui-menus-label-s-states-in-name = { $label }'s states, in { $name }
# in component_state, passed to submenu
ui-menus-display-state = Display State
# in component_finish, passed to sel
ui-menus-display-name-s-finish-in-name = { $display_name }'s finish in { $name }
# in component_finish, passed to sel
ui-menus-count-components-finish-in-name = Finish of { $count } components in { $name }
# in component_finish, passed to new
ui-menus-reset-finish = Reset Finish
# in component_finish, passed to Some
ui-menus-no-finish-is-set-in-name = There is no finish set in { $name }
# in component_finish, passed to item
ui-menus-raw = Raw
# in component_finish, passed to new
ui-menus-all-finishes = All Finishes
# in edit_sketch_plane, passed to new
ui-menus-edit-sketch-plane = Edit Sketch Plane
# in folder_rows, passed to new
ui-menus-remove-from-folder = Remove from Folder
# in new_folder_item, passed to new
ui-menus-add-to-new-folder = Add to New Folder
# in folder_menu, passed to new
ui-menus-select-all = Select All
# in folder_menu, passed to new
ui-menus-rename-folder = Rename Folder
# in folder_menu, passed to Some
ui-menus-what-it-holds-stays-in-the = The items in the folder stay in the tree
# in folder_menu, passed to new
ui-menus-delete-folder = Delete Folder
# in tree_row_any, passed to new
ui-menus-sketch = Sketch
# in tree_row_any, passed to new
ui-menus-edit-sketch = Edit Sketch
# in tree_row_any, passed to new
ui-menus-edit-feature = Edit Feature
# in tree_row_any, passed to new
ui-menus-update-from-file = Update from File
# in tree_row_any, passed to else
ui-menus-delete-with-its-sketches = { $n ->
    [1] Delete with Its Sketch
   *[other] Delete with Its Sketches
}
# in rollback_items, passed to item
ui-menus-roll-back = Roll Back
# in rollback_items, passed to item
ui-menus-roll-forward = Roll Forward
# in with_grouping, passed to new
ui-menus-group = Group
# in with_grouping, passed to new
ui-menus-remove-from-group = Remove from Group
# in group_row, passed to new
ui-menus-ungroup = Ungroup
# in view_pick_any, passed to new
ui-menus-fillet = Fillet
# in view_pick_any, passed to new
ui-menus-chamfer = Chamfer
# in view_pick_any, passed to new
ui-menus-edit-label = Edit { $label }
# in view_pick_any, passed to new
ui-menus-suppress-label = Suppress { $label }
# in view_pick_any, passed to hide_selection
ui-menus-hide-bodies = Hide Bodies
# in view_pick_any, passed to new
ui-menus-hide-body = Hide Body
# in view_pick_any, passed to new
ui-menus-delete-label = Delete { $label }
# in configuration_material, passed to item
ui-menus-no-material = No Material
# in vary_material_item, passed to varies
ui-menus-same-material-in-every-configuration = Same Material in Every Configuration
# in vary_material_item, passed to else
ui-menus-vary-material-by-configuration = Vary Material by Configuration
# in tool_field, passed to new
ui-menus-vary-by-configuration = Vary by Configuration
# in variable_row: the variable has one value again, whatever configuration shows
ui-menus-same-in-every-configuration = Same in Every Configuration
# in variable_row: types a variable's description, shown under its name
ui-menus-add-description = Add Description
ui-menus-edit-description = Edit Description
# in tool_field, passed to Some
ui-menus-it-varies = Different in each configuration
# in tool_field, passed to new
ui-menus-show-variable = Show Variable
# in tool_field, passed to new
ui-menus-unlink-from-name = Unlink from { $name }
# in component_argument, passed to new
ui-menus-unlink-from-variable = Unlink from { $variable }
# in with_line, passed to new
ui-menus-go-to-line-line = Go to Line { $line }
# in features_more, passed to new
ui-menus-convert-to-features = Convert to Features
# in features_more, passed to new
ui-menus-convert-to-freeform = Convert to Freeform…
# in features_more, passed to MenuItem
ui-menus-new-folder = New Folder
# in features_more, passed to new
ui-menus-scroll-to-clicked-feature = Scroll to Clicked Feature
# in app_menu
ui-menus-open-a-part-an-assembly-or = Open a part, an assembly or a drawing first.
# in app_menu, passed to row
ui-menus-new-part = New Part
# in app_menu, passed to row
ui-menus-new-assembly = New Assembly
# in app_menu, passed to row
ui-menus-new-drawing = New Drawing…
# in app_menu, passed to row
ui-menus-new-algorithmic-part = New Algorithmic Part
# in app_menu, passed to row
ui-menus-open-2 = Open…
# in app_menu, passed to submenu
ui-menus-open-recent = Open Recent
# in app_menu, passed to Some
ui-menus-no-files-opened-yet = No files opened yet.
# in app_menu, passed to row
ui-menus-save = Save
# in app_menu, passed to row
ui-menus-save-as = Save As…
# in app_menu, passed to export
ui-menus-export-drawing = Export Drawing…
# in app_menu, passed to export
ui-menus-export-assembly = Export Assembly…
# in app_menu, passed to export
ui-menus-export-part = Export Part…
# in app_menu, passed to row
ui-menus-print = Print…
# in app_menu, passed to row
ui-menus-close-tab = Close Tab
# in app_menu, passed to row
ui-menus-close-window = Close Window
# in app_menu, passed to row
ui-menus-settings = Settings…
# in app_menu: once a new version is downloaded
ui-menus-restart-to-update = Restart to Update
# in app_menu
ui-menus-check-for-updates = Check for Updates…
# in app_menu: what changed in this version
ui-menus-whats-new = What's New
# in app_menu
ui-menus-exit = Exit
# in app_menu
ui-menus-quit-volastra = Quit { -app }
# in configurations_list, passed to new
ui-menus-count-more-in-configurations = { $count } more in Configurations
# in configurations_list, passed to new
ui-menus-configuration-table = Configuration Table
# in configuration_menu, passed to new
ui-menus-show-name = Show { $name }
# in configuration_menu, passed to new
ui-menus-make-the-default = Make the Default
# in configuration_menu, passed to Some
ui-menus-the-default-stays = The default stays
# in body_finish, passed to MenuItem
ui-menus-label-s-finish-in-name = { $label }'s finish in { $name }
# in selection_looks
ui-menus-count-bodies = { $count } Bodies
# in selection_looks
ui-menus-finish-of-n-faces = { $n ->
    [1] Finish of This Face
   *[other] Finish of { $n } Faces
}
# in selection_looks, passed to sub
ui-menus-finish-of-whose = Finish of { $whose }
# in selection_looks, passed to sub
ui-menus-material-of-whose = Material of { $whose }
# in look_list
ui-menus-all-materials = All Materials
# in part_row, passed to submenu
ui-menus-material = Material
# in face_finish_row, passed to new
ui-menus-re-attach = Re-attach…
# in delete_body
ui-menus-delete-n-bodies = { $n ->
    [1] Delete Body
   *[other] Delete { $n } Bodies
}
# in look_entry, passed to new
ui-menus-apply = Apply
# in look_entry, passed to new
ui-menus-revert-to-library = Revert to Library
# in bar_button, passed to new
ui-menus-remove-from-tab = Remove from Tab
# in bar_button, passed to new
ui-menus-reset-tab-layout = Reset Tab Layout…
# in bar_button, passed to new
ui-menus-customise-command-bar = Customise Command Bar…
# in standard_views, passed to submenu
ui-menus-standard-views = Standard Views
# in standard_views, passed to view
ui-menus-isometric = Isometric
# in standard_views, passed to view
ui-menus-front = Front
# in standard_views, passed to view
ui-menus-back = Back
# in standard_views, passed to view
ui-menus-left = Left
# in standard_views, passed to view
ui-menus-right = Right
# in standard_views, passed to view
ui-menus-top = Top
# in standard_views, passed to view
ui-menus-bottom = Bottom
# in view_space, passed to view
ui-menus-zoom-to-fit = Zoom to Fit
# in view_space, passed to new
ui-menus-section-view = Section View
# in view_space, passed to new
ui-menus-draft-analysis = Draft Analysis
# in view_space, passed to toggle
ui-menus-reference-geometry = Reference Geometry
# in view_space, passed to toggle
ui-menus-planes = Planes
# in view_space, passed to toggle
ui-menus-edges = Edges
# in view_space, passed to toggle
ui-menus-sketches = Sketches
# in view_space, passed to toggle
ui-menus-perspective = Perspective
# in view_space, passed to toggle
ui-menus-render-materials = Render Materials
# in view_space, passed to toggle
ui-menus-shadows = Shadows
# in view_space, passed to toggle
ui-menus-ambient-occlusion = Ambient Occlusion
# in sketch_space, passed to view
ui-menus-exit-sketch = Exit Sketch
# in sketch_space, passed to view
ui-menus-normal-to = Normal To
# in curve_menu, passed to new
ui-menus-join-curves = Join Curves
# in curve_menu, passed to new
ui-menus-unjoin-curves = Unjoin Curves
# in curve_menu, passed to new
ui-menus-fit-curve = Fit Curve
# in view_menu, passed to submenu
ui-menus-view = View
# in view_menu, passed to new
ui-menus-zoom-to-selection = Zoom to Selection
# in property_row, passed to new
ui-menus-required = Required
# in property_row, passed to new
ui-menus-move-up = Move Up
# in property_row, passed to new
ui-menus-move-down = Move Down
# in property_row, passed to submenu
ui-menus-kind = Kind
# in property_row, passed to kind
ui-menus-text = Text
# in property_row, passed to kind
ui-menus-number = Number…
# in property_row, passed to kind
ui-menus-choice = Choice…
# in property_row, passed to kind
ui-menus-yes-or-no = Yes or No
# in property_choices, passed to item
ui-menus-not-set = Not Set
# in configuration_property_choices
ui-menus-the-models-not-set = The Model's: Not Set
# in configuration_property_choices, passed to else
ui-menus-the-models-value = The Model's: { $value }
# in configuration_property_cell, passed to new
ui-menus-use-the-models-value = Use the Model's Value
# in configuration_property_cell, passed to Some
ui-menus-it-is-the-models = From the model
# in configuration_property_cell, passed to new
ui-menus-show-in-properties = Show in Properties
# in property_template, passed to new
ui-menus-name-rev-revision = { $name } · Rev { $revision }
# in property_template, passed to new
ui-menus-property-templates = Property Templates…
# in property_template, passed to new
ui-menus-update = Update
# in property_template, passed to Some
ui-menus-it-is-the-latest = This is already the latest
# in property_template, passed to submenu
ui-menus-change-template = Change Template
# in property_template, passed to new
ui-menus-remove-template = Remove Template
# in template_more, passed to new
ui-menus-duplicate-to-my-templates = Duplicate to My templates
# in template_more, passed to new
ui-menus-duplicate-template = Duplicate Template
# in template_more, passed to new
ui-menus-delete-template = Delete Template
# in template_starts
ui-menus-not-set-2 = Not set
# in drawing_item, passed to new
ui-menus-re-attach-2 = Re-attach
# in component_use, passed to of
ui-menus-display-name-label-s-in-of = { $display_name } · From { $label }, in { $of }
# in component_use, passed to of
ui-menus-display-name-label-s = { $display_name } · { $label }'s
# in component_menu: why Split Part… is greyed, in the menu item's note
ui-menus-no-body-is-its-own-part = Choose Role › Its Own Part on its bodies first
# in configuration_menu and component_use: the note of a display-only configuration (in configuration_menu, why Make Default is greyed)
ui-menus-display-only-note = Display only
# in configuration_menu: the item that marks a configuration display only (made to show something, not a product)
ui-menus-display-only = Display Only
# in configuration_menu: why Display Only is greyed on the default configuration, in its note
ui-menus-the-default-cannot-be-display-only = The default cannot be display only
# in body_role_menu: why Its Own Part is greyed for a surface body, in its note
ui-menus-a-surface = A surface
# in body_role_menu: why Its Own Part is greyed where the part has one solid body, in its note
ui-menus-one-solid = One solid
# in body_role_menu: the submenu of a body's role
ui-menus-role = Role
# a menu's rows that open a feature, a sketch, a mate or a pattern only to look
# at, in a released or committed version or a branch someone else has locked:
# in place of Edit Feature, Edit Sketch, Edit Mate and Edit Pattern
ui-menus-view-feature = View Feature
ui-menus-view-sketch = View Sketch
ui-menus-view-mate = View Mate
ui-menus-view-pattern = View Pattern
# the same, in place of "Edit Extrude1". $label: the feature's name
ui-menus-view-label = View { $label }
# in view_pick_any: an assembly's right-click menu, the one part or body under the pointer
# inside the component, by its name
ui-menus-select-label = Select { $label }
