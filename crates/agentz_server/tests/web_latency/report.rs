//! The report: each phase's time, round trips and bytes, the largest message types, and what
//! the session and thread snapshots are made of.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;

use super::{Direction, Scenario, gzip_size, variant};

fn kb(bytes: usize) -> String {
    if bytes < 10_000 {
        format!("{:.1}", bytes as f64 / 1000.0)
    } else {
        format!("{:.0}", bytes as f64 / 1000.0)
    }
}

fn ms(duration: Duration) -> String {
    format!("{:.0}", duration.as_secs_f64() * 1000.0)
}

/// Sizes of a JSON value's fields (or array items, by their variant), largest first.
fn breakdown(value: &Value, by_variant: bool) -> Vec<(String, usize, usize, usize)> {
    let mut sizes: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut add = |name: String, value: &Value| {
        let text = value.to_string();
        let entry = sizes.entry(name).or_default();
        entry.0 += 1;
        entry.1 += text.len();
        entry.2 += gzip_size(text.as_bytes());
    };
    match value {
        Value::Object(fields) if !by_variant => {
            for (name, field) in fields {
                add(name.clone(), field);
            }
        }
        Value::Array(items) => {
            for item in items {
                add(variant(item), item);
            }
        }
        _ => {}
    }
    let mut sizes: Vec<_> = sizes
        .into_iter()
        .map(|(name, (count, bytes, gzip))| (name, count, bytes, gzip))
        .collect();
    sizes.sort_by_key(|size| Reverse(size.2));
    sizes
}

