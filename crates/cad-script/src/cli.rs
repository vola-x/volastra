//! The command line: one request a run, or a file of them. The app's own
//! executable is it too (`--cli`), so there is nothing else to install.

use crate::message::{Request, Which};
use crate::{actions, reference, socket};
use cad_brand::APP_ID;
use serde_json::{Map, Value};
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::time::Duration;

/// The app's flag that makes it the command line.
pub const FLAG: &str = "--cli";

/// Done.
const DONE: i32 = 0;
/// The app refused, saying why.
const REFUSED: i32 = 1;
/// Nothing was asked: the command line could not be read.
const UNREAD: i32 = 2;
/// The app is not running, stopped, or took longer than was allowed.
const UNREACHED: i32 = 3;

/// How long an answer is waited for unless `--timeout` says: a big part's
/// rebuild takes minutes.
const WAIT: Duration = Duration::from_secs(600);

fn usage() -> String {
    format!(
        "usage: {APP_ID} <action> [first argument] [name=value ...] ['{{json}}'] [--doc <number or name>]\n\
         \x20      {APP_ID} find <words>              what there is of that, in a few lines\n\
         \x20      {APP_ID} tool.get <tool>           what a feature tool is for and takes, with an example\n\
         \x20      {APP_ID} help [action or topic]    what can be asked\n\
         \x20      {APP_ID} run <file.jsonl | ->      a request a line: {{\"do\": action, \"args\": {{...}}, \"doc\"?}}\n\
         \x20      {APP_ID} reference                 all of it, as one page\n\
         options: --doc, --json (lists are text without it), --timeout <seconds>, --app <process number>\n\
         exit: 0 done, 1 refused (why, on stderr), 2 not understood, 3 not running or too slow"
    )
}

/// Runs the command line; the process's exit code.
pub fn main(args: impl Iterator<Item = String>) -> i32 {
    match run(args.collect()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{APP_ID}: {message}");
            UNREAD
        }
    }
}

struct Asked {
    words: Vec<String>,
    doc: Option<Which>,
    limit: Duration,
    app: Option<PathBuf>,
    /// What there is, as JSON too.
    json: bool,
}

fn read_args(args: Vec<String>) -> Result<Asked, String> {
    let mut asked = Asked {
        words: vec![],
        doc: None,
        limit: WAIT,
        app: None,
        json: false,
    };
    // "--doc 3" as one word, which a shell that does not part a variable's
    // words hands over (zsh), and --doc=3
    let mut args = args.into_iter().flat_map(|a| {
        for flag in ["--doc", "--timeout", "--app"] {
            if let Some(v) = a
                .strip_prefix(flag)
                .and_then(|v| v.strip_prefix(['=', ' ']))
                .filter(|v| !v.trim().is_empty())
            {
                return vec![flag.to_owned(), v.trim().to_owned()];
            }
        }
        vec![a]
    });
    while let Some(a) = args.next() {
        let mut value = |flag: &str| args.next().ok_or_else(|| format!("{flag} needs a value"));
        match a.as_str() {
            "--doc" => asked.doc = Some(Which::read(&value("--doc")?)),
            "--timeout" => {
                let v = value("--timeout")?;
                let s: f64 = v
                    .parse()
                    .ok()
                    .filter(|s: &f64| *s > 0.0 && s.is_finite())
                    .ok_or("--timeout is a number of seconds")?;
                asked.limit = Duration::from_secs_f64(s);
            }
            "--json" => asked.json = true,
            // the app's own word for being the command line, given again
            FLAG => {}
            "--app" => {
                let v = value("--app")?;
                let pid = v.parse().map_err(|_| "--app is a process's number")?;
                asked.app = socket::path_of(pid);
            }
            _ => asked.words.push(a),
        }
    }
    Ok(asked)
}

