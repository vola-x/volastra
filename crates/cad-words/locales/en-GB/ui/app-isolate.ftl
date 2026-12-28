### Text of crates/cad-ui/src/app_isolate.rs: Isolate in a part.
### Each message's comment names the function it is in and
### what it is passed to.

# in isolate_part, passed to Err: "." with nothing selected and nothing isolated
ui-app-isolate-select-what-to-isolate = Select the bodies, sketches or planes to isolate
# in isolate_part, passed to Err: all of the selection is left out by the level before
ui-app-isolate-select-what-shows-to-isolate-it = Select something visible to isolate it
# in isolate_part, passed to say_status; $levels is "Isolated" or "Isolated, 2 levels"
ui-app-isolate-levels-only-the-selection-shows-press = { $levels } · Only the selection is shown. Press { $k } with nothing selected to go up one level.
# in isolate_part, passed to say_status, where Isolate has no key
ui-app-isolate-levels-only-the-selection-shows = { $levels } · Only the selection is shown
# in exit_part_isolate, passed to say_status
ui-app-isolate-isolate-is-off = Isolate is off
