### Text of crates/cad-ui/src/app_show_me.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in outline_state, passed to NotBuilt
ui-app-show-me-an-outline-links-nothing = This text does not contain links
# in guide_show_target, passed to ok_or
ui-app-show-me-no-part-shows = There is no part open
# in guide_show_target, passed to ok_or
ui-app-show-me-this-step-has-nothing-to-show = There is nothing to show in the view for this step
# in guide_card, passed to unwrap_or
ui-app-show-me-the-agent = The agent
# in guide_card, passed to map_or_else
ui-app-show-me-show-me-how = Show Me How
# in guide_card, passed to asked
ui-app-show-me-who-is-making-a-new-plan = { $who } is making a new plan.
# in guide_card, passed to asked
ui-app-show-me-who-is-making-a-plan = { $who } is making a plan.
# in guide_card
ui-app-show-me-step-i-of-n = Step { $i } of { $n }
# in guide_card
ui-app-show-me-n-of-n-done = { $n } of { $n } done
# in guide_card, passed to map_or
ui-app-show-me-another-tool = another tool
# in guide_card
ui-app-show-me-open-is-open-this-step-needs = { $open } is open. This step needs { $wanted }.
# in guide_card
ui-app-show-me-press-cancel-to-cancel-open = Press { $cancel } to cancel { $open }.
# in guide_card, passed to Some
ui-app-show-me-tells-who-what-happened-in-the = Tells { $who } what happened, in the Terminal
# in guide_card
ui-app-show-me-what-was-deleted-and-the-plan = { $what } was deleted, and the plan needs it.
# in guide_card
ui-app-show-me-undo-the-delete-undo-or-ask = Undo the delete ({ $undo }), or ask for a new plan.
# in guide_card
ui-app-show-me-done-made-is-in-the-features = Done. { $made } is in the Features panel.
# in guide_card
ui-app-show-me-double-click-made-to-change-it = Double-click { $made } to change it.
# in guide_card, passed to phase
ui-app-show-me-click-plane-then-new-sketch = Click { $plane }, then New Sketch.
# in guide_card
ui-app-show-me-click-new-sketch-or-press-k = Click New Sketch, or press { $k }.
# in guide_card
ui-app-show-me-click-new-sketch = Click New Sketch.
# in guide_card
ui-app-show-me-type-words-height-mm-high-then = type { $words }, { $height } mm high, then click where the outline's text starts
# in guide_card
ui-app-show-me-click-the-outlines-points-in-the = click the outline's points in the order shown, then press ↵
# in guide_card
ui-app-show-me-click-the-outlines-points-in-the-2 = click the outline's points in the order shown
# in guide_card
ui-app-show-me-click-tool-then-then = Click { $tool }, then { $then }.
# in guide_card, passed to phase
ui-app-show-me-add-the-relations-and-dimensions-shown = Add the relations and dimensions shown until the sketch is fully defined ({ $n } { $n ->
    [one] degree
   *[other] degrees
} of freedom left), then click Exit Sketch.
# in guide_card, passed to phase
ui-app-show-me-click-exit-sketch-to-keep-the = Click Exit Sketch to finish the sketch.
# in guide_card
ui-app-show-me-click-exit-sketch-this-sketch-is = Click Exit Sketch, because this sketch is not on { $plane }
# in guide_card, passed to Some
ui-app-show-me-clicks-exit-sketch = Clicks Exit Sketch
# in guide_card, passed to Some
ui-app-show-me-draw-it-by-hand-while-a = Draw this yourself while a sketch is open
# in guide_does, passed to Some
ui-app-show-me-opens-the-panel-to-choose-the = Opens the panel to choose the image file
# in guide_does, passed to aim
ui-app-show-me-opens-id = Opens { $id }
# in guide_does, passed to aim
ui-app-show-me-runs-id = Runs { $id }
# in guide_does
ui-app-show-me-puts-what-in-the-box-label = Puts { $what } in the { $box_label } box
# in guide_does
ui-app-show-me-types-typed-in-label = Types { $typed } in { $label }
# in guide_does, passed to to
ui-app-show-me-turns-label-on = Turns { $label } on
# in guide_does, passed to to
ui-app-show-me-turns-label-off = Turns { $label } off
# in guide_does
ui-app-show-me-sets-label-to-label2 = Sets { $label } to { $label2 }
# in guide_does, passed to aim
ui-app-show-me-clicks-ok = Clicks OK
# in guide_does, passed to aim
ui-app-show-me-makes-the-sketch-on-on = Makes the sketch on { $on }
# in show_me_command, passed to Err
ui-app-show-me-there-is-no-step-before-this = This is the first step
# in show_me_command, passed to Err
ui-app-show-me-no-guide-is-showing = No guide is open
# in show_me_command, passed to Err
ui-app-show-me-there-is-no-step-to-go = This is the last step
# in guide_ask
ui-app-show-me-the-user-asked-for-a-new = The user asked for a new plan
# in guide_ask, passed to step
ui-app-show-me-why-at-step-n = { $why } (at step { $n })
# in guide_do_step, passed to ok_or
ui-app-show-me-this-step-cannot-be-done-for = This step cannot be done for you at the moment
# in guide_do_step, passed to Err
ui-app-show-me-this-step-does-not-say-what = This step has nothing to click
# in guide_do_step, passed to Err
ui-app-show-me-the-box-label-box-does-not = The { $box_label } box does not accept { $what }
# in guide_do_step, passed to ok_or
ui-app-show-me-open-the-tool-first = Open the tool first
# in guide_do_step, passed to ok_or
ui-app-show-me-that-value-is-not-in-the = That value is not in the panel at the moment
# in guide_do_step, passed to Err
ui-app-show-me-that-value-follows-a-variable-change = That value uses a variable. Change the variable instead.
# in guide_do_step, passed to Err
ui-app-show-me-this-step-is-done-by-doing = Do this step yourself. It cannot be done for you.
# in guide_target
ui-app-show-me-double-click-to-edit = Double-click to edit
# in guide_does
ui-app-show-me-called-s-element = { $called }'s { $element }
# Show Me How's card once the plan is done and made nothing to name
ui-app-show-me-done = Done.