fn run(args: Vec<String>) -> Result<i32, String> {
    let asked = read_args(args)?;
    let mut words = asked.words.iter().map(String::as_str);
    match words.next() {
        None | Some("-h" | "--help") => {
            println!("{}", usage());
            Ok(DONE)
        }
        Some("--version") => {
            println!("{APP_ID} {}", cad_brand::VERSION);
            Ok(DONE)
        }
        Some("help") => {
            let rest: Vec<&str> = words.collect();
            print!("{}", reference::help(&rest));
            if rest.is_empty() {
                println!("\n{}", usage());
            }
            Ok(DONE)
        }
        Some("reference") => {
            print!("{}", reference::page());
            Ok(DONE)
        }
        // an agent's hook, which nothing it does may hold up
        Some("agent") => {
            let is = words.next().unwrap_or_default();
            if crate::agent::Is::read(is).is_some()
                && let Ok(mut to) = connection(&asked)
            {
                let mut args = serde_json::json!({ "is": is });
                if let Some(session) = hook_session() {
                    args["session"] = session.into();
                }
                let _ = to.ask(
                    request(crate::agent::ACTION, args, None),
                    Some(Duration::from_secs(5)),
                );
            }
            Ok(DONE)
        }
        Some("run") => {
            let from = words
                .next()
                .ok_or("run needs a file, or - for what is typed")?;
            let text = read_file(from)?;
            script(&asked, &text)
        }
        Some(action) => {
            let rest: Vec<&str> = words.collect();
            if rest.iter().any(|w| matches!(*w, "--help" | "-h")) {
                print!("{}", reference::help(&[action]));
                return Ok(DONE);
            }
            let Some(found) = actions::find(action) else {
                return Err(format!(
                    "there is no action called {action}{}",
                    reference::alike(action)
                ));
            };
            let args = read_values(&rest, found)?;
            let mut to = match connection(&asked) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{APP_ID}: {e}");
                    return Ok(UNREACHED);
                }
            };
            Ok(ask(&mut to, &asked, action, args, asked.doc.clone()).0)
        }
    }
}

fn connection(asked: &Asked) -> Result<socket::Connection, String> {
    let told = asked
        .app
        .clone()
        .or_else(|| std::env::var_os(crate::SOCKET_VAR).map(PathBuf::from));
    socket::connect(told.as_deref())
}

/// The session a hook is of: what it is handed names it. Nothing else of
/// that is read. One that hands nothing is not waited for.
fn hook_session() -> Option<String> {
    use std::io::IsTerminal as _;
    if std::io::stdin().is_terminal() {
        return None;
    }
    let (told, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::stdin().take(16 << 20).read_to_string(&mut text);
        let _ = told.send(text);
    });
    let text = heard.recv_timeout(Duration::from_secs(2)).ok()?;
    let handed: Value = serde_json::from_str(&text).ok()?;
    Some(handed.get("session_id")?.as_str()?.to_owned())
}

fn request(action: &str, args: Value, doc: Option<Which>) -> Request {
    Request {
        id: 0,
        action: action.to_owned(),
        doc,
        terminal: std::env::var(crate::TERMINAL_VAR)
            .ok()
            .and_then(|t| t.parse().ok()),
        args,
    }
}

/// Asks and prints what came: the exit code, and whether to go on.
fn ask(
    to: &mut socket::Connection,
    asked: &Asked,
    action: &str,
    args: Value,
    doc: Option<Which>,
) -> (i32, bool) {
    match to.ask(request(action, args, doc), Some(asked.limit)) {
        Ok(answer) if answer.ok => {
            let text = (!asked.json)
                .then(|| crate::lay::answer(action, &answer.result))
                .flatten();
            match text {
                Some(text) => {
                    let _ = writeln!(std::io::stdout(), "{text}");
                }
                None => print_result(&answer.result),
            }
            if let Some(said) = answer.said {
                eprintln!("{APP_ID}: {action}: {said}");
            }
            (DONE, true)
        }
        Ok(answer) => {
            let why = answer.error.unwrap_or_else(|| "It was refused".into());
            eprintln!("{APP_ID}: {action}: {why}");
            if let Some(detail) = answer.detail {
                for line in detail.trim().lines() {
                    eprintln!("  {line}");
                }
            }
            (REFUSED, false)
        }
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            eprintln!(
                "{APP_ID}: {action}: still working after {} s (--timeout allows more); it may finish yet, and edit.stop stops a change",
                asked.limit.as_secs_f64()
            );
            (UNREACHED, false)
        }
        Err(e) => {
            eprintln!("{APP_ID}: {action}: {e}");
            (UNREACHED, false)
        }
    }
}

fn print_result(result: &Value) {
    let text = match result {
        Value::Null => return,
        Value::String(s) => s.clone(),
        v => lay_out(v, 0),
    };
    // a reader that went (`| head`) is no failure
    let _ = writeln!(std::io::stdout(), "{text}");
}

/// How long a line of an answer is at most.
const LINE: usize = 110;

/// An answer laid out to be read: what fits on a line on one, the rest an
/// entry a line.
fn lay_out(v: &Value, indent: usize) -> String {
    let v = &rounded(v);
    let flat = serde_json::to_string(v).unwrap_or_default();
    if indent + flat.chars().count() <= LINE {
        return flat;
    }
    let pad = " ".repeat(indent + 2);
    let end = " ".repeat(indent);
    match v {
        Value::Array(list) => {
            let rows: Vec<String> = list
                .iter()
                .map(|v| format!("{pad}{}", lay_out(v, indent + 2)))
                .collect();
            format!("[\n{}\n{end}]", rows.join(",\n"))
        }
        Value::Object(o) => {
            let rows: Vec<String> = o
                .iter()
                .map(|(k, v)| {
                    let k = serde_json::to_string(k).unwrap_or_default();
                    format!("{pad}{k}: {}", lay_out(v, indent + 2))
                })
                .collect();
            format!("{{\n{}\n{end}}}", rows.join(",\n"))
        }
        _ => flat,
    }
}

