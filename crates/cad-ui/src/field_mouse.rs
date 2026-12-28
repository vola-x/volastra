//! Pressing and dragging in a field typed in place, the same in every one: a press puts the caret where it lands
//! (Shift extends the selection, a second press selects the word, a third
//! all of it), and dragging selects, past the field's edge too, so text is
//! chosen with the mouse and then typed over or erased, as in a web page's
//! text box.
//!
//! A click that opens a field puts its caret where it landed, nothing
//! selected (a user clicked after the 2 of `132`, pressed Backspace and
//! lost the whole value). A field opened from the keyboard (Tab, F2, a key
//! that starts a value) or by a double-click on what it names (a row, a
//! dimension in the view) still opens with all of it selected, to be typed
//! over, as a browser selects a box Tab goes to. Two ways a click opens
//! one:
//! - a field drawn with [`Mouse`] while nobody types in it opens at the
//!   press ([`Mouse::new`]'s `open`; [`ValueCaret::opens`]), so a drag
//!   from it selects at once;
//! - any other field opens on its owner's click, all of it selected; the
//!   press that click began is kept ([`Presses`]), and the field drawn
//!   open where it landed puts its caret there on the frame it first
//!   shows.
//!
//! A field gives [`Mouse`] the text as it draws it (dots for a password),
//! its font, how its `TextField` is reached in the state and how it opens;
//! [`Mouse::mark`] goes where the text starts, [`Mouse::on`] on its box.

use crate::app_state::AppState;
use crate::text_field::TextField;
use gpui::{
    Div, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    SharedString, Stateful, Styled, Window, px,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What the pointer did that a field opening or being dragged in needs, kept in the state since a field's view is made anew
/// each frame. The window tells it of every press, release and key
/// (`Shell`); a field drawn open reads it as it is drawn ([`Mouse::on`]).
#[derive(Debug, Default)]
pub struct Presses {
    /// A single click's press (window pixels) that no field has taken yet:
    /// the field its click opens is drawn open on a later frame, and puts
    /// its caret here if it is drawn under it. A key, the next press or
    /// [`PENDING_FOR`] after the release drops it.
    pending: Option<Pending>,
    /// Where a press in a field typed in began, while the button is held:
    /// the field drawn there follows the pointer wherever it goes.
    dragging: Option<[f32; 2]>,
    /// Tab opened a field: the pane it is in scrolls to show it as it is
    /// next drawn.
    show: bool,
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    at: [f32; 2],
    released: Option<Instant>,
}

/// How long after its release a click's press still places the caret of
/// a field it opened: the field shows a frame or two later, never more
/// than this even in a debug build; a field opened later is not this
/// click's.
const PENDING_FOR: Duration = Duration::from_millis(1500);

impl Presses {
    /// The left button pressed at (`x`, `y`), the `count`th press of a
    /// click (2 a double-click; 0 a press no field takes, a menu's row).
    pub fn press(&mut self, x: f32, y: f32, count: usize) {
        self.pending = (count == 1).then_some(Pending {
            at: [x, y],
            released: None,
        });
        self.dragging = None;
    }

    /// The left button let go: a drag in a field ends.
    pub fn release(&mut self) {
        if let Some(p) = self.pending.as_mut() {
            p.released = Some(Instant::now());
        }
        self.dragging = None;
    }

    /// A key pressed: a field it opens is the keyboard's, all of it
    /// selected.
    pub fn key(&mut self) {
        self.pending = None;
        self.show = false;
    }

    /// Tab went on to a field, which may be out of sight in a pane that
    /// scrolls: it comes into view (`controls::scroll_y`).
    pub fn show_opened(&mut self) {
        self.show = true;
    }

    /// The press not yet taken, if a field is still to take it.
    fn pending(&self) -> Option<[f32; 2]> {
        let p = self.pending?;
        p.released
            .is_none_or(|t| t.elapsed() < PENDING_FOR)
            .then_some(p.at)
    }
}

/// How a field's `TextField` is reached: `None` while it is not typed.
pub(crate) type Buf = Rc<dyn for<'a> Fn(&'a mut AppState) -> Option<&'a mut TextField>>;

