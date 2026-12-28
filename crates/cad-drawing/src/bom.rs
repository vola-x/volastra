//! An assembly's bill of materials and its balloons' numbers: one row a part, counted from the
//! assembly's components, numbered in the order each part's first
//! component was inserted; the table's geometry for the layout. Pure.

use crate::geom::P2;
use crate::model::{BomCells, BomColumn, ComponentInfo};
use crate::text::font;
use cad_core::ids::ObjectName;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The columns every BOM has.
pub const COLUMNS: [&str; 4] = ["ITEM NO.", "PART NUMBER", "DESCRIPTION", "QTY."];

/// A BOM's headings: its four, with what it is asked to show besides
/// where it is read: the material after the description,
/// the mass of one after how many.
pub fn headings(extra: &BTreeSet<BomColumn>) -> Vec<&'static str> {
    let [item, number, description, qty] = COLUMNS;
    in_order(
        extra,
        [item, number, description, qty],
        "MATERIAL",
        "MASS EACH",
    )
}

fn in_order<T>(extra: &BTreeSet<BomColumn>, four: [T; 4], material: T, mass: T) -> Vec<T> {
    let [item, number, description, qty] = four;
    let mut out = vec![item, number, description];
    if extra.contains(&BomColumn::Material) {
        out.push(material);
    }
    out.push(qty);
    if extra.contains(&BomColumn::Mass) {
        out.push(mass);
    }
    out
}

/// One row of a BOM.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub item: u32,
    /// Under a part expanded into its bodies: its place
    /// among them, the item reading `2.1`.
    pub sub: Option<u32>,
    /// What its cells are typed under: its part (`ComponentInfo::item_key`),
    /// a body's row under its part `<part>/<n>`, never typed.
    pub part: String,
    pub part_number: String,
    pub description: String,
    pub qty: u32,
    pub material: String,
    pub mass: String,
    /// A part of several bodies that went in whole: how many, so the BOM can
    /// be expanded into them; 0 otherwise.
    pub bodies: usize,
}

impl Row {
    /// Its cells under [`headings`] with the same columns.
    pub fn cells(&self, extra: &BTreeSet<BomColumn>) -> Vec<String> {
        let four = [
            self.number(),
            self.part_number.clone(),
            self.description.clone(),
            self.qty.to_string(),
        ];
        in_order(extra, four, self.material.clone(), self.mass.clone())
    }

    /// Its item number, `2.1` for a body under its part.
    pub fn number(&self) -> String {
        match self.sub {
            Some(n) => format!("{}.{n}", self.item),
            None => self.item.to_string(),
        }
    }
}

/// Each component's item, as what its row's cells are typed under
/// (`Row::part`): its part, or its part's body. Bodies of one part that
/// share a number and description are one item, as they are listed under the
/// part where it went in whole: a pattern's screws, split off, are one row
/// of sixteen. So are a part used as its default and
/// used as that same configuration by name.
pub fn items(components: &[ComponentInfo]) -> Vec<String> {
    let mut numbered: HashMap<(&str, &[String; 2]), String> = HashMap::new();
    let mut configured: HashMap<(&str, &str), String> = HashMap::new();
    components
        .iter()
        .map(|c| {
            let own = c.item_key();
            match c.body_number().filter(|n| !n[0].is_empty()) {
                Some(n) => numbered.entry((&c.part, n)).or_insert(own).clone(),
                None if c.body.is_none() && !c.configuration.is_empty() => configured
                    .entry((&c.configured, &c.configuration))
                    .or_insert(own)
                    .clone(),
                None => own,
            }
        })
        .collect()
}

