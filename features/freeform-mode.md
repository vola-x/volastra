# Freeform mode

Modelling with no history. Every tool changes the bodies directly and leaves no feature
behind, so there is nothing to rebuild and nothing to go back and edit.

## Switching

Open the ⋯ menu at the top of the Features panel.

- **Convert to Freeform…** merges every feature into the bodies as they are now. It lists
  what goes and what stays before you agree. Undo brings the features back.
- **Convert to Features** goes back to recording history, starting after the bodies you
  have.

A part with several configurations must be cut down to one first. A sheet metal body
becomes a plain solid.

## Curves

There are no sketches. The curve tools are always there at the left of the view, and you
draw straight into the model, as in a [3D sketch](3d-sketches.md). **Fit Curve**, **Join
Curves** and **Unjoin Curves** tidy curves up.

Extrude, Revolve, Sweep, Loft and the surface tools take these curves directly. While
extruding, X, Y and Z set the direction.

## Moving things

Select bodies, faces, edges, curves or points, then choose **Move**, **Rotate**, **Scale** or
**Duplicate** (⌘D).

- Move the pointer, or type a distance. X, Y and Z keep it to one direction, and ⇧ with one
  of them keeps it to a plane.
- **Orientation** changes which way the axes point, and **Pivot** the point it turns or
  scales about.
- **Freestyle**: click a point to move from and a point to move to.

When you move a face, the faces round it follow.

## Changing something you just made

While a body is still as a tool left it, right-click it to update it with that tool again.
Once another tool has changed the body, that is no longer offered.
