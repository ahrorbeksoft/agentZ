//! Messages of another version: what can still be told of one this side can't decode, so it
//! fails alone. Ending the connection for it had the client connect and send it again, over
//! and over, where the two spoke the same protocol version and yet differed.

use serde_json::Value;

/// A whole message that isn't one this side knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnknownMessage {
    /// The other side waits for its answer.
    Request {
        id: u64,
        name: String,
    },
    /// The answer to a request of this side's.
    Response {
        id: u64,
    },
    Event {
        name: String,
    },
}

impl UnknownMessage {
    /// What `json` is by its outline, which every version shares; `None` when it hasn't one.
    pub(super) fn read(json: &[u8]) -> Option<Self> {
        let message: Value = serde_json::from_slice(json).ok()?;
        if let Some(request) = message.get("Request") {
            return Some(Self::Request {
                id: request.get("id")?.as_u64()?,
                name: variant_name(request.get("request")?)?,
            });
        }
        if let Some(response) = message.get("Response") {
            return Some(Self::Response {
                id: response.get("id")?.as_u64()?,
            });
        }
        Some(Self::Event {
            name: variant_name(message.get("Event")?)?,
        })
    }
}

/// An enum's variant as serde writes it: its name, or an object of its name and what it holds.
fn variant_name(value: &Value) -> Option<String> {
    match value {
        Value::String(name) => Some(name.clone()),
        Value::Object(variant) => variant.keys().next().cloned(),
        _ => None,
    }
}