/// The rows of an assembly's BOM: one a part, or a part's body that went in
/// as a component of its own, its count the components,
/// its number its first component's place among them; under a part of
/// several bodies in `expanded`, a row for each number its bodies have, as
/// many as there are of it.
pub fn rows(
    components: &[ComponentInfo],
    cells: &BTreeMap<String, BomCells>,
    expanded: &std::collections::BTreeSet<String>,
) -> Vec<Row> {
    let mut out: Vec<(Row, &ComponentInfo)> = Vec::new();
    for (c, key) in components.iter().zip(items(components)) {
        if let Some((r, _)) = out.iter_mut().find(|(r, _)| r.part == key) {
            r.qty += 1;
            continue;
        }
        let typed = cells.get(&key);
        // typed in the table, else the body's or the part's own, else its name and nothing
        let own = |k: &str| c.properties.get(k).filter(|v| !v.is_empty()).cloned();
        let body = c.body_number();
        // a body component never takes its whole part's number: several of
        // them would share it (a part saved before bodies had numbers)
        let number = match &c.body {
            Some(_) => body
                .map(|b| b[0].clone())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| c.display.clone()),
            None => own("part_number").unwrap_or_else(|| c.label.clone()),
        };
        let description = match body {
            // (a body's name is its number until it is given one: once)
            Some(b) if b[1] == number => String::new(),
            Some(b) => b[1].clone(),
            // a part known by its number alone says its name, or the table
            // names nothing
            None => own("description").unwrap_or_else(|| {
                if number == c.label {
                    String::new()
                } else {
                    c.label.clone()
                }
            }),
        };
        out.push((
            Row {
                item: out.len() as u32 + 1,
                sub: None,
                part: key,
                part_number: typed.and_then(|t| t.part_number.clone()).unwrap_or(number),
                description: typed
                    .and_then(|t| t.description.clone())
                    .unwrap_or(description),
                qty: 1,
                material: c.material.clone(),
                mass: c.mass.clone(),
                bodies: if c.body.is_none() && c.bodies.len() > 1 {
                    c.bodies.len()
                } else {
                    0
                },
            },
            c,
        ));
    }
    // rows that read the same are configurations of one part with no number
    // of their own: each says which it is, but where its description is typed
    let mut alike: HashMap<[String; 2], usize> = HashMap::new();
    for (r, _) in &out {
        let says = [r.part_number.clone(), r.description.clone()];
        *alike.entry(says).or_default() += 1;
    }
    for (r, c) in &mut out {
        let typed = cells.get(&r.part).is_some_and(|t| t.description.is_some());
        let says = [r.part_number.clone(), r.description.clone()];
        if typed || c.configuration.is_empty() || alike[&says] < 2 {
            continue;
        }
        if !r.description.is_empty() {
            r.description.push_str(", ");
        }
        r.description.push_str(&c.configuration);
    }
    let mut all = Vec::with_capacity(out.len());
    for (r, c) in out {
        let under = (r.bodies > 0 && expanded.contains(&r.part)).then(|| {
            // one row a number, in the part's order, counted in the part and
            // times the part's count
            let mut subs: Vec<Row> = Vec::new();
            for (_, [number, description]) in &c.bodies {
                if let Some(s) = subs
                    .iter_mut()
                    .find(|s| &s.part_number == number && &s.description == description)
                {
                    s.qty += r.qty;
                    continue;
                }
                subs.push(Row {
                    item: r.item,
                    sub: Some(subs.len() as u32 + 1),
                    part: format!("{}/{}", r.part, subs.len() + 1),
                    part_number: number.clone(),
                    description: description.clone(),
                    qty: r.qty,
                    // (its part's row says the part's)
                    material: String::new(),
                    mass: String::new(),
                    bodies: 0,
                });
            }
            for s in &mut subs {
                if s.description == s.part_number {
                    s.description.clear();
                }
            }
            subs
        });
        all.push(r);
        all.extend(under.into_iter().flatten());
    }
    all
}

/// The item number a component has in the BOM (what a balloon on it
/// says): its part's, or its body's where it is one body; `None` for a
/// component the assembly no longer has.
pub fn item_of(components: &[ComponentInfo], component: &ObjectName) -> Option<u32> {
    let keys = items(components);
    let key = &keys[components.iter().position(|c| &c.name == component)?];
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for k in &keys {
        seen.insert(k);
        if k == key {
            return Some(seen.len() as u32);
        }
    }
    None
}

/// A BOM table laid out: its cells' text and where its lines go, in sheet
/// millimetres, hanging from its top-right corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Every cell: (row, column, text, baseline origin); row 0 the header.
    pub cells: Vec<(usize, usize, String, P2)>,
    /// The grid: horizontal and vertical segments.
    pub lines: Vec<[P2; 2]>,
    pub min: P2,
    pub max: P2,
    /// Each column's left edge, and the right edge last; of a table that
    /// goes on beside itself, its first stretch's.
    pub columns: Vec<f64>,
    /// Each row's top edge, and the bottom edge last, likewise.
    pub rows: Vec<f64>,
}