impl Scenario {
    pub(super) fn write(&self, label: &str, out: &mut String) -> Result<()> {
        let rtt = self.link.round_trip();
        let rate = self
            .link
            .bits_per_second
            .map_or(String::new(), |rate| format!(", {} kbit/s", rate / 1000));
        writeln!(out, "## {label}\n")?;
        if self.simulates_tcp {
            writeln!(
                out,
                "Delay and bandwidth from `tc netem` on the proxy's port: TCP's own handshake, slow start and acknowledgements included.\n"
            )?;
        } else {
            writeln!(
                out,
                "Proxy: {} ms round trip{rate}. TCP's handshake isn't delayed by the proxy, so connect adds one round trip for it (modeled). TLS to Cloudflare's edge (1 round trip on TLS 1.3) isn't counted anywhere.\n",
                rtt.as_millis()
            )?;
        }
        writeln!(
            out,
            "| Phase | Time (ms) | Round trips waited | Msgs ↑/↓ | KB ↑ | KB ↓ | ↓ gzip each (KB) | ↓ deflate stream (KB) | Wire KB ↑/↓ |"
        )?;
        writeln!(out, "|---|---:|---:|---:|---:|---:|---:|---:|---:|")?;
        for (index, phase) in self.phases.iter().enumerate() {
            let records = self.records.iter().filter(|record| record.phase == index);
            let (mut up, mut down) = ((0, 0), (0, 0, 0, 0));
            for record in records {
                match record.direction {
                    Direction::Up => {
                        up.0 += 1;
                        up.1 += record.bytes;
                    }
                    Direction::Down => {
                        down.0 += 1;
                        down.1 += record.bytes;
                        down.2 += record.gzip;
                        down.3 += record.deflate;
                    }
                }
            }
            let duration = phase.duration + rtt * phase.modeled_round_trips;
            let modeled = if phase.modeled_round_trips > 0 {
                format!(" (+{} modeled)", phase.modeled_round_trips)
            } else {
                String::new()
            };
            writeln!(
                out,
                "| {} | {} | {}{modeled} | {}/{} | {} | {} | {} | {} | {}/{} |",
                phase.name,
                ms(duration),
                phase.round_trips + phase.modeled_round_trips,
                up.0,
                down.0,
                kb(up.1),
                kb(down.1),
                kb(down.2),
                kb(down.3),
                kb(phase.wire.0 as usize),
                kb(phase.wire.1 as usize),
            )?;
        }
        writeln!(out)?;
        for phase in &self.phases {
            if phase.milestones.is_empty() {
                continue;
            }
            let milestones: Vec<String> = phase
                .milestones
                .iter()
                .map(|(name, at)| format!("{name} {}", ms(*at)))
                .collect();
            writeln!(out, "- {}: {} ms", phase.name, milestones.join(", "))?;
        }
        if let Some(stream) = &self.stream {
            let seconds = stream.streaming.as_secs_f64().max(0.001);
            writeln!(
                out,
                "- streaming: first update {} ms, first text {} ms, end {} ms; {} messages in {:.1} s = {:.0}/s, {:.0} bytes each, {:.1} KB/s",
                ms(stream.first_update),
                ms(stream.first_text),
                ms(stream.end),
                stream.messages,
                seconds,
                stream.messages as f64 / seconds,
                stream.bytes as f64 / stream.messages.max(1) as f64,
                stream.bytes as f64 / 1000.0 / seconds,
            )?;
        }
        writeln!(out)?;

        // The largest message types, over every phase.
        let mut kinds: BTreeMap<(String, bool), (usize, usize, usize, usize, usize)> =
            BTreeMap::new();
        for record in &self.records {
            let entry = kinds
                .entry((record.kind.clone(), record.direction == Direction::Up))
                .or_default();
            entry.0 += 1;
            entry.1 += record.bytes;
            entry.2 += record.gzip;
            entry.3 += record.deflate;
            entry.4 = entry.4.max(record.bytes);
        }
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by_key(|kind| Reverse(kind.1.1));
        writeln!(
            out,
            "| Message type | Dir | Count | KB | gzip each KB | deflate stream KB | Largest KB |"
        )?;
        writeln!(out, "|---|---|---:|---:|---:|---:|---:|")?;
        for ((kind, up), (count, bytes, gzip, deflate, largest)) in kinds.iter().take(14) {
            writeln!(
                out,
                "| {kind} | {} | {count} | {} | {} | {} | {} |",
                if *up { "↑" } else { "↓" },
                kb(*bytes),
                kb(*gzip),
                kb(*deflate),
                kb(*largest),
            )?;
        }
        writeln!(out)?;

        if let Some(session) = &self.session {
            write_breakdown(out, "Session snapshot by field", &breakdown(session, false))?;
            if let Some(projects) = session.get("projects") {
                write_breakdown(out, "Its `projects` by field", &breakdown(projects, false))?;
            }
        }
        if let Some(thread) = &self.thread {
            write_breakdown(out, "Thread snapshot by field", &breakdown(thread, false))?;
            // A window's entries are its page's.
            if let Some(entries) = thread
                .get("entries")
                .or_else(|| thread.pointer("/page/entries"))
            {
                write_breakdown(out, "Its entries by kind", &breakdown(entries, true))?;
            }
            if let Some(state) = thread.get("state") {
                let fields: Vec<_> = breakdown(state, false).into_iter().take(8).collect();
                write_breakdown(out, "Its state's largest fields", &fields)?;
            }
        }
        Ok(())
    }
}

fn write_breakdown(
    out: &mut String,
    title: &str,
    sizes: &[(String, usize, usize, usize)],
) -> Result<()> {
    let total: usize = sizes.iter().map(|size| size.2).sum();
    let gzip: usize = sizes.iter().map(|size| size.3).sum();
    writeln!(
        out,
        "{title} ({} KB, {} KB gzipped by part):\n",
        kb(total),
        kb(gzip)
    )?;
    writeln!(out, "| Part | Count | KB | gzip KB |\n|---|---:|---:|---:|")?;
    for (name, count, bytes, gzip) in sizes.iter().filter(|size| size.2 >= 200) {
        writeln!(out, "| {name} | {count} | {} | {} |", kb(*bytes), kb(*gzip))?;
    }
    writeln!(out)?;
    Ok(())
}
