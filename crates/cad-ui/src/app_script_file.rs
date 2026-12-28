//! An algorithmic part's file, watched: the file is its script alone, plain Ruby, so any code
//! editor edits it, and a save there runs it here (a save is the key that runs it).
//!
//! - Every half second the app looks at the file of each algorithmic part
//!   open ([`Watch`]): its time and size, by path, since editors save by
//!   writing a new file over the old one.
//! - Where it changed and holds another script, the engine takes it
//!   (`algo.reload`): one step of the part's Undo, the part its file again.
//!   A save of this app's own, or a file touched and not changed, changes
//!   nothing: the engine decides by the text.
//! - Where the tab has changes not saved, both are kept and the user is told
//!   where they look: Save writes the tab's, Reload Script from File takes the
//!   file's.
//! - The functions a script can call are written once to the app's folder as
//!   Ruby ([`stub_of`]), for a code editor's Ruby support to complete them.

use crate::app_state::{AppState, KernelReply, block};
use crate::busy::Task;
use cad_core::ids::DocId;
use cad_protocol::methods::algo as pa;
use cad_words::ui::app_script_file as words;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Why an algorithmic part refuses what its file has nowhere to keep:
/// display states, its own materials and finishes, a body's look.
pub const NOT_KEPT: cad_words::Msg = words::AN_ALGORITHMIC_PARTS_FILE_IS_ITS;

/// How often each script's file is looked at.
const EVERY: Duration = Duration::from_millis(500);

/// What the app last saw of each algorithmic part's file.
#[derive(Default)]
pub struct Watch {
    checked: Option<Instant>,
    /// Each part's file's time and size as last seen.
    seen: HashMap<DocId, (Option<SystemTime>, u64)>,
    /// The parts told their file changed while they had changes not saved,
    /// until it changes again or they are saved.
    told: HashSet<DocId>,
    /// The functions' stub written this run.
    stub_written: bool,
}

