//! What stands at the top centre of a view: the banners of what it is in (a
//! document only looked at, a part edited in an assembly, Isolate, a section),
//! then what is under way there (New Sketch's prompt, a sketch's Snap bar).
//! One under another, in that order, in one place: each on its own knew
//! nothing of the rest and they covered one another.

use gpui::{AnyElement, InteractiveElement, IntoElement, ParentElement, Styled, div, px};

/// How far below the view's top the first stands.
const TOP: f32 = 12.;
/// The gap between two.
const GAP: f32 = 8.;
/// The least room beside the view's controls a banner is legible in: two
/// buttons and what they are about.
const LEAST: f32 = 440.;
/// How far down the controls at the view's top reach.
const CONTROLS: f32 = 48.;

/// [`stack`] in a view `width` wide: beside its controls at the left and right,
/// `clear` of them, or under them where that is too narrow (a script's view
/// beside its editor: the strip of a committed version lost its words and ran
/// out of its box).
pub fn stack_in(
    banners: Vec<AnyElement>,
    (left, right): (f32, f32),
    width: f32,
) -> Option<AnyElement> {
    if width - left.max(TOP) - right.max(TOP) >= crate::kit::dense_f(LEAST) {
        return stack(banners, (left, right));
    }
    stack_from(banners, (0., 0.), TOP + crate::kit::dense_f(CONTROLS))
}

/// `banners` one under another, each centred in what is left of the view clear
/// of its left and right edges by `clear` (the selection pane and the display
/// controls there): moved aside only where the view is too narrow for both.
/// None for none.
pub fn stack(banners: Vec<AnyElement>, clear: (f32, f32)) -> Option<AnyElement> {
    stack_from(banners, clear, TOP)
}

fn stack_from(banners: Vec<AnyElement>, (left, right): (f32, f32), top: f32) -> Option<AnyElement> {
    if banners.is_empty() {
        return None;
    }
    let row = |banner: AnyElement| {
        div()
            .flex()
            .w_full()
            .child(div().flex_1().flex_basis(px(0.)).min_w(px(left.max(TOP))))
            // a click on one is its own: it picked the face behind it too
            .child(div().min_w_0().occlude().child(banner))
            .child(div().flex_1().flex_basis(px(0.)).min_w(px(right.max(TOP))))
    };
    Some(
        div()
            .absolute()
            .top(px(top))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .children(banners.into_iter().map(row))
            .into_any_element(),
    )
}