/// A [`Buf`] from a closure (the type is spelled here so the closure's
/// borrow is the state's).
pub(crate) fn buf(
    f: impl for<'a> Fn(&'a mut AppState) -> Option<&'a mut TextField> + 'static,
) -> Buf {
    Rc::new(f)
}

/// The part's pane's field being typed (one at a time).
pub(crate) fn part_buf() -> Buf {
    buf(|s| {
        s.active_mut()
            .and_then(|d| d.pane.typing.as_mut())
            .map(|e| &mut e.buf)
    })
}

/// The part's pane's field `target`, while it is the one typed: a field
/// that opens on a press reaches only its own.
pub(crate) fn part_buf_for(target: crate::part_state::PartField) -> Buf {
    buf(move |s| {
        s.active_mut()
            .and_then(|d| d.pane.typing.as_mut())
            .filter(|e| e.target == target)
            .map(|e| &mut e.buf)
    })
}

/// The open drawing's field being typed (a rename in its outliner, a
/// style's name).
pub(crate) fn drawing_buf() -> Buf {
    buf(|s| {
        s.drawing_mut()
            .and_then(|d| d.editing.as_mut())
            .map(|e| &mut e.buf)
    })
}

/// The feature tool's field `index` while it is the one typed.
pub(crate) fn feature_buf(index: usize) -> Buf {
    buf(move |s| {
        s.active_mut()
            .and_then(|d| d.feature_tool.as_mut())
            .filter(|t| t.field == index)
            .and_then(|t| t.entry.as_mut())
            .map(|f| &mut f.edit)
    })
}

/// A component pattern's value `which`, while it is the one typed.
pub(crate) fn pattern_buf(which: crate::assembly_edit::PatternField) -> Buf {
    buf(move |s| {
        s.view_mut()?
            .pattern
            .as_mut()
            .filter(|t| t.typing == which)?
            .entry
            .as_mut()
            .map(|f| &mut f.edit)
    })
}

/// The Mate tool's value `which`, while it is the one typed.
pub(crate) fn mate_buf(which: crate::assembly_edit::MateField) -> Buf {
    buf(move |s| {
        s.view_mut()?
            .mate
            .as_mut()
            .filter(|t| t.typing == which)?
            .entry
            .as_mut()
            .map(|f| &mut f.edit)
    })
}

/// Move or Rotate Component's value being typed.
pub(crate) fn transform_buf() -> Buf {
    buf(|s| {
        s.view_mut()?
            .transform
            .as_mut()?
            .entry
            .as_mut()
            .map(|f| &mut f.edit)
    })
}

/// The Curves' Move, Rotate, Scale or Duplicate value `field`, while it is
/// the one typed.
pub(crate) fn curves_move_buf(field: crate::curves_move::Field) -> Buf {
    buf(move |s| {
        s.active_mut()?
            .curves_move
            .as_mut()
            .filter(|m| m.field == field)?
            .entry
            .as_mut()
            .map(|f| &mut f.edit)
    })
}

/// The Reference Image tool's value `field`, while it is the one typed.
pub(crate) fn ref_image_buf(field: crate::ref_images::Field) -> Buf {
    buf(move |s| {
        s.active_mut()?
            .ref_image_tool
            .as_mut()
            .filter(|t| t.field == field)?
            .entry
            .as_mut()
            .map(|f| &mut f.edit)
    })
}

/// Fit Curve's tolerance being typed.
pub(crate) fn curves_fit_buf() -> Buf {
    buf(|s| {
        s.active_mut()?
            .curves_fit
            .as_mut()?
            .entry
            .as_mut()
            .map(|f| &mut f.edit)
    })
}

/// The sketch tool's field `index` while it is the one typed (a part's
/// or a drawing's sketch), not a dimension's value.
pub(crate) fn sketch_field_buf(index: usize) -> Buf {
    buf(move |s| {
        let e = s.sketch_editor_mut()?;
        if e.dim_edit.is_some() {
            return None;
        }
        e.entry
            .as_mut()
            .filter(|en| en.field == index)
            .map(|en| &mut en.value.edit)
    })
}

