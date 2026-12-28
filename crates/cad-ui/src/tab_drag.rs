//! A tab dragged, as Chrome drags one. No GPUI: the shell hands in where the pointer is and
//! where every window and strip is on the screen; what the drag does is
//! said back as [`Effect`]s, which the state runs as commands
//! (`window.move_tab`, `window.new_window`) and window requests.
//!
//! Pressed on a tab, nothing happens until the pointer has gone
//! [`SLOP`]: a press and release is the tab's click. Along its own strip
//! the tab follows the pointer and the others make room, the order
//! changing as its middle passes theirs. Pulled more than [`PULL_OUT`]
//! above or below the strip, it comes out: a window of its own appears
//! under the pointer and follows it (the window it was in follows instead
//! when the tab was all it had). Over any window's strip the window
//! carrying it fades and a mark shows where it would go; let go there, it
//! joins that strip and the window carrying it closes. Let go anywhere
//! else, its window stays where it is.

use crate::windows::{TabKey, WinId};

/// How far (px) the pointer goes before a press is a drag.
pub const SLOP: f32 = 4.0;

/// How far (px) above or below its strip the pointer pulls a tab out.
pub const PULL_OUT: f32 = 28.0;

/// How opaque a window carrying a tab is while it would drop into a
/// strip.
pub const FADED: f32 = 0.45;

/// A rectangle: left, top, width, height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }

    fn mid_x(&self) -> f32 {
        self.x + self.w / 2.0
    }

    fn offset(&self, by: (f32, f32)) -> Rect {
        Rect::new(self.x + by.0, self.y + by.1, self.w, self.h)
    }
}

/// A window's strip as last drawn, in the window's own pixels: where the
/// tabs may go, and each tab's slot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip {
    pub area: Rect,
    pub tabs: Vec<(TabKey, Rect)>,
}

/// Where every window is: its frame on the screen (top-left origin,
/// points) and its strip, front to back as the screen stacks them.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub windows: Vec<(WinId, Rect, Strip)>,
}

impl Layout {
    fn frame(&self, id: WinId) -> Option<Rect> {
        self.windows.iter().find(|w| w.0 == id).map(|w| w.1)
    }

    fn strip(&self, id: WinId) -> Option<&Strip> {
        self.windows.iter().find(|w| w.0 == id).map(|w| &w.2)
    }
}

/// Where a drag is.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Pressed, not moved [`SLOP`] yet.
    Pressed,
    /// Moving along its own strip.
    Along,
    /// Out of every strip, carried by `window` (one made for it, or the
    /// one it was alone in).
    Out { window: WinId },
    /// Over `window`'s strip, where it would go in at `index`; carried by
    /// `carrier` until let go.
    Over {
        window: WinId,
        index: usize,
        carrier: Option<WinId>,
    },
}

/// A tab being dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct TabDrag {
    pub tab: TabKey,
    /// The window it was pressed in, whose events the drag hears to its
    /// end.
    pub from: WinId,
    /// Where it was pressed, in `from`'s pixels.
    pub press: (f32, f32),
    /// The pointer's place in the tab where it was pressed.
    pub grab: (f32, f32),
    /// The pointer now, in `from`'s pixels.
    pub at: (f32, f32),
    pub phase: Phase,
}

/// What a step of a drag does.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// The tab into `window`'s strip at `index` (`window.move_tab`).
    Move {
        tab: TabKey,
        window: WinId,
        index: usize,
    },
    /// The tab out into a window of its own, its top left at `at` on the
    /// screen (`window.new_window`).
    Out {
        tab: TabKey,
        at: (f32, f32),
    },
    /// A window's top left to `at` on the screen.
    Carry {
        window: WinId,
        at: (f32, f32),
    },
    Fade {
        window: WinId,
        alpha: f32,
    },
    /// To the front.
    Raise(WinId),
}

impl TabDrag {
    pub fn new(tab: TabKey, from: WinId, press: (f32, f32), grab: (f32, f32)) -> Self {
        Self {
            tab,
            from,
            press,
            grab,
            at: press,
            phase: Phase::Pressed,
        }
    }

