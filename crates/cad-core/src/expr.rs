//! The app's expressions: what any numeric
//! field takes, and what a part's variables hold. One language for sketch
//! dimensions, tool fields, feature inputs and the Variables tab, so a value
//! typed anywhere means the same thing everywhere.
//!
//! - Numbers with units: `12`, `12.5mm`, `1/2in`, `30deg`, `0.5rad`. A bare
//!   number is in the field's own unit (millimetres for a length, degrees
//!   for an angle). A unit at the end of a product applies to the whole
//!   product (`1/2in` is half an inch), inside one to the product so far.
//! - A number may have an exponent, as FreeCAD's expressions read one: `1e-3`, `2.5E6`, `1e+2`, `5e-1mm`. An `e` with
//!   no digits after it is not one (`2e` is refused).
//! - Arithmetic: `+ - * / ^` and parentheses.
//! - Names of the part's variables (`width`), case-sensitive.
//! - Functions: `abs sqrt min max round floor ceil sin cos tan` (angles in
//!   degrees) and `pi`.
//! - A leading `=` is allowed and means the same (equations often start
//!   with one); a field whose text names a variable is *bound* to it
//!   and follows it.
//!
//! Values are plain numbers in the app's internal units (mm, degrees):
//! there is no unit algebra beyond what a unit word scales. The engine
//! adapter translates the same text to its own expression language,
//! never the other way round, so FreeCAD's syntax never reaches the
//! user.

use cad_words::core::expr as words;
use serde::{Deserialize, Serialize};
use std::fmt;

/// What a value measures, for the units it takes and how it reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Millimetres.
    #[default]
    Length,
    /// Degrees.
    Angle,
    /// A plain number (a count, a ratio).
    Number,
}

/// A unit word and what it scales by (to mm or degrees).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Mm,
    Cm,
    M,
    In,
    Ft,
    Deg,
    Rad,
}

impl Unit {
    pub fn parse(word: &str) -> Option<Unit> {
        Some(match word.to_ascii_lowercase().as_str() {
            "mm" => Unit::Mm,
            "cm" => Unit::Cm,
            "m" => Unit::M,
            "in" | "\"" => Unit::In,
            "ft" => Unit::Ft,
            "deg" | "°" => Unit::Deg,
            "rad" => Unit::Rad,
            _ => return None,
        })
    }

    pub fn factor(self) -> f64 {
        match self.length() {
            Some(l) => l.mm(),
            None if self == Unit::Rad => 180.0 / std::f64::consts::PI,
            None => 1.0,
        }
    }

    /// The length unit it is, if it is one (`units::LengthUnit`, the one
    /// table of what each is in millimetres).
    pub fn length(self) -> Option<crate::units::LengthUnit> {
        use crate::units::LengthUnit as L;
        Some(match self {
            Unit::Mm => L::Mm,
            Unit::Cm => L::Cm,
            Unit::M => L::M,
            Unit::In => L::In,
            Unit::Ft => L::Ft,
            Unit::Deg | Unit::Rad => return None,
        })
    }

    pub fn kind(self) -> Kind {
        match self {
            Unit::Deg | Unit::Rad => Kind::Angle,
            _ => Kind::Length,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Unit::Mm => "mm",
            Unit::Cm => "cm",
            Unit::M => "m",
            Unit::In => "in",
            Unit::Ft => "ft",
            Unit::Deg => "deg",
            Unit::Rad => "rad",
        }
    }
}

/// Functions an expression may call, all taking and giving plain numbers
/// (the trigonometric ones in degrees).
pub const FUNCTIONS: [&str; 10] = [
    "abs", "sqrt", "min", "max", "round", "floor", "ceil", "sin", "cos", "tan",
];

