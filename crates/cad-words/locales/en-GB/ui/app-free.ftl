### Text of crates/cad-ui/src/app_free.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in sentence, passed to self
ui-app-free-this-part-has-n-configurations-freeform = This part has { $n } configurations. Delete all but one to use Freeform.
# in sentence, passed to self
ui-app-free-the-rollback-bar-is-above-features = The rollback bar is above { $features ->
    [one] { $features } feature
   *[other] { $features } features
}. Move the rollback bar to the end first.
# in why
ui-app-free-freeform-keeps-one-configuration-delete-the = Delete the other configurations to use Freeform
# in why, passed to self
ui-app-free-move-the-rollback-bar-to-the = Move the rollback bar to the end first
# in action
ui-app-free-configurations = Configurations…
# in action
ui-app-free-roll-to-end = Roll to End
# in free_direction, passed to ok_or
ui-app-free-open-a-part-first = Open a part first
# in free_direction, passed to ok_or
ui-app-free-this-part-has-no-axes = This part does not have any axes
# in free_direction, passed to ok_or
ui-app-free-start-extrude-first = Start Extrude first
# in free_direction, passed to Err
ui-app-free-this-tool-takes-no-direction = This tool does not use a direction
# in free_direction, passed to Err
ui-app-free-a-face-goes-square-to-itself = A face can only be extruded along its normal. X, Y and Z only work on curves.
# in convert_free, passed to Err
ui-app-free-freeform-works-on-a-part-not = Freeform only works on a part
# in convert_free, passed to Err
ui-app-free-the-part-is-in-freeform-already = The part is already in Freeform
# in convert_answer, passed to ok_or
ui-app-free-convert-to-freeform-is-not-asking = Convert to Freeform is not waiting for an answer
# in convert_answer, passed to ok_or
ui-app-free-the-part-is-closed = The part is closed
# in convert_answer, passed to Err
ui-app-free-part-convert-answer-takes-convert-cancel = part.convert_answer accepts convert, cancel, configurations or roll_to_end
# in convert_features, passed to Err
ui-app-free-the-part-is-in-features-mode = The part is already in Features mode
# in set_part_mode, passed to free
ui-app-free-converting-to-freeform = Converting to Freeform
# in set_part_mode, passed to else
ui-app-free-converting-to-features = Converting to Features
# in set_part_mode, passed to free
ui-app-free-converted-to-freeform-undo-brings-the = Converted to Freeform. Use Undo to bring the features back.
# in set_part_mode, passed to else
ui-app-free-converted-to-features-history-starts-after = Converted to Features. The history starts after the existing bodies.
# in set_part_mode, passed to free
ui-app-free-convert-to-freeform = Convert to Freeform
# in set_part_mode, passed to else
ui-app-free-convert-to-features = Convert to Features
