//! The app's own formats, ISO and ANSI, as definitions like any user's
//! format: a border and zones that follow the paper, and a 180 mm title
//! block held to the border's bottom-right corner, squeezed across on
//! paper narrower than it. Edit Sheet Format on one takes a copy into the
//! drawing (copy on write), and Save Format As writes it as a file to
//! start a format of one's own from.

use super::def::*;
use crate::standard::{Paper, Projection, Standard};

/// The built-in formats: id and title.
pub const BUILTIN: [(&str, &str); 2] = [("iso", "ISO"), ("ansi", "ANSI")];

/// Whether a key is a built-in format's.
pub fn is_builtin(id: &str) -> bool {
    BUILTIN.iter().any(|(i, _)| *i == id)
}

/// The format a new sheet takes under a standard.
pub fn default_for(standard: Standard) -> &'static str {
    match standard {
        Standard::Iso => "iso",
        Standard::Ansi => "ansi",
    }
}

/// "ISO A3": a built-in format's name on a paper.
pub fn title(id: &str, paper: Paper) -> String {
    let family = BUILTIN
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, t)| *t)
        .unwrap_or(id);
    format!("{family} {}", paper.short())
}

/// The general tolerance a format's title block states unless the sheet
/// says otherwise: ISO's is ISO 2768-m; ASME Y14.5 has no such standard,
/// so an ANSI block states its own, by places of decimals and for angles.
pub fn general_tolerance(id: &str) -> &'static str {
    match id {
        "ansi" => "X.X ±0.2  X.XX ±0.1  ANGLES ±0.5°",
        _ => "ISO 2768-m",
    }
}

/// The fields the built-in format `id` declares, in reading order: name,
/// label, default.
pub fn field_names(id: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("title", "TITLE", "{{title}}"),
        ("part_number", "PART NO.", "{{part_number}}"),
        ("material", "MATERIAL", "{{material}}"),
        ("mass", "MASS", "{{mass}}"),
        ("scale", "SCALE", "{{sheet_scale}}"),
        ("sheet", "SHEET", "{{sheet_number}} / {{sheet_count}}"),
        ("revision", "REV", "{{revision}}"),
        ("drawn_by", "DRAWN", ""),
        ("checked_by", "CHECKED", ""),
        ("approved_by", "APPROVED", ""),
        ("date", "DATE", "{{date}}"),
        ("tolerance", "GENERAL TOLERANCE", general_tolerance(id)),
    ]
}

