### Text of crates/cad-sketch/src/tools/bridge.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in output, passed to Label
sketch-tools-bridge-u-along = { $u }% along
# in output: the hint in a 3D sketch before both ends are placed
sketch-tools-bridge-click-where-it-starts-and-where = Click the start and the end on edges, curves or faces · Tab changes how the end under the pointer meets · Hold ⌘ for no relations
# in output: the hint on a plane before both ends are placed
sketch-tools-bridge-click-where-it-starts-on-a-plane = Click the start and the end on curves · Tab changes how the end under the pointer meets · Hold ⌘ for no relations
# in output
sketch-tools-bridge-click-where-it-ends-tab-how = Click where it ends · Tab changes how it meets ({ $title }) · Esc starts again
# in output: the hint once both ends are placed
sketch-tools-bridge-drag-a-handle = Drag a diamond along its curve, or a dot to change the tension · Click a G to change how that end meets · Click the curled arrow to reverse it · ↵ or right-click to finish
# in output: the hint with the pointer on an end's G badge
sketch-tools-bridge-click-for-g-title = Click for { $g }, { $title }
# in handle
sketch-tools-bridge-click-an-edge-a-curve-or = Click an edge, a curve or a face for the bridge's end
# in handle, on a plane
sketch-tools-bridge-click-a-curve-for-the = Click a curve for the bridge's end
# in handle: a closed spline clicked
sketch-tools-bridge-click-an-open-curve = A closed spline cannot be bridged yet. Click an open curve.
# in handle
sketch-tools-bridge-bridge = Bridge
# in Meet's title (cad-sketch/src/bridge.rs), how an end meets: the badge's tooltip, the pane
sketch-tools-bridge-contact = Contact
sketch-tools-bridge-tangent = Tangent
sketch-tools-bridge-curvature = Curvature
sketch-tools-bridge-flow = Flow
# in pane: each end's heading
sketch-tools-bridge-start = Start
sketch-tools-bridge-end = End
# in pane: how an end meets, G0 to G3
sketch-tools-bridge-continuity = Continuity
# in values, passed to Field
sketch-tools-bridge-position = Position
sketch-tools-bridge-tension-g1 = Tension G1
sketch-tools-bridge-tension-g2 = Tension G2
sketch-tools-bridge-tension-g3 = Tension G3
# in pane, passed to PaneSwitch
sketch-tools-bridge-reverse-direction = Reverse direction
# in pane: an end's box waiting for its click, on a plane
sketch-tools-bridge-click-a-curve-where-it-starts = Click a curve where the bridge starts
sketch-tools-bridge-click-a-curve-where-it-ends = Click a curve where the bridge ends
# in pane: an end's box waiting for its click, in a 3D sketch
sketch-tools-bridge-click-where-it-starts-in-space = Click an edge, a curve or a face where the bridge starts
sketch-tools-bridge-click-where-it-ends-in-space = Click an edge, a curve or a face where the bridge ends
# in pane: an end's box when the end is on a face
sketch-tools-bridge-a-face-of-the-model = A face of the model
# in pane: why G3 is greyed for an end on a face
sketch-tools-bridge-place-this-end-on-an-edge = Place this end on an edge or a curve for Flow
# in pane: what a click in the view does, in the keys card
sketch-tools-bridge-place-the-start = Place the start
sketch-tools-bridge-place-the-end = Place the end
sketch-tools-bridge-shape-it = Drag a handle
# in pane: what Tab does in the keys card while no value is typed (how the end to be placed, else the nearest, meets)
sketch-tools-bridge-next-continuity = Next continuity
# in handle: the name of OK's step on an edit
sketch-tools-bridge-edit-bridge = Edit Bridge
# in kept: Edit Bridge on a curve that is not a bridge
sketch-tools-bridge-select-a-bridge-to-edit = Select a bridge to edit. A bridge is a control point curve with both ends on curves or edges.
# in kept: Edit Bridge on a bridge with an end on a face
sketch-tools-bridge-a-bridge-on-a-face = A bridge that ends on a face cannot be edited yet. Delete it and make it again.
# in kept: Edit Bridge on a bridge whose control points or degree were changed after it was made
sketch-tools-bridge-this-bridge-was-reshaped = This curve's control points or degree have changed since the bridge was made. Make it again with Bridge to change how its ends meet.
