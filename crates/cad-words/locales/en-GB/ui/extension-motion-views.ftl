### Text of crates/cad-ui/src/extension_motion_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in corner, passed to muted
ui-extension-motion-views-part-drawn-scale-larger = Part drawn { $scale }× larger
# in corner, passed to camera
ui-extension-motion-views-seen-from-the-right = Seen from the right
# in corner, passed to camera
ui-extension-motion-views-seen-from-behind = Seen from behind
# in corner, passed to camera
ui-extension-motion-views-seen-from-above = Seen from above
# in corner, passed to camera
ui-extension-motion-views-seen-from-the-side = Seen from the side
# in corner
ui-extension-motion-views-drag-the-what = Drag the { LOWER($what) }
# in corner, passed to else
ui-extension-motion-views-from-drag-the-what = { $from } · drag the { LOWER($what) }
# in corner, passed to muted
ui-extension-motion-views-exaggeration = Exaggeration
# in corner, passed to tip
ui-extension-motion-views-the-motion-as-it-is = The motion at its real size
# in corner, passed to tip
ui-extension-motion-views-the-motion-made-larger-so-it = The motion made larger so that you can see it. The values are not changed.
# in playback_bar, passed to view
ui-extension-motion-views-restart = Restart
# in playback_bar, passed to child
ui-extension-motion-views-unit-of-end = { $unit } of { $end }
# in scrubber_bar, passed to playing
ui-extension-motion-views-pause = Pause
# in scrubber_bar, passed to else
ui-extension-motion-views-play-through-the-what-s = Play through the { $what }s
# in playback_control, passed to labelled
ui-extension-motion-views-playback = Playback
# in playhead_control, passed to child
ui-extension-motion-views-not-ready-yet = Not ready yet
# in the readout: a value and the zone it is in ("12 m/s · climb"). $value: the value with its unit; $zone: the zone's name, as the extension gives it
ui-extension-motion-views-value-zone = { $value } · { LOWER_FIRST($zone) }
