//! `--live <dir>`: harness steps taken as they come, not from a script
//! written beforehand. A script says every step
//! before the first is seen; using the app as a person does means looking
//! at what a click did before choosing the next, on a document that takes
//! a minute to open, so the app stays open between.
//!
//! A batch is `<dir>/<n>.json`, `n` from 1: a script's array of steps, or
//! `{"steps": […], "shot": "a.png", "targets": "word"}`, or `{"quit": true}`.
//! Its answer is `<dir>/<n>.out.json`: how long each step took to settle, the
//! first that failed (the rest of its batch is dropped, the app stays), the
//! status bar's message, what held the window past the budget, and the named
//! targets drawn whose name has the word. Both are written under another name
//! and moved, so neither side reads half a file.

use super::{HarnessError, Result, Step, parse_script};
use crate::targets::Board;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

pub struct Live {
    dir: PathBuf,
    batch: usize,
    asked: Option<Asked>,
    played: Vec<Value>,
    failed: Option<String>,
}

/// What a batch asks for beside its steps.
#[derive(Clone, Default)]
pub struct Asked {
    pub shot: Option<PathBuf>,
    targets: Option<String>,
}

impl Asked {
    pub fn targets_of(&self, board: &Board) -> Vec<Value> {
        let Some(word) = &self.targets else {
            return vec![];
        };
        board
            .drawn()
            .iter()
            .filter(|d| d.name.contains(word.as_str()) && !d.shown.is_empty())
            .map(|d| {
                json!([
                    d.name,
                    d.shown.x.round(),
                    d.shown.y.round(),
                    d.shown.w.round(),
                    d.shown.h.round()
                ])
            })
            .collect()
    }
}

/// What the app says after a batch.
pub struct Said {
    pub status: Option<(String, bool)>,
    pub slow: Vec<(String, Duration)>,
}

pub enum Next {
    Steps(Vec<Step>),
    Quit,
}

impl Live {
    pub fn new(dir: PathBuf) -> Result<Live> {
        std::fs::create_dir_all(&dir)
            .map_err(|e| HarnessError(format!("{}: {e}", dir.display())))?;
        Ok(Live {
            dir,
            batch: 0,
            asked: None,
            played: vec![],
            failed: None,
        })
    }

    pub fn running(&self) -> bool {
        self.asked.is_some()
    }

    /// The batch played to its end, which now wants its answer.
    pub fn answers(&self) -> Option<Asked> {
        self.asked.clone()
    }

    pub fn played(&mut self, step: &str, took: Duration, failed: Option<HarnessError>) {
        self.played.push(json!([step, took.as_millis() as u64]));
        if let Some(e) = failed {
            self.failed = Some(e.to_string());
        }
    }

    pub fn answer(&mut self, said: Said, targets: Vec<Value>) -> Result<()> {
        let out = json!({
            "failed": self.failed.take(),
            "status": said.status,
            "steps": std::mem::take(&mut self.played),
            "slow": said.slow.iter().map(|(w, t)| json!([w, t.as_millis() as u64])).collect::<Vec<_>>(),
            "targets": targets,
        });
        self.asked = None;
        let to = self.dir.join(format!("{}.out.json", self.batch));
        let part = self.dir.join(format!("{}.out.part", self.batch));
        std::fs::write(&part, out.to_string())
            .and_then(|()| std::fs::rename(&part, &to))
            .map_err(|e| HarnessError(format!("{}: {e}", to.display())))
    }

    /// The next batch, once it is written. One that does not parse is
    /// answered as failed, and the app stays.
    pub fn next(&mut self) -> Option<Next> {
        let text =
            std::fs::read_to_string(self.dir.join(format!("{}.json", self.batch + 1))).ok()?;
        self.batch += 1;
        self.asked = Some(Asked::default());
        let read = || -> std::result::Result<(Asked, Next), String> {
            let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            if v["quit"] == true {
                return Ok((Asked::default(), Next::Quit));
            }
            let steps = if v.is_array() { &v } else { &v["steps"] };
            let steps = if steps.is_null() {
                vec![]
            } else {
                parse_script(&steps.to_string()).map_err(|e| e.to_string())?
            };
            let asked = Asked {
                shot: v["shot"].as_str().map(PathBuf::from),
                targets: v["targets"].as_str().map(str::to_owned),
            };
            Ok((asked, Next::Steps(steps)))
        };
        match read() {
            Ok((asked, next)) => {
                self.asked = Some(asked);
                Some(next)
            }
            Err(e) => {
                self.failed = Some(e);
                Some(Next::Steps(vec![]))
            }
        }
    }
}
