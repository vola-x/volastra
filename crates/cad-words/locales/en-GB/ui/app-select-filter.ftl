### Text of crates/cad-ui/src/app_select_filter.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in the select-filter commands: turning off the last kind the filter lets through, Groups or another
ui-app-select-filter-turn-on-another-selection-filter = Turn on another selection filter first
# in select_body, passed to Err
ui-app-select-filter-that-body-is-not-shown = That body is not shown
# in change_selection_to (Change Selection to Points, Edges, Faces or Bodies) with nothing selected, passed to Err
ui-app-select-filter-select-something-to-change = Select something first
# in change_selection_to: Change Selection to Faces or Bodies in a sketch with only its own curves and points selected, passed to Err
ui-app-select-filter-the-sketch-s-curves-and-points-have = The sketch only has curves and points, so there are no faces or bodies to select
# in the select-filter commands: a kind's key pressed where there is nothing of it to select (points while Intersection Curve waits, a tool box that uses no points), passed to Err
ui-app-select-filter-unable-to-select-points-here = Unable to select points here
ui-app-select-filter-unable-to-select-edges-here = Unable to select edges here
ui-app-select-filter-unable-to-select-faces-here = Unable to select faces here
ui-app-select-filter-unable-to-select-bodies-here = Unable to select bodies here
# in the select-filter commands: Groups' key pressed where groups are not selected (a sketch's tool, a running tool, an assembly), passed to Err
ui-app-select-filter-unable-to-select-groups-here = Unable to select groups here
# in left_out: a click in the view on what the selection filter leaves out, in the status bar; $k the key that turns every kind on
ui-app-select-filter-points-are-off-k = Points are turned off in the selection filter · { $k } turns everything on
ui-app-select-filter-edges-are-off-k = Edges are turned off in the selection filter · { $k } turns everything on
ui-app-select-filter-faces-are-off-k = Faces are turned off in the selection filter · { $k } turns everything on
ui-app-select-filter-bodies-are-off-k = Bodies are turned off in the selection filter · { $k } turns everything on
# the same with no key set for it
ui-app-select-filter-points-are-off = Points are turned off in the selection filter
ui-app-select-filter-edges-are-off = Edges are turned off in the selection filter
ui-app-select-filter-faces-are-off = Faces are turned off in the selection filter
ui-app-select-filter-bodies-are-off = Bodies are turned off in the selection filter
