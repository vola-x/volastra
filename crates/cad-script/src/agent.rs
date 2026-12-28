//! What an agent says of itself: working, asking something, finished. The
//! plugin it is started with has it run the command line as each begins
//! (`volastra agent working`), so its document's tab can say so. It is no
//! action: nothing is asked of a document, and it is answered at once.

use crate::CLI_VAR;
use serde_json::{Value, json};

/// How the app is told.
pub const ACTION: &str = "agent.is";

/// What an agent is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    /// Started, nothing asked of it yet.
    Idle,
    Working,
    /// It waits for an answer: what it may do, or which way to go on.
    Asking,
    Finished,
    /// It stopped on an error.
    Failed,
}

impl Is {
    const ALL: [(Is, &str); 5] = [
        (Is::Idle, "idle"),
        (Is::Working, "working"),
        (Is::Asking, "asking"),
        (Is::Finished, "finished"),
        (Is::Failed, "failed"),
    ];

    pub fn word(self) -> &'static str {
        Is::ALL
            .iter()
            .find(|(is, _)| *is == self)
            .map_or("", |(_, w)| w)
    }

    pub fn read(word: &str) -> Option<Is> {
        Is::ALL.iter().find(|(_, w)| *w == word).map(|(is, _)| *is)
    }
}

/// The plugin's hooks (Claude Code's `hooks/hooks.json`), each run beside
/// the agent, which waits for none of them. What they print would be read
/// by it, so they print nothing.
pub fn hooks() -> String {
    let run = |is: Is| {
        json!({
            "type": "command",
            "command": format!(
                "[ -z \"${CLI_VAR}\" ] || \"${CLI_VAR}\" agent {} >/dev/null 2>&1; true",
                is.word()
            ),
            "async": true,
            "timeout": 10,
        })
    };
    let on = |matcher: Option<&str>, is: Is| -> Value {
        let mut entry = json!({ "hooks": [run(is)] });
        if let Some(m) = matcher {
            entry["matcher"] = json!(m);
        }
        entry
    };
    // a turn the user interrupts ends with no event (Claude Code's docs)
    let hooks = json!({
        "hooks": {
            // not as it compacts, which it does amid its work
            "SessionStart": [on(Some("startup|resume|clear"), Is::Idle)],
            "UserPromptSubmit": [on(None, Is::Working)],
            "PreToolUse": [on(Some("AskUserQuestion|ExitPlanMode"), Is::Asking)],
            "PermissionRequest": [on(None, Is::Asking)],
            "Notification": [on(
                Some("permission_prompt|elicitation_dialog|elicitation_url_dialog"),
                Is::Asking,
            )],
            "PostToolUse": [on(None, Is::Working)],
            "PostToolUseFailure": [on(None, Is::Working)],
            "Stop": [on(None, Is::Finished)],
            "StopFailure": [on(None, Is::Failed)],
        }
    });
    format!("{hooks:#}\n")
}