/// Names a variable cannot have: unit words, functions, `pi`, and the
/// part's own properties, which `{{name}}` in a drawing also reads
/// (`cad-drawing`'s model scope).
pub const RESERVED: [&str; 24] = [
    "mm",
    "cm",
    "m",
    "in",
    "ft",
    "deg",
    "rad",
    "pi",
    "abs",
    "sqrt",
    "min",
    "max",
    "round",
    "floor",
    "ceil",
    "sin",
    "cos",
    "tan",
    "title",
    "model_name",
    "part_number",
    "material",
    "mass",
    "description",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

/// A parsed expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Name(String),
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    /// What comes before scaled by a unit.
    Unit(Box<Expr>, Unit),
    Call(String, Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExprError {
    Syntax(cad_words::Text),
    /// A name that is not a variable.
    Unknown(String),
    /// A variable that, through others, uses itself.
    Cycle(String),
    Math(cad_words::Text),
    /// A unit of the wrong kind for the field (`30deg` for a length).
    Unit(cad_words::Text),
}

impl ExprError {
    /// What it says, drawn in the language showing as it is drawn.
    pub fn text(&self) -> cad_words::Text {
        match self {
            ExprError::Syntax(m) | ExprError::Math(m) | ExprError::Unit(m) => m.clone(),
            ExprError::Unknown(n) => words::no_variable_is_called_n(n),
            ExprError::Cycle(n) => words::n_uses_itself(n),
        }
    }
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.text())
    }
}

impl std::error::Error for ExprError {}

/// A valid name: a letter or underscore, then letters, digits, underscores;
/// letters of any script (`länge`, `幅`), as a drawing's `{{name}}` takes
/// them.
pub fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(ch) if name_start(ch)) && c.all(name_char)
}

/// Whether a name can start with `c`: a letter of any script, or `_`.
fn name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

/// Whether a name can go on with `c`: a letter, a digit or `_`.
fn name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Why `name` cannot be a variable's name, if it cannot.
pub fn name_problem(name: &str) -> Option<cad_words::Text> {
    if name.is_empty() {
        return Some(words::A_VARIABLE_NEEDS_A_NAME.into());
    }
    if !is_name(name) {
        return Some(words::name_is_not_a_name_use(name));
    }
    // a unit word in any case is read as the unit (`Unit::parse`, as the
    // kernel's expressions.py reads it): a variable of that name could
    // never be used
    if RESERVED.contains(&name) || Unit::parse(name).is_some() {
        return Some(words::name_is_taken_it_is_a(name));
    }
    None
}

// ---------------------------------------------------------------- lexing

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    /// `"` or `°`, which can only be units.
    UnitSym(char),
    Op(char),
}

/// Tokens with their byte spans in the text.
fn lex(s: &str) -> Result<Vec<(Tok, std::ops::Range<usize>)>, ExprError> {
    let mut out = Vec::new();
    let b: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < b.len() {
        let (at, c) = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && b.get(i + 1).is_some_and(|d| d.1.is_ascii_digit()))
        {
            while i < b.len() && (b[i].1.is_ascii_digit() || b[i].1 == '.') {
                i += 1;
            }
            // an exponent, as FreeCAD reads one (its lexer's EXPO,
            // `[eE][-+]?[0-9]+`): `1e-3`, `2.5E6`. An `e` with no digits
            // after it is none, so `2e` stays a number and a name, refused.
            if b.get(i).is_some_and(|x| matches!(x.1, 'e' | 'E')) {
                let mut j = i + 1;
                if b.get(j).is_some_and(|x| matches!(x.1, '+' | '-')) {
                    j += 1;
                }
                if b.get(j).is_some_and(|x| x.1.is_ascii_digit()) {
                    while b.get(j).is_some_and(|x| x.1.is_ascii_digit()) {
                        j += 1;
                    }
                    i = j;
                }
            }
            let end = b.get(i).map(|x| x.0).unwrap_or(s.len());
            let text = &s[at..end];
            let v: f64 = text
                .parse()
                .map_err(|_| ExprError::Syntax(words::text_is_not_a_number(text)))?;
            out.push((Tok::Num(v), at..end));
        } else if name_start(c) {
            while i < b.len() && name_char(b[i].1) {
                i += 1;
            }
            let end = b.get(i).map(|x| x.0).unwrap_or(s.len());
            out.push((Tok::Ident(s[at..end].to_owned()), at..end));
        } else if c == '"' || c == '°' {
            i += 1;
            let end = b.get(i).map(|x| x.0).unwrap_or(s.len());
            out.push((Tok::UnitSym(c), at..end));
        } else if "+-*/^(),".contains(c) {
            i += 1;
            out.push((Tok::Op(c), at..at + 1));
        } else {
            return Err(ExprError::Syntax(words::did_not_understand_at(&s[at..])));
        }
    }
    Ok(out)
}

