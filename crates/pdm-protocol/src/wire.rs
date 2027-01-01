//! The WebSocket's frames (`GET /v1/ws`, `Authorization: Bearer <token>`),
//! JSON text, one per message.
//!
//! - The server's first frame is [`ServerFrame::Welcome`]: the latest
//!   event's number. Connected with `?since=<n>`, the events after `n` up
//!   to it follow, in order; then each new one as it happens. Whatever the
//!   caller may see, nothing else.
//! - The client sends [`ClientFrame::Call`]s, numbered by itself; each is
//!   answered by a `Result` or an `Error` with its number, in any order.
//!   The event of a change may come before or after its call's answer.

use crate::*;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientFrame {
    Call {
        id: u64,
        method: String,
        #[serde(default)]
        params: Value,
    },
}

// A frame lives only from being read or made to being sent: its size
// costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerFrame {
    Welcome {
        protocol: u32,
        /// The latest event's number when the connection opened.
        seq: u64,
        /// The oldest event the server still keeps (older ones are pruned): a
        /// connection back from before it missed
        /// some, and looks again at what it holds. 0: none pruned.
        #[serde(default, skip_serializing_if = "is_zero")]
        oldest: u64,
    },
    Result {
        id: u64,
        result: Value,
    },
    Error {
        id: u64,
        error: ApiError,
    },
    Event(Happened),
    /// The server is being updated, or was: told as it changes, and after
    /// [`ServerFrame::Welcome`] while one is under way. Not an event: it is
    /// kept nowhere, and a client before it passes it by.
    Updating(ServerUpdate),
}

impl ClientFrame {
    /// A call of `M` numbered `id`.
    pub fn call<M: Method>(id: u64, params: &M::Params) -> ClientFrame {
        ClientFrame::Call {
            id,
            method: M::NAME.to_string(),
            params: serde_json::to_value(params).unwrap_or(Value::Null),
        }
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::methods::{OnBranch, TakeLock};
    use serde_json::json;

    #[test]
    fn frames_say_their_type() {
        let branch = BranchId::new();
        let call = ClientFrame::call::<TakeLock>(3, &OnBranch { branch });
        let v = serde_json::to_value(&call).unwrap();
        assert_eq!(
            v,
            json!({"type": "call", "id": 3, "method": "locks.take", "params": {"branch": branch}})
        );
        let welcome: ServerFrame =
            serde_json::from_value(json!({"type": "welcome", "protocol": 1, "seq": 0})).unwrap();
        assert_eq!(
            welcome,
            ServerFrame::Welcome {
                protocol: 1,
                seq: 0,
                oldest: 0
            }
        );
        let event = ServerFrame::Event(Happened {
            seq: 2,
            at: 0,
            by: None,
            project: None,
            event: Event::UserAdded {
                user: UserRef {
                    id: UserId::new(),
                    name: "Bea".into(),
                },
            },
        });
        let v = serde_json::to_value(&event).unwrap();
        assert_eq!(
            (v["type"].as_str(), v["seq"].as_u64()),
            (Some("event"), Some(2))
        );
        assert_eq!(serde_json::from_value::<ServerFrame>(v).unwrap(), event);
    }

    #[test]
    fn a_call_without_params_reads() {
        let c: ClientFrame =
            serde_json::from_value(json!({"type": "call", "id": 1, "method": "me.get"})).unwrap();
        assert!(matches!(
            c,
            ClientFrame::Call {
                params: Value::Null,
                ..
            }
        ));
    }
}
