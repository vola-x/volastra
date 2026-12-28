### Text of crates/cad-ui/src/pdm_merge.rs, pdm_merge_start.rs, pdm_merge_rows.rs and
### pdm_merge_view.rs: one branch of a part merged into another.

## Why a merge cannot start or go on: a greyed button's tooltip, or a toast

ui-pdm-merge-only-parts-can-be-merged = Only parts, assemblies and drawings in { -pdm } can be merged
ui-pdm-merge-finish-or-cancel-the-merge = Finish or cancel the merge first
ui-pdm-merge-commit-your-changes-first = Commit your changes first
ui-pdm-merge-there-is-no-such-branch = That branch does not exist
ui-pdm-merge-the-other-branches-have-nothing-new = The other branches do not have any changes that this one does not already have
ui-pdm-merge-it-has-nothing-new = That branch does not have any changes that the other does not already have
# $name: who holds the branch's lock
ui-pdm-merge-locked-by-name = { $name } has it locked
# $device: another of the user's own computers
ui-pdm-merge-you-have-it-locked-on-device = You have it locked on { $device }
ui-pdm-merge-they-have-no-version-in-common = The two branches do not have a version in common
ui-pdm-merge-the-branch-did-not-open = The branch could not be opened
ui-pdm-merge-nothing-is-being-merged = Nothing is being merged
ui-pdm-merge-that-is-no-conflict = That is not a conflict
ui-pdm-merge-it-cannot-be-both = Select one of the two branches
ui-pdm-merge-still-building = Still building
ui-pdm-merge-undo-what-you-changed-since = Undo your changes since the merge first
# a toast's title, why under it
ui-pdm-merge-the-branches-were-not-merged = The branches were not merged

## What a merge leaves out: the user's own changes on the branch merged, not committed

# in the Merge… list, under the branches. $name: the branch
ui-pdm-merge-name-has-uncommitted-changes = { $name } has uncommitted changes. They will not be merged.
# over the merged branch's column, after its version
ui-pdm-merge-your-uncommitted-changes = Your uncommitted changes are not included

## Under Other changes: what the merged branch changed and the merge does not bring

ui-pdm-merge-display-states = Display states
ui-pdm-merge-groups = Groups
ui-pdm-merge-folders = Folders
ui-pdm-merge-saved-sections = Saved sections
ui-pdm-merge-reference-images = Reference images
# in the merged column, at the end of such a line
ui-pdm-merge-not-merged = Not merged
# its tooltip. $name: the branch merged into
ui-pdm-merge-name-keeps-its-own = This was not changed in { $name }. To change it, edit the part after you finish the merge.
ui-pdm-merge-name-keeps-its-own-assembly = This was not changed in { $name }. To change it, edit the assembly after you finish the merge.

## The bar over the columns while a merge runs

# $from: the branch merged, $into: the branch it goes into
ui-pdm-merge-merge-from-into = Merge { $from } into { $into }
# the button after it, its tooltip; the second where sides have been selected
ui-pdm-merge-merge-the-other-way-round = Merge in the other direction
ui-pdm-merge-merge-the-other-way-round-clears = Merge in the other direction. This clears your choices.
# in the middle of the bar
ui-pdm-merge-count-conflicts-left =
    { $count ->
        [one] 1 conflict left
       *[other] { $count } conflicts left
    }
ui-pdm-merge-previous-conflict = Previous conflict
ui-pdm-merge-next-conflict = Next conflict
ui-pdm-merge-every-conflict-is-resolved = Every conflict is resolved
ui-pdm-merge-there-are-no-conflicts = There are no conflicts
# $label: the one feature that does not build
ui-pdm-merge-label-does-not-build = { $label } could not be built
# $label: the one mate that cannot be met, in an assembly
ui-pdm-merge-label-cannot-be-met = { $label } could not be solved
ui-pdm-merge-cancel = Cancel
ui-pdm-merge-finish-merge = Finish Merge
# its tooltip once all is settled, and with conflicts left ($into the branch merged into)
ui-pdm-merge-shows-the-merged-part = Shows the merged part, for you to check and commit
ui-pdm-merge-shows-the-merged-assembly = Shows the merged assembly, for you to check and commit
ui-pdm-merge-shows-the-merged-drawing = Shows the merged drawing, for you to check and commit
ui-pdm-merge-count-conflicts-stay-as-in = { $count ->
    [one] The unresolved conflict will stay as it is in { $into }
   *[other] The { $count } unresolved conflicts will stay as they are in { $into }
}

## The status bar while a merge runs