// --------------------------------------------------------------- parsing

/// Parses `text` (a leading `=` is allowed).
pub fn parse(text: &str) -> Result<Expr, ExprError> {
    parse_spanned(text).map(|s| s.expr())
}

/// A parsed expression that knows where each of its parts is in the text
/// it was read from (byte ranges of the whole text, its `=` and spaces
/// included), so a text can be changed in place, as typed, rather than
/// written out again (`units::Units::keep`, a bare length
/// given its unit, a unit taken off). Parentheses are kept as a node.
#[derive(Clone, Debug, PartialEq)]
pub struct Spanned {
    pub node: Node,
    pub span: std::ops::Range<usize>,
}

/// One part of a [`Spanned`] expression, as [`Expr`]'s.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A number as written (`pi` too).
    Num(f64),
    Name(String),
    /// `( … )`.
    Group(Box<Spanned>),
    Neg(Box<Spanned>),
    Bin(Op, Box<Spanned>, Box<Spanned>),
    /// What comes before scaled by a unit, and where the unit's word is.
    Unit(Box<Spanned>, Unit, std::ops::Range<usize>),
    Call(String, Vec<Spanned>),
}

impl Spanned {
    /// The expression without where its parts are.
    pub fn expr(&self) -> Expr {
        match &self.node {
            Node::Num(n) => Expr::Num(*n),
            Node::Name(n) => Expr::Name(n.clone()),
            Node::Group(a) => a.expr(),
            Node::Neg(a) => Expr::Neg(Box::new(a.expr())),
            Node::Bin(op, a, b) => Expr::Bin(*op, Box::new(a.expr()), Box::new(b.expr())),
            Node::Unit(a, u, _) => Expr::Unit(Box::new(a.expr()), *u),
            Node::Call(n, args) => Expr::Call(n.clone(), args.iter().map(|a| a.expr()).collect()),
        }
    }
}

/// Parses `text` as [`parse`] does, keeping where each part is.
pub fn parse_spanned(text: &str) -> Result<Spanned, ExprError> {
    let lead = text.len() - text.trim_start().len();
    let body = &text[lead..];
    let skip = lead + if body.starts_with('=') { 1 } else { 0 };
    let t = &text[skip..];
    if t.trim().is_empty() {
        return Err(ExprError::Syntax(words::TYPE_A_VALUE.into()));
    }
    let tokens = lex(t)?;
    let mut p = Parser {
        s: tokens
            .iter()
            .map(|(_, r)| r.start + skip..r.end + skip)
            .collect(),
        t: tokens.into_iter().map(|(t, _)| t).collect(),
        i: 0,
    };
    let e = p.expr()?;
    if p.i != p.t.len() {
        return Err(ExprError::Syntax(match &p.t[p.i] {
            Tok::Ident(n) => words::did_not_understand_n_there(n),
            Tok::Num(n) => words::did_not_understand_n_there(n),
            Tok::Op(c) => words::did_not_understand_c_there(c),
            Tok::UnitSym(c) => words::did_not_understand_c_there(c),
        }));
    }
    Ok(e)
}

