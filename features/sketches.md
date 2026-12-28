# Sketches

A sketch is a 2D drawing on a plane or a flat face. Most solid features start from one.

## Starting and finishing

- **New Sketch**, then select a plane or a flat face.
- Double-click a sketch in the Features panel to edit it. **Edit Sketch Plane** moves it to
  another plane.
- **Exit Sketch** keeps it. **Discard Sketch Changes** (⌘Esc) drops what you changed.

## Drawing

- **Lines and shapes**: Line, Corner Rectangle, Centre Rectangle, Straight Slot, Polygon
- **Round**: Circle, 3 Point Arc, Centrepoint Arc, Ellipse, Partial Ellipse
- **Curves**: Spline, Curve (Control Point), and Bridge, which joins two curves smoothly
- **Point** and **Text**

The pointer snaps to points, curves and the model behind the sketch. Type a number while
drawing to set a length, radius or angle.

**Toggle Construction** makes a curve a guide that features ignore.

## Relations and dimensions

Select curves or points, then choose a relation: Horizontal, Vertical, Coincident, Tangent,
Equal, Parallel, Perpendicular, Collinear, Concentric, Midpoint, Symmetric, Point on Entity,
Equal Curvature, Fix or Pierce.

**Automode Dimension** chooses the kind of dimension from what you select.
Double-click a dimension to change it.

A sketch changes colour when nothing in it can move any more, and when relations
contradict each other. **Solver Details** shows which ones, and can remove them.

## Changing what is drawn

- **Power Trim**: drag across the pieces to remove. There are also Extend, Split
  Entities, Sketch Fillet and Sketch Chamfer.
- **Offset Entities** and **Mirror Entities**.
- **Move, Copy, Rotate** and **Scale Entities**, and linear and circular patterns.

## Using the model

- **Project Geometry** copies model edges into the sketch and keeps them linked.
- **Intersection Curve** makes a curve where the sketch's plane cuts a body.
- **Pierce** holds a point where another curve passes through the plane.

## Checking

- **Check Sketch** finds gaps and overlaps that would stop a feature.
- **Find Intersections** marks where curves cross.
- **Curvature Comb** shows how smooth a curve is.

## Reusing a sketch

**Save as Sketch Entity Template…** keeps the selected curves, with their relations and
dimensions. **Insert Sketch Entity** puts them in another sketch.