/// Lays out `rows` under the header at text size `size` (the glyphs'
/// em size, mm), the table's top-right corner at `at`. Columns are as
/// wide as their widest text plus a margin each side; numbers are
/// centred, names left. With `per_column`, no more rows than that are under
/// each other: the rest go on to the right, under the headings again, the
/// whole hanging from `at`.
pub fn table(
    rows: &[Row],
    extra: &BTreeSet<BomColumn>,
    per_column: Option<u32>,
    at: P2,
    size: f64,
) -> Table {
    let f = font();
    let cap = f.cap_height(size);
    let pad = cap * 0.8;
    let row_h = cap * 2.4;
    let heads = headings(extra);
    let body: Vec<Vec<String>> = rows.iter().map(|r| r.cells(extra)).collect();
    let qty = heads.iter().position(|h| *h == COLUMNS[3]);
    let mut widths = vec![0.0f64; heads.len()];
    for (k, w) in widths.iter_mut().enumerate() {
        let header = f.width(heads[k], size);
        let widest = body
            .iter()
            .map(|r| f.width(&r[k], size))
            .fold(header, f64::max);
        // a description column has room to be typed in
        let least = if k == 2 { cap * 14.0 } else { 0.0 };
        *w = widest.max(least) + 2.0 * pad;
    }
    let total: f64 = widths.iter().sum();
    let per = per_column.map_or(usize::MAX, |n| n.max(1) as usize);
    // each stretch's rows; one with the headings alone where there are none
    let mut stretches: Vec<&[Vec<String>]> = body.chunks(per.min(body.len().max(1))).collect();
    if stretches.is_empty() {
        stretches.push(&[]);
    }
    let step = total + row_h / 2.0;
    let left = at[0] - total - (stretches.len() - 1) as f64 * step;
    let mut out = Table {
        cells: Vec::new(),
        lines: Vec::new(),
        min: [left, at[1]],
        max: at,
        columns: vec![],
        rows: vec![],
    };
    let mut first = 0;
    for (s, stretch) in stretches.into_iter().enumerate() {
        let left = left + s as f64 * step;
        let mut columns = vec![left];
        let mut x = left;
        for w in &widths {
            x += w;
            columns.push(x);
        }
        let n = stretch.len() + 1;
        let rows_y: Vec<f64> = (0..=n).map(|i| at[1] + i as f64 * row_h).collect();
        for (r, texts) in
            std::iter::once(&heads.iter().map(|h| (*h).to_owned()).collect::<Vec<_>>())
                .chain(stretch)
                .enumerate()
        {
            for (k, text) in texts.iter().enumerate() {
                let w = f.width(text, size);
                let (x0, x1) = (columns[k], columns[k + 1]);
                // the header and the numbers centred, names from the left
                let x = if r == 0 || k == 0 || Some(k) >= qty {
                    (x0 + x1 - w) / 2.0
                } else {
                    x0 + pad
                };
                let base = rows_y[r] + (row_h + cap) / 2.0;
                let row = if r == 0 { 0 } else { first + r };
                out.cells.push((row, k, text.clone(), [x, base]));
            }
        }
        first += stretch.len();
        let (top, bottom, right) = (rows_y[0], rows_y[n], columns[widths.len()]);
        for y in &rows_y {
            out.lines.push([[left, *y], [right, *y]]);
        }
        for x in &columns {
            out.lines.push([[*x, top], [*x, bottom]]);
        }
        out.max[1] = out.max[1].max(bottom);
        if s == 0 {
            out.columns = columns;
            out.rows = rows_y;
        }
    }
    out
}

impl Table {
    /// The whole of it `by` further down.
    fn lower(&mut self, by: f64) {
        for (.., at) in &mut self.cells {
            at[1] += by;
        }
        for p in self.lines.iter_mut().flatten() {
            p[1] += by;
        }
        for y in &mut self.rows {
            *y += by;
        }
        self.min[1] += by;
        self.max[1] += by;
    }
}

