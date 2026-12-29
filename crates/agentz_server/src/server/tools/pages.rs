//! Lists' pages: as many of a list's rows as an agent's client shows it of one answer, and
//! where the next page starts.

use serde_json::{Value, json};

/// The most a list's page shows, as t3code's: Claude Code saves an MCP result over about
/// 25,000 tokens to a file instead of showing it. Bytes, not characters, since CJK text runs
/// near a token a character.
const MAX_LIST_RESULT_BYTES: usize = 30_000;

/// The answer `list` with a page of `items` under `name`, from `cursor` on: at most `limit` of
/// them, each as `row` tells it, and fewer when they're long. `nextCursor` is where the next
/// page starts, at the first left out, and `total` how many there are in all.
pub(super) fn with_page<Item>(
    mut list: Value,
    name: &str,
    items: &[Item],
    (cursor, limit): (usize, usize),
    row: impl FnMut(&Item) -> Value,
) -> Value {
    let total = items.len();
    list[name] = json!([]);
    // The widest cursor the page can end with, for its size.
    list["nextCursor"] = json!(total);
    list["total"] = json!(total);
    let mut rows: Vec<Value> = items.iter().skip(cursor).take(limit).map(row).collect();
    rows.truncate(rows_within_budget(shown_bytes(&list, 0), &rows));
    let next_cursor = (cursor + rows.len() < total).then_some(cursor + rows.len());
    list[name] = Value::Array(rows);
    list["nextCursor"] = json!(next_cursor);
    list
}

/// How many leading rows of a page fit [`MAX_LIST_RESULT_BYTES`] with the rest of the page
/// (`envelope_bytes`). Never none of a page that has rows, so paging moves on.
fn rows_within_budget(envelope_bytes: usize, rows: &[Value]) -> usize {
    let mut bytes = envelope_bytes;
    let mut count = 0;
    for row in rows {
        // A row sits two levels down in the page, after a comma and a line break.
        bytes += shown_bytes(row, 2) + 2;
        if count > 0 && bytes > MAX_LIST_RESULT_BYTES {
            break;
        }
        count += 1;
    }
    count
}

/// The bytes of `value` as an agent reads it, `depth` levels down in a result:
/// `mcp_tools::call_result` pretty-prints it, two spaces a level.
fn shown_bytes(value: &Value, depth: usize) -> usize {
    let text = serde_json::to_string_pretty(value).unwrap_or_default();
    let lines = text.matches('\n').count() + 1;
    text.len() + lines * depth * 2
}
