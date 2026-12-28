### Text of crates/cad-ui/src/feature_extrude.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in slots, passed to Field
ui-feature-extrude-angle = Angle
# in slots, passed to length
ui-feature-extrude-offset = Offset
# in slots, passed to length
ui-feature-extrude-distance = Distance
# in slots, passed to length
ui-feature-extrude-thickness = Thickness
# in set_field, passed to Err
ui-feature-extrude-that-value-is-not-the-tools = This tool does not use that value
# in set_field, passed to Err
ui-feature-extrude-type-how-thick-the-wall-is = Type the wall thickness
# in set_field, passed to Err
ui-feature-extrude-a-draft-leans-less-than-89 = The draft angle must be less than 89°
# in set_field, passed to Err
ui-feature-extrude-type-how-far-direction-2-goes = Type the depth of Direction 2
# in set_second, passed to Some
ui-feature-extrude-mid-plane-goes-both-ways-it = Mid Plane already extrudes both ways
ui-feature-extrude-a-loft-through-curves-makes-a = A loft through curves makes a surface. To make a solid, click inside each closed loop, or select each sketch in the feature tree.
# in waiting_for, passed to end
ui-feature-extrude-click-a-vertex-or-a-sketch = Select a vertex or a sketch point to set the height where the extrude ends
# in waiting_for, passed to end
ui-feature-extrude-click-the-body-it-ends-at = Select the body to end at
# in waiting_for, passed to end
ui-feature-extrude-click-the-face-to-go-past = Select the face to end past
# in waiting_for, passed to end
ui-feature-extrude-click-the-face-to-stop-short = Select the face to end before
# in waiting_for, passed to end
ui-feature-extrude-click-a-face-a-plane-or = Select a face, a plane or a surface to end at
# in waiting_for, passed to end
ui-feature-extrude-click-a-vertex-or-a-sketch-2 = Select a vertex or a sketch point to set the height where Direction 2 ends
# in waiting_for, passed to end
ui-feature-extrude-click-the-body-direction-2-ends = Select the body for Direction 2 to end at
# in waiting_for, passed to end
ui-feature-extrude-click-the-face-direction-2-is = Select the face to offset Direction 2 from
# in waiting_for, passed to end
ui-feature-extrude-click-a-face-a-plane-or-2 = Select a face, a plane or a surface for Direction 2 to end at
# in hint
ui-feature-extrude-click-the-vertex-or-point-it = select the vertex or point to end level with
# in hint
ui-feature-extrude-click-the-face-direction-2-ends = select the face for Direction 2 to end at
# in hint
ui-feature-extrude-click-the-face-it-ends-at = select the face to end at
# in hint
ui-feature-extrude-click-the-body-direction-2-ends-2 = select the body for Direction 2 to end at
# in hint
ui-feature-extrude-click-the-body-it-ends-at-2 = select the body to end at
# in hint, passed to Some. $profile: regions or profile, the message's choice
ui-feature-extrude-result-name-what-or-tab-to = { $result_name }: { $what }, or press Tab to go to the { $profile ->
    [regions] regions
   *[profile] profile
}
