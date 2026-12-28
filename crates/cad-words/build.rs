//! Reads the English catalogue (`locales/en-GB/*.ftl`, and a folder's for each
//! crate, `locales/en-GB/ui/*.ftl`) as the crate compiles.
//! It refuses what would otherwise only show at run time: a file that does not
//! parse, an id used twice, an id outside its file's area, a product's name
//! typed instead of its term. A translation (`locales/de`, `fr`, `it`) is
//! refused for the first and the last alone: a message in it that no longer
//! fits the English is left out, and shows in English. It then writes the constant or function code asks
//! for each message by, so an id or an argument the catalogue does not have
//! does not compile.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::{env, fs};

use fluent_syntax::{ast, parser};

/// Files whose name starts with this give command titles, by command id
/// (`cmd-` and the id, its dots as dashes): `CommandSpec::title` asks for them
/// by the command, so no constant is written for them. A title may have a
/// `.keywords` attribute: the other words the palette finds it by, separated
/// by commas (`CommandSpec::keywords`).
const KEYED: &str = "commands";
/// The one attribute a message may have, and only a command's title.
const KEYWORDS_ATTRIBUTE: &str = "keywords";

/// The terms supplied as the catalogue loads: the products' names, from
/// `cad-brand`, and the system's file browser's (Finder, Explorer).
const BRAND_TERMS: &[&str] = &["app", "apps", "pdm", "link", "files-app"];

/// The translations: each a folder beside the English one, with its files
/// under the same names, and the list of sources it is written as.
const TRANSLATIONS: &[(&str, &str)] = &[("de", "DE"), ("fr", "FR"), ("it", "IT")];

/// Rust's keywords, which a variable's name cannot be as it is.
const KEYWORDS: &[&str] = &[
    "as", "async", "await", "box", "break", "const", "continue", "crate", "do", "dyn", "else",
    "enum", "extern", "false", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "match",
    "mod", "move", "mut", "priv", "pub", "ref", "return", "static", "struct", "super", "trait",
    "true", "try", "type", "unsafe", "use", "where", "while", "yield",
];

