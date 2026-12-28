//! The numbers a file names, as the part's variables: a spreadsheet's named
//! cells, a set of variables, a sketch's named dimensions; and the formulas
//! over them, as what is bound to those.
//!
//! A formula is read only where it says the same in the app's own expressions:
//! numbers with a unit of length or angle, `+ - * / ^`, brackets, a few
//! functions, and names read here. Whatever it comes to is held against the
//! number the file has beside it, and one that comes to another is not bound:
//! the number stays as it is.

use super::Run;
use cad_core::expr;
use cad_fcstd::{Kind, Object, Value};
use cad_features::Feature;
use cad_model::{ObjectId, Variables};
use std::collections::HashMap;

/// How deep formulas may name formulas.
const DEEPEST: usize = 32;
/// The most variables made of one file.
const MOST: usize = 1000;
/// The longest formula read, and the longest one written out.
const LONGEST: usize = 2000;

/// What was read of the file's names so far.
#[derive(Default)]
pub(super) struct Numbers {
    /// By object and property (or cell): the app's text for it, a variable's
    /// name or a formula in brackets; none where it does not translate.
    read: HashMap<(String, String), Option<String>>,
    made: usize,
}

/// A property's name in a formula or a path: with no dot before it.
fn plain(path: &str) -> &str {
    path.trim_start_matches('.')
}

/// A number as text that reads back as the same.
fn shown(v: f64) -> String {
    // (the exponent `Display` never writes is one the app's reader takes)
    format!("{v}")
}

/// A unit of a formula, by what it scales to millimetres or degrees.
fn unit(word: &str) -> Option<f64> {
    Some(match word {
        "mm" | "°" | "deg" => 1.0,
        "cm" => 10.0,
        "dm" => 100.0,
        "m" => 1000.0,
        "in" | "\"" => 25.4,
        "ft" | "'" => 304.8,
        "um" | "µm" => 0.001,
        "rad" => 180.0 / std::f64::consts::PI,
        _ => return None,
    })
}

/// A cell that is a number, with a unit or none: the app's text for it.
fn constant(text: &str) -> Option<String> {
    let t = text.trim();
    let end = t
        .char_indices()
        .find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || (*i == 0 && "+-".contains(*c))))
        .map_or(t.len(), |(i, _)| i);
    let (number, word) = t.split_at(end);
    let v: f64 = number.parse().ok().filter(|v: &f64| v.is_finite())?;
    match word.trim() {
        "" => Some(shown(v)),
        "mm" => Some(format!("{}mm", shown(v))),
        "°" | "deg" => Some(format!("{}deg", shown(v))),
        w => Some(format!("{}mm", shown(v * unit(w).filter(|_| w != "rad")?))),
    }
}

/// A piece of a formula.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Number(f64),
    /// `Sheet.width`, `<<Sheet>>.width` (`true`: by its label), `width`.
    Name(Vec<String>, bool),
    Op(char),
}

