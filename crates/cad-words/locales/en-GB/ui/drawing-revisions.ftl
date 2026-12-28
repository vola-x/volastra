# A drawing's revisions: New Revision, the revision table, clouds and marks,
# and the steps their changes are named by in Undo
# (drawing_revisions.rs, drawing_revision_views.rs)

# The tool that types the next revision, its panel's title and its button
ui-drawing-revisions-new-revision = New Revision
# As New Revision, for a revision typed before opened again; its button's tooltip
ui-drawing-revisions-edit-revision = Edit Revision
# The tooltip of the × on a revision in the table's panel, and its step
ui-drawing-revisions-delete-revision = Delete Revision
# The tool's title: a cloud round what a revision changed
ui-drawing-revisions-revision-cloud = Revision Cloud
# The tool's title: a triangle with the revision's letter
ui-drawing-revisions-revision-mark = Revision Mark
ui-drawing-revisions-revision-table = Revision Table
# The step of Undo that chose which clouds the sheets show
ui-drawing-revisions-show-revisions = Show Revisions
# The step of Undo that gave a cloud another revision
ui-drawing-revisions-change-revision = Change Revision

# Why New Revision cannot be used on a drawing in Imbrex
ui-drawing-revisions-release-the-drawing-to-make-a-revision = Release the drawing to create a revision
ui-drawing-revisions-that-revision-is-gone = That revision no longer exists
# OK with no letter typed
ui-drawing-revisions-type-the-revision = Type the revision's letter or number
ui-drawing-revisions-there-is-a-revision-label = There is already a revision { $label }
ui-drawing-revisions-add-a-sheet-first = Add a sheet first
ui-drawing-revisions-this-sheet-has-a-revision-table = This sheet already has a revision table
# A script named something the revisions do not have
ui-drawing-revisions-nothing-of-the-revisions-by-that-name = That name does not exist in the revisions

# What to do in the view, in the tool's box
ui-drawing-revisions-drag-a-box-or-select = Drag a box around what changed, or click it
ui-drawing-revisions-draw-round-what-changed = Draw around what changed
ui-drawing-revisions-click-where-the-mark-goes = Click where the mark should go
# In the status bar while New Revision's panel is filled in
ui-drawing-revisions-type-what-changed = Type what changed
# Rows of New Revision's Marks, numbered. $n: 1, 2, …
ui-drawing-revisions-cloud-n = Cloud { $n }
ui-drawing-revisions-mark-n = Mark { $n }
# The heading of Revision Cloud's box, and what it holds once drawn
ui-drawing-revisions-around = Around
ui-drawing-revisions-an-outline = Outline

# The panels' labels
ui-drawing-revisions-revision = Revision
ui-drawing-revisions-revisions = Revisions
# Beside the letter of the next revision. $label: the one before it
ui-drawing-revisions-after-label = after { $label }
ui-drawing-revisions-what-changed = What changed
ui-drawing-revisions-date = Date
ui-drawing-revisions-approved = Approved
# In the empty Approved field: who approved it
ui-drawing-revisions-name = Name
ui-drawing-revisions-marks = Marks
ui-drawing-revisions-remove = Remove
# Buttons that draw on the sheet
ui-drawing-revisions-draw-cloud = Draw Cloud
ui-drawing-revisions-place-mark = Place Mark
ui-drawing-revisions-shape = Shape
ui-drawing-revisions-rectangle = Rectangle
ui-drawing-revisions-freehand = Freehand
# A switch: the cloud has a triangle with the revision's letter beside it
ui-drawing-revisions-mark = Mark
# Which clouds and marks the sheets show: a heading and its three choices
ui-drawing-revisions-show-on-the-sheet = Show on the sheet
ui-drawing-revisions-latest = Latest
ui-drawing-revisions-all = All
ui-drawing-revisions-no-clouds = None
# A revision in a menu. $description: what changed. $label: its letter
ui-drawing-revisions-label-description = { $label }, { $description }

# The table's panel. From Imbrex: its rows are the drawing's releases
ui-drawing-revisions-from-imbrex = From { -pdm }
ui-drawing-revisions-next-revision = Next revision
# Under the next revision's text
ui-drawing-revisions-filled-in-as-the-message = Copied into the message for this drawing when it is released.
ui-drawing-revisions-no-revisions-yet = No revisions yet
ui-drawing-revisions-released = Released
# How many rows the table lists: All, or the newest $n
ui-drawing-revisions-rows = Rows
ui-drawing-revisions-last-n = Last { $n }
# Switches: rows for Prototype releases; the row of the revision not released yet
ui-drawing-revisions-prototypes = Prototypes
ui-drawing-revisions-next-row = Next row
# After their keys (G, ⌫) at the panel's foot
ui-drawing-revisions-key-move = move
ui-drawing-revisions-key-delete = delete