struct Parser {
    t: Vec<Tok>,
    /// Each token's bytes in the whole text.
    s: Vec<std::ops::Range<usize>>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Op(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    /// From the token `start` to the last one taken.
    fn node(&self, start: usize, node: Node) -> Spanned {
        Spanned {
            node,
            span: self.s[start].start..self.s[self.i - 1].end,
        }
    }

    fn expr(&mut self) -> Result<Spanned, ExprError> {
        let start = self.i;
        let mut v = self.term()?;
        loop {
            let op = if self.eat('+') {
                Op::Add
            } else if self.eat('-') {
                Op::Sub
            } else {
                return Ok(v);
            };
            let r = self.term()?;
            v = self.node(start, Node::Bin(op, Box::new(v), Box::new(r)));
        }
    }

    /// A unit word right here, taken.
    fn unit(&mut self) -> Option<Unit> {
        let u = match self.peek()? {
            Tok::Ident(w) => Unit::parse(w)?,
            Tok::UnitSym(c) => Unit::parse(&c.to_string())?,
            _ => return None,
        };
        // a unit word followed by `(` is a call (none are named so)
        self.i += 1;
        Some(u)
    }

    fn term(&mut self) -> Result<Spanned, ExprError> {
        let start = self.i;
        let mut v = self.power()?;
        loop {
            let at = self.i;
            if let Some(u) = self.unit() {
                v = self.node(start, Node::Unit(Box::new(v), u, self.s[at].clone()));
            }
            let op = if self.eat('*') {
                Op::Mul
            } else if self.eat('/') {
                Op::Div
            } else {
                return Ok(v);
            };
            let r = self.power()?;
            v = self.node(start, Node::Bin(op, Box::new(v), Box::new(r)));
        }
    }

    fn power(&mut self) -> Result<Spanned, ExprError> {
        let start = self.i;
        let base = self.unary()?;
        if self.eat('^') {
            let e = self.power()?;
            return Ok(self.node(start, Node::Bin(Op::Pow, Box::new(base), Box::new(e))));
        }
        Ok(base)
    }

    fn unary(&mut self) -> Result<Spanned, ExprError> {
        let start = self.i;
        if self.eat('-') {
            let a = self.unary()?;
            return Ok(self.node(start, Node::Neg(Box::new(a))));
        }
        if self.eat('+') {
            return self.unary();
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Spanned, ExprError> {
        let start = self.i;
        let Some(t) = self.peek().cloned() else {
            return Err(ExprError::Syntax(words::THE_VALUE_ENDS_TOO_SOON.into()));
        };
        self.i += 1;
        match t {
            Tok::Num(n) => Ok(self.node(start, Node::Num(n))),
            Tok::Op('(') => {
                let v = self.expr()?;
                if !self.eat(')') {
                    return Err(ExprError::Syntax(words::MISSING.into()));
                }
                Ok(self.node(start, Node::Group(Box::new(v))))
            }
            Tok::Ident(name) => {
                if self.eat('(') {
                    let mut args = Vec::new();
                    if !self.eat(')') {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(')') {
                                break;
                            }
                            if !self.eat(',') {
                                return Err(ExprError::Syntax(words::name_is_not_closed(&name)));
                            }
                        }
                    }
                    if !FUNCTIONS.contains(&name.as_str()) {
                        return Err(ExprError::Syntax(words::name_is_not_a_function(&name)));
                    }
                    return Ok(self.node(start, Node::Call(name, args)));
                }
                if name == "pi" {
                    return Ok(self.node(start, Node::Num(std::f64::consts::PI)));
                }
                if Unit::parse(&name).is_some() {
                    return Err(ExprError::Syntax(words::name_needs_a_number_before_it(
                        &name,
                    )));
                }
                Ok(self.node(start, Node::Name(name)))
            }
            Tok::UnitSym(c) => Err(ExprError::Syntax(words::c_needs_a_number_before_it(&c))),
            Tok::Op(c) => Err(ExprError::Syntax(words::expected_a_number_at_c(&c))),
        }
    }
}

// ------------------------------------------------------------ evaluation

impl Expr {
    /// Every variable it names, in order of first use.
    pub fn names(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.walk(&mut |e| {
            if let Expr::Name(n) = e
                && !out.contains(n)
            {
                out.push(n.clone());
            }
        });
        out
    }

    fn walk(&self, f: &mut impl FnMut(&Expr)) {
        f(self);
        match self {
            Expr::Num(_) | Expr::Name(_) => {}
            Expr::Neg(a) | Expr::Unit(a, _) => a.walk(f),
            Expr::Bin(_, a, b) => {
                a.walk(f);
                b.walk(f);
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.walk(f)),
        }
    }

    /// Whether it names a variable: a field with such a text follows the
    /// variable (it is bound), any other is a value.
    pub fn is_bound(&self) -> bool {
        !self.names().is_empty()
    }

    /// Its value in internal units, `lookup` giving each variable's.
    pub fn eval(&self, lookup: &dyn Fn(&str) -> Option<f64>) -> Result<f64, ExprError> {
        let v = self.eval_inner(lookup)?;
        if !v.is_finite() {
            return Err(ExprError::Math(words::THAT_IS_NOT_A_FINITE_NUMBER.into()));
        }
        Ok(v)
    }

    fn eval_inner(&self, lookup: &dyn Fn(&str) -> Option<f64>) -> Result<f64, ExprError> {
        Ok(match self {
            Expr::Num(n) => *n,
            Expr::Name(n) => lookup(n).ok_or_else(|| ExprError::Unknown(n.clone()))?,
            Expr::Neg(a) => -a.eval_inner(lookup)?,
            Expr::Unit(a, u) => a.eval_inner(lookup)? * u.factor(),
            Expr::Bin(op, a, b) => {
                let (a, b) = (a.eval_inner(lookup)?, b.eval_inner(lookup)?);
                match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div if b == 0.0 => {
                        return Err(ExprError::Math(words::DIVISION_BY_ZERO.into()));
                    }
                    Op::Div => a / b,
                    Op::Pow => a.powf(b),
                }
            }
            Expr::Call(name, args) => {
                let v: Vec<f64> = args
                    .iter()
                    .map(|a| a.eval_inner(lookup))
                    .collect::<Result<_, _>>()?;
                let one = || {
                    if v.len() == 1 {
                        Ok(v[0])
                    } else {
                        Err(ExprError::Syntax(words::name_takes_one_value(name)))
                    }
                };
                match name.as_str() {
                    "abs" => one()?.abs(),
                    "sqrt" => {
                        let x = one()?;
                        if x < 0.0 {
                            return Err(ExprError::Math(
                                words::A_SQUARE_ROOT_TAKES_A_NUMBER.into(),
                            ));
                        }
                        x.sqrt()
                    }
                    "round" => one()?.round(),
                    "floor" => one()?.floor(),
                    "ceil" => one()?.ceil(),
                    "sin" => one()?.to_radians().sin(),
                    "cos" => one()?.to_radians().cos(),
                    "tan" => one()?.to_radians().tan(),
                    "min" | "max" if v.is_empty() => {
                        return Err(ExprError::Syntax(words::name_needs_a_value(name)));
                    }
                    "min" => v.iter().copied().fold(f64::INFINITY, f64::min),
                    "max" => v.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    _ => {
                        return Err(ExprError::Syntax(words::name_is_not_a_function(name)));
                    }
                }
            }
        })
    }

    /// The kind its units and variables say, if any (`None`: a plain
    /// number, the field's own unit).
    pub fn kind(&self, var_kind: &dyn Fn(&str) -> Option<Kind>) -> Option<Kind> {
        match self {
            Expr::Num(_) => None,
            Expr::Name(n) => var_kind(n).filter(|k| *k != Kind::Number),
            Expr::Neg(a) => a.kind(var_kind),
            Expr::Unit(_, u) => Some(u.kind()),
            Expr::Bin(Op::Div, a, b) => match (a.kind(var_kind), b.kind(var_kind)) {
                (Some(x), Some(y)) if x == y => Some(Kind::Number),
                (x, _) => x,
            },
            Expr::Bin(Op::Pow, a, _) => a.kind(var_kind),
            Expr::Bin(_, a, b) => a.kind(var_kind).or_else(|| b.kind(var_kind)),
            Expr::Call(name, args) => match name.as_str() {
                "sin" | "cos" | "tan" | "sqrt" => Some(Kind::Number),
                _ => args.iter().find_map(|a| a.kind(var_kind)),
            },
        }
    }

    /// The first unit of the wrong kind for a field of `kind`, as an error.
    pub fn check_units(&self, kind: Kind) -> Result<(), ExprError> {
        let mut bad = None;
        self.walk(&mut |e| {
            if let Expr::Unit(_, u) = e
                && kind != Kind::Number
                && u.kind() != kind
                && bad.is_none()
            {
                bad = Some(*u);
            }
        });
        match bad {
            Some(u) => Err(ExprError::Unit(match kind {
                Kind::Length => words::word_is_an_angles_unit_this(u.word()),
                _ => words::word_is_a_lengths_unit_this(u.word()),
            })),
            None => Ok(()),
        }
    }
}

/// Parses and evaluates `text` for a field of `kind`; a name that is not a
/// variable is an error. What [`crate::units`]-aware fields call.
pub fn value_of(
    text: &str,
    kind: Kind,
    lookup: &dyn Fn(&str) -> Option<f64>,
) -> Result<f64, ExprError> {
    let e = parse(text)?;
    e.check_units(kind)?;
    e.eval(lookup)
}

/// A variable's value among others, following names through them and
/// refusing cycles: `source(name)` gives a variable's text.
pub fn eval_variable(
    name: &str,
    source: &dyn Fn(&str) -> Option<String>,
) -> Result<f64, ExprError> {
    fn go(
        name: &str,
        source: &dyn Fn(&str) -> Option<String>,
        stack: &mut Vec<String>,
    ) -> Result<f64, ExprError> {
        if stack.iter().any(|s| s == name) {
            return Err(ExprError::Cycle(stack[0].clone()));
        }
        let text = source(name).ok_or_else(|| ExprError::Unknown(name.into()))?;
        let e = parse(&text)?;
        stack.push(name.into());
        let err = std::cell::RefCell::new(None);
        let stack_cell = std::cell::RefCell::new(std::mem::take(stack));
        let v = e.eval(&|n| {
            let mut st = stack_cell.borrow_mut();
            match go(n, source, &mut st) {
                Ok(v) => Some(v),
                Err(x) => {
                    err.borrow_mut().get_or_insert(x);
                    None
                }
            }
        });
        *stack = stack_cell.into_inner();
        stack.pop();
        match (v, err.into_inner()) {
            (_, Some(e)) => Err(e),
            (v, None) => v,
        }
    }
    go(name, source, &mut Vec::new())
}

/// The variable's kind among others (its units, else what it names).
pub fn kind_of_variable(name: &str, source: &dyn Fn(&str) -> Option<String>) -> Kind {
    fn go(name: &str, source: &dyn Fn(&str) -> Option<String>, depth: usize) -> Option<Kind> {
        if depth > 32 {
            return None;
        }
        let e = parse(&source(name)?).ok()?;
        e.kind(&|n| go(n, source, depth + 1))
    }
    go(name, source, 0).unwrap_or(Kind::Number)
}

/// `text` with every use of the variable `from` named `to`, the rest kept
/// as typed (units and function names are not variables).
pub fn rename(text: &str, from: &str, to: &str) -> String {
    let Ok(tokens) = lex(text
        .trim_start()
        .strip_prefix('=')
        .unwrap_or(text.trim_start()))
    else {
        return text.to_owned();
    };
    // spans are into the text after a leading `=` and whitespace
    let skip = text.len()
        - text
            .trim_start()
            .strip_prefix('=')
            .unwrap_or(text.trim_start())
            .len();
    let mut out = String::new();
    let mut last = 0;
    for (k, (tok, span)) in tokens.iter().enumerate() {
        let Tok::Ident(name) = tok else { continue };
        if name != from {
            continue;
        }
        let after_value = k > 0 && matches!(tokens[k - 1].0, Tok::Num(_) | Tok::Op(')'));
        if after_value && Unit::parse(name).is_some() {
            continue;
        }
        if tokens.get(k + 1).is_some_and(|t| t.0 == Tok::Op('(')) {
            continue;
        }
        let (a, b) = (span.start + skip, span.end + skip);
        out.push_str(&text[last..a]);
        out.push_str(to);
        last = b;
    }
    out.push_str(&text[last..]);
    out
}

/// Where `text` names variables: the bytes of each name in it, in order,
/// for a field to colour (`cad-ui`'s `expression_view`). As `rename`
/// reads it: a unit, a function and `pi` are not names, and neither is a
/// word where only a unit can stand, after a number or a `)`. A text still
/// being typed is read as far as it goes; one the lexer refuses has none.
pub fn name_spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let body = text.trim_start();
    let body = body.strip_prefix('=').unwrap_or(body);
    let skip = text.len() - body.len();
    let Ok(tokens) = lex(body) else {
        return Vec::new();
    };
    tokens
        .iter()
        .enumerate()
        .filter(|(k, (tok, _))| {
            let Tok::Ident(name) = tok else { return false };
            let after_value = *k > 0 && matches!(tokens[k - 1].0, Tok::Num(_) | Tok::Op(')'));
            let called = tokens.get(k + 1).is_some_and(|t| t.0 == Tok::Op('('));
            !after_value && !called && name != "pi" && Unit::parse(name).is_none()
        })
        .map(|(_, (_, span))| span.start + skip..span.end + skip)
        .collect()
}