ui-pdm-merge-comparing-the-branches = Comparing the branches…
# where a branch's model would be, over the list: its file could not be read
ui-pdm-merge-this-model-could-not-be-shown = This model could not be shown
ui-pdm-merge-for-each-conflict-select = For each conflict, select the side to keep
ui-pdm-merge-select-finish-merge-to-check = Use Finish Merge to check the part and commit it
# the same, an assembly's
ui-pdm-merge-select-finish-to-check-the-assembly = Use Finish Merge to check the assembly and commit it
# the same, a drawing's
ui-pdm-merge-select-finish-to-check-the-drawing = Use Finish Merge to check the drawing and commit it
ui-pdm-merge-select-finish-to-fix-the-mates = Use Finish Merge to fix the mates
# the same, an algorithmic part's
ui-pdm-merge-select-finish-to-fix-the-script = Use Finish Merge to fix the script
ui-pdm-merge-select-finish-merge-to-fix = Use Finish Merge to fix the features that could not be built

## Over the list

# a switch: what is the same in both branches is left out
ui-pdm-merge-only-show-changes = Only show changes
# beside it: how much either branch changed, conflicts too, and which of them Next Change is at
ui-pdm-merge-count-changes =
    { $count ->
        [0] No changes
        [one] 1 change
       *[other] { $count } changes
    }
ui-pdm-merge-n-of-count-changes =
    { $count ->
        [one] { $n } of 1 change
       *[other] { $n } of { $count } changes
    }
# the buttons through them
ui-pdm-merge-previous-change = Previous change
ui-pdm-merge-next-change = Next Change

## A part's configurations, a tab each over the columns

ui-pdm-merge-there-is-no-such-configuration = That configuration does not exist
# tooltips on a tab; $branch the one that added the configuration
ui-pdm-merge-something-does-not-build = A feature in this version could not be built
ui-pdm-merge-added-in-branch = Added in { $branch }
# in place of a branch's model; $branch a branch, or a version as "v3", $name the configuration
ui-pdm-merge-branch-has-no-name = { $branch } does not have { $name }
# in the middle of the bar, where the configuration that shows is another; $name the configuration
ui-pdm-merge-something-does-not-build-in = A feature in { $name } could not be built
# the same two, of an assembly
ui-pdm-merge-a-mate-cannot-be-met = This has a mate that cannot be solved
ui-pdm-merge-a-mate-cannot-be-met-in = { $name } has a mate that cannot be solved
# tooltip on a feature struck through; $name the configuration
ui-pdm-merge-suppressed-in-name = Suppressed in { $name }
# over the values a configuration has of its own
ui-pdm-merge-in-name = In { $name }
# beside a value that several configurations have the same conflict about
ui-pdm-merge-in-count-configurations =
    { $count ->
        [one] In 1 configuration
       *[other] In { $count } configurations
    }
# a second line of a tooltip on a branch's side of it; $names the other configurations
ui-pdm-merge-also-in-names = Also in { $names }

## The three columns

# the middle one's name, and what it shows instead when asked
ui-pdm-merge-merged = Merged
ui-pdm-merge-before-both = Before both
ui-pdm-merge-show-before = Show Before
ui-pdm-merge-show-merged = Show Merged
ui-pdm-merge-building = Building…
ui-pdm-merge-v-number = v{ $number }
ui-pdm-merge-v-number-who = v{ $number } · { $who }
ui-pdm-merge-you = You
# lines of a script in a row that are the same in both, folded to one
ui-pdm-merge-count-unchanged-lines = { $count } unchanged lines
# over what is no feature: variables, configurations, bodies
ui-pdm-merge-other-changes = Other changes
# tooltip on a mate or a pattern in the merged column that is deleted because a
# component it is on is
ui-pdm-merge-deleted-with-its-component = Deleted because a component it uses was deleted
# a view the merged branch added on a sheet, or from a view, that the merge deletes
ui-pdm-merge-deleted-with-what-it-is-made-from = Deleted because the sheet or view it belongs to was deleted
# over an assembly's mates, under its components
ui-pdm-merge-mates = Mates
# tooltip on a branch's dot
ui-pdm-merge-taken-from-branch = Taken from { $branch }
# tooltip on a branch's side of a conflict
ui-pdm-merge-take-label-from-branch = Use { $label } from { $branch }
# the same where the branch deleted it
ui-pdm-merge-delete-label-as-branch-does = Delete { $label }, as in { $branch }
# the same on lines of a script
ui-pdm-merge-take-these-lines-from-branch = Take these lines from { $branch }
# the same where the branch deleted them
ui-pdm-merge-delete-these-lines-as-branch-does = Delete these lines, as in { $branch }
# in the merged column, where each branch changed another setting; its tooltip
ui-pdm-merge-use-both = Use Both
ui-pdm-merge-keeps-what-each-branch-changed = Keeps the changes from both branches
# the same on lines of a script: where both changed the same lines, one branch's then the other's
ui-pdm-merge-keeps-the-lines-of-both-branches = Keeps the lines of both branches

