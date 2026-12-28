//! `{{...}}` in text: names in the
//! case the user writes them, case-sensitive, and expressions inside the
//! braces (`{{width / 2}}`, `{{"REV " + revision}}`). One resolver walks a
//! chain of scopes, innermost first: the dimension, the view, the sheet,
//! the drawing, the model the view shows, the system. An unknown name is
//! never silent: the text keeps the literal `{{name}}` and the problem is
//! reported, for the editor and the drawing check.
//!
//! The one way braces are filled in anywhere: a drawing's text
//! (`cad_drawing::vars`, which is this module) and a model's text
//! properties (`crate::properties`), so `{{width}}` comes
//! to the same text in both. A rename of a name in braces is
//! [`rename_in_text`], for the same reason.

use cad_words::core::text_vars as words;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
}

impl Value {
    fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            Value::Text(t) => t.trim().parse().ok(),
        }
    }

    /// As text, numbers with up to `precision` decimals and no trailing
    /// zeros.
    pub fn show(&self, precision: u8) -> String {
        match self {
            Value::Number(n) => format_number(*n, precision, true),
            Value::Text(t) => t.clone(),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.show(6))
    }
}

/// `n` with `precision` decimals, trailing zeros dropped when `trim`.
pub fn format_number(n: f64, precision: u8, trim: bool) -> String {
    let n = if n.abs() < 0.5 * 10f64.powi(-(precision as i32)) {
        0.0
    } else {
        n
    };
    let mut s = format!("{:.*}", precision as usize, n);
    if trim && s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".into() } else { s }
}

/// One scope's names: what each is, and where it comes from (shown in
/// autocomplete: "Showcase · property").
#[derive(Clone, Debug, Default)]
pub struct Scope {
    pub label: String,
    /// Name to (value or expression source, description).
    pub entries: BTreeMap<String, Entry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub value: EntryValue,
    pub description: String,
    /// Read but never offered: a name a part's variable had before a
    /// rename, which a drawing closed meanwhile still says.
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryValue {
    Value(Value),
    /// A user variable's text, evaluated on use (it may name others).
    Expr(String),
}

impl Scope {
    pub fn new(label: impl Into<String>) -> Self {
        Scope {
            label: label.into(),
            entries: BTreeMap::new(),
        }
    }

    pub fn value(&mut self, name: &str, v: Value, description: &str) -> &mut Self {
        self.entries.insert(
            name.into(),
            Entry {
                value: EntryValue::Value(v),
                description: description.into(),
                hidden: false,
            },
        );
        self
    }

    /// A name that reads `v` but is never suggested nor taken as a
    /// built-in: what a part's variable was called before a rename.
    pub fn former(&mut self, name: &str, v: Value, description: &str) -> &mut Self {
        self.entries.insert(
            name.into(),
            Entry {
                value: EntryValue::Value(v),
                description: description.into(),
                hidden: true,
            },
        );
        self
    }

    pub fn text(&mut self, name: &str, v: impl Into<String>, description: &str) -> &mut Self {
        self.value(name, Value::Text(v.into()), description)
    }

    pub fn number(&mut self, name: &str, v: f64, description: &str) -> &mut Self {
        self.value(name, Value::Number(v), description)
    }

    /// A user variable: its value may be an expression (`=width/2`) or
    /// plain text.
    pub fn user(&mut self, name: &str, source: &str, description: &str) -> &mut Self {
        self.entries.insert(
            name.into(),
            Entry {
                value: EntryValue::Expr(source.into()),
                description: description.into(),
                hidden: false,
            },
        );
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Unknown(String),
    Syntax(String),
    Cycle(String),
    Math(String),
}

/// "{n} refers to itself", for a caller that words the name itself.
pub(crate) fn refers_to_itself(n: &str) -> cad_words::Text {
    words::n_refers_to_itself(n)
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Unknown(n) => write!(f, "{}", words::nothing_is_called_n(n)),
            Problem::Syntax(m) => write!(f, "{m}"),
            Problem::Cycle(n) => write!(f, "{}", words::n_refers_to_itself(n)),
            Problem::Math(m) => write!(f, "{m}"),
        }
    }
}

/// A chain of scopes, innermost first.
#[derive(Clone, Debug, Default)]
pub struct Resolver {
    pub scopes: Vec<Scope>,
    /// Decimals numbers show with.
    pub precision: u8,
}

/// A suggestion for `{{` autocomplete.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub name: String,
    pub value: String,
    pub source: String,
    pub description: String,
}

