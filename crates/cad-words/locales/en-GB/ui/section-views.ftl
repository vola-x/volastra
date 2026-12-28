### Text of crates/cad-ui/src/section_views.rs. Each message's
### comment names the function it is in and what it is passed to.

# in pill: what the pill at the top of the view says while a section is on
ui-section-views-sectioned = Sectioned
# in pill: the button keeping the section showing as a saved one
ui-section-views-save = Save
# in pill: the button turning the section off
ui-section-views-exit = Exit
# in outliner_rows: the Outliner's heading over the saved sections
ui-section-views-sections = Sections
# in outliner_rows: after a saved section's name, its plane gone
ui-section-views-plane-missing = Plane missing
# in outliner_rows: after a saved section's name, drawn Precise
ui-section-views-precise = Precise
# in pill: after Sectioned, while the engine works out a Precise section's
# cut faces (the view's own cut shows until they come)
ui-section-views-cutting = Cutting…
# in pill: after Sectioned, the bodies of a Precise section the engine could
# not cut, which show the view's own cut instead
ui-section-views-n-body-not-cut = { $n } { $n ->
    [one] body
   *[other] bodies
} could not be cut precisely