/// The sketch's value being typed, a dimension's or a tool's (a part's
/// or a drawing's sketch).
pub(crate) fn sketch_buf() -> Buf {
    buf(|s| s.typing_editor_mut().and_then(|e| e.typed_text_mut()))
}

/// What a value field (a tool's, a mate's, a sketch's) needs for presses
/// in it to put the caret where they land and drags to select: the state, its text's `Buf`, and where it is drawn
/// (`AppState::value_box`), so a press there is not a click away; and
/// how a press opens it while nobody types in it ([`Self::opens`]).
#[derive(Clone)]
pub(crate) struct ValueCaret {
    pub state: Entity<AppState>,
    pub buf: Buf,
    open: Option<Rc<dyn Fn(&mut AppState)>>,
    /// Drawn in the view beside its handle, the same value as a panel's
    /// field (`AppState::value_view_box`).
    in_view: bool,
    /// Opens all selected whatever click opened it ([`Self::all_selected`]).
    all_selected: bool,
    /// The byte its caret is at, in a box the text may be longer than
    /// ([`Self::kept_in_sight`]).
    sight: Option<usize>,
}

impl ValueCaret {
    /// `buf` must reach this field's value alone, so that a press on it
    /// while another field is typed opens it.
    pub(crate) fn new(state: &Entity<AppState>, buf: Buf) -> Self {
        Self {
            state: state.clone(),
            buf,
            open: None,
            in_view: false,
            all_selected: false,
            sight: None,
        }
    }

    /// The box may be narrower than the text typed: the caret, at byte
    /// `caret` of it, stays in sight.
    pub(crate) fn kept_in_sight(mut self, caret: usize) -> Self {
        self.sight = Some(caret);
        self
    }

    /// The field opens with all of it selected even where a click opened
    /// it: a dimension just placed, whose field is drawn
    /// under the click that placed it, is typed from scratch, not where
    /// that click landed.
    pub(crate) fn all_selected(mut self, yes: bool) -> Self {
        self.all_selected = yes;
        self
    }

    /// The value drawn in the view as well as in its panel's field: it
    /// says where it is apart from the field (`AppState::value_view_box`).
    pub(crate) fn in_view(mut self) -> Self {
        self.in_view = true;
        self
    }

    /// A press on the field while nobody types in it runs `open` (the
    /// field's own command), and its caret goes where the press landed in
    /// what the field said; a drag from there selects.
    pub(crate) fn opens(mut self, open: impl Fn(&mut AppState) + 'static) -> Self {
        self.open = Some(Rc::new(open));
        self
    }

    /// Whether a press opens the field ([`Self::opens`]).
    pub(crate) fn opens_on_press(&self) -> bool {
        self.open.is_some()
    }

    /// `text`, the value as typed, in `box_` (its field's box, with an
    /// id): presses in it place the caret, drags select, and the box says
    /// where it is (`AppState::value_box`). `family` and `size` are the
    /// text's font.
    pub(crate) fn on(
        self,
        box_: Stateful<Div>,
        shown: &str,
        text: impl IntoElement,
        family: impl Into<SharedString>,
        size: f32,
    ) -> Stateful<Div> {
        let state = self.state.clone();
        let in_view = self.in_view;
        let probe = gpui::canvas(
            move |b, _, cx| {
                let s = state.read(cx);
                let cell = if in_view {
                    &s.value_view_box
                } else {
                    &s.value_box
                };
                cell.set(Some([
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height),
                ]))
            },
            |_, _, _, _| {},
        )
        // its edges on the box's: a box as wide as its text (a value in
        // the view) does not grow to a child of its full size
        .absolute()
        .inset_0();
        let sight = self.sight;
        let family = family.into();
        let mouse = self.mouse(shown, family.clone(), size);
        let line = mouse.wrap(text);
        let line = match sight {
            Some(caret) => crate::in_sight::InSight {
                line: line.into_any_element(),
                text: shown.to_owned(),
                caret,
                family,
                size,
            }
            .into_any_element(),
            None => line.into_any_element(),
        };
        mouse.on(box_.relative().child(probe).child(line))
    }

    /// The field while nobody types in it, saying `label` (`text`, drawn
    /// in `family` at `size`): a press opens it ([`Self::opens`]), its
    /// caret where the press landed in `label` while that reads as what it
    /// opens on, else at its end.
    pub(crate) fn on_closed(
        self,
        box_: Stateful<Div>,
        label: &str,
        text: impl IntoElement,
        family: impl Into<SharedString>,
        size: f32,
    ) -> Stateful<Div> {
        let mouse = self.mouse(label, family, size);
        let el = box_.relative().child(mouse.wrap(text));
        mouse.on(el)
    }

    fn mouse(self, shown: &str, family: impl Into<SharedString>, size: f32) -> Mouse {
        let open = self.open.clone();
        let mut mouse = Mouse::new(&self.state, shown, family, size, self.buf, move |s| {
            if let Some(open) = &open {
                open(s);
            }
        });
        mouse.takes_opening_click = !self.all_selected;
        mouse
    }
}

