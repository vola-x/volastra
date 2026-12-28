### Text of crates/cad-ui/src/settings_view.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-settings-view-for-new-documents = For new documents
ui-settings-view-what-new-parts-assemblies-and-drawings = The units of new parts, assemblies and drawings. Mass follows the length: g with mm and cm, kg with m, lb with in and ft. To change one document, click the unit in the status bar. You can type any unit anywhere, such as 2in, 30cm or 1ft.
# in folder, passed to child
ui-settings-view-browse = Browse…
# in folder, passed to choose_folder
ui-settings-view-use-this-folder = Use this folder
# in render, passed to child
ui-settings-view-settings = Settings
# in scripting, passed to heading
ui-settings-view-scripting = Scripting
# in scripting
ui-settings-view-scripts-and-ai-agents-on-this = Lets scripts and AI agents on this computer change the parts and assemblies open in { -app }
# in scripting, passed to switch_setting
ui-settings-view-allow-scripts = Allow scripts
# in scripting, passed to switch_setting
ui-settings-view-programs-you-run-can-use-the = Lets programs you run use the command line. Other people and websites cannot use it.
# in language, the section's heading
ui-settings-view-language = Language
# in language, the row's label: what is shown in the language chosen beside it, the app's own text
ui-settings-view-interface = Interface
# in language, a choice beside English, Deutsch, Français and Italiano: the language of this computer
ui-settings-view-system = System
# in language, a tooltip
ui-settings-view-system-is-the-language-of-this-computer = System uses the language of this computer. Drawings and files are not translated.
# in units, passed to heading
ui-settings-view-units = Units
# in units, passed to noted_row
ui-settings-view-length = Length
# in camera_dropdown, passed to map_or
ui-settings-view-custom = Custom
# in gesture_chips, passed to child
ui-settings-view-drag-in-the-box-below = Drag in the box below…
# in gesture_chips, passed to view
ui-settings-view-change-this-one-the-others-stay = Changes this one only
# in gesture_chips, passed to empty
ui-settings-view-none = None
# in gesture_chips, passed to view
ui-settings-view-add-a-way = Add a way
# in gesture_box, passed to child. $verb: orbit, pan, zoom or roll, the message's choice
ui-settings-view-drag-here-as-you-would-to = Drag here as you would to { $verb ->
    [orbit] orbit
    [pan] pan
    [zoom] zoom
   *[roll] roll
}
# in gesture_box, passed to child
ui-settings-view-with-the-buttons-and-keys-you = Drag with the buttons and keys you want to use · Esc cancels
# in camera, passed to heading
ui-settings-view-camera = Camera
# in camera, passed to Some
ui-settings-view-how-the-mouse-turns-moves-and = How the mouse rotates, moves and zooms the view. Start from another program's controls, then change any of them.
# in camera, passed to row
ui-settings-view-controls-like = Controls like
# in camera, passed to row
ui-settings-view-another-programs-mouse-controls-its-wheels = Start from another program's mouse controls, including the wheel direction. Your trackpad settings are not changed.
# in camera
ui-settings-view-click-one-to-change-it-adds = Select one to change it, or use + to add one. Then drag in the box as you would to orbit.
# in camera
ui-settings-view-click-one-to-change-it-adds-2 = Select one to change it, or use + to add one. Then drag in the box as you would to pan.
# in camera
ui-settings-view-a-drag-up-or-right-zooms = Dragging up or right zooms in. The wheel always zooms too.
# in camera
ui-settings-view-turns-the-picture-about-the-line = Rolls the view around the direction you are looking in
# in camera
ui-settings-view-orbit = Orbit
# in camera
ui-settings-view-pan = Pan
# in camera, passed to row
ui-settings-view-orbit-style = Orbit style
# in camera, passed to row
ui-settings-view-turntable-keeps-the-model-upright-free = Turntable keeps the model upright. Free rotates it in any direction.
# in camera, passed to row
ui-settings-view-orbit-about = Orbit about
# in camera, passed to row
ui-settings-view-pointer-where-the-press-meets-the = The point the view rotates about. Pointer: the place you click on the model, or the centre of the view. Automatic: the centre of the model when all of it is visible, or the pointer. Model: the centre of what is visible. View Centre: the centre of the view.
# in camera, passed to switch_setting
ui-settings-view-zoom-about-the-pointer = Zoom about the pointer
# in camera, passed to switch_setting
ui-settings-view-the-wheel-a-pinch-and-a = The wheel, a pinch and a zoom drag all zoom at the pointer. When off, they zoom at the centre of the view.
# in camera, passed to switch_setting
ui-settings-view-invert-zoom-direction = Invert zoom direction
# in camera, passed to switch_setting
ui-settings-view-wheel-down-zooms-in = Wheel down zooms in
# in camera, passed to row
ui-settings-view-zoom-per-wheel-click = Zoom per wheel click (%)
# in camera, passed to row
ui-settings-view-how-far-one-click-of-a = How much one click of the mouse wheel zooms in parts and drawings ({ $zoom_step }–{ $zoom_step2 } %)
# in camera, passed to row
ui-settings-view-two-finger-scroll = Two-finger scroll
# in camera, passed to row
ui-settings-view-on-a-trackpad-two-fingers-orbit = On a trackpad, two fingers orbit or pan, and Shift with two fingers does the other. Pinch, or use ⌘ with two fingers, to zoom.
# in diagnostics, passed to child
ui-settings-view-log-file = Log file
# in diagnostics, passed to child
ui-settings-view-show-log = Show Log
# in diagnostics, passed to heading
ui-settings-view-diagnostics = Diagnostics
# in diagnostics
ui-settings-view-what-volastra-writes-down-for-finding = Records errors and crashes, to help find problems
# in diagnostics, passed to row
ui-settings-view-log-level = Log level
# in diagnostics, passed to row
ui-settings-view-how-much-goes-in-the-log = How much is written to the log. Error records only errors and crashes. Each level after it adds more, up to Trace.
# in drawings, passed to row
ui-settings-view-any-text-is-the-measured-value = Type any text. {"{"}{"{"}dim{"}"}{"}"} is the measured value and {"{"}{"{"}dim_unit{"}"}{"}"} is its unit.
# in drawings, passed to heading
ui-settings-view-defaults-for-new-drawings = Defaults for new drawings
# in drawings, passed to Some
ui-settings-view-copied-into-each-new-drawing-change = Copied into each new drawing. To change one drawing, use its Drawing Properties.
# in drawings, passed to row
ui-settings-view-standard = Standard
# in drawings, passed to row
ui-settings-view-line-types-text-and-dimension-style = Sets line types, text and dimension style
# in drawings, passed to row
ui-settings-view-projection = Projection
# in drawings, passed to row
ui-settings-view-which-side-projected-views-go = Sets which side projected views are placed on
# in drawings, passed to opt
ui-settings-view-first-angle = First angle
# in drawings, passed to opt
ui-settings-view-third-angle = Third angle
# in drawings, passed to row
ui-settings-view-precision = Precision
# in drawings, passed to row
ui-settings-view-decimals-shown = Decimals shown
# in drawings, passed to row
ui-settings-view-sheet = Sheet
# in drawings, passed to row
ui-settings-view-the-first-sheets-size = The first sheet's size
# in drawings, passed to row
ui-settings-view-first-views = First views
# in drawings, passed to row
ui-settings-view-placed-when-a-drawing-is-made = The views added when you make a drawing from a part
# in drawings, passed to opt
ui-settings-view-standard-3-view = Standard 3 View
# in drawings, passed to opt
ui-settings-view-by-hand = By hand
# in drawings, passed to heading
ui-settings-view-dimension-text = Dimension text
# in drawings, passed to Some
ui-settings-view-type-for-what-a-dimension-can = Type {"{"}{"{"} to see what a dimension can show: {"{"}{"{"}dim{"}"}{"}"} {"{"}{"{"}dim_unit{"}"}{"}"}, brackets, a prefix…
# in drawings, passed to template
ui-settings-view-linear = Linear
# in drawings, passed to template
ui-settings-view-radius = Radius
# in drawings, passed to template
ui-settings-view-diameter = Diameter
# in drawings, passed to template
ui-settings-view-angular = Angular
# in drawings, passed to heading
ui-settings-view-while-drawing = While drawing
# in drawings, passed to switch_setting
ui-settings-view-snap-views-into-alignment = Snap views into alignment
# in drawings, passed to switch_setting
ui-settings-view-alt-holds-it-off-while-dragging = Hold Alt while dragging to turn this off
# in drawings, passed to switch_setting
ui-settings-view-quick-views = Quick views
# in drawings, passed to switch_setting
ui-settings-view-lines-from-the-parts-mesh-at = Shows approximate lines straight away, until the exact ones are ready
# in drawings, passed to heading
ui-settings-view-quality = Quality
# in quality_rows
ui-settings-view-mesh-quality = Mesh quality
# in quality_rows
ui-settings-view-how-finely-parts-are-meshed-to = How finely parts are drawn. Finer looks smoother close up but is slower on a large part. Simple sets a level, and Advanced sets the numbers.
# in quality_rows
ui-settings-view-curve-quality = Curve quality
# in quality_rows
ui-settings-view-how-closely-drawn-curves-follow-the = How closely drawn curves follow the model, for splines and curves across surfaces. Finer is closer, but makes larger files that draw more slowly.
# in quality_rows, passed to mode
ui-settings-view-simple = Simple
# in quality_rows, passed to mode
ui-settings-view-advanced = Advanced
# in quality_rows
ui-settings-view-faster = Faster
# in quality_rows
ui-settings-view-finer = Finer
# in quality_rows
ui-settings-view-low-meshes-coarser-and-faster-high = Low is faster and draws less detail. High is slower and draws more. Medium is the standard setting. Large bodies are drawn with less detail at every level.
# in quality_rows, passed to else
ui-settings-view-low-draws-curves-coarser-and-faster = Low is faster and draws curves with less detail. High draws more. Medium is accurate to a hundredth of a millimetre, or less on a model several metres across.
# in quality_rows, passed to row
ui-settings-view-detail = Detail
# in quality_rows, passed to number
ui-settings-view-deviation-mm = Deviation (mm)
# in quality_rows, passed to number
ui-settings-view-how-far-a-facet-may-lie = The largest distance between a facet and the true surface. Smaller is smoother but slower.
# in quality_rows, passed to number
ui-settings-view-angle = Angle (°)
# in quality_rows, passed to number
ui-settings-view-how-far-a-facet-may-turn = The largest angle between neighbouring facets on a curved face. Smaller improves small fillets and holes.
# in quality_rows, passed to number
ui-settings-view-size-ratio = Size ratio
# in quality_rows, passed to number
ui-settings-view-a-big-body-is-meshed-coarser = Large bodies are drawn with less detail. The deviation can grow up to the body's size divided by this number. With 5000, a body 5 m across is drawn to within 1 mm. 0 uses the same deviation for every body.
# in quality_rows, passed to number
ui-settings-view-how-far-a-drawn-curve-may = The largest distance between a drawn curve and the true curve on the model (at 1:1)
# in quality_rows, passed to number
ui-settings-view-a-big-models-curves-are-drawn = Curves of large models are drawn with less detail. The deviation can grow up to the model's size divided by this number. 0 uses the same deviation for every model.
# in appearance, passed to heading
ui-settings-view-layout = Layout
# in appearance, passed to row
ui-settings-view-corner-radius = Corner radius
# in appearance, passed to row
ui-settings-view-square-square-corners-as-classic-cad = Square: square corners, as in classic CAD. Tight: small corners. Relaxed: separate rounded panels.
# in appearance, passed to opt
ui-settings-view-square = Square
# in appearance, passed to opt
ui-settings-view-tight = Tight
# in appearance, passed to opt
ui-settings-view-relaxed = Relaxed
# in appearance, passed to row
ui-settings-view-density = Density
# in appearance, passed to row
ui-settings-view-how-large-icons-are-and-how = The size of icons, the space around them and the gaps between panels. Text size does not change.
# in appearance, passed to opt
ui-settings-view-compact = Compact
# in appearance, passed to opt
ui-settings-view-regular = Regular
# in appearance, passed to opt
ui-settings-view-comfortable = Comfortable
# in appearance, passed to heading
ui-settings-view-icons = Icons
# in appearance, passed to switch_setting
ui-settings-view-coloured-icons = Coloured icons
# in appearance, passed to switch_setting
ui-settings-view-each-tools-icon-in-its-familys = Colours each tool's icon by type: sketches, solids, planes, surfaces and sheet metal. When off, icons are the same colour as text.
# in appearance, passed to row
ui-settings-view-icon-size = Icon size
# in appearance, passed to row
ui-settings-view-how-large-icons-are-in-their = The size of icons in buttons, rows and menus. Button size does not change.
# in appearance, passed to heading
ui-settings-view-3d-view = 3D view
# in appearance, passed to row
ui-settings-view-shadow-quality = Shadow quality
# in appearance, passed to row
ui-settings-view-how-sharp-shadows-are-with-shadows = How sharp shadows are, when Shadows is on. Lower is faster on a large part.
# in appearance, passed to row
ui-settings-view-ambient-occlusion-quality = Ambient occlusion quality
# in appearance, passed to row
ui-settings-view-how-fine-the-shading-in-corners = The quality of the shading in corners and creases, when Ambient Occlusion is on. Lower is faster.
# in appearance, passed to row
ui-settings-view-edge-colour = Edge colour
# in appearance, passed to row
ui-settings-view-the-models-edges-in-the-3d = The colour of the model's edges in the 3D view. Use the theme's colour, or always dark or light. Sketch colours are under Sketch, below.
# in appearance, passed to switch_setting
ui-settings-view-smooth-edges-when-still = Smooth edges when still
# in appearance, passed to switch_setting
ui-settings-view-once-the-view-stops-moving-its = Smooths the edges and silhouettes over a quarter of a second when the view stops moving
# in appearance, passed to heading
ui-settings-view-theme = Theme
# in sketch_look, passed to heading
ui-settings-view-sketch = Sketch
# in sketch_look, passed to row
ui-settings-view-line-width-px = Line width (px)
# in sketch_look, passed to row
ui-settings-view-how-thick-a-sketchs-curves-are = The thickness of sketch curves, both in the open sketch and in the model ({ $range })
# in sketch_look, passed to row
ui-settings-view-point-size-px = Point size (px)
# in sketch_look, passed to row
ui-settings-view-how-big-a-sketchs-ends-centres = The size of the end points, centres and points in a sketch ({ $range })
# in sketch_look, passed to row
ui-settings-view-point-pick-distance-px = Point selection distance (px)
# in sketch_look, passed to row
ui-settings-view-how-near-the-pointer-must-be = How near the pointer must be to select or snap to a point instead of a curve next to it. Curves are selected within { $sketch_edit } px ({ $range }).
# in sketch_colours, passed to switch_setting
ui-settings-view-custom-colours = Custom colours
# in sketch_colours, passed to switch_setting
ui-settings-view-sketches-in-colours-of-your-own = Uses your own sketch colours with every theme
# in sketch_colours, passed to open
ui-settings-view-close-the-colour-picker = Close the colour picker
# in sketch_colours, passed to else
ui-settings-view-pick-a-colour = Choose a colour
# in sketch_colours, passed to small_button
ui-settings-view-use-themes-colours = Use Theme's Colours
# in sketch_colours, passed to view
ui-settings-view-each-colour-as-the-theme-showing = Uses the colours of the current theme
# in files, passed to line
ui-settings-view-message-not-listed-until-mended = { $message }. It is not listed until this is fixed.
# in files, passed to child
ui-settings-view-none-yet = None yet.
# in files, passed to else
ui-settings-view-n-sheet-templates = { $n ->
    [one] { $n } sheet template
   *[other] { $n } sheet templates
}
# in files, passed to heading
ui-settings-view-files = Files
# in files, passed to place
ui-settings-view-materials = Materials
# in files, passed to place
ui-settings-view-the-materials-and-finishes-every-part = The materials and finishes that can be used in every part (library.json)
# in files, passed to place. $ext: sheet templates' extension, without its dot
ui-settings-view-your-ext-files-subfolders-are-groups = Your .{ $ext } files. Subfolders become groups. New Sheet Template… saves here.
# in files, passed to place
ui-settings-view-sheet-templates = Sheet templates
# in files
ui-settings-view-reading-the-folder = Reading the folder…
# in files, passed to else
ui-settings-view-found-count-read = Found: { $count }{ $read }
# in files
ui-settings-view-n-not-read = , { $n } could not be read
# in files, passed to small
ui-settings-view-read-again = Read Again
# in files, passed to small
ui-settings-view-show-in-finder = Show in { -files-app }
# in files, passed to heading
ui-settings-view-saving = Saving
# in files, passed to switch_setting
ui-settings-view-autosave = Autosave
# in files, passed to switch_setting
ui-settings-view-every-as-secs-minutes-unsaved-work = Saves a recovery copy of unsaved work every { $as_secs } minutes. Your own file is not changed.
# in files, passed to switch_setting
ui-settings-view-drawings-next-to-their-part = Save drawings next to their part
# in files, passed to switch_setting
ui-settings-view-a-new-drawings-save-as-starts = Save As for a new drawing starts in the folder of its part
# in extension_page, passed to Some
ui-settings-view-where-name-finds-the-programs-it = Where { $name } finds the programs it runs. Leave this empty to use their usual places. { $name } restarts to use a new one when nothing is running in it.
# in program
ui-settings-view-where-it-is-usually-installed = Default location
# in program, passed to view
ui-settings-view-look-where-it-is-usually-installed = Look in the usual place
# in program, passed to choose_files
ui-settings-view-use-this = Use This
# in about, passed to Some
ui-settings-view-version-cad-brand = Version { $cad_brand }
# in about, passed to line
ui-settings-view-engine = Engine
# in about, passed to line
ui-settings-view-drawings = Drawings
# in about, passed to mock_kernel
ui-settings-view-replayed-by-the-mock-kernel = Replayed by the test engine
# in about, passed to else
ui-settings-view-projected-by-kernel-label = Projected by { $kernel_label }
# in about, passed to line
ui-settings-view-settings-file = Settings file
ui-settings-view-freecad-ported = FreeCAD (ported)
ui-settings-view-lgpl-2-1-or-later = LGPL 2.1 or later
ui-settings-view-juergen-riegel-werner-mayer-yorik-van = © Juergen Riegel, Werner Mayer, Yorik van Havre and others
ui-settings-view-open-cascade-technology = Open CASCADE Technology
ui-settings-view-lgpl-2-1-with-exception = LGPL 2.1 with exception
ui-settings-view-open-cascade-sas = © Open CASCADE SAS
ui-settings-view-sketch-solver = Sketch solver
ui-settings-view-konstantinos-poulios-victor-titov-freecads = © Konstantinos Poulios, Victor Titov (FreeCAD's planegcs, its equations ported)
ui-settings-view-gpui-gpui-ce = GPUI (gpui-ce)
ui-settings-view-apache-2-0 = Apache 2.0
ui-settings-view-zed-industries-inc-and-the-gpui = © Zed Industries, Inc. and the gpui-ce contributors
ui-settings-view-ibm-plex = IBM Plex
ui-settings-view-sil-open-font-license-1-1 = SIL Open Font License 1.1
ui-settings-view-ibm-corp = © IBM Corp.
ui-settings-view-open-cascade-technology-is-a-set = Open CASCADE Technology is a set of shared libraries next to the engine. You can replace them with your own versions, and change { -app } to work with them. Their source is the Open CASCADE Technology release with { -app }'s patches (occt/patches in { -app }'s repository). The engine and the sketch solver are under the LGPL, the licence of the FreeCAD code they are based on. Their source is in { -app }'s repository.
# in licences, passed to heading
ui-settings-view-open-source-software = Open-source software
# in licences: the heading over { -app }'s own licence
ui-settings-view-licence = Licence
# in licences: under that heading, the copyright line
ui-settings-view-volastra-authors = © 2026 The { -app } authors
# in licences: under it, what the licence allows
ui-settings-view-volastra-is-open-source = { -app } is open source. You can use, change and share it under the GNU General Public License, version 3 or later. It comes with no warranty. Show Licences has the full text.
# in licences
ui-settings-view-what-volastra-is-built-on-each = The software { -app } is built with, and its licences
# in licences, passed to note
ui-settings-view-and-the-other-pieces-show-licences = …and the other software listed in Show Licences, with its licence texts.
# in licences, passed to child
ui-settings-view-show-licences = Show Licences
# in keymap, passed to child
ui-settings-view-search-commands = Search commands…
# in keymap, passed to child
ui-settings-view-press-a-key = Press a key…
# in keymap, passed to badge
ui-settings-view-change-this-key-the-others-stay = Changes this key only
# in keymap, passed to badge
ui-settings-view-add-a-key = Add a key
# in keymap, passed to child
ui-settings-view-reset = Reset
# in keymap, passed to view
ui-settings-view-reset-to-default-was = Reset to default ({ $was })
# in keymap
ui-settings-view-in-place-chord-stays-other-title = In { $place }, { $chord } still runs { $other_title }
# in keymap
ui-settings-view-bind-anyway = Bind Anyway
# in keymap
ui-settings-view-chord-is-other-title-place = { $chord } is { $other_title } ({ $place })
# in keymap
ui-settings-view-reassign = Reassign
# in keymap, passed to child
ui-settings-view-no-command-matches = No commands match.
# in keymap, passed to small_button
ui-settings-view-reset-all = Reset All…
# in keymap, passed to view
ui-settings-view-every-key-back-to-its-default = Sets every key back to its default
# in keymap
ui-settings-view-reset-every-key-to-its-default = Reset every key to its default?
# in keymap, passed to child
ui-settings-view-reset-all-2 = Reset All
# in keymap, passed to heading
ui-settings-view-keymap = Keymap
# in keymap, passed to Some
ui-settings-view-click-a-key-to-change-it = Select a key to change it. The same key can do different things in a part, a sketch, a drawing and an assembly. It only conflicts within one of them.
# in keymap, passed to child
ui-settings-view-shortcuts-as-in = Shortcuts like
# in keymap, passed to child
ui-settings-view-another-programs-keys-to-start-from = Start from { -app }'s own keys or another program's. Your changes are kept.
# in theme_choices: the theme that follows Omarchy's, by the name of the Linux system that sets it
ui-settings-view-omarchy = Omarchy
# in appearance: under Omarchy's, the theme it follows now; $now is its name
ui-settings-view-omarchys-theme-now-now = Omarchy's theme, now { $now }
