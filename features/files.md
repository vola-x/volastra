# Files

## Volastra's files

| File | Holds |
|---|---|
| `.volapart` | a part |
| `.volaasm` | an assembly |
| `.voladraw` | a drawing |
| `.volascript` | an [algorithmic part](algorithmic-parts.md) |
| `.vola-template` | a [sheet template](sheet-templates.md) |
| `.volaset` | a sketch entity template |

New Part is ⌘N, Open… ⌘O, Save ⌘S and Save As… ⇧⌘S. If an assembly or drawing cannot find
a file it uses, it names the file and lets you locate it.

## Import

**Import…** on the Solids tab adds bodies to the open part. It reads:

- a STEP file
- another Volastra part, or a part from Imbrex, as it was last saved
- an algorithmic part, with the arguments you set

Bodies appear as they are read. Untick the ones you do not want. **Open…** on a STEP file
makes a new part from it.

**Update from File**, in the import's menu, reads the file again. Later features stay
attached where the geometry is still there, and anything lost is listed for you to select
again.

## Opening a FreeCAD part

**Open…** on a `.FCStd` file makes a new part from it, with its sketches and features to
edit like any other. Its bodies, sketch relations and dimensions come across, and its named
numbers become [variables](variables-and-configurations.md). The file itself is only read:
**Save** asks where to keep the part.

Each feature is rebuilt and checked against the shape in the file. One that is not supported,
or does not match, is imported as geometry only: the part has the right shape, but you cannot
edit that feature. A message says how many there are, and its **Details** list each one and
why. They show in the tree as imports, and an import's panel gives the reason too. If one
replaces a whole body, editing the features before it no longer changes the part.

Most features made with a FreeCAD add-on are imported as geometry only. Drawings and copies of
other files' parts are not imported.

## Opening a FreeCAD assembly

**Open…** on a `.FCStd` file that holds an assembly makes a new
[assembly](assemblies.md) from it. Each component is where the file has it, a sub-assembly is
a sub-assembly, and a part used several times is one part with several instances. The parts are
kept inside the new assembly, with their features to edit as above, so nothing is written to
disk until you save.

Parts that are in files of their own are read too, from beside the assembly or from the folder
it says. One that is not there shows in the tree as missing: open the part, save it, then use
**Locate…**, and it goes where the assembly had it. Where the assembly keeps a copy of the part's shape, that is imported
as geometry instead.

Fixed, Revolute, Cylindrical, Slider, Ball, Distance, Parallel, Perpendicular and Angle joints
become [mates](assemblies.md) with the same limits, and a grounded part is fixed. A joint is
imported only if its mates leave every part where it is, with the same freedom to move. Joints
that do not match where the parts are, and rack, screw, gear and belt joints are not imported:
the parts stay in place and a message lists the joints.

Assemblies made with a FreeCAD add-on open with every part in position, but without the add-on's
constraints. Scaled copies of a part and meshes are not imported.

## Export

**Export Part…** (⌘E) writes STEP, STL, 3MF, or a flat DXF of a
[sheet metal](sheet-metal.md) part. **Export Assembly…** writes STEP. Drawings export as
PDF, SVG and DXF.

## Recovering work

Unsaved work is copied away while you work, never over your file. If Volastra closes
unexpectedly, it offers to recover it the next time it starts. If only the modelling
engine stops, it restarts and opens your parts again.

**Show Log** shows the log file, for reporting a problem.
