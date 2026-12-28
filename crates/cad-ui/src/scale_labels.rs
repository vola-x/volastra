//! Where a scale's tick labels go (the ReportFlight
//! board's speed bar): along the bar, each centred on its tick and kept on
//! the bar, above it; a label that would run into the one before it goes
//! below instead, and when both rows are taken it goes in the row that
//! ends first, pushed right of the label there. So labels alternate above
//! and below only where they crowd. GPUI-free: the view
//! (`extension_views::scale`) draws what this places.

/// Above or below the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Above,
    Below,
}

/// A label's row and its left edge, px from the bar's left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub row: Row,
    pub left: f32,
}

/// Places labels `widths` px wide at ticks `at` px along a bar `width` px
/// wide, at least `gap` apart in a row; in the ticks' order whatever
/// order they come in (the result is in theirs).
pub fn place(at: &[f32], widths: &[f32], width: f32, gap: f32) -> Vec<Placed> {
    let mut order: Vec<usize> = (0..at.len().min(widths.len())).collect();
    order.sort_by(|&a, &b| at[a].total_cmp(&at[b]));
    let mut out = vec![
        Placed {
            row: Row::Above,
            left: 0.0,
        };
        order.len()
    ];
    // where each row's last label ends
    let mut ends = [f32::NEG_INFINITY; 2];
    for i in order {
        let w = widths[i];
        let room = (width - w).max(0.0);
        let want = (at[i] - 0.5 * w).clamp(0.0, room);
        let row = if want >= ends[0] + gap {
            0
        } else if want >= ends[1] + gap {
            1
        } else if ends[0] <= ends[1] {
            0
        } else {
            1
        };
        let left = want.max(ends[row] + gap).min(room);
        ends[row] = left + w;
        out[i] = Placed {
            row: if row == 0 { Row::Above } else { Row::Below },
            left,
        };
    }
    out
}

/// A label's width on screen, roughly: the panels' 11 px face averages
/// under 6 px a character; a little over, so neighbours keep apart.
pub fn label_width(text: &str) -> f32 {
    6.2 * text.chars().count() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Far apart, every label is above, centred on its tick.
    #[test]
    fn apart_they_sit_above_on_their_ticks() {
        let p = place(&[100.0, 300.0], &[40.0, 60.0], 500.0, 6.0);
        assert_eq!(
            p[0],
            Placed {
                row: Row::Above,
                left: 80.0
            }
        );
        assert_eq!(
            p[1],
            Placed {
                row: Row::Above,
                left: 270.0
            }
        );
    }

    /// The board's speeds: Stall 9, Slowest sink 10, Trim 12.1, Best
    /// glide 12.5 on 0 to 25 m/s, 500 px: stall above, slowest sink below,
    /// trim above, best glide below pushed right of slowest sink; none
    /// covers another in its row.
    #[test]
    fn crowded_they_alternate_above_and_below() {
        let labels = ["Stall 9", "Slowest sink 10", "Trim 12.1", "Best glide 12.5"];
        let speeds = [9.0, 10.0, 12.1, 12.5];
        let at: Vec<f32> = speeds.iter().map(|v| v / 25.0 * 500.0).collect();
        let w: Vec<f32> = labels.iter().map(|l| label_width(l)).collect();
        let p = place(&at, &w, 500.0, 6.0);
        let rows: Vec<Row> = p.iter().map(|q| q.row).collect();
        assert_eq!(rows, [Row::Above, Row::Below, Row::Above, Row::Below]);
        for row in [Row::Above, Row::Below] {
            let mut spans: Vec<(f32, f32)> = p
                .iter()
                .zip(&w)
                .filter(|(q, _)| q.row == row)
                .map(|(q, w)| (q.left, q.left + w))
                .collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert!(
                spans.windows(2).all(|s| s[1].0 >= s[0].1),
                "{row:?}: {spans:?}"
            );
        }
        assert!(p[3].left > at[3] - 0.5 * w[3], "best glide pushed right");
    }

    /// Labels stay on the bar at its ends.
    #[test]
    fn labels_stay_on_the_bar() {
        let p = place(&[2.0, 498.0], &[50.0, 50.0], 500.0, 6.0);
        assert_eq!(p[0].left, 0.0);
        assert_eq!(p[1].left, 450.0);
    }

    /// Whatever order the ticks come in, each label is its own tick's.
    #[test]
    fn any_order_in_the_ticks_order_out() {
        let p = place(&[300.0, 100.0], &[40.0, 40.0], 500.0, 6.0);
        assert_eq!(p[0].left, 280.0);
        assert_eq!(p[1].left, 80.0);
    }
}