/// A file's time and size, or none where it cannot be read.
fn stat(path: &Path) -> Option<(Option<SystemTime>, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

impl AppState {
    /// Looks at each algorithmic part's file, every half second: where another
    /// program saved it, its script runs here. Whether anything was done.
    pub(crate) fn watch_scripts(&mut self, now: Instant) -> bool {
        if self
            .script_watch
            .checked
            .is_some_and(|t| now.saturating_duration_since(t) < EVERY)
        {
            return false;
        }
        self.script_watch.checked = Some(now);
        let open: Vec<(DocId, PathBuf, String, bool)> = self
            .documents
            .iter()
            .filter_map(|d| {
                let algo = d.state.algo.as_ref()?;
                let path = d.state.path.clone()?;
                Some((d.id, path, algo.script.clone(), AppState::part_unsaved(d)))
            })
            .collect();
        if !open.is_empty() {
            self.ask_script_functions();
        }
        let ids: HashSet<DocId> = open.iter().map(|o| o.0).collect();
        self.script_watch.seen.retain(|id, _| ids.contains(id));
        self.script_watch.told.retain(|id| ids.contains(id));
        let mut changed = false;
        for (doc, path, script, unsaved) in open {
            let Some(now_seen) = stat(&path) else {
                continue;
            };
            let before = self.script_watch.seen.insert(doc, now_seen);
            if before.is_none_or(|b| b == now_seen) {
                continue;
            }
            // decided by the text: the app's own save changes nothing
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            // the uid's first line is the file's, never the script's: compared without it
            let (_, text) = cad_files::script_uid(text);
            if text == script {
                self.script_watch.told.remove(&doc);
                continue;
            }
            if unsaved {
                if self.script_watch.told.insert(doc) {
                    let name = crate::files::file_name(&path);
                    self.toast(
                        true,
                        words::name_was_changed_by_another_program(&name),
                        Some(words::YOUR_CHANGES_HERE_ARE_KEPT_SAVE.into()),
                        None,
                    );
                    changed = true;
                }
                continue;
            }
            self.reload_script(doc, false);
            changed = true;
        }
        changed
    }

    /// The engine takes the script as `doc`'s file has it now; `force`
    /// replaces changes the tab has not saved.
    pub(crate) fn reload_script(&mut self, doc: DocId, force: bool) {
        let name = self
            .doc(doc)
            .map(|d| d.state.label.clone())
            .unwrap_or_default();
        self.script_watch.told.remove(&doc);
        let _ = name;
        // run as Run Script runs, on the part's lane, nothing held: the
        // Script panel's header says Building…
        let Some(d) = self.doc_mut(doc) else { return };
        if d.script.running.is_some() {
            return;
        }
        d.script.running = Some(Instant::now());
        d.script.shown_secs = 0;
        d.script.asked = crate::app_script_run::Asked::Script;
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(doc);
        self.worker.submit_as(Task::Background, move |k| {
            let asked = block(k.call_typed::<cad_core::document::DocumentState>(
                pa::RELOAD,
                pa::ReloadParams { doc, force },
            ));
            match asked {
                Ok(tree) => KernelReply::ScriptReloaded { doc, tree },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::RELOAD_SCRIPT_FROM_FILE.into(),
                    message: crate::app_state::human_text(&e),
                    leave_sketch: false,
                },
            }
        });
        self.worker.lane = was;
    }

    /// `algo.reload_file`: Reload Script from File, the file's script taken
    /// over what the tab has not saved.
    pub(crate) fn reload_script_command(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ALGORITHMIC_PART_FIRST))?;
        if d.state.algo.is_none() {
            return Err(words::THIS_IS_NOT_AN_ALGORITHMIC_PART.into());
        }
        if d.state.path.is_none() {
            return Err(words::THIS_PART_HAS_NO_FILE_YET.into());
        }
        let doc = d.id;
        self.reload_script(doc, true);
        Ok(())
    }

    /// Writes the functions a script can call where a code editor's Ruby
    /// support can read them (`<support folder>/scripts/functions.rb`), once
    /// a run, where it is not already as they are now.
    pub(crate) fn write_script_stub(&mut self, functions: &[pa::Function]) {
        if self.script_watch.stub_written || functions.is_empty() {
            return;
        }
        self.script_watch.stub_written = true;
        let Some(path) = stub_path() else { return };
        let text = stub_of(functions);
        std::thread::spawn(move || {
            if std::fs::read_to_string(&path).is_ok_and(|t| t == text) {
                return;
            }
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&path, text));
            if let Err(e) = written {
                log::warn!("the scripts' functions could not be written: {e}");
            }
        });
    }
}

/// Where the functions' stub goes: the app's own folder, never beside the
/// user's script.
pub fn stub_path() -> Option<PathBuf> {
    Some(
        crate::settings::support_dir()?
            .join("scripts")
            .join("functions.rb"),
    )
}

/// A parameter list Ruby takes for a function called as `call` says
/// (`fillet(edges, radius)`, `body(b, name:, material:)`): each positional
/// one optional, each keyword `nil`, anything else taken as it comes.
fn params_of(call: &str) -> String {
    let inner = call
        .split_once('(')
        .and_then(|(_, rest)| rest.rsplit_once(')'))
        .map(|(inner, _)| inner)
        .unwrap_or("");
    let ident = |s: &str| {
        !s.is_empty()
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !s.starts_with(|c: char| c.is_ascii_digit())
    };
    let mut out = vec![];
    for part in inner.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(key) = part.strip_suffix(':').filter(|k| ident(k)) {
            out.push(words::key_nil(&key).to_string());
        } else if ident(part) {
            out.push(words::part_nil(&part).to_string());
        } else {
            return words::ARGS_OPTIONS.text().into();
        }
    }
    if !out.iter().any(|p| p.contains(':')) {
        out.push("**options".into());
    }
    out.join(", ")
}