/// The `{{` being typed at the end of `before` (the text before the
/// caret): the name typed so far, for suggestions.
pub fn variable_prefix(before: &str) -> Option<String> {
    let open = before.rfind("{{")?;
    if before[open..].contains("}}") {
        return None;
    }
    let prefix = &before[open + 2..];
    is_name(prefix)
        .then(|| prefix.to_owned())
        .or_else(|| prefix.is_empty().then(String::new))
}

/// `text` with the `{{` being typed before `caret` completed as
/// `{{name}}` (and what was already typed of it after the caret replaced):
/// the new text and caret.
pub fn complete_variable(text: &str, caret: usize, name: &str) -> (String, usize) {
    let before = &text[..caret];
    let Some(open) = before.rfind("{{") else {
        return (text.to_owned(), caret);
    };
    let mut out = text[..open].to_owned();
    out.push_str(&format!("{{{{{name}}}}}"));
    let at = out.len();
    let rest = &text[caret..];
    let rest = rest.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_');
    out.push_str(rest.strip_prefix("}}").unwrap_or(rest));
    (out, at)
}

/// Text with its variables replaced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rendered {
    pub text: String,
    pub problems: Vec<Problem>,
}

impl Resolver {
    pub fn new(precision: u8) -> Self {
        Resolver {
            scopes: Vec::new(),
            precision,
        }
    }

    pub fn with(mut self, scope: Scope) -> Self {
        self.scopes.push(scope);
        self
    }

    /// Adds a scope inside the current ones (it wins over them).
    pub fn inner(&self, scope: Scope) -> Resolver {
        let mut r = self.clone();
        r.scopes.insert(0, scope);
        r
    }

    /// Finds `name`, innermost scope first. A variable being evaluated
    /// that names itself means the next one out: a title block field
    /// `title` whose default is `{{title}}` shows the model's title.
    fn lookup(&self, name: &str, stack: &mut Vec<String>) -> Result<Value, Problem> {
        // `stack` holds "name@scope" for variables being evaluated.
        let from = stack
            .iter()
            .filter_map(|s| s.rsplit_once('@'))
            .filter(|(n, _)| *n == name)
            .filter_map(|(_, i)| i.parse::<usize>().ok())
            .max()
            .map(|i| i + 1)
            .unwrap_or(0);
        for (i, scope) in self.scopes.iter().enumerate().skip(from) {
            let Some(e) = scope.entries.get(name) else {
                continue;
            };
            return match &e.value {
                EntryValue::Value(v) => Ok(v.clone()),
                EntryValue::Expr(src) => {
                    let key = format!("{name}@{i}");
                    if stack.contains(&key) || stack.len() > 64 {
                        return Err(Problem::Cycle(name.into()));
                    }
                    stack.push(key);
                    let v = self.variable_value(src, stack);
                    stack.pop();
                    v
                }
            };
        }
        if from > 0 {
            return Err(Problem::Cycle(name.into()));
        }
        Err(Problem::Unknown(name.into()))
    }

    /// A variable's value: `=expr` (or anything that parses as a number)
    /// evaluates; other text is itself, with its own `{{...}}` filled in.
    fn variable_value(&self, src: &str, stack: &mut Vec<String>) -> Result<Value, Problem> {
        let t = src.trim();
        if let Some(e) = t.strip_prefix('=') {
            return self.eval_with(e, stack);
        }
        if let Ok(n) = t.parse::<f64>() {
            return Ok(Value::Number(n));
        }
        let r = self.render_with(t, stack);
        match r.problems.into_iter().next() {
            Some(p) => Err(p),
            None => Ok(Value::Text(r.text)),
        }
    }

    pub fn eval(&self, expr: &str) -> Result<Value, Problem> {
        self.eval_with(expr, &mut Vec::new())
    }

    fn eval_with(&self, expr: &str, stack: &mut Vec<String>) -> Result<Value, Problem> {
        let tokens = lex(expr)?;
        let mut p = Parser {
            tokens,
            pos: 0,
            r: self,
            stack,
        };
        let v = p.expr()?;
        if p.pos != p.tokens.len() {
            return Err(Problem::Syntax(
                words::unexpected_pos_in(expr, &(p.tokens[p.pos])).to_string(),
            ));
        }
        Ok(v)
    }

    /// Fills in every `{{...}}`. What cannot be filled stays as written.
    pub fn render(&self, text: &str) -> Rendered {
        self.render_with(text, &mut Vec::new())
    }