## An algorithmic part's script

# lines one branch put in, called by the line of the script before them
ui-pdm-merge-after-line-n = After line { $n }
# over the lines both branches changed, in the merged column until a side is selected; the lines under it are as they were before
ui-pdm-merge-not-resolved = Not resolved
ui-pdm-merge-the-lines-as-they-were = The lines before either branch changed them
# in the bar, and over the part once the merge is finished; $why is the script's own reason, where it is no line's
ui-pdm-merge-the-script-fails-at-line = The script failed at line { $line }
ui-pdm-merge-the-script-fails-why = The script fails: { $why }

## What a line says a branch did

ui-pdm-merge-new = New
ui-pdm-merge-changed = Changed
ui-pdm-merge-not-changed = Not changed
ui-pdm-merge-deleted = Deleted
ui-pdm-merge-moved = Moved
ui-pdm-merge-used-by-what-it-added = Used by a feature that this branch added
# the same, a sheet or a view of a drawing
ui-pdm-merge-used-by-a-view-it-added = Used by a view that this branch added
ui-pdm-merge-does-not-build = Could not be built
# a mate's, and what the other branch deleted that a mate or a pattern needs
ui-pdm-merge-cannot-be-met = Could not be solved
ui-pdm-merge-used-by-a-mate = Used by a mate or pattern
ui-pdm-merge-count-settings-changed =
    { $count ->
        [one] 1 setting changed
       *[other] { $count } settings changed
    }
# in the merged column, where one branch deleted what the other uses, and once the side that keeps it is selected
ui-pdm-merge-keep-or-delete = Keep or delete
ui-pdm-merge-kept = Kept
# a value before and after: "10 → 16 mm"
ui-pdm-merge-was-to-now = { $was } → { $now }
# what each branch has, neither selected yet: "60 or 86 mm"
ui-pdm-merge-one-or-other = { $one } or { $other }
# one branch deleted the feature: "12 mm or deleted"
ui-pdm-merge-one-or-deleted = { $one } or deleted
# the other branch changed it, more than one value can say: "Deleted or changed"
ui-pdm-merge-one-or-changed = { $one } or changed
# a line of a tooltip: a setting and its value
ui-pdm-merge-label-value = { $label }: { $value }

## What a line's settings are called, and their values

ui-pdm-merge-none = None
ui-pdm-merge-on = On
ui-pdm-merge-off = Off
ui-pdm-merge-name = Name
ui-pdm-merge-settings = Settings
ui-pdm-merge-suppressed = Suppressed
ui-pdm-merge-curves-and-relations = Curves and relations
ui-pdm-merge-curve-positions = Curve positions
ui-pdm-merge-sketch-plane = Sketch plane
ui-pdm-merge-radius = Radius
ui-pdm-merge-diameter = Diameter
ui-pdm-merge-angle = Angle
ui-pdm-merge-distance = Distance
ui-pdm-merge-material = Material
ui-pdm-merge-finish = Finish
ui-pdm-merge-mass = Mass
ui-pdm-merge-part-number = Part number
ui-pdm-merge-description = Description
ui-pdm-merge-role = Role
ui-pdm-merge-the-part = The part
ui-pdm-merge-timeline-order = Timeline order
ui-pdm-merge-default-configuration = Default configuration
ui-pdm-merge-property-template = Property template
ui-pdm-merge-bend-rule = Bend rule
ui-pdm-merge-sheet-limits = Sheet limits
ui-pdm-merge-part-setting = Part setting

## An assembly's: the settings of its components, mates and patterns

