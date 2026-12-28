//! A line being typed that may be longer than its box: drawn from as far
//! along as keeps its caret in the box, its end otherwise. How far is worked
//! out from the text and the box each time it is drawn, so nothing has to
//! remember where it was scrolled to.

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, SharedString, Style, Window, point, px, relative, size,
};

/// Room for the caret itself at the left edge.
const CARET: f32 = 2.;

/// How far a line `wide` goes left in a box of `room` for the caret at
/// `caret` to be seen: all of it fits, else its end shows, else the caret is
/// at the left edge.
pub fn offset(wide: f32, room: f32, caret: f32) -> f32 {
    if wide <= room {
        return 0.;
    }
    (wide - room).min((caret - CARET).max(0.))
}

/// `line` in what room its parent leaves it, which it takes no more of than
/// it is long. `text` as drawn in it, in `family` at `size`; `caret` a byte
/// of it.
pub(crate) struct InSight {
    pub line: AnyElement,
    pub text: String,
    pub caret: usize,
    pub family: SharedString,
    pub size: f32,
}

impl IntoElement for InSight {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for InSight {
    type RequestLayoutState = ();
    type PrepaintState = ();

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
        let line = self.line.request_layout(window, cx);
        let style = Style {
            min_size: size(px(0.).into(), px(0.).into()),
            max_size: size(relative(1.).into(), gpui::Length::Auto),
            ..Default::default()
        };
        (window.request_layout(style, [line], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let wide = |upto: usize, window: &mut Window| {
            let w = crate::drawing_panels::text_width(
                window,
                &self.text[..upto],
                &self.family,
                self.size,
            );
            f32::from(w)
        };
        let all = wide(self.text.len(), window);
        let room = f32::from(bounds.size.width);
        let by = offset(all, room, wide(self.caret.min(self.text.len()), window));
        window.with_element_offset(point(px(-by), px(0.)), |window| {
            self.line.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.line.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::offset;

    #[test]
    fn a_long_line_keeps_its_caret_in_its_box() {
        // it fits: where it was
        assert_eq!(offset(80., 100., 0.), 0.);
        // the caret at its end, and near it: the end shows
        assert_eq!(offset(300., 100., 300.), 200.);
        assert_eq!(offset(300., 100., 250.), 200.);
        // further back: the caret at the left edge, and the start whole
        assert_eq!(offset(300., 100., 150.), 148.);
        assert_eq!(offset(300., 100., 0.), 0.);
    }
}