/// A field's press and drag.
pub(crate) struct Mouse {
    state: Entity<AppState>,
    origin: Rc<Cell<Option<Point<Pixels>>>>,
    shown: Rc<str>,
    family: SharedString,
    size: f32,
    buf: Buf,
    open: Rc<dyn Fn(&mut AppState)>,
    /// A click that opened the field elsewhere puts its caret where it
    /// landed ([`Presses`]); off, the field keeps what it opened with.
    takes_opening_click: bool,
}

impl Mouse {
    /// `shown`: the text as drawn now (while nobody types in the field,
    /// what it says); `family` and `size` its font; `open` starts typing
    /// in it when it is not.
    pub(crate) fn new(
        state: &Entity<AppState>,
        shown: &str,
        family: impl Into<SharedString>,
        size: f32,
        buf: Buf,
        open: impl Fn(&mut AppState) + 'static,
    ) -> Mouse {
        Mouse {
            state: state.clone(),
            origin: Rc::default(),
            shown: shown.into(),
            family: family.into(),
            size,
            buf,
            open: Rc::new(open),
            takes_opening_click: true,
        }
    }

    /// A mark of no size where the text starts: put it, absolute, in a
    /// relative box whose left edge is the text's (or just before the text
    /// in its row).
    pub(crate) fn mark(&self) -> impl IntoElement {
        let origin = self.origin.clone();
        gpui::canvas(move |b, _, _| origin.set(Some(b.origin)), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .w(px(0.))
            .h(px(0.))
    }

    /// `text` with the mark at its start, for a row whose padding or icon
    /// comes before the text.
    /// The text is drawn in the font it is measured in.
    pub(crate) fn wrap(&self, text: impl IntoElement) -> Div {
        gpui::div()
            .relative()
            .min_w_0()
            .flex()
            .items_center()
            .font_family(self.family.clone())
            .text_size(px(self.size))
            .child(self.mark())
            .child(text)
    }

    /// Gives the field's box its press and drag. The box becomes
    /// relative: one placed absolutely goes in a box of its own that is.
    pub(crate) fn on(self, el: Stateful<Div>) -> Stateful<Div> {
        let at = {
            let (origin, shown, family, size) = (
                self.origin.clone(),
                self.shown.clone(),
                self.family.clone(),
                self.size,
            );
            // characters from the start: a password's dots are as many as
            // its characters, though not as many bytes
            move |x: Pixels, window: &mut Window| -> usize {
                match origin.get() {
                    Some(o) => {
                        let b = crate::drawing_panels::nearest_byte(
                            window,
                            &shown,
                            &family,
                            size,
                            x - o.x,
                        );
                        shown[..b].chars().count()
                    }
                    None => usize::MAX,
                }
            }
        };
        // drawn open: a click that opened it puts its caret where it
        // landed, and a press in it held follows the pointer anywhere
        let painted = {
            let (state, buf, at) = (self.state.clone(), self.buf.clone(), at.clone());
            let takes_opening_click = self.takes_opening_click;
            let (shown_in, shown_buf) = (self.state.clone(), self.buf.clone());
            gpui::canvas(
                move |bounds, window, cx| {
                    let show = shown_in.update(cx, |s, _| {
                        s.field_presses.show
                            && shown_buf(s).is_some()
                            && std::mem::take(&mut s.field_presses.show)
                    });
                    if show {
                        window.request_autoscroll(bounds);
                    }
                },
                move |bounds, _, window, cx| {
                    let inside = |p: [f32; 2]| bounds.contains(&gpui::point(px(p[0]), px(p[1])));
                    let (open, pending, dragging) = state.update(cx, |s, _| {
                        let p = &s.field_presses;
                        let (pending, dragging) = (p.pending(), p.dragging);
                        (buf(s).is_some(), pending, dragging)
                    });
                    if !open {
                        return;
                    }
                    if let Some(p) = pending.filter(|p| inside(*p)) {
                        let n = at(px(p[0]), window);
                        let (state, buf) = (state.clone(), buf.clone());
                        cx.defer(move |cx| {
                            state.update(cx, |s, cx| {
                                s.field_presses.pending = None;
                                // the click was spent opening it: nothing
                                // else drawn there later takes it either
                                if !takes_opening_click {
                                    return;
                                }
                                if let Some(b) = buf(s) {
                                    let i = byte_of(&b.text, n);
                                    b.click(i, 1, false);
                                }
                                cx.notify();
                            })
                        });
                    }
                    if dragging.is_some_and(inside) {
                        let (state, buf, at) = (state.clone(), buf.clone(), at.clone());
                        window.on_mouse_event(
                            move |ev: &gpui::MouseMoveEvent, phase, window, cx| {
                                if phase != gpui::DispatchPhase::Capture
                                    || ev.pressed_button != Some(MouseButton::Left)
                                {
                                    return;
                                }
                                let n = at(ev.position.x, window);
                                state.update(cx, |s, cx| {
                                    if s.field_presses.dragging.is_none() {
                                        return;
                                    }
                                    if let Some(b) = buf(s) {
                                        let i = byte_of(&b.text, n);
                                        b.drag_to(i);
                                        cx.notify();
                                    }
                                })
                            },
                        );
                    }
                },
            )
            .absolute()
            .inset_0()
        };
        let (state, buf, open, shown) = (self.state, self.buf, self.open, self.shown);
        // relative, for `painted` to take its bounds: a field placed
        // absolutely is put in a box that is (a value in the view)
        el.relative()
            .child(painted)
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                cx.stop_propagation();
                let n = at(ev.position.x, window);
                let (count, shift) = (ev.click_count, ev.modifiers.shift);
                let from = [f32::from(ev.position.x), f32::from(ev.position.y)];
                state.update(cx, |s, cx| {
                    // this press is the field's own: nothing for a field
                    // drawn later to take
                    s.field_presses.pending = None;
                    let opened = buf(s).is_none();
                    if opened {
                        open(s);
                    }
                    if let Some(b) = buf(s) {
                        let (n, count, shift) = if opened {
                            (carry(&shown, &b.shown(), n), 1, false)
                        } else {
                            (n, count, shift)
                        };
                        let i = byte_of(&b.text, n);
                        b.click(i, count, shift);
                        s.field_presses.dragging = Some(from);
                    }
                    cx.notify();
                })
            })
    }
}

/// Where the caret goes in `text`, a field just opened, for a press `n`
/// characters into `label`, what it said before: the same place while
/// `label` reads as `text` up to there (`10 mm` opening on `10`, an
/// expression opening on itself without what it comes to), else its end
/// (a word in its place, `Through All`, or a press past what they share).
fn carry(label: &str, text: &str, n: usize) -> usize {
    let same = label
        .chars()
        .zip(text.chars())
        .take_while(|(a, b)| a == b)
        .count();
    if n <= same { n } else { text.chars().count() }
}

/// The byte where the `n`th character starts (the end past the last).
fn byte_of(text: &str, n: usize) -> usize {
    text.char_indices()
        .nth(n)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_count_lands_on_its_byte() {
        assert_eq!(byte_of("abc", 0), 0);
        assert_eq!(byte_of("abc", 2), 2);
        assert_eq!(byte_of("abc", 9), 3);
        // a password's dot is one character of three bytes; the password's
        // own characters are where the count says
        assert_eq!(byte_of("é1", 1), 2);
    }
}