/// The functions as Ruby a code editor reads for completion: each a method
/// that does nothing, its line and what it takes as its comment; a sketch's
/// shapes on the `Sketch` a `sketch` block gives.
pub fn stub_of(functions: &[pa::Function]) -> String {
    use std::fmt::Write;
    let mut out = format!(
        "# The functions an algorithmic part's script can call, for a code editor's\n\
         # Ruby support (Solargraph, Ruby LSP) to complete them. {app} writes this\n\
         # file again when its functions change: do not edit it.\n\
         #\n\
         # A .{ext} file is Ruby: tell your editor so (VS Code's settings:\n\
         # \"files.associations\": {{\"*.{ext}\": \"ruby\"}}), and add this folder to\n\
         # its workspace.\n\n",
        app = cad_brand::APP,
        ext = cad_brand::ALGO_EXT,
    );
    let comment = |out: &mut String, f: &pa::Function, indent: &str| {
        let _ = writeln!(out, "{indent}# {} — {}", f.call, f.title);
        for line in f.help.lines() {
            let _ = writeln!(out, "{indent}#   {line}");
        }
    };
    // a name Ruby takes as a method's: a tool the script refuses is
    // listed by a sentence, which has no method to complete
    let method = |n: &str| {
        !n.is_empty()
            && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !n.starts_with(|c: char| c.is_ascii_digit())
    };
    let (shapes, plain): (Vec<_>, Vec<_>) = functions
        .iter()
        .filter(|f| method(&f.name))
        .partition(|f| f.call.starts_with("s."));
    for f in plain {
        comment(&mut out, f, "");
        let _ = writeln!(
            out,
            "{}",
            words::def_name_call_end(&params_of(&f.call), &f.name)
        );
    }
    out.push_str("# What a sketch block gives: sketch { |s| s.circle(d: 10.mm) }\nclass Sketch\n");
    for f in shapes {
        comment(&mut out, f, "  ");
        let _ = writeln!(out, "{}", words::def_name_args_options_end(&f.name));
    }
    out.push_str("end\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn function(name: &str, call: &str) -> pa::Function {
        pa::Function {
            name: name.into(),
            call: call.into(),
            title: format!("{name}'s title"),
            help: "  edges: Edges\n  radius: Radius".into(),
        }
    }

    /// A call's arguments as Ruby takes them: by place optional, keywords
    /// nil, and anything else taken as it comes.
    #[test]
    fn a_calls_arguments_are_a_method_that_takes_anything() {
        assert_eq!(
            params_of("fillet(edges, radius)"),
            "edges = nil, radius = nil, **options"
        );
        assert_eq!(
            params_of("body(b, name:, material:)"),
            "b = nil, name: nil, material: nil"
        );
        assert_eq!(params_of("vec(x, y, z = 0)"), "*args, **options");
        assert_eq!(params_of("find(**words)"), "*args, **options");
        assert_eq!(params_of("pi"), "**options");
    }

    /// Each function a method with its comment; a sketch's shapes on
    /// `Sketch`; a name Ruby has no method for left out.
    #[test]
    fn the_stub_has_a_method_for_each_function() {
        let stub = stub_of(&[
            function("fillet", "fillet(edges, radius)"),
            function("circle", "s.circle(centre:, radius:)"),
            function("bridge curve", "Bridge Curve is retired"),
        ]);
        assert!(stub.contains(&format!(".{}", cad_brand::ALGO_EXT)));
        assert!(stub.contains(
            "# fillet(edges, radius) — fillet's title\n#     edges: Edges\n#     radius: Radius\n\
             def fillet(edges = nil, radius = nil, **options); end\n"
        ));
        let sketch = stub.split("class Sketch\n").nth(1).expect("class Sketch");
        assert!(sketch.contains("  def circle(*args, **options); end\n"));
        assert!(!stub[..stub.find("class Sketch").unwrap()].contains("def circle"));
        assert!(!stub.contains("bridge"));
        assert!(stub.ends_with("end\n"));
    }
}
