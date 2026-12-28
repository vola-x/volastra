//! A line of small things, as many as fit, then one that stands for the
//! rest ("+3"): Recent's version pills. Each is measured as
//! the line is drawn, so a window made narrower never cuts one in half and
//! nothing is hidden without a mark that says so.

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Size, Style, Window, point, px, relative,
    size,
};

/// How many of `widths` fit `room`, `gap` apart: all of them, else those
/// that leave place for what stands for the rest, `more` wide. One at
/// least: it is made narrower.
pub fn fitting(widths: &[f32], gap: f32, more: f32, room: f32) -> usize {
    let line = |n: usize| widths[..n].iter().sum::<f32>() + gap * n.saturating_sub(1) as f32;
    let n = widths.len();
    // half a pixel: widths are rounded as they are laid out
    if line(n) <= room + 0.5 {
        return n;
    }
    (1..n)
        .rev()
        .find(|k| line(*k) + gap + more <= room + 0.5)
        .unwrap_or(1)
}

/// The line. `item(i, max)` builds the one at `i`, no wider than `max`;
/// `more(k)` what stands for those from `k` on.
pub struct FitRow {
    pub count: usize,
    pub height: f32,
    pub gap: f32,
    /// The widest one may be.
    pub widest: f32,
    pub item: Box<dyn Fn(usize, f32) -> AnyElement>,
    pub more: Box<dyn Fn(usize) -> AnyElement>,
}

impl IntoElement for FitRow {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// `el` laid out on its own, and how wide it is.
fn measured(mut el: AnyElement, window: &mut Window, cx: &mut App) -> (AnyElement, f32) {
    let space: Size<AvailableSpace> = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    let w = el.layout_as_root(space, window, cx).width;
    (el, f32::from(w))
}

impl Element for FitRow {
    type RequestLayoutState = ();
    /// What is drawn.
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            size: size(relative(1.).into(), px(self.height).into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        if self.count == 0 {
            return Vec::new();
        }
        let room = f32::from(bounds.size.width);
        let (mut items, widths): (Vec<AnyElement>, Vec<f32>) = (0..self.count)
            .map(|i| measured((self.item)(i, self.widest), window, cx))
            .unzip();
        // as wide as it gets: standing for all but the first
        let more = if self.count > 1 {
            measured((self.more)(1), window, cx).1
        } else {
            0.
        };
        let shown = fitting(&widths, self.gap, more, room);
        items.truncate(shown);
        let mut widths = widths[..shown].to_vec();
        // the first alone too wide: narrower, its text ending in …
        let left = if shown < self.count {
            room - self.gap - more
        } else {
            room
        };
        if shown == 1 && widths[0] > left {
            let (el, w) = measured((self.item)(0, left.max(0.)), window, cx);
            (items[0], widths[0]) = (el, w);
        }
        if shown < self.count {
            let (el, w) = measured((self.more)(shown), window, cx);
            items.push(el);
            widths.push(w);
        }
        let mut x = bounds.origin.x;
        for (el, w) in items.iter_mut().zip(widths) {
            el.prepaint_at(point(x, bounds.origin.y), window, cx);
            x += px(w + self.gap);
        }
        items
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        items: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for el in items {
            el.paint(window, cx);
        }
    }
}
