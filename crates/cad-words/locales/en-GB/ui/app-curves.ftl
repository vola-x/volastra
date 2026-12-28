### Text of crates/cad-ui/src/app_curves.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-curves-relation = Relation
# in gesture_name
ui-app-curves-move-curve = Move Curve
# in gesture_name
ui-app-curves-move-curves = Move Curves
# in gesture_name
ui-app-curves-move-point = Move Point
# in gesture_name
ui-app-curves-move-points = Move Points
# in gesture_name, passed to deletes
ui-app-curves-delete-curves = { $n ->
    [1] Delete Curve
   *[other] Delete Curves
}
# in gesture_name, passed to r
ui-app-curves-save-as-sketch-entity-template = Save as Sketch Entity Template
# in curves_abort, passed to Failed
ui-app-curves-the-curves = the Curves
# in curves_join, passed to ok_or
ui-app-curves-open-a-part-first = Open a part first
# in curves_join, passed to Err
ui-app-curves-join-works-on-the-curves-in = Join only works in Freeform
# in curves_join, passed to Err
ui-app-curves-select-two-or-more-curves-to = Select two or more curves to join
# in curves_join, passed to Err
ui-app-curves-join-takes-curves-that-meet-end = Selected curves are not connected
# in curves_join
ui-app-curves-join-curves = Join Curves
# in curves_join, passed to Err
ui-app-curves-none-of-the-curves-selected-is = None of the selected curves are joined
# in curves_join
ui-app-curves-unjoin-curves = Unjoin Curves
# in curves_join, passed to ok_or
ui-app-curves-the-curves-are-not-open = The curves are not open for editing
