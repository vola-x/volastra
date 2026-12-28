# Velar Fill

Makes one smooth surface that fills a gap, or that joins two rows of edges. Velarium is the
part of Volastra that works the surface out.

## Filling a gap

1. Start **Velar Fill** on the Surfaces tab.
2. Select the edges round the gap. ⌥-click selects a whole run at once.
3. Choose how the surface meets its neighbours: **Contact**, **Tangent** or **Curvature**.
   Set it for every edge, or for one edge in its row.
4. Press Enter.

## Joining two rows of edges

Select a row of edges on one side, then a row on the other. The result is a strip between
them, or a ring if both rows are closed, such as the fairing where a wing meets a body.
**Tension** on each side sets how soon the surface turns after it leaves the edge.

If three or more edges meet at a point, Volastra does not guess which belong together.
Click the link between two rows in the panel to make them one curve.

## Guides

Select curves or points in the **Guides** box to pull the surface through them. **Relax**
lets it pass near them instead, for a smoother shape. The outer edges are still met exactly.

## If an edge is not met

The panel says how each edge was met. If the surface could not meet one the way you asked,
the edge's row says so.

**Open Velarium Showcase**, in the command palette, opens a part with examples to try.