fn main() {
    // `make words-check`: cad-words refuses a Text or a Msg passed by
    // reference as an argument (`NotWords` in lib.rs)
    println!("cargo:rustc-check-cfg=cfg(words_check)");
    println!("cargo:rerun-if-env-changed=CAD_WORDS_CHECK");
    if env::var_os("CAD_WORDS_CHECK").is_some() {
        println!("cargo:rustc-cfg=words_check");
    }
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("cargo sets it"))
        .join("locales")
        .join("en-GB");
    println!("cargo:rerun-if-changed={}", dir.display());
    // (its crate's folder, if any; the file)
    let mut files: Vec<(Option<String>, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("a folder's entry reads").path();
        if path.is_dir() {
            println!("cargo:rerun-if-changed={}", path.display());
            let area = name_of(&path);
            for inner in fs::read_dir(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())) {
                let inner = inner.expect("a folder's entry reads").path();
                if inner.extension().is_some_and(|x| x == "ftl") {
                    files.push((Some(area.clone()), inner));
                }
            }
        } else if path.extension().is_some_and(|x| x == "ftl") {
            files.push((None, path));
        }
    }
    files.sort();

    let mut seen: HashMap<String, String> = HashMap::new();
    // each message's arguments, which a translation has too
    let mut arguments: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut sources = String::new();
    let mut plain = String::new();
    let mut count: u32 = 0;
    // a crate's folder's modules, by folder ("" for the top level's)
    let mut modules: BTreeMap<String, String> = BTreeMap::new();
    for (area, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let stem = name_of(path);
        let name = match area {
            Some(a) => format!("{a}/{stem}"),
            None => stem.clone(),
        };
        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let resource = match parser::parse(text.as_str()) {
            Ok(r) => r,
            Err((_, errors)) => {
                let e = &errors[0];
                let line = text[..e.pos.start].lines().count().max(1);
                panic!("{}:{line}: does not parse: {:?}", path.display(), e.kind);
            }
        };
        let keyed = area.is_none() && stem.starts_with(KEYED);
        let prefix = match area {
            _ if keyed => "cmd-".to_owned(),
            Some(a) => format!("{a}-{stem}-"),
            None => format!("{stem}-"),
        };
        let mut items = String::new();
        for entry in &resource.body {
            match entry {
                ast::Entry::Message(m) => {
                    let id = m.id.name;
                    let fail = |why: String| -> ! { panic!("{}: {id}: {why}", path.display()) };
                    if !id.starts_with(&prefix) || id.len() == prefix.len() {
                        fail(format!("an id in this file starts with {prefix}"));
                    }
                    if let Some(other) = seen.insert(id.to_owned(), name.clone()) {
                        fail(format!("the same id is in {other}.ftl"));
                    }
                    let Some(value) = &m.value else {
                        fail("a message needs a value".into());
                    };
                    let mut vars = BTreeSet::new();
                    let mut texts = String::new();
                    let mut doc = String::new();
                    pattern(value, &mut vars, &mut texts, &mut doc);
                    for a in &m.attributes {
                        if !keyed || a.id.name != KEYWORDS_ATTRIBUTE {
                            fail(format!(
                                "only a command's title has an attribute, .{KEYWORDS_ATTRIBUTE}"
                            ));
                        }
                        let mut words = BTreeSet::new();
                        let mut ignored = String::new();
                        pattern(&a.value, &mut words, &mut texts, &mut ignored);
                        if !words.is_empty() {
                            fail("a command's keywords are words, with no arguments".into());
                        }
                    }
                    for name in [cad_brand::APP, cad_brand::PDM] {
                        if texts.contains(name) {
                            fail(format!(
                                "{name} is typed: the products' names are the terms {{ -app }}, \
                                 {{ -apps }}, {{ -pdm }} and {{ -link }}"
                            ));
                        }
                    }
                    arguments.insert(id.to_owned(), vars.clone());
                    let index = count;
                    if vars.is_empty() {
                        writeln!(plain, "    {id:?},").expect("writing to a String does not fail");
                        count += 1;
                    }
                    if keyed {
                        continue;
                    }
                    let mut rust = id[prefix.len()..].replace('-', "_");
                    if rust.starts_with(|c: char| c.is_ascii_digit()) {
                        rust.insert(0, '_');
                    }
                    let doc = doc.replace('\n', " ");
                    if vars.is_empty() {
                        writeln!(
                            items,
                            "    /// {doc}\n    pub const {}: Msg = Msg::new({index}, {id:?});",
                            rust.to_uppercase()
                        )
                        .expect("writing to a String does not fail");
                    } else {
                        // in the order of their names (`vars` is a BTreeSet),
                        // never of the sentence: a translation may reorder them
                        let params: Vec<String> = vars
                            .iter()
                            .map(|v| format!("{}: impl IntoArg", ident(v)))
                            .collect();
                        let args: Vec<String> = vars
                            .iter()
                            .map(|v| format!("({v:?}, {}.into_arg())", ident(v)))
                            .collect();
                        writeln!(
                            items,
                            "    /// {doc}\n    #[allow(non_snake_case)]\n    pub fn {}({}) -> Text {{\n        Text::with({id:?}, vec![{}])\n    }}",
                            ident(&rust.to_lowercase()),
                            params.join(", "),
                            args.join(", ")
                        )
                        .expect("writing to a String does not fail");
                    }
                }
                ast::Entry::Term(t) if BRAND_TERMS.contains(&t.id.name) => panic!(
                    "{}: -{} is supplied as the catalogue loads (a product's name, the file browser's)",
                    path.display(),
                    t.id.name
                ),
                _ => {}
            }
        }
        writeln!(
            sources,
            "    ({name:?}, include_str!({:?})),",
            path.display().to_string()
        )
        .expect("writing to a String does not fail");
        if !keyed {
            writeln!(
                modules.entry(area.clone().unwrap_or_default()).or_default(),
                "/// The messages of `locales/en-GB/{name}.ftl`.\n#[allow(clippy::module_inception)]\npub mod {} {{\n    #[allow(unused_imports)]\n    use crate::{{IntoArg, Msg, Text}};\n\n{items}}}\n",
                stem.replace('-', "_")
            )
            .expect("writing to a String does not fail");
        }
    }
    let mut all = String::new();
    for (area, items) in &modules {
        if area.is_empty() {
            all.push_str(items);
        } else {
            writeln!(
                all,
                "/// The messages of `locales/en-GB/{area}/`.\npub mod {} {{\n{items}}}\n",
                area.replace('-', "_")
            )
            .expect("writing to a String does not fail");
        }
    }

    // a translation's folder or file added (a file named here that is not there
    // would build the crate anew every time)
    println!(
        "cargo:rerun-if-changed={}",
        dir.with_file_name("").display()
    );
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("cargo sets it"));
    let mut translations = String::new();
    for (code, constant) in TRANSLATIONS {
        let dir = dir.with_file_name(code);
        let mut sources = String::new();
        for (area, english) in &files {
            let name = match area {
                Some(a) => format!("{a}/{}", name_of(english)),
                None => name_of(english),
            };
            let path = dir.join(format!("{name}.ftl"));
            // not translated yet: shown in English
            if !path.is_file() {
                continue;
            }
            println!("cargo:rerun-if-changed={}", path.display());
            let text = translated(&path, &name, &seen, &arguments);
            let kept = out_dir.join(format!("{code}-{}.ftl", name.replace('/', "-")));
            fs::write(&kept, text).unwrap_or_else(|e| panic!("{}: {e}", kept.display()));
            writeln!(
                sources,
                "    ({name:?}, include_str!({:?})),",
                kept.display().to_string()
            )
            .expect("writing to a String does not fail");
        }
        writeln!(
            translations,
            "/// The files of `locales/{code}`.\npub(crate) const {constant}: &[(&str, &str)] = &[\n{sources}];\n"
        )
        .expect("writing to a String does not fail");
    }

    let out = format!(
        "// Written by build.rs from locales/en-GB: do not edit.\n\n\
         /// Each file of the English catalogue, by name, as it was read.\n\
         pub(crate) const SOURCES: &[(&str, &str)] = &[\n{sources}];\n\n\
         {translations}\n\
         /// Every message without arguments, in the order of their `Msg`s' index.\n\
         pub(crate) const PLAIN: &[&str] = &[\n{plain}];\n\n{all}"
    );
    let dest = out_dir.join("messages.rs");
    fs::write(&dest, out).unwrap_or_else(|e| panic!("{}: {e}", dest.display()));
}