    fn render_with(&self, text: &str, stack: &mut Vec<String>) -> Rendered {
        let mut out = Rendered::default();
        let mut rest = text;
        while let Some(start) = rest.find("{{") {
            out.text.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else {
                out.text.push_str(&rest[start..]);
                out.problems
                    .push(Problem::Syntax(words::A_IS_NOT_CLOSED.text().into()));
                return out;
            };
            let inner = &after[..end];
            match self.eval_with(inner, stack) {
                Ok(v) => out.text.push_str(&v.show(self.precision)),
                Err(p) => {
                    out.text.push_str(&rest[start..start + 2 + end + 2]);
                    out.problems.push(p);
                }
            }
            rest = &after[end + 2..];
        }
        out.text.push_str(rest);
        out
    }

    /// Names starting with `prefix` (case-insensitive match, so typing
    /// `mat` finds `material`), innermost scope first; a name shadowed by
    /// an inner scope is listed once.
    pub fn suggest(&self, prefix: &str) -> Vec<Suggestion> {
        let lower = prefix.to_lowercase();
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for scope in &self.scopes {
            for (name, e) in &scope.entries {
                if e.hidden
                    || !name.to_lowercase().starts_with(&lower)
                    || !seen.insert(name.clone())
                {
                    continue;
                }
                let value = match self.lookup(name, &mut Vec::new()) {
                    Ok(v) => v.show(self.precision),
                    Err(p) => format!("({p})"),
                };
                out.push(Suggestion {
                    name: name.clone(),
                    value,
                    source: scope.label.clone(),
                    description: e.description.clone(),
                });
            }
        }
        // Names with a value first: an unset property is rarely the one
        // wanted.
        out.sort_by_key(|s| s.value.is_empty());
        out
    }

    /// Whether a name is taken by a scope other than the user's: built-ins
    /// are reserved, so a user variable never claims to override one.
    pub fn is_builtin(&self, name: &str, user_scope: &str) -> bool {
        self.scopes
            .iter()
            .filter(|s| s.label != user_scope)
            .any(|s| s.entries.get(name).is_some_and(|e| !e.hidden))
    }
}

/// Every `{{name}}` a text uses, for "where used".
pub fn names_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        if let Ok(tokens) = lex(&after[..end]) {
            for t in tokens {
                if let Tok::Ident(n) = t
                    && !out.contains(&n)
                {
                    out.push(n);
                }
            }
        }
        rest = &after[end + 2..];
    }
    out
}

/// `text` with `from` called `to` inside each `{{...}}`: names only, not
/// quoted text nor a function called so.
pub fn rename_in_text(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        out.push_str(&rest[..start + 2]);
        out.push_str(&rename_names(&after[..end], from, to));
        out.push_str("}}");
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

fn rename_names(inner: &str, from: &str, to: &str) -> String {
    let cs: Vec<char> = inner.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '"' || c == '\'' {
            let q = c;
            out.push(c);
            i += 1;
            while i < cs.len() && cs[i] != q {
                out.push(cs[i]);
                i += 1;
            }
            if i < cs.len() {
                out.push(cs[i]);
                i += 1;
            }
        } else if c.is_alphabetic() || c == '_' {
            let st = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let word: String = cs[st..i].iter().collect();
            let call = cs[i..].iter().find(|c| !c.is_whitespace()) == Some(&'(');
            let after_digit = st > 0 && cs[st - 1].is_ascii_digit();
            if word == from && !call && !after_digit {
                out.push_str(to);
            } else {
                out.push_str(&word);
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// A valid name: a letter or underscore, then letters, digits, underscores.
pub fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some(ch) if ch.is_alphabetic() || ch == '_')
        && c.all(|ch| ch.is_alphanumeric() || ch == '_')
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    Op(char),
}

impl fmt::Display for Tok {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Tok::Num(n) => write!(f, "{n}"),
            Tok::Str(s) => write!(f, "\"{s}\""),
            Tok::Ident(s) => write!(f, "{s}"),
            Tok::Op(c) => write!(f, "{c}"),
        }
    }
}

fn lex(s: &str) -> Result<Vec<Tok>, Problem> {
    let mut out = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let st = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                i += 1;
            }
            if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                let save = i;
                i += 1;
                if i < cs.len() && (cs[i] == '+' || cs[i] == '-') {
                    i += 1;
                }
                if i < cs.len() && cs[i].is_ascii_digit() {
                    while i < cs.len() && cs[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    i = save;
                }
            }
            let t: String = cs[st..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| {
                Problem::Syntax(words::t_is_not_a_number(&t).to_string())
            })?));
        } else if c.is_alphabetic() || c == '_' {
            let st = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(cs[st..i].iter().collect()));
        } else if c == '"' || c == '\'' {
            let q = c;
            i += 1;
            let st = i;
            while i < cs.len() && cs[i] != q {
                i += 1;
            }
            if i >= cs.len() {
                return Err(Problem::Syntax(words::A_QUOTE_IS_NOT_CLOSED.text().into()));
            }
            out.push(Tok::Str(cs[st..i].iter().collect()));
            i += 1;
        } else if "+-*/^%(),".contains(c) {
            out.push(Tok::Op(c));
            i += 1;
        } else {
            return Err(Problem::Syntax(
                words::c_cannot_be_used_here(&c).to_string(),
            ));
        }
    }
    if out.is_empty() {
        return Err(Problem::Syntax(words::IS_EMPTY.text().into()));
    }
    Ok(out)
}

