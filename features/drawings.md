# Drawings

2D drawings of a part or an assembly. They follow the model: change it and the views,
dimensions and tables update.

## Starting one

**Make Drawing…** on a part or an assembly, or **New Drawing…** on the start page. Choose a
paper size and a [sheet template](sheet-templates.md).

## Views

| Tool | What it does |
|---|---|
| Model View | Places the model from any direction |
| Standard 3 View | Front, top and side, on an empty sheet |
| Projected View | A view folded out from another |
| Section View | Cuts a view along a line you draw |
| Detail View | Enlarges part of a view |
| Flat Pattern View | A [sheet metal](sheet-metal.md) part laid flat |

Drag a view to move it. Projected views stay lined up unless you choose **Break
Alignment**. **Hidden Lines** turns them on and off. The view's panel sets its scale, its turn on the sheet
and which configuration it shows.

## Dimensions and notes

- **Automode Dimension** chooses the kind of dimension from what you select. There are
  also Radius, Diameter, Angle and Aligned.
- **Note**. Click the model to give it a leader, or empty space for none.
- **Centre Mark**, **Centreline** and **Intersection Point**.
- **Geometric Tolerance**, **Datum Feature**, **Weld Symbol** and **Surface Finish**.

Notes and title blocks can show a property by its name in double braces, such as
`{{part_number}}`.

If the model changes so that a dimension has nothing to attach to, it is marked as lost.
**Re-attach** gives it something new.

You can sketch on a sheet or in a view with the ordinary [sketch](sketches.md) tools.

## Assemblies

- **Bill of Materials** lists the parts and how many there are.
- **Balloon** numbers a part to match the list. **Auto Balloon** numbers them all.
- Select a component's line and choose **Hidden Lines** to hide it in that view. **Show
  Hidden Components** draws hidden ones faintly, so that you can bring them back.
- **Exclude from Section** leaves a component whole in a section, such as a bolt.

## Revisions

**New Revision** adds a row to the **Revision Table**. **Revision Cloud** and **Revision
Mark** show what changed.

## Sheets and output

A drawing can have several sheets. ⌘↑ and ⌘↓ move between them. **Export Drawing…** (⌘E)
writes PDF, SVG or DXF. On a Mac, **Print…** (⌘P) prints the set, and **Print
Sheet…** the one showing.

**Drawing Properties…** sets the standard, projection angle, units and precision.
**Settings › Drawings** sets what new drawings start with.