/// A translation's file `path` (the English's `name`) as the app carries it:
/// without its comments, and without a message that is out of date, one the
/// English has no more or has with other arguments. That one shows in English
/// until it is translated anew, so whoever changes the English need not touch
/// the translations. Refuses a file that does not parse, or types a product's
/// name.
fn translated(
    path: &std::path::Path,
    name: &str,
    seen: &HashMap<String, String>,
    arguments: &HashMap<String, BTreeSet<String>>,
) -> String {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let resource = match parser::parse(text.as_str()) {
        Ok(r) => r,
        Err((_, errors)) => {
            let e = &errors[0];
            let line = text[..e.pos.start].lines().count().max(1);
            panic!("{}:{line}: does not parse: {:?}", path.display(), e.kind);
        }
    };
    let mut keep = BTreeSet::new();
    for entry in &resource.body {
        let ast::Entry::Message(m) = entry else {
            continue;
        };
        let id = m.id.name;
        let (mut vars, mut texts, mut doc) = (BTreeSet::new(), String::new(), String::new());
        if let Some(value) = &m.value {
            pattern(value, &mut vars, &mut texts, &mut doc);
        }
        for a in &m.attributes {
            pattern(&a.value, &mut BTreeSet::new(), &mut texts, &mut doc);
        }
        for product in [cad_brand::APP, cad_brand::PDM] {
            if texts.contains(product) {
                panic!(
                    "{}: {id}: {product} is typed: use the term the English has",
                    path.display()
                );
            }
        }
        let current = seen.get(id).is_some_and(|file| file == name)
            && arguments.get(id) == Some(&vars)
            && m.value.is_some();
        if current && !keep.insert(id) {
            panic!("{}: {id} is there twice", path.display());
        }
    }
    // a message is its first line, `id = …`, and the lines after it that start
    // with a space or close its choice
    let mut out = String::new();
    let mut keeping = false;
    for line in text.lines() {
        if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
            let id = line.split([' ', '=']).next().unwrap_or("");
            keeping = keep.contains(id);
        } else if line.starts_with('#') {
            keeping = false;
        }
        if keeping {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// A file's or folder's name without its extension.
fn name_of(path: &std::path::Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .expect("a file's name is text")
        .to_owned()
}

/// A variable's or a message's name, made a valid Rust name.
fn ident(name: &str) -> String {
    if KEYWORDS.contains(&name) {
        format!("r#{name}")
    } else {
        name.to_owned()
    }
}

/// Collects a pattern's variables and its text, and writes it back as one
/// line for the doc comment.
fn pattern(
    p: &ast::Pattern<&str>,
    vars: &mut BTreeSet<String>,
    texts: &mut String,
    doc: &mut String,
) {
    for element in &p.elements {
        match element {
            ast::PatternElement::TextElement { value } => {
                texts.push_str(value);
                doc.push_str(value);
            }
            ast::PatternElement::Placeable { expression } => {
                doc.push('{');
                expr(expression, vars, texts, doc);
                doc.push('}');
            }
        }
    }
}

fn expr(
    e: &ast::Expression<&str>,
    vars: &mut BTreeSet<String>,
    texts: &mut String,
    doc: &mut String,
) {
    match e {
        ast::Expression::Inline(i) => inline(i, vars, texts, doc),
        ast::Expression::Select { selector, variants } => {
            inline(selector, vars, texts, doc);
            doc.push_str(" ->");
            for v in variants {
                doc.push_str(if v.default { " *[" } else { " [" });
                match &v.key {
                    ast::VariantKey::Identifier { name } => doc.push_str(name),
                    ast::VariantKey::NumberLiteral { value } => doc.push_str(value),
                }
                doc.push_str("] ");
                pattern(&v.value, vars, texts, doc);
            }
        }
    }
}

fn inline(
    i: &ast::InlineExpression<&str>,
    vars: &mut BTreeSet<String>,
    texts: &mut String,
    doc: &mut String,
) {
    match i {
        ast::InlineExpression::VariableReference { id } => {
            vars.insert(id.name.to_owned());
            doc.push('$');
            doc.push_str(id.name);
        }
        ast::InlineExpression::TermReference { id, arguments, .. } => {
            doc.push('-');
            doc.push_str(id.name);
            if let Some(a) = arguments {
                call(a, vars, texts, doc);
            }
        }
        ast::InlineExpression::MessageReference { id, .. } => doc.push_str(id.name),
        ast::InlineExpression::FunctionReference { id, arguments } => {
            doc.push_str(id.name);
            call(arguments, vars, texts, doc);
        }
        ast::InlineExpression::StringLiteral { value } => {
            texts.push_str(value);
            doc.push_str(value);
        }
        ast::InlineExpression::NumberLiteral { value } => doc.push_str(value),
        ast::InlineExpression::Placeable { expression } => expr(expression, vars, texts, doc),
    }
}

fn call(
    a: &ast::CallArguments<&str>,
    vars: &mut BTreeSet<String>,
    texts: &mut String,
    doc: &mut String,
) {
    doc.push('(');
    for p in &a.positional {
        inline(p, vars, texts, doc);
    }
    for n in &a.named {
        inline(&n.value, vars, texts, doc);
    }
    doc.push(')');
}
