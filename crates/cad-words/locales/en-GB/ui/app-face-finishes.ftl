### Text of crates/cad-ui/src/app_face_finishes.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in hint
ui-app-face-finishes-click-a-face-in-the-view = Select a face in the view
# in hint
ui-app-face-finishes-click-a-body-in-the-view = Select a body in the view or the Outliner
# in hint
ui-app-face-finishes-click-a-body-of-a-component = Select a body of a component in the view
# in hint
ui-app-face-finishes-click-the-part = Select the part
# in hint
ui-app-face-finishes-click-a-component = Select a component
# in finish_target_label, passed to target
ui-app-face-finishes-apply-to-part = Apply to Part
# in finish_target_label
ui-app-face-finishes-apply-to-as-str = Apply to { $as_str }
# in finish_target_label, passed to map_or
ui-app-face-finishes-body = Body
# in finish_target_label
ui-app-face-finishes-apply-to-count-bodies = Apply to { $count } Bodies
# in finish_target_label
ui-app-face-finishes-apply-to-n-faces = { $n ->
    [1] Apply to Face
   *[other] Apply to { $n } Faces
}
# in finish_target_label
ui-app-face-finishes-apply-to-n-bodies = { $n ->
    [1] Apply to Body
   *[other] Apply to { $n } Bodies
}
# in body_finish_source, passed to Some
ui-app-face-finishes-the-bodys = the body's
# in body_finish_source, passed to Some
ui-app-face-finishes-the-parts = the part's
# in face_finish_source, passed to Some
ui-app-face-finishes-this-face = this face
# in apply_finish_to
ui-app-face-finishes-apply-unwrap-or = Apply { $unwrap_or }
# in apply_finish_to, passed to unwrap_or
ui-app-face-finishes-raw = Raw
# in apply_finish_to, passed to ok_or
ui-app-face-finishes-open-a-part-first = Open a part first
# in apply_finish_to, passed to ok_or
ui-app-face-finishes-open-an-assembly-first = Open an assembly first
# in took_face_finish_ids, passed to say_status
ui-app-face-finishes-move-the-rollback-bar-to-the = Move the rollback bar to the end before you give a face its own finish
# in remove_face_finish, passed to change_states
ui-app-face-finishes-remove-face-finish = Remove Face Finish
# in material_from_assembly, passed to Err
ui-app-face-finishes-select-a-component-to-give-its = Select a component to give its part a material
# in material_from_assembly, passed to ok_or
ui-app-face-finishes-that-component-is-gone = That component no longer exists
# in material_from_assembly, passed to Err
ui-app-face-finishes-open-the-sub-assembly-to-give = Open the sub-assembly to give its parts a material
# in material_from_assembly, passed to Err
ui-app-face-finishes-label-has-no-file-to-open = { $label } does not have a file to open
# in material_from_assembly, passed to Err
ui-app-face-finishes-label-could-not-be-opened-it = { $label } could not be opened. It is not at { $p }.
# in send_pending_look, passed to say_status
ui-app-face-finishes-those-bodies-are-no-longer-in = Those bodies are no longer in the part