/// The built-in format `id` as a definition.
pub fn builtin(id: &str) -> Option<FormatDef> {
    let ansi = match id {
        "iso" => false,
        "ansi" => true,
        _ => return None,
    };
    // ISO 5457: a 20 mm filing margin on the left, 10 elsewhere; ANSI
    // Y14.1: half an inch all round.
    let (ml, m) = if ansi { (12.7, 12.7) } else { (20.0, 10.0) };
    let mut def = FormatDef {
        title: if ansi { "ANSI" } else { "ISO" }.into(),
        description: if ansi {
            "ASME Y14.1: a half-inch border, zones and a title block"
        } else {
            "ISO 5457 and ISO 7200: a filing margin, zones and a title block"
        }
        .into(),
        standard: Some(if ansi { Standard::Ansi } else { Standard::Iso }),
        papers: Vec::new(),
        orientation: None,
        border: Some(Border {
            margins: Margins {
                left: ml,
                top: m,
                right: m,
                bottom: m,
            },
            centring_marks: false,
        }),
        // about 50 mm each, ticks and labels in the margin's outer half
        zones: Some(Zones {
            size: 50.0,
            start: ZoneStart::TopLeft,
            letters: zone_letters(),
            height: 2.5,
            tick: m * 0.5,
            label_at: m * 0.5,
        }),
        blocks: Vec::new(),
        draft: None,
        next_id: 1,
    };
    let block = def.next();
    let mut marks = Vec::new();
    // three rows, 180 mm wide, from the corner up and to the left
    let rows = [12.0, 10.0, 10.0];
    let th: f64 = rows.iter().sum();
    let (x0, y0) = (-180.0, -th);
    for (from, to) in [([x0, y0], [0.0, y0]), ([x0, y0], [x0, 0.0])] {
        marks.push(Mark {
            id: def.next(),
            kind: MarkKind::Line {
                from,
                to,
                weight: Weight::Thick,
            },
        });
    }
    let names = field_names(id);
    // (field index or the symbol, width)
    let layout: [&[(Option<usize>, f64)]; 3] = [
        &[(Some(0), 110.0), (Some(1), 70.0)],
        &[
            (Some(2), 55.0),
            (Some(3), 25.0),
            (Some(4), 25.0),
            (Some(5), 25.0),
            (Some(6), 25.0),
            (None, 25.0),
        ],
        &[
            (Some(7), 35.0),
            (Some(8), 35.0),
            (Some(9), 35.0),
            (Some(10), 30.0),
            (Some(11), 45.0),
        ],
    ];
    let mut cells = Vec::new();
    let mut y = y0;
    for (r, row) in layout.iter().enumerate() {
        let rh = rows[r];
        if r > 0 {
            marks.push(Mark {
                id: def.next(),
                kind: MarkKind::Line {
                    from: [x0, y],
                    to: [0.0, y],
                    weight: Weight::Thin,
                },
            });
        }
        let mut x = x0;
        for (c, (f, w)) in row.iter().enumerate() {
            if c > 0 {
                marks.push(Mark {
                    id: def.next(),
                    kind: MarkKind::Line {
                        from: [x, y],
                        to: [x, y + rh],
                        weight: Weight::Thin,
                    },
                });
            }
            cells.push((*f, [x, y], [x + w, y + rh], r));
            x += w;
        }
        y += rh;
    }
    for (f, min, max, r) in &cells {
        let kind = match f {
            Some(i) => {
                let (name, label, default) = names[*i];
                MarkKind::Field(FieldDef {
                    name: name.into(),
                    label: label.into(),
                    default: default.into(),
                    min: *min,
                    max: *max,
                    height: if *r == 0 { 3.5 } else { 2.5 },
                    label_height: 1.8,
                    align: HAlign::Left,
                    show_label: true,
                })
            }
            None => MarkKind::Symbol {
                min: *min,
                max: *max,
            },
        };
        marks.push(Mark {
            id: def.next(),
            kind,
        });
    }
    def.blocks.push(Block {
        id: block,
        name: "Title block".into(),
        frame: Frame::Border,
        anchor: Anchor::BottomRight,
        offset: [0.0, 0.0],
        keep_clear: true,
        fit_width: true,
        loose: false,
        marks,
    });
    Some(def)
}

/// The built-in `id` for a drawing's following sheets (ISO 7200's
/// continuation sheet): its border and zones, and a title block of one
/// row, 12 mm high: title, part number, sheet and revision.
pub fn builtin_following(id: &str) -> Option<FormatDef> {
    let mut def = builtin(id)?;
    let names = field_names(id);
    let row: [(usize, f64); 4] = [(0, 95.0), (1, 45.0), (5, 20.0), (6, 20.0)];
    let (x0, y0, h) = (-180.0, -12.0, 12.0);
    let mut marks = Vec::new();
    for (from, to) in [([x0, y0], [0.0, y0]), ([x0, y0], [x0, 0.0])] {
        marks.push(Mark {
            id: def.next(),
            kind: MarkKind::Line {
                from,
                to,
                weight: Weight::Thick,
            },
        });
    }
    let mut x = x0;
    for (c, (i, w)) in row.iter().enumerate() {
        if c > 0 {
            marks.push(Mark {
                id: def.next(),
                kind: MarkKind::Line {
                    from: [x, y0],
                    to: [x, y0 + h],
                    weight: Weight::Thin,
                },
            });
        }
        let (name, label, default) = names[*i];
        marks.push(Mark {
            id: def.next(),
            kind: MarkKind::Field(FieldDef {
                name: name.into(),
                label: label.into(),
                default: default.into(),
                min: [x, y0],
                max: [x + w, y0 + h],
                height: if c == 0 { 3.5 } else { 2.5 },
                label_height: 1.8,
                align: HAlign::Left,
                show_label: true,
            }),
        });
        x += w;
    }
    let block = def.blocks.first_mut()?;
    block.marks = marks;
    Some(def)
}

/// Builds a built-in format for a sheet `size` (millimetres).
pub fn build(id: &str, size: crate::geom::P2, projection: Projection) -> Option<super::Format> {
    builtin(id).map(|d| d.resolve(id, size, projection))
}
