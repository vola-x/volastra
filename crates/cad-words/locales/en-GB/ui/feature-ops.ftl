### Text of crates/cad-ui/src/feature_ops.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in title, passed to self
ui-feature-ops-revolve = Revolve
# in title, passed to self
ui-feature-ops-shell = Shell
# in title, passed to self
ui-feature-ops-hole-wizard = Hole Wizard
# in title, passed to self
ui-feature-ops-linear-pattern = Linear Pattern
# in title, passed to self
ui-feature-ops-circular-pattern = Circular Pattern
# in title, passed to self
ui-feature-ops-mirror = Mirror
# in title, passed to self
ui-feature-ops-sweep = Sweep
# in title, passed to self
ui-feature-ops-draft = Draft
# in title, passed to self
ui-feature-ops-combine = Combine
# in title, passed to self
ui-feature-ops-cut = Cut
# in title, passed to self
ui-feature-ops-move-copy-bodies = Move/Copy Bodies
# in title, passed to self
ui-feature-ops-scale = Scale
# in title, passed to self
ui-feature-ops-delete-body = Delete Body
# in title, passed to self
ui-feature-ops-axis = Axis
# in title, passed to self
ui-feature-ops-point = Point
# in title, passed to self
ui-feature-ops-import = Import
# in title, passed to self
ui-feature-ops-projected-curve = Projected Curve
# in title, passed to self
ui-feature-ops-bridge-curve = Bridge Curve
# in title, passed to self
ui-feature-ops-base-flange = Base Flange
# in title, passed to self
ui-feature-ops-edge-flange = Edge Flange
# in title, passed to self
ui-feature-ops-hem = Hem
# in title, passed to self
ui-feature-ops-normal-cut = Normal Cut
# in title, passed to self
ui-feature-ops-break-corner = Break Corner
# in title, passed to self
ui-feature-ops-corner-relief = Corner Relief
# in title, passed to self
ui-feature-ops-bend-notch = Bend Notch
# in title, passed to self
ui-feature-ops-thicken = Thicken
# in title, passed to self
ui-feature-ops-offset-surface = Offset Surface
# in title, passed to self
ui-feature-ops-delete-face = Delete Face
# in title, passed to self
ui-feature-ops-extend-surface = Extend Surface
# in title, passed to self
ui-feature-ops-repair-surface = Repair Surface
# in title, passed to self
ui-feature-ops-split-surface = Split Surface
# in result_name, passed to unwrap_or
ui-feature-ops-pattern = Pattern
# in result_name
ui-feature-ops-counterbore = Counterbore
# in result_name
ui-feature-ops-countersink = Countersink
# in result_name
ui-feature-ops-tapped-hole = Tapped Hole
# in result_name
ui-feature-ops-hole = Hole
# in fields, passed to Field
ui-feature-ops-angle = Angle
# in fields, passed to Field
ui-feature-ops-direction-2 = Direction 2
# in fields, passed to Field
ui-feature-ops-thickness = Thickness
# in fields, passed to Field
ui-feature-ops-depth = Depth
ui-feature-ops-passes-within = Passes within
# in minus, passed to Refused
ui-feature-ops-a-scale-is-more-than-0 = The scale must be more than 0. Type a factor such as 2 or 0.5.
# in minus, passed to Refused
ui-feature-ops-mid-plane-goes-both-ways-type = The thickness cannot be negative. Mid Plane already extrudes in both directions.
# in minus, passed to Refused
ui-feature-ops-it-goes-on-past-the-edge = The distance past the edge cannot be negative
# in minus, passed to Refused
ui-feature-ops-a-hole-goes-into-its-face = The depth cannot be negative
# in minus, passed to Refused
ui-feature-ops-a-sheets-thickness-has-no-way = The thickness cannot be negative. Use Thickness direction.
# in minus, passed to Refused
ui-feature-ops-a-flange-goes-out-from-its = The flange length cannot be negative. Use Flip for the other side.
# in minus, passed to Refused
ui-feature-ops-a-hem-folds-back-use-flip = The hem length cannot be negative. Use Flip for the other side.
# in minus, passed to Refused
ui-feature-ops-type-how-much-of-the-corner = Type how much of the corner to remove
# in set_field, passed to Err
ui-feature-ops-type-how-thick-the-wall-is = Type the wall thickness
# in set_field, passed to Err
ui-feature-ops-that-value-is-not-the-tools = This tool does not use that value
# in zero_value, passed to kind
ui-feature-ops-drag-the-arrow-or-type-a = Drag the arrow or type a spacing
# in zero_value, passed to kind
ui-feature-ops-type-how-many = Type how many
# in zero_value, passed to kind
ui-feature-ops-type-a-draft-angle = Type a draft angle
# in zero_value, passed to kind
ui-feature-ops-type-a-thickness = Type a thickness
# in zero_value, passed to kind
ui-feature-ops-drag-the-arrow-or-type-a-2 = Drag the arrow or type a length
# in zero_value, passed to kind
ui-feature-ops-type-how-far-it-reaches-back = Type how far back the hem folds
# in zero_value, passed to kind
ui-feature-ops-type-how-far-or-turn-about = Type how far to move, or rotate about an axis
# in zero_value, passed to kind
ui-feature-ops-type-a-scale-more-than-0 = The scale must be more than 0
# in zero_value, passed to kind
ui-feature-ops-drag-the-dot-round-or-type = Drag the dot around or type an angle
# in zero_value, passed to kind
ui-feature-ops-drag-the-arrow-or-type-a-3 = Drag the arrow or type a thickness
# in zero_value, passed to kind
ui-feature-ops-drag-the-arrow-or-type-a-4 = Drag the arrow or type a depth
# in result_name
ui-feature-ops-base-flange-2 = Base-Flange
# in result_name
ui-feature-ops-edge-flange-2 = Edge-Flange
# in result_name
ui-feature-ops-normal-cut-2 = Normal-Cut
# in result_name
ui-feature-ops-break-corner-2 = Break-Corner
# in result_name
ui-feature-ops-corner-relief-2 = Corner-Relief
# in result_name
ui-feature-ops-bend-notch-2 = Bend-Notch
# in result_name
ui-feature-ops-surface-revolve = Surface-Revolve
# in result_name
ui-feature-ops-cut-revolve = Cut-Revolve
# in title, passed to self
ui-feature-ops-sketched-bend = Sketched Bend
# in title, passed to self
ui-feature-ops-jog = Jog
# in title, passed to self
ui-feature-ops-tab = Tab
# in title, passed to self
ui-feature-ops-closed-corner = Closed Corner
# in result_name
ui-feature-ops-sketched-bend-2 = Sketched-Bend
# in result_name
ui-feature-ops-closed-corner-2 = Closed-Corner
# a minus typed into a Sketched Bend's or a Jog's value
ui-feature-ops-use-flip-to-bend-the-other = The angle cannot be negative. Use Flip to bend the other way.
# a minus typed into a Closed Corner's gap
ui-feature-ops-a-corners-gap-must-be-more = The corner gap must be more than zero
# in value_hint, a Sketched Bend's
ui-feature-ops-type-an-angle = Type an angle
# in value_hint, a Jog's
ui-feature-ops-type-how-far-it-steps = Type the offset of the panel
# in value_hint, a Closed Corner's
ui-feature-ops-type-the-gap-between-the-flanges = Type the gap between the flanges