struct Parser<'a, 's> {
    tokens: Vec<Tok>,
    pos: usize,
    r: &'a Resolver,
    stack: &'s mut Vec<String>,
}

impl Parser<'_, '_> {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Op(c)) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Result<Value, Problem> {
        let mut v = self.term()?;
        loop {
            if self.eat('+') {
                let w = self.term()?;
                v = match (v.as_number(), w.as_number(), &v, &w) {
                    (Some(a), Some(b), Value::Number(_), _)
                    | (Some(a), Some(b), _, Value::Number(_)) => Value::Number(a + b),
                    _ => Value::Text(format!(
                        "{}{}",
                        v.show(self.r.precision),
                        w.show(self.r.precision)
                    )),
                };
            } else if self.eat('-') {
                let w = self.term()?;
                v = Value::Number(num(&v)? - num(&w)?);
            } else {
                return Ok(v);
            }
        }
    }

    fn term(&mut self) -> Result<Value, Problem> {
        let mut v = self.power()?;
        loop {
            if self.eat('*') {
                v = Value::Number(num(&v)? * num(&self.power()?)?);
            } else if self.eat('/') {
                let d = num(&self.power()?)?;
                if d == 0.0 {
                    return Err(Problem::Math(words::DIVISION_BY_ZERO.text().into()));
                }
                v = Value::Number(num(&v)? / d);
            } else if self.eat('%') {
                let d = num(&self.power()?)?;
                if d == 0.0 {
                    return Err(Problem::Math(words::DIVISION_BY_ZERO.text().into()));
                }
                v = Value::Number(num(&v)?.rem_euclid(d));
            } else {
                return Ok(v);
            }
        }
    }

    fn power(&mut self) -> Result<Value, Problem> {
        let base = self.unary()?;
        if self.eat('^') {
            let e = self.power()?;
            return Ok(Value::Number(num(&base)?.powf(num(&e)?)));
        }
        Ok(base)
    }

    fn unary(&mut self) -> Result<Value, Problem> {
        if self.eat('-') {
            return Ok(Value::Number(-num(&self.unary()?)?));
        }
        if self.eat('+') {
            return self.unary();
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Value, Problem> {
        let Some(t) = self.peek().cloned() else {
            return Err(Problem::Syntax(
                words::THE_EXPRESSION_ENDS_TOO_SOON.text().into(),
            ));
        };
        self.pos += 1;
        match t {
            Tok::Num(n) => Ok(Value::Number(n)),
            Tok::Str(s) => Ok(Value::Text(s)),
            Tok::Op('(') => {
                let v = self.expr()?;
                if !self.eat(')') {
                    return Err(Problem::Syntax(words::A_IS_NOT_CLOSED_2.text().into()));
                }
                Ok(v)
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
                                return Err(Problem::Syntax(
                                    words::name_is_not_closed(&name).to_string(),
                                ));
                            }
                        }
                    }
                    return call(&name, &args);
                }
                if name == "pi" && !self.has(&name) {
                    return Ok(Value::Number(std::f64::consts::PI));
                }
                self.r.lookup(&name, self.stack)
            }
            Tok::Op(c) => Err(Problem::Syntax(
                words::c_cannot_start_a_value(&c).to_string(),
            )),
        }
    }

    fn has(&self, name: &str) -> bool {
        self.r.scopes.iter().any(|s| s.entries.contains_key(name))
    }
}

fn num(v: &Value) -> Result<f64, Problem> {
    v.as_number()
        .ok_or_else(|| Problem::Math(words::v_is_not_a_number(v).to_string()))
}