    /// Has gone past a click.
    pub fn dragging(&self) -> bool {
        self.phase != Phase::Pressed
    }

    /// How far (px) the tab is drawn from its slot along its strip while
    /// it moves along it: under the pointer where it was grabbed.
    pub fn along_offset(&self, slot: Rect) -> Option<f32> {
        (self.phase == Phase::Along).then_some(self.at.0 - self.grab.0 - slot.x)
    }

    /// Where a window carrying the tab goes for the pointer at `screen`:
    /// the tab's grab point under it, the tab as the first in the strip
    /// of a window laid out as `like`'s.
    fn carried_at(&self, screen: (f32, f32), first: Rect) -> (f32, f32) {
        (
            screen.0 - first.x - self.grab.0,
            screen.1 - first.y - self.grab.1,
        )
    }

    /// The pointer moved to `at` in `from`'s pixels, `screen` on the
    /// screen. `alone`: the tab is the only one in its window (not the
    /// primary), which then carries it rather than a new one.
    pub fn moved(
        &mut self,
        at: (f32, f32),
        screen: (f32, f32),
        layout: &Layout,
        alone: bool,
    ) -> Vec<Effect> {
        self.at = at;
        let mut out = vec![];
        let Some(own) = layout.strip(self.from) else {
            return out;
        };
        // the first tab's slot in a strip: where a carried window's one
        // tab sits
        let first = own
            .tabs
            .first()
            .map(|t| t.1)
            .unwrap_or(Rect::new(92.0, 7.0, 120.0, 28.0));
        match self.phase.clone() {
            Phase::Pressed => {
                let (dx, dy) = (at.0 - self.press.0, at.1 - self.press.1);
                if dx.hypot(dy) >= SLOP {
                    self.phase = Phase::Along;
                    return self.moved(at, screen, layout, alone);
                }
            }
            Phase::Along => {
                let band = own.area;
                let pulled = at.1 < band.y - PULL_OUT || at.1 > band.y + band.h + PULL_OUT;
                if pulled {
                    let carrier = if alone {
                        self.from
                    } else {
                        out.push(Effect::Out {
                            tab: self.tab,
                            at: self.carried_at(screen, first),
                        });
                        // its id is the state's to give: `Out` is
                        // followed by the window it made
                        WinId(u32::MAX)
                    };
                    self.phase = Phase::Out { window: carrier };
                    if alone {
                        out.push(Effect::Carry {
                            window: carrier,
                            at: self.carried_at(screen, first),
                        });
                    }
                    return out;
                }
                // along the strip: in before the first tab whose middle
                // it has not passed
                let mid = at.0 - self.grab.0
                    + own
                        .tabs
                        .iter()
                        .find(|t| t.0 == self.tab)
                        .map_or(60.0, |t| t.1.w / 2.0);
                let others: Vec<&(TabKey, Rect)> =
                    own.tabs.iter().filter(|t| t.0 != self.tab).collect();
                let index = others
                    .iter()
                    .position(|t| mid < t.1.mid_x())
                    .unwrap_or(others.len());
                let now = own.tabs.iter().position(|t| t.0 == self.tab);
                if now != Some(index) {
                    out.push(Effect::Move {
                        tab: self.tab,
                        window: self.from,
                        index,
                    });
                }
            }
            Phase::Out { window: carrier }
            | Phase::Over {
                carrier: Some(carrier),
                ..
            } => {
                let over = self.strip_under(screen, layout, carrier);
                let was_over = matches!(self.phase, Phase::Over { .. });
                match over {
                    Some((window, index)) => {
                        if !was_over {
                            out.push(Effect::Fade {
                                window: carrier,
                                alpha: FADED,
                            });
                        }
                        self.phase = Phase::Over {
                            window,
                            index,
                            carrier: Some(carrier),
                        };
                    }
                    None => {
                        if was_over {
                            out.push(Effect::Fade {
                                window: carrier,
                                alpha: 1.0,
                            });
                        }
                        self.phase = Phase::Out { window: carrier };
                    }
                }
                out.push(Effect::Carry {
                    window: carrier,
                    at: self.carried_at(screen, first),
                });
            }
            Phase::Over { carrier: None, .. } => {}
        }
        out
    }

