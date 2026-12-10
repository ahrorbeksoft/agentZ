//! Context usage: v2's `usage_update` is a patch (schema 1.24), where a count left out keeps
//! its value and `null` clears it, while v1's carries both counts every time. So each
//! session's counts are kept here, and v1 gets them whole.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::Translator;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub(super) struct ContextCounts {
    used: Option<u64>,
    size: Option<u64>,
}

impl Translator {
    pub(super) fn v1_usage_update(
        &mut self,
        session: &str,
        mut update: Map<String, Value>,
    ) -> Value {
        let counts = self.usage.entry(session.to_string()).or_default();
        for (key, count) in [("used", &mut counts.used), ("size", &mut counts.size)] {
            if let Some(value) = update.get(key) {
                *count = value.as_u64();
            }
        }
        // v1 can't leave a count out: an unknown one goes as 0, and a window of size 0 shows
        // as none.
        update.insert("used".into(), counts.used.unwrap_or(0).into());
        update.insert("size".into(), counts.size.unwrap_or(0).into());
        Value::Object(update)
    }
}
