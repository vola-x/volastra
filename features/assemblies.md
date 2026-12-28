# Assemblies

Parts put together, in a file of their own. The assembly links to its parts, so a change to
a part shows in every assembly that uses it.

## Adding parts

- **Insert Components**: choose an open part or a file, then click where it goes. An
  assembly can go inside another.
- ⌘C and ⌘V, or ⌘D, add another copy of the selected components.
- **Linear** and **Circular Component Pattern** add rows and rings of copies.

The first component is fixed in place. **Fix** and **Float** change that.

## Placing them

**Mate** holds two components together. Select a face, edge, point, plane or axis on
each, and it suggests a mate:

Coincident, Parallel, Perpendicular, Tangent, Concentric, Lock, Distance or Angle.

**Alignment** turns one of them round, and **Flip dimension** takes a distance, or an
angle with limits, the other way.

**Limits**, on a Distance or an Angle, lets it move between a **Minimum** and a
**Maximum**. Leave one empty for no limit at that end. The view shows how far it can go
while you edit the mate or drag the component, and the component stops when it gets there.

Drag a component to move it as far as its mates allow. **Quick Move** and **Quick Rotate** move and turn it with the
pointer.
The tree marks each component as fixed (f), under-defined (-) or over-defined (+). If a
mate loses what it was attached to, use **Re-attach** on its row.

## Working with components

Right-click a component to hide or isolate it, open its part, suppress it, make it
transparent or set its mesh quality. **Show All Components** brings back what is hidden.

Set **Mesh Quality** to **Fast** for a part used many times over, to keep a large assembly
quick to move around.

## Sub-assemblies

**Make Sub-assembly** turns the selected components into an assembly of their own inside
this one. It lists what will change first. **Dissolve Sub-assembly** puts them back.

A sub-assembly is rigid at first: it moves as one piece, and the parts inside it stay where
its own file has them. Open it to move them.

**Make Flexible**, on its right-click menu, lets those parts move in this assembly too, as
far as the sub-assembly's own mates and limits allow. Drag one, or mate it to something
outside. Each use of a sub-assembly is made flexible by itself, so one box can have its lid
up while another of the same has it shut, and the sub-assembly's own file does not change. A
mark on the row in the Outliner shows which are flexible.

**Make Rigid** makes it one piece again, with its parts back where its own file has them.

Make Flexible is on the menu where something inside the sub-assembly can move. In a
sub-assembly that is itself inside another, the parts move only where both are flexible.

## Parts that live in the assembly

**New Part in Assembly** makes a part saved inside the assembly's own file. **Save to Its
Own File…** gives it a file, and **Make Virtual** takes a part back in.

An assembly also has [configurations](variables-and-configurations.md),
[display states](materials-and-display-states.md), [exploded views](exploded-views.md) and
[drawings](drawings.md).