    /// The window made to carry the tab (after [`Effect::Out`]).
    pub fn carried_by(&mut self, window: WinId) {
        if let Phase::Out { window: w } = &mut self.phase {
            *w = window;
        }
    }

    /// Which window's strip is under the pointer, and where in it the tab
    /// would go; never the carrier's own.
    fn strip_under(
        &self,
        screen: (f32, f32),
        layout: &Layout,
        carrier: WinId,
    ) -> Option<(WinId, usize)> {
        for (id, frame, strip) in &layout.windows {
            if *id == carrier || !frame.contains(screen) {
                continue;
            }
            // the strip's band, the whole width of the window, a little
            // taller than the strip so the drop is easy to hit
            let area = strip.area.offset((frame.x, frame.y));
            let band = Rect::new(frame.x, area.y - 8.0, frame.w, area.h + 16.0);
            if !band.contains(screen) {
                // the frontmost window under the pointer decides
                return None;
            }
            let mid = screen.0 - frame.x - self.grab.0 + 60.0;
            let others: Vec<&(TabKey, Rect)> =
                strip.tabs.iter().filter(|t| t.0 != self.tab).collect();
            let index = others
                .iter()
                .position(|t| mid < t.1.mid_x())
                .unwrap_or(others.len());
            return Some((*id, index));
        }
        None
    }

    /// Let go: what it does last.
    pub fn released(&self) -> Vec<Effect> {
        match &self.phase {
            Phase::Over { window, index, .. } => vec![
                Effect::Move {
                    tab: self.tab,
                    window: *window,
                    index: *index,
                },
                Effect::Raise(*window),
            ],
            Phase::Out { window } => vec![
                Effect::Fade {
                    window: *window,
                    alpha: 1.0,
                },
                Effect::Raise(*window),
            ],
            Phase::Pressed | Phase::Along => vec![],
        }
    }

    /// Where a window should draw the mark of a tab that would drop into
    /// its strip: before its `index`th tab (not counting the dragged one).
    pub fn drop_mark(&self, window: WinId) -> Option<usize> {
        match &self.phase {
            Phase::Over {
                window: w, index, ..
            } if *w == window => Some(*index),
            _ => None,
        }
    }

