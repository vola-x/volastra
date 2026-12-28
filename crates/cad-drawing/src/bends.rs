//! A flat pattern's bends on a drawing: each bend's tag,
//! the note its line carries, and the bend table's rows and geometry. Pure.
//!
//! Each bend line is noted in full ("UP 90° R3") until a bend table
//! lists the view's bends; then each line carries its tag (A, B, ...) and the
//! table says the rest. Bends are tagged in the order the flat gives them, the
//! order they were made in.

use crate::bom::Table;
use crate::geom::P2;
use crate::text::font;
use cad_protocol::methods::drawing::FlatBendLine;

/// The table's columns, as a bend table is usually headed, with K.
pub const COLUMNS: [&str; 5] = ["TAG", "DIRECTION", "ANGLE", "INNER RADIUS", "K-FACTOR"];

/// The `i`th bend's tag: A to Z, then AA, AB, ...
pub fn tag(i: usize) -> String {
    let mut n = i;
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (n % 26) as u8);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// Which bend each line is of, counted from 0 in the flat's order: a bend a cut-out
/// runs across is several lines and still one bend, one letter and one row.
pub fn numbers(bends: &[FlatBendLine]) -> Vec<usize> {
    let mut seen: Vec<u64> = vec![];
    bends
        .iter()
        .map(|b| match seen.iter().position(|s| *s == b.bend) {
            Some(i) => i,
            None => {
                seen.push(b.bend);
                seen.len() - 1
            }
        })
        .collect()
}

/// Which way a bend folds, seen as the flat is drawn.
pub fn direction(b: &FlatBendLine) -> &'static str {
    if b.up { "UP" } else { "DOWN" }
}

/// A number as a note says it: to two places, nothing trailing.
fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// What a bend line says without a table: its direction, angle and inside
/// radius.
pub fn note(b: &FlatBendLine) -> String {
    format!("{} {}° R{}", direction(b), num(b.angle), num(b.radius))
}

/// The table's rows, one a bend, in the flat's order.
pub fn rows(bends: &[FlatBendLine]) -> Vec<[String; 5]> {
    let mut said = 0;
    bends
        .iter()
        .zip(numbers(bends))
        .filter(|(_, i)| {
            let first = *i == said;
            said += usize::from(first);
            first
        })
        .map(|(b, i)| {
            [
                tag(i),
                direction(b).to_owned(),
                format!("{}°", num(b.angle)),
                num(b.radius),
                num(b.k),
            ]
        })
        .collect()
}

/// Lays out `rows` under the header at text size `size` (the glyphs' em
/// size, mm), its top-left corner at `at`; every cell centred.
pub fn table(rows: &[[String; 5]], at: P2, size: f64) -> Table {
    let f = font();
    let cap = f.cap_height(size);
    let pad = cap * 0.8;
    let row_h = cap * 2.4;
    let mut widths = [0.0f64; 5];
    for (k, w) in widths.iter_mut().enumerate() {
        let widest = rows
            .iter()
            .map(|r| f.width(&r[k], size))
            .fold(f.width(COLUMNS[k], size), f64::max);
        *w = widest + 2.0 * pad;
    }
    let mut columns = vec![at[0]];
    let mut x = at[0];
    for w in widths {
        x += w;
        columns.push(x);
    }
    let n = rows.len() + 1;
    let rows_y: Vec<f64> = (0..=n).map(|i| at[1] + i as f64 * row_h).collect();
    let mut cells = Vec::new();
    for (r, texts) in std::iter::once(COLUMNS.map(str::to_owned))
        .chain(rows.iter().cloned())
        .enumerate()
    {
        for (k, text) in texts.into_iter().enumerate() {
            let w = f.width(&text, size);
            let x = (columns[k] + columns[k + 1] - w) / 2.0;
            let base = rows_y[r] + (row_h + cap) / 2.0;
            cells.push((r, k, text, [x, base]));
        }
    }
    let (left, right) = (columns[0], columns[5]);
    let (top, bottom) = (rows_y[0], rows_y[n]);
    let mut lines = Vec::new();
    for y in &rows_y {
        lines.push([[left, *y], [right, *y]]);
    }
    for x in &columns {
        lines.push([[*x, top], [*x, bottom]]);
    }
    Table {
        cells,
        lines,
        min: [left, top],
        max: [right, bottom],
        columns,
        rows: rows_y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bend(up: bool, angle: f64, radius: f64, k: f64) -> FlatBendLine {
        FlatBendLine {
            bend: 1,
            from: [0.0, 0.0],
            to: [0.0, 30.0],
            up,
            angle,
            radius,
            allowance: 5.0,
            deduction: None,
            k,
        }
    }

    #[test]
    fn tags_run_a_to_z_then_two_letters() {
        assert_eq!(tag(0), "A");
        assert_eq!(tag(25), "Z");
        assert_eq!(tag(26), "AA");
        assert_eq!(tag(27), "AB");
        assert_eq!(tag(26 + 26 * 26), "AAA");
    }

    #[test]
    fn a_note_and_a_row_say_the_bend_as_a_shop_reads_it() {
        let b = bend(true, 90.0, 1.5, 0.44);
        assert_eq!(note(&b), "UP 90° R1.5");
        assert_eq!(note(&bend(false, 45.25, 3.0, 0.4)), "DOWN 45.25° R3");
        assert_eq!(
            rows(&[b])[0],
            ["A", "UP", "90°", "1.5", "0.44"].map(String::from)
        );
    }

    #[test]
    fn a_bend_a_cut_out_splits_is_one_row_and_one_letter() {
        let line = |id: u64| FlatBendLine {
            bend: id,
            ..bend(true, 90.0, 2.0, 0.42)
        };
        let lines = [line(7), line(3), line(3), line(9), line(3)];
        assert_eq!(numbers(&lines), [0, 1, 1, 2, 1]);
        let tags: Vec<String> = rows(&lines).into_iter().map(|r| r[0].clone()).collect();
        assert_eq!(tags, ["A", "B", "C"]);
    }

    #[test]
    fn the_table_hangs_from_its_top_left_corner_a_row_a_bend() {
        let second = FlatBendLine {
            bend: 2,
            ..bend(false, 90.0, 1.5, 0.44)
        };
        let r = rows(&[bend(true, 90.0, 1.5, 0.44), second]);
        let t = table(&r, [20.0, 30.0], 3.5);
        assert_eq!(t.min, [20.0, 30.0]);
        assert_eq!(t.rows.len(), 4, "the header, two bends, the bottom edge");
        assert_eq!(t.columns.len(), 6);
        assert_eq!(t.cells.len(), 15);
        assert!(
            t.cells
                .iter()
                .all(|(_, _, _, at)| at[0] > 20.0 && at[0] < t.max[0])
        );
    }
}
