### Text of crates/cad-ui/src/part_state.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-part-state-show-all = Show All
ui-part-state-resize-plane = Resize Plane
# in title, passed to String
ui-part-state-delete-name = Delete { $name }?
# in sentence
ui-part-state-used-by-bodies-in-one = Used by { $bodies } in { $one }.
# in sentence
ui-part-state-used-by-bodies-in-count-parts = Used by { $bodies } in { $count } parts: { $many }.
# in sentence, passed to else
ui-part-state-those-bodies = { $n ->
    [1] That body
   *[other] Those bodies
}
# in sentence, passed to kind
ui-part-state-those-will-have-no-material = { $those } will not have a material.
# in sentence, passed to kind
ui-part-state-those-will-go-back-to-raw = { $those } will change back to Raw.
# in name_taken
ui-part-state-a-sketch-named-label-already-exists = There is already a sketch called { $label }
# in name_taken
ui-part-state-a-feature-named-label-already-exists = There is already a feature called { $label }
# in name_taken, passed to else
ui-part-state-the-name-label-is-in-use = The name { $label } is already used. Try another.
# in edit_step, passed to kind
ui-part-state-edit-material = Edit Material
# in edit_step, passed to kind
ui-part-state-edit-finish = Edit Finish
# in library_not_here, passed to String
ui-part-state-name-is-the-librarys-which-is = { $name } belongs to the library and cannot be changed here
# in kind_arg, passed to ok_or_else
ui-part-state-which-section-material-or-finish = Give the section, material or finish
# in part_command, passed to Err
ui-part-state-which-face = No face was given
# in part_command, passed to Err
ui-part-state-that-face-finish-is-gone = That face finish no longer exists
# in part_command, passed to Err
ui-part-state-a-level-is-face-body-or = The level must be face, body or part
# in part_command, passed to Err
ui-part-state-no-such-body = That body does not exist
# in part_command, passed to show
ui-part-state-show = Show
# in part_command, passed to else
ui-part-state-hide = Hide
# in part_command, passed to say_status. $how: shown or hidden, the message's choice
ui-part-state-label-how-for-now-update-state = { $label } is { $how ->
    [shown] shown
   *[hidden] hidden
} for now · Use Update { $state } to save this
# in part_rename, passed to ok_or
ui-part-state-open-a-part-first = Open a part first
# in part_rename, passed to Err
ui-part-state-there-is-no-object-named-name = There is no object called { $name }
# in part_rename, passed to ok_or_else
ui-part-state-no-category-id = There is no category { $id }
# in part_rename, passed to ok_or
ui-part-state-select-a-variable-to-rename = Select a variable to rename
# in part_rename, passed to ok_or
ui-part-state-select-a-material-or-finish-to = Select a material or finish to rename
# in part_rename, passed to Err
ui-part-state-select-something-to-rename = Select something to rename
# in part_rename, passed to Err
ui-part-state-select-one-thing-to-rename = Select one thing to rename
# in part_edit, passed to Err
ui-part-state-which-material = No material was given
# in part_edit, passed to Err
ui-part-state-no-field-other = There is no field { $other }
# in look_new, passed to Err
ui-part-state-select-a-material-or-finish-to-2 = Select a material or finish to duplicate
# in look_new
ui-part-state-duplicate = Duplicate
# in look_new
ui-part-state-new-material = New Material
# in look_new
ui-part-state-new-finish = New Finish
# in look_define, passed to ok_or
ui-part-state-which-one = No item was given
# in look_define, passed to Err. $noun: material or finish, the message's choice
ui-part-state-a-noun-is-a-parts-open = Only a part can have a { $noun ->
    [material] material
   *[finish] finish
}. Open the part.
# in look_define, passed to Err. $noun: material or finish, the message's choice
ui-part-state-there-is-a-noun-called-name = { $name } already exists
# in look_define, passed to Err. $noun: material or finish, the message's choice
ui-part-state-no-noun-called-l = There is no { $noun ->
    [material] material
   *[finish] finish
} called { $l }
# in look_define, passed to Err. $noun: material or finish, the message's choice
ui-part-state-no-noun-called-name = There is no { $noun ->
    [material] material
   *[finish] finish
} called { $name }
# in look_define, passed to ok_or_else
ui-part-state-key-is-0-to-1 = { $key } must be from 0 to 1
# in look_define, passed to ok_or
ui-part-state-no-such-entry = That item does not exist
# in look_define, passed to ok_or
ui-part-state-color-is-rrggbb = color must be #rrggbb
# in look_define, passed to ok_or
ui-part-state-metal-is-true-or-false = metal must be true or false
# in look_define, passed to Err
ui-part-state-a-finish-has-no-density-it = A finish does not have a density. Set the density on the material.
# in look_define, passed to ok_or
ui-part-state-density-is-a-number-of-kg = density must be a number in kg/m³
# in look_define, passed to ok_or
ui-part-state-no-such-material = That material does not exist
# in look_delete, passed to ok_or
ui-part-state-select-a-material-or-finish-to-3 = Select a material or finish to delete
# in look_delete_answer, passed to Err
ui-part-state-look-delete-answer-takes-delete-or = look.delete_answer accepts delete or cancel
# in look_delete_answer, passed to ok_or
ui-part-state-nothing-is-waiting-to-be-deleted = There is nothing waiting to be deleted
# in delete_look
ui-part-state-revert-to-library = Revert to Library
# in delete_look
ui-part-state-delete-material = Delete Material
# in delete_look
ui-part-state-delete-finish = Delete Finish
# in look_apply, passed to ok_or
ui-part-state-open-an-assembly-first = Open an assembly first
# in look_apply, passed to Err. $noun: material or finish, the message's choice
ui-part-state-no-noun-called-n = There is no { $noun ->
    [material] material
   *[finish] finish
} called { $n }
# in look_apply, passed to Err. $noun: material or finish, the message's choice
ui-part-state-select-a-body-to-give-the = Select a body to give the { $noun ->
    [material] material
   *[finish] finish
} to
# in look_apply, passed to name
ui-part-state-material-set-to-n = Material set to { $n }
# in look_apply, passed to name
ui-part-state-material-removed = Material removed
# in look_apply, passed to rest
ui-part-state-finish-still-last = Finish still { $last }
# in look_apply, passed to rest
ui-part-state-finishes-still-join-and-last = The finishes { $join } and { $last } were not changed
# in look_set, passed to ok_or
ui-part-state-a-colour-is-rrggbb = The colour must be #rrggbb
# in look_set, passed to ok_or
ui-part-state-metal-is-on-or-off = Metal must be on or off
# in look_set, passed to ok_or
ui-part-state-roughness-is-0-to-1 = Roughness must be from 0 to 1
# in look_set, passed to ok_or
ui-part-state-clarity-is-0-opaque-to-1 = Clarity must be from 0 (opaque) to 1 (clear)
# in look_set, passed to ok_or
ui-part-state-clearcoat-is-0-none-to-1 = Clearcoat must be from 0 (none) to 1 (full)
# in set_prop, the wood property
ui-part-state-wood-grain-is-on-or-off = Wood grain must be on (true) or off (false)
# in look_set
ui-part-state-a-density-is-a-number-of = Type the density as a number, in { $units }
# in look_set, passed to Err
ui-part-state-no-property-other = There is no property { $other }
# in look_drop, passed to Err
ui-part-state-what-was-dragged = Nothing was given to drag
# in look_drop, passed to say_status
ui-part-state-n-is-in-name-already = { $n } is already in { $name }
# in look_category, passed to ok_or
ui-part-state-which-category = No category was given
# in look_category
ui-part-state-new-category = New Category
# in look_category, passed to ok_or
ui-part-state-a-category-needs-a-name = Type a name for the category
# in look_category
ui-part-state-rename-category = Rename Category
# in look_category
ui-part-state-move-category = Move Category
# in look_category
ui-part-state-delete-category = Delete Category
# in look_category, passed to ok_or_else
ui-part-state-no-category-c = There is no category { $c }
# in look_category, passed to ok_or
ui-part-state-which-material-or-finish = No material or finish was given
# in look_category, passed to into
ui-part-state-add-to-category = Add to Category
# in look_category, passed to else
ui-part-state-remove-from-category = Remove from Category
# in set_library, passed to say_status
ui-part-state-the-material-library-could-not-be = The material library could not be saved: { $e }
# in set_bodies, passed to change
ui-part-state-rename-body = Rename Body
# in set_bodies, passed to change
ui-part-state-apply-material = Apply Material
# in set_bodies, passed to change
ui-part-state-apply-finish = Apply Finish
# in set_bodies, passed to change
ui-part-state-override-mass = Override Mass
# in rename_feature, passed to Failed
ui-part-state-rename = Rename
# in commit_part_typing, passed to kind
ui-part-state-rename-material = Rename Material
# in commit_part_typing, passed to kind
ui-part-state-rename-finish = Rename Finish
# in commit_part_typing, passed to Err
ui-part-state-text-is-not-a-colour-type = { $text } is not a colour. Type one as #rrggbb.
# in commit_part_typing, passed to Err
ui-part-state-text-is-not-a-density-type = { $text } is not a density. Type it in { $units }.
# in material_target_label, passed to Some
ui-part-state-apply-to-part = Apply to Part
# in material_target_label, passed to Some
ui-part-state-apply-to-label = Apply to { $label }
# in material_target_label, passed to Some
ui-part-state-apply-to-count-bodies = Apply to { $count } Bodies
# in look_choices: an entry of the part's own in a menu beside one of the library's of its name. $what: assembly or part, the message's choice
ui-part-state-name-in-this-what = { $name } (in this { $what ->
    [assembly] assembly
   *[part] part
})
# in look_choices: one of the app's own entries, which this part uses, where the user's library or the organisation's has one of its name
ui-part-state-name-built-in = { $name } (built in)
# in look_choices: a material or finish an Import brought from another part, where another has its name
ui-part-state-name-imported = { $name } (imported)
# in look_typed: a material typed by a name that more than one entry has, in the Terminal or a script
ui-part-state-materials-share-name = More than one material is called { $name }. Rename one of them first.
# in look_typed: the same of a finish
ui-part-state-finishes-share-name = More than one finish is called { $name }. Rename one of them first.
# in set_fill_prop, passed to Err
ui-part-state-type-a-whole-number-up-to = Type a whole number from { $least } to { $most }
# in set_fill_prop, passed to Err
ui-part-state-type-a-percentage = Type a percentage from { $least } to 100
# in set_fill_prop, passed to Err: a print's line width or layer height
ui-part-state-type-a-length-up-to = Type a length from { $least } to { $most }
# in set_fill_prop, passed to Err: a material that is solid has no infill to change
ui-part-state-this-material-is-solid = This material is solid. Add a version first.
# in look_define, to a program that says how a material is printed and not of which it is a version
ui-part-state-say-which-material-it-is = Give the material that this is a version of: like=PLA
# in applied_step, an undo step: the axis a body is 3D printed along is set
ui-part-state-set-print-direction = Set Print Direction