fn call(name: &str, args: &[Value]) -> Result<Value, Problem> {
    let n = |i: usize| args.get(i).map(num).unwrap_or(Ok(0.0));
    let deg = std::f64::consts::PI / 180.0;
    let v = match (name, args.len()) {
        ("abs", 1) => n(0)?.abs(),
        ("sqrt", 1) => n(0)?.sqrt(),
        ("round", 1) => n(0)?.round(),
        ("round", 2) => {
            let k = 10f64.powi(n(1)? as i32);
            (n(0)? * k).round() / k
        }
        ("floor", 1) => n(0)?.floor(),
        ("ceil", 1) => n(0)?.ceil(),
        ("min", k) if k > 0 => args
            .iter()
            .map(num)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .fold(f64::INFINITY, f64::min),
        ("max", k) if k > 0 => args
            .iter()
            .map(num)
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max),
        ("sin", 1) => (n(0)? * deg).sin(),
        ("cos", 1) => (n(0)? * deg).cos(),
        ("tan", 1) => (n(0)? * deg).tan(),
        ("upper", 1) => return Ok(Value::Text(args[0].to_string().to_uppercase())),
        ("lower", 1) => return Ok(Value::Text(args[0].to_string().to_lowercase())),
        _ => {
            return Err(Problem::Syntax(
                words::name_is_not_a_function(name).to_string(),
            ));
        }
    };
    Ok(Value::Number(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolver() -> Resolver {
        let mut dim = Scope::new("Dimension");
        dim.number("dim", 20.0, "the measured value");
        let mut drawing = Scope::new("Drawing");
        drawing
            .user("half", "=width / 2", "")
            .user("label", "REV {{revision}}", "")
            .user("loop_a", "=loop_b", "")
            .user("loop_b", "=loop_a + 1", "")
            .user("revision", "B", "");
        let mut model = Scope::new("Showcase");
        model.number("width", 50.0, "part variable").text(
            "material",
            "Aluminium 6061-T6",
            "property",
        );
        Resolver::new(2).with(dim).with(drawing).with(model)
    }

    #[test]
    fn text_fills_in_names_and_expressions() {
        let r = resolver();
        assert_eq!(r.render("Ø{{dim}} THRU").text, "Ø20 THRU");
        assert_eq!(r.render("{{half}}").text, "25");
        assert_eq!(r.render("{{width/3}}").text, "16.67");
        assert_eq!(r.render("{{label}}").text, "REV B");
        assert_eq!(
            r.render("{{\"MAT: \" + material}}").text,
            "MAT: Aluminium 6061-T6"
        );
        assert_eq!(r.render("{{round(width / 3, 1)}} mm").text, "16.7 mm");
        assert_eq!(r.render("{{ 2 ^ 3 ^ 2 }}").text, "512");
    }

    #[test]
    fn names_are_case_sensitive_and_unknowns_are_reported() {
        let r = resolver();
        let out = r.render("{{Width}} and {{material}}");
        assert_eq!(out.text, "{{Width}} and Aluminium 6061-T6");
        assert_eq!(out.problems, vec![Problem::Unknown("Width".into())]);
        assert!(matches!(
            r.render("{{loop_a}}").problems[0],
            Problem::Cycle(_)
        ));
        assert!(matches!(r.render("{{1/0}}").problems[0], Problem::Math(_)));
        assert!(matches!(
            r.render("{{(1+}}").problems[0],
            Problem::Syntax(_)
        ));
        assert!(!r.render("{{dim").problems.is_empty());
    }

    #[test]
    fn autocomplete_lists_inner_scopes_first_with_values() {
        let r = resolver();
        let s = r.suggest("m");
        assert_eq!(s[0].name, "material");
        assert_eq!(s[0].source, "Showcase");
        assert_eq!(r.suggest("")[0].name, "dim");
        assert_eq!(r.suggest("ha")[0].value, "25");
        assert!(r.is_builtin("width", "Drawing"));
        assert!(!r.is_builtin("half", "Drawing"));
    }

    #[test]
    fn a_field_naming_itself_reads_the_outer_value() {
        let mut sheet = Scope::new("Sheet1");
        sheet
            .user("title", "{{title}}", "field")
            .user("rev", "{{rev}}", "field");
        let mut model = Scope::new("Showcase");
        model.text("title", "Showcase", "property");
        let r = Resolver::new(1).with(sheet).with(model);
        assert_eq!(r.render("{{title}}").text, "Showcase");
        assert!(matches!(r.render("{{rev}}").problems[0], Problem::Cycle(_)));
    }

    #[test]
    fn names_used_are_found() {
        assert_eq!(names_in("{{a}} x {{b + a}} {{c"), vec!["a", "b"]);
        assert!(is_name("max_load") && is_name("MyVariable") && !is_name("2x") && !is_name("a-b"));
        assert_eq!(format_number(12.50, 2, true), "12.5");
        assert_eq!(format_number(12.0, 2, false), "12.00");
        assert_eq!(format_number(-0.0001, 2, true), "0");
    }
}