/// Whether `text` names `name`.
pub fn uses(text: &str, name: &str) -> bool {
    parse(text).is_ok_and(|e| e.names().iter().any(|n| n == name))
}

/// A number to up to `decimals` places, no trailing zeros: how
/// `units::Units` writes one. A value with a unit is written by its
/// document's `Units` (`show`, `number`, `field`), never with this alone.
pub fn format_number(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        &s
    };
    if s == "-0" { "0".into() } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(n: &str) -> Option<f64> {
        match n {
            "width" => Some(40.0),
            "angle" => Some(30.0),
            "n" => Some(6.0),
            _ => None,
        }
    }

    fn v(s: &str) -> f64 {
        value_of(s, Kind::Length, &vars).unwrap()
    }

    #[test]
    fn numbers_units_and_arithmetic_as_typed_values_always_were() {
        assert_eq!(v("12"), 12.0);
        assert_eq!(v(" 12.5mm "), 12.5);
        assert_eq!(v("1/2in"), 12.7);
        assert!((v("2in*3") - 152.4).abs() < 1e-9);
        assert_eq!(v("10mm+1in"), 35.4);
        assert_eq!(v("(1/2)in"), 12.7);
        assert_eq!(v("=40/2"), 20.0);
        assert_eq!(v("10+2.5*2"), 15.0);
        assert_eq!(v("2cm"), 20.0);
        assert_eq!(v("1\""), 25.4);
        assert_eq!(v("2^3"), 8.0);
        assert_eq!(value_of("30", Kind::Angle, &vars).unwrap(), 30.0);
        assert_eq!(value_of("30°", Kind::Angle, &vars).unwrap(), 30.0);
        assert!((value_of("1rad", Kind::Angle, &vars).unwrap() - 57.29577951308232).abs() < 1e-9);
        assert!(value_of("12kg", Kind::Length, &vars).is_err());
        assert!(value_of("12 +", Kind::Length, &vars).is_err());
        assert!(value_of("", Kind::Length, &vars).is_err());
        assert!(value_of("1/0", Kind::Length, &vars).is_err());
        assert!(matches!(
            value_of("30deg", Kind::Length, &vars),
            Err(ExprError::Unit(_))
        ));
        assert!(matches!(
            value_of("3mm", Kind::Angle, &vars),
            Err(ExprError::Unit(_))
        ));
    }

    /// A number written with an exponent reads as
    /// FreeCAD reads it (`[eE][-+]?[0-9]+` after the digits, its lexer's
    /// EXPO), which CSV files, scripts and pasted values write; an `e` with
    /// no digits after it is not an exponent.
    #[test]
    fn a_number_may_be_written_with_an_exponent() {
        assert_eq!(v("1e-3"), 0.001);
        assert_eq!(v("2.5E6"), 2.5e6);
        assert_eq!(v("1e+2"), 100.0);
        assert_eq!(v("1.5e0"), 1.5);
        assert_eq!(v("5e-1mm"), 0.5);
        assert_eq!(v("-2e2"), -200.0);
        assert_eq!(v(".5e1"), 5.0);
        assert_eq!(v("1e3/2"), 500.0);
        assert_eq!(v("=2e1*width"), 800.0);
        assert_eq!(value_of("1.5E1deg", Kind::Angle, &vars).unwrap(), 15.0);
        for bad in ["2e", "2E", "2e+", "2e-", "2e-x", "1e5e5", "2 e3"] {
            assert!(value_of(bad, Kind::Length, &vars).is_err(), "{bad}");
        }
        assert!(matches!(
            value_of("1e999", Kind::Length, &vars),
            Err(ExprError::Math(_))
        ));
        // a variable's text, and renames: the exponent is no name
        let src = |n: &str| (n == "w").then(|| "1e1".to_owned());
        assert_eq!(eval_variable("w", &src), Ok(10.0));
        assert_eq!(rename("=e1 + 2e1", "e1", "x"), "=x + 2e1");
        assert!(!uses("=2e1", "e1"));
    }

    #[test]
    fn names_bind_and_evaluate() {
        assert_eq!(v("=width/2"), 20.0);
        assert_eq!(v("width / 2 + 5"), 25.0);
        assert_eq!(v("=max(width, 50mm)"), 50.0);
        assert!((v("=sin(angle)*width") - 20.0).abs() < 1e-9);
        assert!((v("=2*pi") - std::f64::consts::TAU).abs() < 1e-12);
        assert_eq!(
            value_of("=Width", Kind::Length, &vars),
            Err(ExprError::Unknown("Width".into())),
            "case-sensitive"
        );
        assert!(parse("=width/2").unwrap().is_bound());
        assert!(!parse("=40/2").unwrap().is_bound());
        assert_eq!(parse("a + b*a").unwrap().names(), vec!["a", "b"]);
        assert!(parse("foo(2)").is_err());
        assert!(parse("in").is_err(), "a unit alone");
    }

    #[test]
    fn variables_follow_each_other_and_refuse_cycles() {
        let src = |n: &str| -> Option<String> {
            Some(
                match n {
                    "width" => "40",
                    "half" => "=width/2",
                    "quarter" => "=half/2",
                    "a" => "=b+1",
                    "b" => "=a",
                    "inch" => "1in",
                    "turn" => "=90deg",
                    "ratio" => "=width/half",
                    _ => return None,
                }
                .into(),
            )
        };
        assert_eq!(eval_variable("quarter", &src), Ok(10.0));
        assert!(matches!(eval_variable("a", &src), Err(ExprError::Cycle(_))));
        assert_eq!(kind_of_variable("inch", &src), Kind::Length);
        assert_eq!(kind_of_variable("turn", &src), Kind::Angle);
        assert_eq!(kind_of_variable("width", &src), Kind::Number);
        assert_eq!(kind_of_variable("ratio", &src), Kind::Number);
        let mm = crate::units::Units::MM;
        assert_eq!(mm.show(12.5, Kind::Length.into()), "12.5 mm");
        assert_eq!(mm.show(30.0, Kind::Angle.into()), "30°");
        assert_eq!(mm.show(1.0 / 3.0, Kind::Number.into()), "0.333");
    }

    #[test]
    fn renaming_touches_only_the_variable() {
        assert_eq!(rename("=width/2", "width", "w"), "=w/2");
        assert_eq!(
            rename("= width + width_2 * width", "width", "plate"),
            "= plate + width_2 * plate"
        );
        // a unit and a function are not the variable
        assert_eq!(rename("=2in + in_x", "in", "inch"), "=2in + in_x");
        assert_eq!(rename("=max(a, 2)", "max", "top"), "=max(a, 2)");
        assert!(uses("=half*2", "half"));
        assert!(!uses("=halfway*2", "half"));
        // names of any script: `30°` is still a unit after a number
        assert_eq!(rename("=länge/2 + 30°", "länge", "幅"), "=幅/2 + 30°");
        assert!(uses("=幅*2", "幅"));
    }

    #[test]
    fn names_are_checked() {
        assert!(name_problem("width").is_none());
        assert!(name_problem("_w2").is_none());
        assert!(name_problem("2w").is_some());
        assert!(name_problem("a-b").is_some());
        assert!(name_problem("in").is_some());
        assert!(name_problem("material").is_some());
        assert!(name_problem("").is_some());
        // letters of any script, not symbols
        assert!(name_problem("länge").is_none());
        assert!(name_problem("幅").is_none());
        assert!(name_problem("Straße_2").is_none());
        assert!(name_problem("°c").is_some());
    }
}
