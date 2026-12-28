### Text of crates/cad-ui/src/app_ref_images.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in ref_images_refused, passed to Some
ui-app-ref-images-reference-images-are-a-parts-open = Reference images can only be added to a part. Open a part first.
# in ref_images_refused, passed to Some
ui-app-ref-images-an-algorithmic-parts-file-is-its = An algorithmic part cannot have a reference image
# in ref_images_refused, passed to Some
ui-app-ref-images-a-sketch-entity-template-keeps-no = A sketch entity template cannot have a reference image
# in ref_image_command, passed to ok_or_else
ui-app-ref-images-say-which-reference-image = No reference image was given
# in ref_image_command, passed to ok_or_else
ui-app-ref-images-say-which-plane = No plane was given
# in ref_image_command, passed to say_status
ui-app-ref-images-click-a-plane = Select a plane
# in ref_image_command
ui-app-ref-images-a-reference-images-edges-are-x1 = A reference image's edges are [x1, y1, x2, y2] in mm, x1 < x2 and y1 < y2
# in ref_image_command, passed to ok_or
ui-app-ref-images-start-reference-image-first = Start Reference Image first
# in ref_image_begin, passed to ok_or
ui-app-ref-images-open-a-part-first = Open a part first
# in ref_image_begin, passed to say_status
ui-app-ref-images-click-a-plane-for-the-image = Select a plane to place the image on
# in ref_image_edit, passed to ok_or
ui-app-ref-images-no-such-reference-image = That reference image does not exist
# in ref_image_edit, passed to Some
ui-app-ref-images-its-plane-is-missing-click-another = The image's plane is missing. Select another plane.
# in ref_image_choose, passed to Pick
ui-app-ref-images-choose = Choose
# in ref_image_file, passed to ok_or
ui-app-ref-images-say-which-file = No file was given
# in ref_image_file, passed to map_err
ui-app-ref-images-name-could-not-be-read-e = { $name } could not be read: { $e }
# in ref_image_file, passed to Err
ui-app-ref-images-name-is-over-ref-images-mb = { $name } is larger than { $ref_images } MB. Save a smaller version to use it.
# in ref_image_file, passed to Some
ui-app-ref-images-the-picture-could-not-be-read = The picture could not be read: { $e }
# in take_ref_reads, passed to Some
ui-app-ref-images-the-parts-pictures-would-come-to = The images in this part would be more than { $ref_images } MB in total. Use a smaller file.
# in ref_image_plane, passed to Err
ui-app-ref-images-there-is-no-plane-plane = There is no plane called { $plane }
# in ref_image_read, passed to Err
ui-app-ref-images-fix-the-value-first = Fix the value first
# in ref_image_accept
ui-app-ref-images-edit-reference-image = Edit Reference Image
# in ref_image_accept, passed to else
ui-app-ref-images-reference-image = Reference Image
# in ref_image_toggle, passed to show
ui-app-ref-images-show = Show
# in ref_image_toggle, passed to else
ui-app-ref-images-hide = Hide
# in ref_image_delete, passed to change_ref_images
ui-app-ref-images-delete-reference-image = Delete Reference Image
# in open_ref_image_menu, passed to else
ui-app-ref-images-edit = Edit
# in open_ref_image_menu, passed to new
ui-app-ref-images-delete = Delete
# in ref_image_do_step, passed to ok_or
ui-app-ref-images-this-step-does-not-say-which = The plan does not say which plane this step uses
# in ref_image_do_step, passed to ok_or
ui-app-ref-images-the-tool-has-no-such-value = That tool does not have that value
# in ref_image_do_step, passed to Err
ui-app-ref-images-this-step-is-done-by-doing = Do this step yourself. It cannot be done for you.
# in row_note, passed to then_some
ui-app-ref-images-plane-missing = plane missing
# in open_ref_image_menu, passed to lost
ui-app-ref-images-re-attach = Re-attach