/// `bom` as the drawing `d` lays it out, hanging from `at` on the canvas or
/// standing on it (`Bom::stands`), its rows and their text's size with it.
pub fn laid_out(
    d: &crate::model::Drawing,
    bom: &crate::model::Bom,
    at: P2,
) -> (Vec<Row>, Table, f64) {
    let components = d.model(bom.model).map_or(&[][..], |l| &l.components);
    let rows = rows(components, &bom.cells, &bom.expanded);
    let height = d.styles.font(crate::style::role::TEXT).height;
    let size = font().size_for_cap_height(height);
    let mut table = table(&rows, &bom.columns, bom.rows_per_column, at, size);
    if bom.stands {
        table.lower(table.min[1] - table.max[1]);
    }
    (rows, table, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp(name: &str, part: &str, label: &str) -> ComponentInfo {
        ComponentInfo {
            name: name.into(),
            part: part.into(),
            label: label.into(),
            display: String::new(),
            properties: Default::default(),
            ..Default::default()
        }
    }

    fn hinge() -> Vec<ComponentInfo> {
        vec![
            comp("Plate", "uid-plate", "Plate"),
            comp("Pin", "uid-pin", "Pin"),
            comp("Block", "uid-block", "Block"),
            comp("Pin001", "uid-pin", "Pin"),
            comp("Pin002", "uid-pin", "Pin"),
        ]
    }

    #[test]
    fn a_row_a_part_counted_in_insertion_order() {
        let r = rows(&hinge(), &BTreeMap::new(), &Default::default());
        assert_eq!(
            r.iter()
                .map(|r| (r.item, r.part_number.as_str(), r.qty))
                .collect::<Vec<_>>(),
            [(1, "Plate", 1), (2, "Pin", 3), (3, "Block", 1)]
        );
        let mut cells = BTreeMap::new();
        cells.insert(
            "uid-pin".to_owned(),
            BomCells {
                part_number: Some("PIN-5x40".into()),
                description: Some("Dowel pin".into()),
            },
        );
        let r = rows(&hinge(), &cells, &Default::default());
        assert_eq!(r[1].part_number, "PIN-5x40");
        assert_eq!(r[1].description, "Dowel pin");
        assert_eq!(r[0].description, "");
    }

    /// A row says its part's own part number and description, as the
    /// configuration its components use has them; one
    /// typed in the table wins, and a part with none says its name.
    #[test]
    fn a_row_says_its_parts_own_properties() {
        let mut c = hinge();
        for x in c.iter_mut().filter(|x| x.part == "uid-pin") {
            x.properties.insert("part_number".into(), "PIN-5x40".into());
            x.properties
                .insert("description".into(), "Dowel pin".into());
        }
        c[0].properties.insert("part_number".into(), String::new());
        let r = rows(&c, &BTreeMap::new(), &Default::default());
        assert_eq!(
            (r[1].part_number.as_str(), r[1].description.as_str()),
            ("PIN-5x40", "Dowel pin")
        );
        assert_eq!(r[0].part_number, "Plate", "empty: its name");
        let mut cells = BTreeMap::new();
        cells.insert(
            "uid-pin".to_owned(),
            BomCells {
                part_number: Some("PIN-TYPED".into()),
                description: None,
            },
        );
        let r = rows(&c, &cells, &Default::default());
        assert_eq!(r[1].part_number, "PIN-TYPED");
        assert_eq!(r[1].description, "Dowel pin");
    }

    #[test]
    fn configurations_with_no_number_of_their_own_say_which_they_are() {
        let used = |name: &str, key: &str, configuration: &str| ComponentInfo {
            configured: "urn".into(),
            configuration: configuration.into(),
            ..comp(name, key, "Urn")
        };
        // the first uses the part's default, the third the same by name
        let c = vec![
            used("Urn", "urn", "Large"),
            used("Urn001", "urn#2", "Porch"),
            used("Urn002", "urn#1", "Large"),
            comp("Plate", "plate", "Plate"),
        ];
        let says = |cells: &BTreeMap<String, BomCells>| {
            rows(&c, cells, &Default::default())
                .into_iter()
                .map(|r| (r.part_number, r.description, r.qty))
                .collect::<Vec<_>>()
        };
        let row = |n: &str, d: &str, q| (n.to_owned(), d.to_owned(), q);
        assert_eq!(
            says(&BTreeMap::new()),
            [
                row("Urn", "Large", 2),
                row("Urn", "Porch", 1),
                row("Plate", "", 1)
            ]
        );
        assert_eq!(item_of(&c, &"Urn002".into()), Some(1));
        // told apart by a number typed, they say nothing more
        let typed = BomCells {
            part_number: Some("URN-P".into()),
            description: None,
        };
        assert_eq!(
            says(&[("urn#2".to_owned(), typed)].into())[..2],
            [row("Urn", "", 2), row("URN-P", "", 1)]
        );
    }

    #[test]
    fn balloons_number_as_the_bom_does() {
        let c = hinge();
        assert_eq!(item_of(&c, &"Pin002".into()), Some(2));
        assert_eq!(item_of(&c, &"Block".into()), Some(3));
        assert_eq!(item_of(&c, &"Gone".into()), None);
    }

    #[test]
    fn the_table_hangs_from_its_top_right_corner() {
        let r = rows(&hinge(), &BTreeMap::new(), &Default::default());
        let t = table(&r, &Default::default(), None, [400.0, 10.0], 3.5);
        assert!((t.max[0] - 400.0).abs() < 1e-9 && (t.min[1] - 10.0).abs() < 1e-9);
        // a header and three rows: four row bands, five lines across
        assert_eq!(t.rows.len(), 5);
        assert_eq!(t.cells.len(), 16);
        // every cell's text inside its cell
        for (row, col, text, at) in &t.cells {
            let w = font().width(text, 3.5);
            assert!(at[0] >= t.columns[*col] - 1e-9, "{text}");
            assert!(at[0] + w <= t.columns[col + 1] + 1e-9, "{text}");
            assert!(at[1] > t.rows[*row] && at[1] < t.rows[row + 1], "{text}");
        }
        // columns widen to their text
        let narrow = table(&r[..1], &Default::default(), None, [400.0, 10.0], 3.5);
        assert!(narrow.max[1] < t.max[1]);
    }
}
