### Text of crates/cad-ui/src/settings.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-settings-every-key-is-its-default = Every key already has its default
# in load_from, passed to Unreadable
ui-settings-it-is-not-a-settings-file = this is not a settings file
# in keep_aside, passed to other
ui-settings-no-free-name-beside-it = no unused file name was found in the folder
ui-settings-all = All
ui-settings-part = Part
ui-settings-sketch = Sketch
ui-settings-drawing = Drawing
ui-settings-assembly = Assembly
ui-settings-extension = Extension
ui-settings-a-left-drag-selects-hold-a = A left drag is used to select. Hold a key with it, or use another button.
# in name, passed to self
ui-settings-look-and-feel = Look and feel
# in name, passed to self
ui-settings-standards = Standards
# in name, passed to self
ui-settings-storage = Storage
# in name, passed to self
ui-settings-iso = ISO
# in name, passed to self
ui-settings-ansi = ANSI
# in name, passed to self
ui-settings-as-1100 = AS 1100
# in sketch_number
ui-settings-the-line-width = The line width
# in sketch_number
ui-settings-the-point-size = The point size
# in sketch_number
ui-settings-the-pick-distance = The selection distance
# in quality_label
ui-settings-the-angle = The angle
# in quality_label
ui-settings-the-size-ratio = The size ratio
# in quality_label
ui-settings-the-deviation = The deviation
# in context_label, passed to context
ui-settings-everywhere = Everywhere
# in context_label, passed to context
ui-settings-freeform = Freeform
# in context_label, passed to context
ui-settings-feature-tool = Feature Tool
# in context_label, passed to context
ui-settings-mate = Mate
# in context_label, passed to context: the keys of a part its script makes
ui-settings-algorithmic-part = Algorithmic Part
# in context_label, passed to context: the keys of a material or finish selected
ui-settings-materials-and-finishes = Materials and Finishes
# in context_label
ui-settings-automode-dimension = Automode Dimension
# in context_label
ui-settings-section-view = Section View
# in context_label
ui-settings-projected-view = Projected View
# in context_label
ui-settings-model-view = Model View
# in context_label
ui-settings-note = Note
# in where_label
ui-settings-part-and-drawing = Part and Drawing
# in read_settings
ui-settings-some-settings-could-not-be-read = Some settings could not be read
# in read_settings
ui-settings-join-went-back-to-their-defaults = { $join } were reset to their defaults.
# in read_settings
ui-settings-settings-could-not-be-read = Settings could not be read
# in read_settings
ui-settings-volastra-started-with-its-defaults-recent = { -app } started with default settings, including recent files, keys, pane widths and the { -pdm } server ({ $why }).
# in read_settings, passed to aside
ui-settings-gone-the-file-as-it-was = { $gone }. The original file was saved as { $into_owned }.
# in read_settings
ui-settings-gone-it-could-not-be-kept = { $gone }. It could not be backed up ({ $e }), so your settings are not saved until you restart { -app }.
# in save_settings, passed to say_status
ui-settings-settings-could-not-be-saved-e = Settings could not be saved: { $e }
# in settings_command, passed to Err
ui-settings-orbit-pan-zoom-or-roll = The action must be orbit, pan, zoom or roll
# in settings_command, passed to Err
ui-settings-which-buttons = No buttons were given
# in settings_command, passed to Err
ui-settings-which-setting = No setting was given
# in settings_command, passed to Err
ui-settings-settings-set-needs-a-key = settings.set needs a key
# in settings_command, passed to Err
ui-settings-the-units-are-mm-cm-m = The units must be mm, cm, m, in or ft
# in settings_command, passed to Err
ui-settings-no-camera-controls-called-vs = There are no camera controls called { $vs }
# in settings_command, passed to Err
ui-settings-the-orbit-is-turntable-or-free = The orbit must be Turntable or Free
# in settings_command, passed to Err
ui-settings-the-orbit-turns-about-the-pointer = The orbit centre must be the pointer, automatic, the model or the view's centre
# in settings_command, passed to Err
ui-settings-the-zoom-step-is-a-percentage = The zoom step must be a percentage, such as 7
# in settings.set: a script gave a language there is not. $codes: the languages' codes, "en-GB, de, fr or it"
ui-settings-the-language-is-system-or = The language must be system, { $codes }
# in settings_command, passed to Err
ui-settings-the-log-level-is-error-warning = The log level must be Error, Warning, Info, Debug or Trace
# in settings_command, passed to Err
ui-settings-no-keys-called-vs = There are no keys called { $vs }
# in settings_command, passed to Err
ui-settings-no-setting-called-k = there is no setting called { $k }
# in settings_command, passed to Err
ui-settings-label-is-a-colour-like-3d7bff = { $label } must be a colour such as #3d7bff
# in settings_command, passed to Err
ui-settings-the-quality-is-low-medium-or = The quality must be low, medium or high
# in settings_command, passed to Err
ui-settings-k-is-a-number = { $k } must be a number
# in settings_command, passed to Err
ui-settings-label-is-a-number-of-pixels = { $label } must be a number of pixels, such as 2
# in settings_command, passed to Err
ui-settings-no-setting-called-other = there is no setting called { $other }
# in settings_command, passed to Err
ui-settings-no-such-step-in-get-started = Get Started does not have that step
# in show_log
ui-settings-volastra-has-no-folder-for-its = There is no folder for { -app }'s log
# in show_log, passed to say_status
ui-settings-nothing-has-been-logged-yet = Nothing has been logged yet
# in show_log, passed to say_status
ui-settings-the-log-is-in-shown = The log is in { $shown }
# in show_licences, passed to say_status
ui-settings-this-build-has-no-notices-make = This build does not include the licences. Create them with make notices (scripts/release/notices.py).
# in show_licences, passed to say_status
ui-settings-the-licences-are-in-path = The licences are in { $path }
# in extension_setting, passed to Err
ui-settings-no-setting-called-key = there is no setting called { $key }
# in extension_setting, passed to Err
ui-settings-no-extension-ext = There is no extension { $ext }
# in extension_setting, passed to Err
ui-settings-name-has-no-setting-id = { $name } does not have a setting { $id }
# in extension_setting, passed to Err
ui-settings-value-is-not-on-this-computer = { $value } is not on this computer
# in extension_setting
ui-settings-look-for-label-itself = look for { $label } itself
# in extension_setting, passed to else
ui-settings-use-this-label = use this { $label }
# in extension_setting, passed to busy
ui-settings-name-starts-again-to-what-once = { $name } will restart to { $what } when nothing is running in it
# in extension_setting, passed to else
ui-settings-name-starts-again-to-what = { $name } is restarting to { $what }
# in settings_suggestions, passed to new
ui-settings-dimension = Dimension
# in settings_suggestions, passed to number
ui-settings-the-measured-value = the measured value
# in settings_suggestions, passed to text
ui-settings-its-unit = its unit
# in settings_suggestions, passed to text
ui-settings-the-drawings-units = the drawing's units
# in settings_suggestions, passed to text
ui-settings-projection-angle = projection angle
# in settings_suggestions, passed to text
ui-settings-the-drawings-name = the drawing's name
# in Page::title: a Settings page's title where it is listed
ui-settings-general = General
# in Page::title
ui-settings-drawings = Drawings
# in Page::title
ui-settings-keymap = Keymap
# in Page::title
ui-settings-appearance = Appearance
# in Page::title
ui-settings-files = Files
# in Page::title
ui-settings-about = About
# in context_label
ui-settings-re-attach = Re-attach