/// A formula's pieces; none for one with anything else in it (a text, a unit
/// alone, another file's object).
fn pieces(text: &str) -> Option<Vec<Piece>> {
    let s: Vec<char> = text.chars().collect();
    let word = |i: usize| s.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let mut out = vec![];
    let mut i = 0;
    while let Some(&c) = s.get(i) {
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let from = i;
            while s.get(i).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                i += 1;
            }
            if s.get(i).is_some_and(|c| "eE".contains(*c)) {
                let signed = usize::from(s.get(i + 1).is_some_and(|c| "+-".contains(*c)));
                if s.get(i + 1 + signed).is_some_and(char::is_ascii_digit) {
                    i += 1 + signed;
                    while s.get(i).is_some_and(char::is_ascii_digit) {
                        i += 1;
                    }
                }
            }
            let v: f64 = s[from..i].iter().collect::<String>().parse().ok()?;
            // its unit, after a space or none
            let mut j = i;
            while s.get(j) == Some(&' ') {
                j += 1;
            }
            let from = j;
            if s.get(j).is_some_and(|c| "\"'°".contains(*c)) {
                j += 1;
            } else {
                while word(j) {
                    j += 1;
                }
            }
            if j > from {
                let v = v * unit(&s[from..j].iter().collect::<String>())?;
                out.push(Piece::Number(v));
                i = j;
            } else {
                out.push(Piece::Number(v));
            }
        } else if c == '<' || c == '.' || word(i) {
            let mut path = vec![];
            let labelled = c == '<';
            if labelled {
                if s.get(i + 1) != Some(&'<') {
                    return None;
                }
                let from = i + 2;
                let end = (from..s.len()).find(|j| s[*j] == '>' && s.get(j + 1) == Some(&'>'))?;
                path.push(s[from..end].iter().collect());
                i = end + 2;
            }
            loop {
                if s.get(i) == Some(&'.') {
                    i += 1;
                }
                let from = i;
                while word(i) {
                    i += 1;
                }
                if i == from {
                    return None;
                }
                path.push(s[from..i].iter().collect());
                if s.get(i) != Some(&'.') {
                    break;
                }
            }
            out.push(Piece::Name(path, labelled));
        } else if "+-*/^(),;".contains(c) {
            out.push(Piece::Op(if c == ';' { ',' } else { c }));
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

impl Run<'_> {
    /// The file's spreadsheets and sets of variables as variables, whatever
    /// uses them.
    pub(super) fn variables(&mut self) {
        let file = self.file;
        for o in file.objects() {
            match o.kind {
                Kind::Spreadsheet => {
                    for (_, v) in o.properties() {
                        let Value::Cells(cells) = v else { continue };
                        for c in cells.iter().filter(|c| !c.alias.is_empty()) {
                            self.read(o, &c.alias, 0);
                        }
                    }
                }
                Kind::VarSet => {
                    let names: Vec<String> = o
                        .properties()
                        .filter(|(_, v)| matches!(v, Value::Number(_) | Value::Whole(_)))
                        .map(|(n, _)| n.to_owned())
                        .collect();
                    for n in names {
                        self.read(o, &n, 0);
                    }
                }
                _ => {}
            }
        }
    }

    /// The app's text for `property` of `o`: a variable's name, made if it is
    /// not there, or a formula in brackets.
    fn read(&mut self, o: &Object, property: &str, depth: usize) -> Option<String> {
        if depth > DEEPEST {
            return None;
        }
        let key = (o.name.clone(), property.to_owned());
        if let Some(known) = self.numbers.read.get(&key) {
            // (one made in a step taken back went with it)
            let there = known.as_ref().is_none_or(|t| {
                Variables::names_in(t)
                    .iter()
                    .all(|n| self.d.model.doc.variables().get(n).is_some())
            });
            if there {
                return known.clone();
            }
        }
        // one that names itself finds nothing
        self.numbers.read.insert(key.clone(), None);
        let out = self.read_anew(o, property, depth);
        self.numbers.read.insert(key, out.clone());
        out
    }

    fn read_anew(&mut self, o: &Object, property: &str, depth: usize) -> Option<String> {
        let formula = o
            .formulas()
            .iter()
            .find(|(p, _)| plain(p) == property)
            .map(|(_, f)| f.clone());
        if o.kind == Kind::Spreadsheet {
            let cell = o.properties().find_map(|(_, v)| match v {
                Value::Cells(cells) => cells
                    .iter()
                    .find(|c| c.alias == property)
                    .or_else(|| cells.iter().find(|c| c.address == property)),
                _ => None,
            })?;
            let text = match cell.content.trim().strip_prefix('=') {
                Some(f) => constant(f).or_else(|| self.formula(o, f, depth + 1))?,
                None => constant(&cell.content)?,
            };
            return if cell.alias.is_empty() {
                Some(format!("({text})"))
            } else {
                self.variable(o, &cell.alias.clone(), &text)
            };
        }
        if o.kind == Kind::VarSet {
            let v = o.number(property)?;
            let text = formula
                .and_then(|f| self.formula(o, &f, depth + 1))
                .filter(|t| self.comes_to(t, v).is_some())
                .unwrap_or_else(|| shown(v));
            return self.variable(o, property, &text);
        }
        if o.kind == Kind::Sketch {
            let name = property.strip_prefix("Constraints.")?;
            let r = o
                .relations("Constraints")
                .iter()
                .find(|r| r.name == name && r.driving)?;
            let v = match r.kind {
                cad_fcstd::sketch::RelationKind::Angle => r.value?.to_degrees(),
                _ => r.value?,
            };
            return match formula {
                Some(f) => {
                    let text = self.formula(o, &f, depth + 1)?;
                    self.comes_to(&text, v).map(|_| format!("({text})"))
                }
                None => self.variable(o, name, &shown(v)),
            };
        }
        // another object's own formula
        let text = self.formula(o, &formula?, depth + 1)?;
        self.comes_to(&text, o.number(property)?)
            .map(|_| format!("({text})"))
    }

    /// A variable of `o`'s called `name`, or as near it as is free, set to
    /// `text`: its name.
    fn variable(&mut self, o: &Object, name: &str, text: &str) -> Option<String> {
        if self.numbers.made >= MOST {
            return None;
        }
        let of: String = format!("{}_{name}", o.label)
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        let free = |n: &String| {
            expr::name_problem(n).is_none() && self.d.model.doc.variables().get(n).is_none()
        };
        let called = [name.to_owned(), of.clone()]
            .into_iter()
            .chain((2..100).map(|i| format!("{of}_{i}")))
            .find(free)?;
        self.d
            .model
            .set_variable(&called, Some(text), None)
            .map_err(|e| log::debug!("{called} is no variable: {}", e.0.english()))
            .ok()?;
        self.numbers.made += 1;
        Some(called)
    }

    /// The file's formula `text`, of `o`'s, in the app's words.
    fn formula(&mut self, o: &Object, text: &str, depth: usize) -> Option<String> {
        if depth > DEEPEST || text.len() > LONGEST {
            return None;
        }
        let file = self.file;
        let all = pieces(text)?;
        let mut out = String::new();
        for (i, p) in all.iter().enumerate() {
            match p {
                Piece::Number(v) => out.push_str(&shown(*v)),
                Piece::Op(c) => out.push(*c),
                Piece::Name(path, labelled) => {
                    let called = all.get(i + 1) == Some(&Piece::Op('('));
                    let one = match path.as_slice() {
                        [f] if called && !labelled => ["abs", "sqrt", "min", "max"]
                            .contains(&f.as_str())
                            .then(|| f.clone()),
                        [f] if f == "pi" && !labelled => Some(f.clone()),
                        // one of its own, or its sheet's
                        [own] if !labelled => self.read(o, own, depth + 1),
                        [first, rest @ ..] => {
                            let of = file.objects().iter().find(|x| match labelled {
                                true => x.label == *first,
                                false => x.name == *first,
                            });
                            match of {
                                Some(x) => self.read(x, &rest.join("."), depth + 1),
                                None if !labelled => self.read(o, &path.join("."), depth + 1),
                                None => None,
                            }
                        }
                        _ => None,
                    };
                    out.push_str(&one?);
                }
            }
            if out.len() > LONGEST {
                return None;
            }
        }
        // it is one the app reads
        self.d.model.doc.variables().evaluate(&out).ok()?;
        Some(out)
    }

    /// `text` as what is bound to a number that is `v` here: turned round where
    /// it comes to the opposite; none where it comes to neither, or names no
    /// variable (a sum of numbers is a number).
    fn comes_to(&self, text: &str, v: f64) -> Option<String> {
        let is = self.d.model.doc.variables().evaluate(text).ok()?;
        let near = 1e-9 * v.abs().max(1.0);
        if (is - v).abs() <= near {
            Some(format!("={text}"))
        } else if (is + v).abs() <= near {
            Some(format!("=-({text})"))
        } else {
            None
        }
    }

    /// What the relation at `i` of sketch `o` follows, where its value is `v`
    /// here: its formula, or the variable of its name.
    pub(super) fn followed(&mut self, o: &Object, i: usize, v: f64) -> Option<String> {
        let r = o.relations("Constraints").get(i)?;
        if !r.driving {
            return None;
        }
        let name = (!r.name.is_empty()).then(|| format!("Constraints.{}", r.name));
        let index = format!("Constraints[{i}]");
        let formula = o
            .formulas()
            .iter()
            .find(|(p, _)| plain(p) == index || Some(plain(p)) == name.as_deref())
            .map(|(_, f)| f.clone());
        let text = match formula {
            Some(f) => self.formula(o, &f, 0)?,
            None => self.read(o, &name?, 0)?,
        };
        let bound = self.comes_to(&text, v)?;
        (!Variables::names_in(&bound).is_empty()).then_some(bound)
    }

    /// The numbers of the features made of step `o` bound as the file has
    /// them.
    pub(super) fn follow(&mut self, o: &Object, made: &[ObjectId]) {
        for (path, f) in o.formulas() {
            let paths: &[&str] = match plain(path) {
                "Length" | "Height" => &["end.length", "first.spacing"],
                "Length2" => &["second.length"],
                "Offset" => &["end.offset", "first.spacing"],
                "Offset2" => &["second.offset"],
                "TaperAngle" => &["draft.angle"],
                "TaperAngle2" => &["second_draft.angle"],
                "Radius" => &["radius"],
                "Size" => &["size"],
                "Size2" => &["second"],
                "Angle" => &["end.angle", "angle"],
                "Angle2" => &["end.second"],
                "Occurrences" => &["count", "first.count"],
                "Value" => &["thickness"],
                "Depth" => &["end.depth"],
                _ => continue,
            };
            let Some(text) = self.formula(o, f, 0) else {
                continue;
            };
            if Variables::names_in(&text).is_empty() {
                continue;
            }
            for id in made {
                let there = paths.iter().find_map(|p| {
                    let v = cad_model::Data::number(&self.d.model.doc.get(*id)?.data, p)?;
                    Some((*p, self.comes_to(&text, v)?))
                });
                if let Some((p, bound)) = there {
                    if let Err(e) = self.d.model.bind(*id, p, Some(&bound)) {
                        log::debug!("{} is not bound: {}", o.name, e.0.english());
                    }
                    break;
                }
            }
            // a solid's sketch drawn here: the one dimension of that size
            if o.kind.is_step() && !matches!(o.kind, Kind::Primitive { .. }) {
                continue;
            }
            self.follow_drawn(made, &text);
        }
    }

    /// The one dimension of the sketches among `made` that is what `text` comes
    /// to, or twice that (a radius said as a diameter), bound to it.
    fn follow_drawn(&mut self, made: &[ObjectId], text: &str) {
        for id in made {
            let Some(Feature::Sketch(s)) = self.d.model.doc.get(*id).map(|x| &x.data) else {
                continue;
            };
            for text in [text.to_owned(), format!("2*({text})")] {
                let fits: Vec<(usize, String)> = s
                    .state
                    .constraints
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.kind.is_dimensional() && c.expression.is_none())
                    .filter_map(|(i, c)| Some((i, self.comes_to(&text, c.value?)?)))
                    .collect();
                let [(i, bound)] = fits.as_slice() else {
                    continue;
                };
                let mut s = s.clone();
                s.state.constraints[*i].expression = Some(bound.clone());
                let set = self.d.model.set(*id, |x| {
                    crate::sketches::bind_dimensions(x, &s.state);
                    x.data = Feature::Sketch(s);
                });
                if let Err(e) = set {
                    log::debug!("a drawn size is not bound: {}", e.text().english());
                }
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_is_taken_apart_or_refused_whole() {
        assert_eq!(
            pieces("<<Set A>>.wall * 2 - 3.9 mm"),
            Some(vec![
                Piece::Name(vec!["Set A".into(), "wall".into()], true),
                Piece::Op('*'),
                Piece::Number(2.0),
                Piece::Op('-'),
                Piece::Number(3.9),
            ])
        );
        assert_eq!(pieces("1 in"), Some(vec![Piece::Number(25.4)]));
        for bad in [
            "other#Sheet.a",
            "a == 1 ? 2 : 3",
            "cells[<<A3:|>>]",
            "<<a",
            "2 kg",
        ] {
            assert_eq!(pieces(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_cell_is_a_number_or_no_number() {
        assert_eq!(constant("4.9").as_deref(), Some("4.9"));
        assert_eq!(constant("-12 mm").as_deref(), Some("-12mm"));
        assert_eq!(constant("1 in").as_deref(), Some("25.4mm"));
        for text in ["'4", "M3", "", "1.2.3", "5 rad", "NaN"] {
            assert_eq!(constant(text), None, "{text}");
        }
    }
}