/// A number to nine places: what is past them is the arithmetic's.
fn rounded(v: &Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap_or(0.0);
            let y = (x * 1e9).round() / 1e9;
            if y.fract() == 0.0 && y.abs() < 1e15 {
                Value::from(y as i64)
            } else {
                Value::from(y)
            }
        }
        Value::Array(list) => Value::Array(list.iter().map(rounded).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), rounded(v))).collect()),
        v => v.clone(),
    }
}

/// A file of requests, a line each, in one connection; stops at the first
/// refused.
fn script(asked: &Asked, text: &str) -> Result<i32, String> {
    let mut to = match connection(asked) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{APP_ID}: {e}");
            return Ok(UNREACHED);
        }
    };
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let n = i + 1;
        let request: Request = serde_json::from_str(line).map_err(|e| format!("line {n}: {e}"))?;
        if actions::find(&request.action).is_none() {
            return Err(format!(
                "line {n}: there is no action called {}",
                request.action
            ));
        }
        let doc = request.doc.or_else(|| asked.doc.clone());
        let (code, on) = ask(&mut to, asked, &request.action, request.args, doc);
        if !on {
            eprintln!("{APP_ID}: stopped at line {n}");
            return Ok(code);
        }
    }
    Ok(DONE)
}

fn read_file(from: &str) -> Result<String, String> {
    if from == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        return Ok(text);
    }
    std::fs::read_to_string(from).map_err(|e| format!("{from}: {e}"))
}

/// An action's arguments: `name=value`s (the value JSON where it reads as
/// JSON, else text; `@file` the file's), objects whole, `-` one typed in; a
/// word or more without a name are its first argument.
fn read_values(words: &[&str], action: &actions::Action) -> Result<Value, String> {
    let mut out = Map::new();
    let mut bare: Vec<&str> = vec![];
    // --name value and --name=value, as other command lines have them; one
    // with no value after it is on
    let mut spelt: Vec<String> = vec![];
    let mut rest = words.iter().peekable();
    while let Some(word) = rest.next() {
        match word.strip_prefix("--").filter(|n| !n.is_empty()) {
            None => spelt.push((*word).to_owned()),
            Some(name) if name.contains('=') => spelt.push(name.to_owned()),
            Some(name) => {
                let value = rest.next_if(|w| {
                    !w.starts_with("--") && !w.starts_with(['{', '@']) && !w.contains('=')
                });
                spelt.push(format!("{name}={}", value.unwrap_or(&"true")));
            }
        }
    }
    for word in spelt.iter().map(String::as_str) {
        let whole = match word.chars().next() {
            Some('{') => Some(word.to_owned()),
            Some('@') => Some(read_file(&word[1..])?),
            Some('-') if word == "-" => Some(read_file("-")?),
            _ => None,
        };
        if let Some(text) = whole {
            match serde_json::from_str(&text) {
                Ok(Value::Object(m)) => out.extend(m),
                Ok(_) => return Err(format!("{word} is not an object")),
                Err(e) => return Err(format!("{word}: {e}")),
            }
            continue;
        }
        let Some((name, value)) = word.split_once('=') else {
            bare.push(word);
            continue;
        };
        let value = match value.strip_prefix('@') {
            Some(file) => read_value(&read_file(file)?),
            None => read_value(value),
        };
        out.insert(name.trim().to_owned(), value);
    }
    if !bare.is_empty() {
        let first = action
            .args
            .first()
            .filter(|a| !out.contains_key(a.name))
            .ok_or_else(|| match action.args.is_empty() {
                true => format!(
                    "{} takes no arguments, and was given {}",
                    action.id, bare[0]
                ),
                false => format!("{} is not name=value, {{json}}, @file or -", bare[0]),
            })?;
        let value = match bare.as_slice() {
            [one] => read_value(one),
            many if first.takes == "names" => many.iter().copied().map(Value::from).collect(),
            many => Value::String(many.join(" ")),
        };
        out.insert(first.name.to_owned(), value);
    }
    Ok(if out.is_empty() {
        Value::Null
    } else {
        Value::Object(out)
    })
}

fn read_value(text: &str) -> Value {
    serde_json::from_str(text.trim()).unwrap_or_else(|_| Value::String(text.to_owned()))
}