    /// The layout's frame of a window, for the shell.
    pub fn frame_of(layout: &Layout, id: WinId) -> Option<Rect> {
        layout.frame(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::ids::DocId;

    const A: TabKey = TabKey::Part(DocId(1));
    const B: TabKey = TabKey::Part(DocId(2));
    const C: TabKey = TabKey::Part(DocId(3));

    /// Two windows side by side, 1000 wide: the primary with A, B, C, the
    /// second (at x 1100) with one tab.
    fn layout() -> Layout {
        let strip = |tabs: &[TabKey]| Strip {
            area: Rect::new(92.0, 7.0, 600.0, 28.0),
            tabs: tabs
                .iter()
                .enumerate()
                .map(|(i, t)| (*t, Rect::new(92.0 + i as f32 * 130.0, 7.0, 120.0, 28.0)))
                .collect(),
        };
        Layout {
            windows: vec![
                (
                    WinId(0),
                    Rect::new(0.0, 0.0, 1000.0, 700.0),
                    strip(&[A, B, C]),
                ),
                (
                    WinId(1),
                    Rect::new(1100.0, 0.0, 800.0, 700.0),
                    strip(&[TabKey::Pdm]),
                ),
            ],
        }
    }

    fn screen(at: (f32, f32)) -> (f32, f32) {
        at // the primary sits at the screen's top left
    }

    #[test]
    fn a_press_without_moving_is_a_click() {
        let l = layout();
        let mut d = TabDrag::new(A, WinId(0), (100.0, 20.0), (8.0, 13.0));
        assert!(
            d.moved((102.0, 21.0), screen((102.0, 21.0)), &l, false)
                .is_empty()
        );
        assert!(!d.dragging());
        assert!(d.released().is_empty());
    }

    #[test]
    fn along_the_strip_it_goes_in_where_its_middle_passes() {
        let l = layout();
        let mut d = TabDrag::new(A, WinId(0), (100.0, 20.0), (8.0, 13.0));
        // its middle past B's (92 + 130 + 60 = 282): after B
        let at = (100.0 + 200.0, 20.0);
        let fx = d.moved(at, screen(at), &l, false);
        assert_eq!(
            fx,
            vec![Effect::Move {
                tab: A,
                window: WinId(0),
                index: 1
            }]
        );
        assert_eq!(d.phase, Phase::Along);
        // drawn under the pointer where it was grabbed
        assert_eq!(
            d.along_offset(Rect::new(92.0, 7.0, 120.0, 28.0)),
            Some(200.0)
        );
        assert!(d.released().is_empty(), "nothing more to do");
    }

    #[test]
    fn pulled_below_the_strip_it_comes_out_into_a_window_under_the_pointer() {
        let l = layout();
        let mut d = TabDrag::new(B, WinId(0), (230.0, 20.0), (8.0, 13.0));
        let at = (230.0, 20.0 + 28.0 + PULL_OUT + 20.0);
        d.moved((233.0, 22.0), screen((233.0, 22.0)), &l, false);
        let fx = d.moved(at, screen(at), &l, false);
        // its window's first tab (at 92, 7) under the pointer, grabbed at
        // (8, 13)
        assert_eq!(
            fx,
            vec![Effect::Out {
                tab: B,
                at: (230.0 - 92.0 - 8.0, at.1 - 7.0 - 13.0)
            }]
        );
        d.carried_by(WinId(2));
        // carried on, the new window follows
        let on = (400.0, 300.0);
        assert_eq!(
            d.moved(on, screen(on), &l, false),
            vec![Effect::Carry {
                window: WinId(2),
                at: (400.0 - 100.0, 300.0 - 20.0)
            }]
        );
        assert_eq!(
            d.released(),
            vec![
                Effect::Fade {
                    window: WinId(2),
                    alpha: 1.0
                },
                Effect::Raise(WinId(2))
            ]
        );
    }

    #[test]
    fn over_another_strip_it_fades_marks_and_drops_in() {
        let l = layout();
        let mut d = TabDrag::new(C, WinId(0), (360.0, 20.0), (8.0, 13.0));
        d.moved((360.0, 30.0), screen((360.0, 30.0)), &l, false);
        let below = (360.0, 200.0);
        d.moved(below, screen(below), &l, false);
        d.carried_by(WinId(2));
        // over the second window's strip, right of its one tab
        let over = (1100.0 + 92.0 + 200.0, 20.0);
        let fx = d.moved(over, screen(over), &l, false);
        assert_eq!(
            fx[0],
            Effect::Fade {
                window: WinId(2),
                alpha: FADED
            }
        );
        assert_eq!(d.drop_mark(WinId(1)), Some(1));
        assert_eq!(
            d.released()[0],
            Effect::Move {
                tab: C,
                window: WinId(1),
                index: 1
            }
        );
        // off it again: full again
        let off = (1500.0, 400.0);
        let fx = d.moved(off, screen(off), &l, false);
        assert_eq!(
            fx[0],
            Effect::Fade {
                window: WinId(2),
                alpha: 1.0
            }
        );
        assert_eq!(d.drop_mark(WinId(1)), None);
    }

    #[test]
    fn a_windows_only_tab_carries_its_window() {
        let l = layout();
        let mut d = TabDrag::new(TabKey::Pdm, WinId(1), (100.0, 20.0), (8.0, 13.0));
        d.moved((100.0, 25.0), (1200.0, 25.0), &l, true);
        let at = (100.0, 150.0);
        let fx = d.moved(at, (1200.0, 150.0), &l, true);
        assert_eq!(
            fx,
            vec![Effect::Carry {
                window: WinId(1),
                at: (1200.0 - 100.0, 150.0 - 20.0)
            }]
        );
        assert_eq!(d.phase, Phase::Out { window: WinId(1) });
    }
}