ui-pdm-merge-the-assembly = The assembly
ui-pdm-merge-assembly-setting = Assembly setting
ui-pdm-merge-part = Part
ui-pdm-merge-version = Version
# a component that follows its part's latest release, and what it is of a branch: "stiffer · v4"
ui-pdm-merge-latest-release = Latest release
ui-pdm-merge-name-and-version = { $name } · { $version }
ui-pdm-merge-body = Body
ui-pdm-merge-all-bodies = All
ui-pdm-merge-configuration = Configuration
# the configuration the part itself has as its default
ui-pdm-merge-the-parts-default = Default
ui-pdm-merge-fixed = Fixed
# A setting of a sub-assembly: the parts inside it move
ui-pdm-merge-flexible = Flexible
ui-pdm-merge-position = Position
ui-pdm-merge-mesh-quality = Mesh quality
ui-pdm-merge-normal = Normal
ui-pdm-merge-fast = Fast
ui-pdm-merge-mate-type = Type
ui-pdm-merge-first-selection = First selection
ui-pdm-merge-second-selection = Second selection
ui-pdm-merge-alignment = Alignment
ui-pdm-merge-aligned = Aligned
ui-pdm-merge-anti-aligned = Anti-Aligned
ui-pdm-merge-flip = Flip
ui-pdm-merge-align-axes = Align axes
# in field_word: the minimum and the maximum of a Distance or an Angle mate
ui-pdm-merge-limits = Limits
ui-pdm-merge-components = Components
ui-pdm-merge-direction = Direction
ui-pdm-merge-spacing = Spacing
ui-pdm-merge-instances = Instances
ui-pdm-merge-equal-spacing = Equal spacing
ui-pdm-merge-instances-to-skip = Instances to skip
# in field_word: a linear component pattern's second direction, what it is on, as Direction
ui-pdm-merge-direction-2 = Direction 2
# in field_word: beside it the value, "2 × 44 mm"
ui-pdm-merge-direction-2-instances-and-spacing = Direction 2 instances
# in field_word: whether the second direction goes the other way, as Flip
ui-pdm-merge-flip-direction-2 = Flip Direction 2
# in place of a component, the assembly's own planes, axes and origin
ui-pdm-merge-the-assemblys-own = This assembly

## Merge… in This Part and on the versions graph

ui-pdm-merge-merge-dots = Merge…
# the popover's title, $into the branch merged into; the branches to merge are listed under it
ui-pdm-merge-merge-into-name = Merge into { $into }
# in place of a branch's version, one merged already
ui-pdm-merge-merged-in-v-number = Merged in v{ $number }
# under the list, where the branch is not locked yet
ui-pdm-merge-name-will-be-locked-to-you = { $name } will be locked to you
# the graph's right-click, the other branches in its submenu
ui-pdm-merge-merge-name-into = Merge { $name } Into

## The strip over the part once a merge is finished, until it is committed

ui-pdm-merge-merged-name = Merged { $name }
ui-pdm-merge-check-the-part-then-commit = Check the part, then commit your changes
ui-pdm-merge-check-the-drawing-then-commit = Check the drawing, then commit your changes
ui-pdm-merge-check-the-assembly-then-commit = Check the assembly, then commit your changes
ui-pdm-merge-count-mates-cannot-be-met = { $count ->
    [one] 1 mate cannot be solved
   *[other] { $count } mates cannot be solved
}
ui-pdm-merge-count-features-do-not-build = { $count ->
    [one] 1 feature could not be built
   *[other] { $count } features could not be built
}
# conflicts left, which are as the branch merged into has them
ui-pdm-merge-count-conflicts-not-resolved =
    { $count ->
        [one] 1 conflict is not resolved
       *[other] { $count } conflicts are not resolved
    }
ui-pdm-merge-back-to-merge = Back to Merge

## The engine's work in hand, named

# $name: the branch merged
ui-pdm-merge-merging-name = Merging { $name }
ui-pdm-merge-merge = Merge

## A drawing's: what differs of its sheets, its views and itself

# rows of what is on no sheet
ui-pdm-merge-drawing-properties = Drawing properties
ui-pdm-merge-revisions = Revisions
# settings of a sheet
ui-pdm-merge-paper = Paper
ui-pdm-merge-scale = Scale
ui-pdm-merge-sheet-template = Sheet template
ui-pdm-merge-title-block = Title block
# settings of a view
ui-pdm-merge-sheet = Sheet
ui-pdm-merge-model = Model
ui-pdm-merge-cut-line = Cut line
ui-pdm-merge-detail-circle = Detail circle
ui-pdm-merge-rotation = Rotation
ui-pdm-merge-hidden-lines = Hidden lines
ui-pdm-merge-tangent-edges = Tangent edges
ui-pdm-merge-label = Label
ui-pdm-merge-components-shown = Components shown
ui-pdm-merge-styles = Styles
ui-pdm-merge-sketch = Sketch
ui-pdm-merge-display-state = Display state
ui-pdm-merge-exploded-view = Exploded view
ui-pdm-merge-hidden = Hidden
ui-pdm-merge-locked = Locked
# before how many: "Dimensions and notes added 3"
ui-pdm-merge-dimensions-and-notes-added = Dimensions and notes added
# a dimension or a note both branches had; $kind "Dimension", $text what it says: "Dimension 42"
ui-pdm-merge-kind-and-text = { $kind } { $text }
# settings of the drawing
ui-pdm-merge-standard = Standard
ui-pdm-merge-projection = Projection
ui-pdm-merge-units = Units
ui-pdm-merge-mass-units = Mass units
ui-pdm-merge-decimals = Decimals
ui-pdm-merge-decimals-of-angles = Decimals of angles
ui-pdm-merge-dimension-text = Dimension text
# what the drawing sets for a part it shows
ui-pdm-merge-properties = Properties
