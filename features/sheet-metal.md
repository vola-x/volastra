# Sheet metal

Parts folded from flat sheet. The tools are on the **Sheet Metal** tab. A sheet metal part
can be shown folded or flat at any time.

## Making the part

1. **Base Flange**, from a sketch. A closed outline makes a plate. An open line bends at
   each corner. Set the thickness and bend radius here.
2. Add to it:

| Tool | What it does |
|---|---|
| Edge Flange | Folds a wall up from a straight edge. Corners between walls are cut to fit |
| Hem | Folds an edge back on itself: closed, open, teardrop or rolled |
| Tab | Adds flat material to a panel |
| Sketched Bend | Bends a panel along a line you draw |
| Jog | Two bends that step a panel up or down |

3. Cut it:

| Tool | What it does |
|---|---|
| Normal Cut | Cuts a shape as it will be on the flat sheet, even across a bend |
| Break Corner | Rounds, bevels or notches corners |
| Closed Corner | Closes the gap between two walls |
| Corner Relief | Cuts away material where two bends meet |
| Bend Notch | Marks each bend's ends with a notch, to line it up on the brake |

Ordinary cuts, holes, fillets and patterns work too.

## The flat

**Toggle Flat Pattern** lays the part flat. If it cannot be laid flat, the view says why.

**Bend Data** lists every bend and how much material it uses. Choose where the figures come
from: a material's table, a table of your own, or a value typed for one bend. Tables can be
kept in the [Library](library.md).

**Sheet Checks** warns about things a workshop may not be able to make, such as a hole too
near a bend. The limits are yours to change, and a warning never stops you.

## Sending it out

- **Export Part…** (⌘E), **Flat DXF**: the outline and the bend lines at full size, on
  separate layers.
- **Flat Pattern View** and **Bend Table** put the flat on a [drawing](drawings.md).
