### Text of crates/cad-ui/src/ref_images.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in read_picture
ui-ref-images-file-name-could-not-be-read = { $file_name } could not be read as a picture (PNG or JPEG): { $e }
# in read_picture, passed to map_err
ui-ref-images-file-name-could-not-be-read-2 = { $file_name } could not be read: { $e }
# in read_picture, passed to ok_or_else
ui-ref-images-file-name-has-no-pixels = { $file_name } is empty
# in read_kept, passed to map_err
ui-ref-images-file-name-in-this-part-could = { $file_name } in this part could not be read: { $e }
# in label, passed to self
ui-ref-images-opacity = Opacity
# in title, passed to editing
ui-ref-images-reference-image = Reference Image
# in ok_waits, passed to Some
ui-ref-images-the-picture-is-still-being-read = The picture is still loading
# in ok_waits, passed to Some
ui-ref-images-pick-a-plane-first = Select a plane first
# in ok_waits, passed to Some
ui-ref-images-choose-an-image-first = Choose an image first
# in set, passed to Err
ui-ref-images-opacity-is-a-percentage-from-0 = The opacity must be a percentage from 0 to 100
