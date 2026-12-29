//! herdr's detection manifests (`src/detect/manifest.rs`): per-agent rules that read a
//! terminal's screen, and its title and progress, and name the agent's state. The bundled
//! manifests are herdr's, unchanged; herdr's remote updates and local overrides are left out.
//!
//! Ported from herdr (https://github.com/herdrdev/herdr), licensed under the Apache License,
//! Version 2.0 (see `LICENSE-APACHE`). Changed: manifests are only bundled, and the explain
//! output is gone.

use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;

use super::{Agent, AgentDetection, AgentState};

/// What the rules read: the bottom of the screen, and the strings programs set through OSC
/// sequences. Empty strings stand for what the terminal didn't capture.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DetectionInput<'a> {
    pub screen: &'a str,
    pub osc_title: &'a str,
    pub osc_progress: &'a str,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentManifest {
    id: String,
    #[serde(rename = "version")]
    _version: Option<String>,
    #[serde(rename = "min_engine_version")]
    _min_engine_version: Option<u32>,
    #[serde(rename = "updated_at")]
    _updated_at: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    rules: Vec<ManifestRule>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct ManifestRule {
    id: String,
    state: Option<ManifestState>,
    #[serde(default)]
    priority: i32,
    #[serde(default = "default_region")]
    region: String,
    #[serde(default)]
    visible_idle: bool,
    #[serde(default)]
    visible_blocker: bool,
    #[serde(default)]
    visible_working: bool,
    #[serde(default)]
    skip_state_update: bool,
    #[serde(default)]
    all: Vec<ManifestGate>,
    #[serde(default)]
    any: Vec<ManifestGate>,
    #[serde(default, rename = "not")]
    not_gate: Vec<ManifestGate>,
    #[serde(default)]
    contains: Vec<String>,
    #[serde(default)]
    regex: Vec<String>,
    #[serde(default)]
    line_regex: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct ManifestGate {
    #[serde(default)]
    all: Vec<ManifestGate>,
    #[serde(default)]
    any: Vec<ManifestGate>,
    #[serde(default, rename = "not")]
    not_gate: Vec<ManifestGate>,
    #[serde(default)]
    contains: Vec<String>,
    #[serde(default)]
    regex: Vec<String>,
    #[serde(default)]
    line_regex: Vec<String>,
}

#[derive(Debug, Clone)]
struct CompiledGate {
    all: Vec<CompiledGate>,
    any: Vec<CompiledGate>,
    not_gate: Vec<CompiledGate>,
    contains: Vec<String>,
    regex: Vec<Regex>,
    line_regex: Vec<Regex>,
}

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ManifestState {
    Idle,
    Working,
    Blocked,
    Unknown,
}

impl From<ManifestState> for AgentState {
    fn from(value: ManifestState) -> Self {
        match value {
            ManifestState::Idle => AgentState::Idle,
            ManifestState::Working => AgentState::Working,
            ManifestState::Blocked => AgentState::Blocked,
            ManifestState::Unknown => AgentState::Unknown,
        }
    }
}

fn default_region() -> String {
    "whole_recent".to_string()
}

/// A manifest with its rules compiled, kept for the server's lifetime so the regexes' caches
/// stay warm across polls (herdr).
struct LoadedManifest {
    manifest: AgentManifest,
    compiled_rules: Vec<CompiledGate>,
}

const BUNDLED_MANIFESTS: &[(&str, &str)] = &[
    ("amp", include_str!("manifests/amp.toml")),
    ("agy", include_str!("manifests/antigravity.toml")),
    ("claude", include_str!("manifests/claude.toml")),
    ("cline", include_str!("manifests/cline.toml")),
    ("codex", include_str!("manifests/codex.toml")),
    ("cursor", include_str!("manifests/cursor.toml")),
    ("devin", include_str!("manifests/devin.toml")),
    ("droid", include_str!("manifests/droid.toml")),
    ("gemini", include_str!("manifests/gemini.toml")),
    ("grok", include_str!("manifests/grok.toml")),
    ("hermes", include_str!("manifests/hermes.toml")),
    ("kilo", include_str!("manifests/kilo.toml")),
    ("kimi", include_str!("manifests/kimi.toml")),
    ("kiro", include_str!("manifests/kiro.toml")),
    ("letta", include_str!("manifests/letta.toml")),
    ("maki", include_str!("manifests/maki.toml")),
    ("muse", include_str!("manifests/muse.toml")),
    ("opencode", include_str!("manifests/opencode.toml")),
    ("pi", include_str!("manifests/pi.toml")),
    ("qodercli", include_str!("manifests/qodercli.toml")),
    ("qwen", include_str!("manifests/qwen.toml")),
    ("copilot", include_str!("manifests/github-copilot.toml")),
];

const MAX_TOP_REGION_LINE_COUNT: usize = u16::MAX as usize;

/// The agent's manifest, compiled when it's first asked for: a server sees one or two agents.
fn loaded(agent: Agent) -> Option<&'static LoadedManifest> {
    static LOADED: [OnceLock<Option<LoadedManifest>>; BUNDLED_MANIFESTS.len()] =
        [const { OnceLock::new() }; BUNDLED_MANIFESTS.len()];
    let id = agent.label();
    let index = BUNDLED_MANIFESTS
        .iter()
        .position(|(manifest_id, _)| *manifest_id == id)?;
    LOADED[index]
        .get_or_init(|| {
            load(agent, BUNDLED_MANIFESTS[index].1)
                .map_err(|error| log::error!("the bundled {id} manifest is invalid: {error}"))
                .ok()
        })
        .as_ref()
}

fn load(agent: Agent, content: &str) -> Result<LoadedManifest, String> {
    let manifest = parse_manifest(content)?;
    if !manifest_matches_agent(&manifest, agent) {
        return Err(format!("it's for {}", manifest.id));
    }
    let compiled_rules = compile_manifest(&manifest)?;
    Ok(LoadedManifest {
        manifest,
        compiled_rules,
    })
}

/// The agent's state on this screen. The highest-priority matching rule wins; a known agent
/// that matches nothing is idle (herdr's `default_known_agent_idle_fallback`).
pub(crate) fn detect(agent: Agent, input: DetectionInput<'_>) -> AgentDetection {
    let Some(loaded) = loaded(agent) else {
        return AgentDetection::idle();
    };
    evaluate(&loaded.manifest, &loaded.compiled_rules, input)
}

fn evaluate(
    manifest: &AgentManifest,
    compiled_rules: &[CompiledGate],
    input: DetectionInput<'_>,
) -> AgentDetection {
    let mut matched: Option<&ManifestRule> = None;
    for (rule, compiled) in manifest.rules.iter().zip(compiled_rules) {
        if !compiled_rule_matches(compiled, region(input, &rule.region)) {
            continue;
        }
        match matched {
            Some(previous) if previous.priority >= rule.priority => {}
            _ => matched = Some(rule),
        }
    }
    let Some(rule) = matched else {
        return AgentDetection::idle();
    };
    let state = rule
        .state
        .map(AgentState::from)
        .unwrap_or(AgentState::Unknown);
    AgentDetection {
        state,
        skip_state_update: rule.skip_state_update,
        visible_idle: rule.visible_idle && state == AgentState::Idle,
    }
}

pub(crate) fn parse_manifest(content: &str) -> Result<AgentManifest, String> {
    let manifest = toml::from_str::<AgentManifest>(content).map_err(|err| err.to_string())?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// What would let a rule quietly never match, or say something else than it means, as herdr's
/// files are taken again. herdr checks the rest before it publishes them.
fn validate_manifest(manifest: &AgentManifest) -> Result<(), String> {
    if manifest.rules.is_empty() {
        return Err("manifest must contain at least one rule".to_string());
    }
    for rule in &manifest.rules {
        if rule.skip_state_update {
            if rule.state != Some(ManifestState::Unknown) {
                return Err(format!(
                    "rule {} uses skip_state_update without state = \"unknown\"",
                    rule.id
                ));
            }
            if rule.visible_idle || rule.visible_blocker || rule.visible_working {
                return Err(format!(
                    "rule {} uses skip_state_update with visible state evidence",
                    rule.id
                ));
            }
        }
        validate_region_name(&rule.region)
            .map_err(|err| format!("rule {} uses invalid region: {err}", rule.id))?;
    }
    Ok(())
}

fn validate_region_name(spec: &str) -> Result<(), String> {
    let trimmed = spec.trim();
    match trimmed {
        "whole_recent"
        | "after_last_prompt_marker"
        | "before_current_prompt_marker"
        | "whole_recent_without_current_prompt_marker"
        | "current_prompt_block_marker"
        | "after_current_prompt_block_marker"
        | "prompt_box_body"
        | "above_prompt_box"
        | "last_non_empty_above_prompt_box"
        | "after_last_horizontal_rule"
        | "osc_title"
        | "osc_progress" => Ok(()),
        _ if region_count(trimmed, "bottom_lines").is_some()
            || region_count(trimmed, "bottom_non_empty_lines").is_some()
            || top_region_count(trimmed).is_some() =>
        {
            Ok(())
        }
        _ => Err(trimmed.to_string()),
    }
}

/// Whether a manifest is for `agent`, by its id or an alias.
fn manifest_matches_agent(manifest: &AgentManifest, agent: Agent) -> bool {
    let id = agent.label();
    manifest.id == id
        || manifest.aliases.iter().any(|alias| alias == id)
        || Agent::from_label(&manifest.id) == Some(agent)
        || manifest
            .aliases
            .iter()
            .any(|alias| Agent::from_label(alias) == Some(agent))
}

fn manifest_gate_from_rule(rule: &ManifestRule) -> ManifestGate {
    ManifestGate {
        all: rule.all.clone(),
        any: rule.any.clone(),
        not_gate: rule.not_gate.clone(),
        contains: rule.contains.clone(),
        regex: rule.regex.clone(),
        line_regex: rule.line_regex.clone(),
    }
}

fn compile_manifest(manifest: &AgentManifest) -> Result<Vec<CompiledGate>, String> {
    manifest
        .rules
        .iter()
        .map(|rule| {
            compile_gate(&manifest_gate_from_rule(rule))
                .map_err(|err| format!("rule {} could not be compiled: {err}", rule.id))
        })
        .collect()
}

fn compile_gate(gate: &ManifestGate) -> Result<CompiledGate, String> {
    Ok(CompiledGate {
        all: gate
            .all
            .iter()
            .map(compile_gate)
            .collect::<Result<_, _>>()?,
        any: gate
            .any
            .iter()
            .map(compile_gate)
            .collect::<Result<_, _>>()?,
        not_gate: gate
            .not_gate
            .iter()
            .map(compile_gate)
            .collect::<Result<_, _>>()?,
        contains: gate
            .contains
            .iter()
            .map(|needle| needle.to_lowercase())
            .collect(),
        regex: gate
            .regex
            .iter()
            .map(|pattern| Regex::new(pattern).map_err(|err| err.to_string()))
            .collect::<Result<_, _>>()?,
        line_regex: gate
            .line_regex
            .iter()
            .map(|pattern| Regex::new(pattern).map_err(|err| err.to_string()))
            .collect::<Result<_, _>>()?,
    })
}

fn compiled_rule_matches(gate: &CompiledGate, text: &str) -> bool {
    let lower_text = text.to_lowercase();
    compiled_gate_matches(gate, text, &lower_text)
}

fn compiled_gate_matches(gate: &CompiledGate, text: &str, lower_text: &str) -> bool {
    if !gate
        .contains
        .iter()
        .all(|needle| lower_text.contains(needle))
    {
        return false;
    }

    if !gate.regex.iter().all(|regex| regex.is_match(text)) {
        return false;
    }

    if !gate
        .line_regex
        .iter()
        .all(|regex| text.lines().any(|line| regex.is_match(line)))
    {
        return false;
    }

    if !gate
        .all
        .iter()
        .all(|nested| compiled_gate_matches(nested, text, lower_text))
    {
        return false;
    }

    if !gate.any.is_empty()
        && !gate
            .any
            .iter()
            .any(|nested| compiled_gate_matches(nested, text, lower_text))
    {
        return false;
    }

    if gate
        .not_gate
        .iter()
        .any(|nested| compiled_gate_matches(nested, text, lower_text))
    {
        return false;
    }

    true
}

fn region<'a>(input: DetectionInput<'a>, spec: &str) -> &'a str {
    let trimmed = spec.trim();
    match trimmed {
        "osc_title" => return input.osc_title,
        "osc_progress" => return input.osc_progress,
        _ => {}
    }
    let content = input.screen;
    match trimmed {
        "whole_recent" => content,
        "after_last_prompt_marker" => after_last_prompt_marker(content),
        "before_current_prompt_marker" => before_current_prompt_marker(content),
        "whole_recent_without_current_prompt_marker" => {
            whole_recent_without_current_prompt_marker(content)
        }
        "current_prompt_block_marker" => current_prompt_block_marker(content).unwrap_or(""),
        "after_current_prompt_block_marker" => {
            after_current_prompt_block_marker(content).unwrap_or("")
        }
        "prompt_box_body" => prompt_box_body(content).unwrap_or(""),
        "above_prompt_box" => above_prompt_box(content),
        "last_non_empty_above_prompt_box" => last_non_empty_line(above_prompt_box(content)),
        "after_last_horizontal_rule" => after_last_horizontal_rule(content),
        _ => {
            if let Some(count) = region_count(trimmed, "bottom_lines") {
                return bottom_lines(content, count);
            }
            if let Some(count) = region_count(trimmed, "bottom_non_empty_lines") {
                return bottom_non_empty_lines(content, count);
            }
            if let Some(count) = top_region_count(trimmed) {
                return top_non_empty_lines(content, count);
            }
            ""
        }
    }
}

fn region_count(spec: &str, name: &str) -> Option<usize> {
    spec.strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
        .and_then(|count| count.parse::<usize>().ok())
}

fn top_region_count(spec: &str) -> Option<usize> {
    let count = spec
        .strip_prefix("top_non_empty_lines")?
        .strip_prefix('(')?
        .strip_suffix(')')?;
    if count.starts_with('0') || !count.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    count
        .parse::<usize>()
        .ok()
        .filter(|count| *count <= MAX_TOP_REGION_LINE_COUNT)
}

fn bottom_lines(content: &str, count: usize) -> &str {
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(count);
    slice_from_line_index(content, &lines, start)
}

fn bottom_non_empty_lines(content: &str, count: usize) -> &str {
    let lines: Vec<&str> = content.lines().collect();
    let Some(start_index) = lines
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, line)| !line.trim().is_empty())
        .take(count)
        .last()
        .map(|(index, _)| index)
    else {
        return "";
    };
    slice_from_line_index(content, &lines, start_index)
}

fn top_non_empty_lines(content: &str, count: usize) -> &str {
    let lines: Vec<&str> = content.lines().collect();
    let Some(end_index) = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .take(count)
        .last()
        .map(|(index, _)| index)
    else {
        return "";
    };
    let byte_offset = line_start_offset(content, &lines, end_index + 1);
    &content[..byte_offset]
}

fn after_last_prompt_marker(content: &str) -> &str {
    let lines: Vec<&str> = content.lines().collect();
    let Some(index) = lines.iter().rposition(|line| codex_prompt_line(line)) else {
        return content;
    };
    slice_from_line_index(content, &lines, index + 1)
}

fn before_current_prompt_marker(content: &str) -> &str {
    let lines: Vec<&str> = content.lines().collect();
    let Some(index) = current_codex_prompt_index(&lines) else {
        return content;
    };
    let byte_offset = lines[..index]
        .iter()
        .map(|line| line.len() + 1)
        .sum::<usize>();
    &content[..byte_offset.min(content.len())]
}

fn whole_recent_without_current_prompt_marker(content: &str) -> &str {
    let lines: Vec<&str> = content.lines().collect();
    if current_codex_prompt_index(&lines).is_some() {
        ""
    } else {
        content
    }
}

fn current_prompt_block_marker(content: &str) -> Option<&str> {
    let lines: Vec<&str> = content.lines().collect();
    let prompt_index = current_codex_prompt_index(&lines)?;
    lines[..prompt_index]
        .iter()
        .rev()
        .find(|line| codex_block_marker_line(line))
        .copied()
}

fn after_current_prompt_block_marker(content: &str) -> Option<&str> {
    let lines: Vec<&str> = content.lines().collect();
    let prompt_index = current_codex_prompt_index(&lines)?;
    let block_index = lines[..prompt_index]
        .iter()
        .rposition(|line| codex_block_marker_line(line))?;
    Some(slice_from_line_index(content, &lines, block_index))
}

fn current_codex_prompt_index(lines: &[&str]) -> Option<usize> {
    let prompt_index = lines.iter().rposition(|line| codex_prompt_line(line))?;
    if lines[prompt_index + 1..]
        .iter()
        .any(|line| codex_block_marker_line(line))
    {
        return None;
    }
    Some(prompt_index)
}

fn codex_prompt_line(line: &str) -> bool {
    line == "›" || line.starts_with("› ")
}

fn codex_block_marker_line(line: &str) -> bool {
    line.starts_with('•') || line.starts_with('■') || line.starts_with('✗') || line.starts_with('✓')
}

fn prompt_box_body(content: &str) -> Option<&str> {
    let lines: Vec<&str> = content.lines().collect();
    let top = prompt_box_top_border_index(&lines)?;
    let start = line_start_offset(content, &lines, top + 1);
    let end_index = lines[top + 1..]
        .iter()
        .position(|line| is_horizontal_rule(line))
        .map(|relative| top + 1 + relative)
        .unwrap_or(lines.len());
    let end = line_start_offset(content, &lines, end_index);
    Some(&content[start.min(content.len())..end.min(content.len())])
}

fn above_prompt_box(content: &str) -> &str {
    let lines: Vec<&str> = content.lines().collect();
    let Some(top) = prompt_box_top_border_index(&lines) else {
        return content;
    };
    let end = line_start_offset(content, &lines, top);
    &content[..end.min(content.len())]
}

fn after_last_horizontal_rule(content: &str) -> &str {
    let mut last_rule_end = 0usize;
    let mut offset = 0usize;
    for line in content.lines() {
        let next_offset = offset + line.len() + 1;
        if is_horizontal_rule(line) {
            last_rule_end = next_offset.min(content.len());
        }
        offset = next_offset;
    }
    &content[last_rule_end..]
}

fn last_non_empty_line(content: &str) -> &str {
    content
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
}

fn prompt_box_top_border_index(lines: &[&str]) -> Option<usize> {
    let mut border_count = 0;
    for index in (0..lines.len()).rev() {
        if is_horizontal_rule(lines[index]) {
            border_count += 1;
            if border_count == 2 {
                return Some(index);
            }
        }
    }
    None
}

fn is_horizontal_rule(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }

    let rule_chars = trimmed.chars().take_while(|&ch| ch == '─').count();
    if rule_chars == 0 {
        return false;
    }

    let rule_bytes = trimmed
        .char_indices()
        .nth(rule_chars)
        .map(|(index, _)| index)
        .unwrap_or(trimmed.len());
    let suffix = trimmed[rule_bytes..].trim_start();

    suffix.is_empty() || rule_chars >= 3
}

fn slice_from_line_index<'a>(content: &'a str, lines: &[&str], index: usize) -> &'a str {
    let byte_offset = line_start_offset(content, lines, index);
    &content[byte_offset.min(content.len())..]
}

fn line_start_offset(content: &str, lines: &[&str], index: usize) -> usize {
    lines[..index.min(lines.len())]
        .iter()
        .map(|line| line.len() + 1)
        .sum::<usize>()
        .min(content.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(screen: &str) -> DetectionInput<'_> {
        DetectionInput {
            screen,
            osc_title: "",
            osc_progress: "",
        }
    }

    fn rules_manifest(rules: &str) -> String {
        format!("id = \"codex\"\n\n{rules}\n")
    }

    /// Evaluates a manifest that isn't bundled, as herdr's tests do with overrides.
    fn detect_with(manifest: &str, input: DetectionInput<'_>) -> AgentDetection {
        let manifest = parse_manifest(manifest).expect("a valid manifest");
        let compiled = compile_manifest(&manifest).expect("compiled rules");
        evaluate(&manifest, &compiled, input)
    }

    #[test]
    fn all_bundled_manifests_parse_and_match_their_agent() {
        for agent in Agent::SCREEN_MANIFEST_AGENTS {
            assert!(loaded(agent).is_some(), "{}", agent.label());
        }
    }

    #[test]
    fn known_agent_no_match_defaults_to_idle() {
        let detection = detect(Agent::Codex, input("unmatched-marker"));
        assert_eq!(detection.state, AgentState::Idle);
        assert!(!detection.visible_idle);
    }

    #[test]
    fn rule_semantics_apply_gates_priority_and_line_regex() {
        let manifest = rules_manifest(
            r#"
[[rules]]
id = "low_contains"
state = "idle"
priority = 1
contains = ["match"]

[[rules]]
id = "high_nested_gates"
state = "working"
priority = 10
contains = ["match"]
all = [
  { any = [{ regex = ["w[io]n"] }, { contains = ["fallback"] }] },
]
not = [
  { contains = ["blocked"] },
]

[[rules]]
id = "line_regex"
state = "blocked"
priority = 20
line_regex = ["^exact line$"]
"#,
        );
        assert_eq!(
            detect_with(&manifest, input("match win")).state,
            AgentState::Working
        );
        assert_eq!(
            detect_with(&manifest, input("MATCH fallback")).state,
            AgentState::Working
        );
        assert_eq!(
            detect_with(&manifest, input("match win blocked")).state,
            AgentState::Idle
        );
        assert_eq!(
            detect_with(&manifest, input("match\nexact line\n")).state,
            AgentState::Blocked
        );
        assert_eq!(
            detect_with(&manifest, input("not an exact line")).state,
            AgentState::Idle
        );
    }

    #[test]
    fn osc_regions_read_their_own_inputs() {
        let manifest = rules_manifest(
            r#"
[[rules]]
id = "title"
state = "working"
priority = 10
region = "osc_title"
contains = ["busy"]

[[rules]]
id = "progress"
state = "idle"
priority = 5
region = "osc_progress"
regex = ["^4;0"]
"#,
        );
        let screen_only = DetectionInput {
            screen: "busy 4;0",
            osc_title: "",
            osc_progress: "",
        };
        assert_eq!(detect_with(&manifest, screen_only).state, AgentState::Idle);
        let title = DetectionInput {
            screen: "",
            osc_title: "busy",
            osc_progress: "4;0",
        };
        assert_eq!(detect_with(&manifest, title).state, AgentState::Working);
    }

    #[test]
    fn skip_rule_suppresses_state_update() {
        let manifest = rules_manifest(
            r#"
[[rules]]
id = "activity"
state = "working"
priority = 10
visible_working = true
contains = ["activity-marker"]

[[rules]]
id = "overlay"
state = "unknown"
priority = 20
skip_state_update = true
contains = ["overlay-marker"]
"#,
        );
        let detection = detect_with(&manifest, input("activity-marker overlay-marker"));
        assert_eq!(detection.state, AgentState::Unknown);
        assert!(detection.skip_state_update);
    }

    #[test]
    fn screen_regions_extract_structure() {
        for (screen, spec, expected) in [
            ("old\n\nnew\n", "bottom_lines(2)", "\nnew\n"),
            (
                "before\n› input\nafter\n",
                "after_last_prompt_marker",
                "after\n",
            ),
            (
                "before\n› input\nafter\n",
                "before_current_prompt_marker",
                "before\n",
            ),
            (
                "before\n› input\nafter\n",
                "whole_recent_without_current_prompt_marker",
                "",
            ),
            (
                "no marker\n",
                "whole_recent_without_current_prompt_marker",
                "no marker\n",
            ),
            (
                "• old\n■ latest\n› input\n",
                "current_prompt_block_marker",
                "■ latest",
            ),
            (
                "• old\n■ latest\n› input\n",
                "after_current_prompt_block_marker",
                "■ latest\n› input\n",
            ),
            ("› old\n• new\n", "current_prompt_block_marker", ""),
            (
                "above\n\n───\nbody\n───\nfooter\n",
                "above_prompt_box",
                "above\n\n",
            ),
            (
                "above\n\n───\nbody\n───\nfooter\n",
                "last_non_empty_above_prompt_box",
                "above",
            ),
            (
                "above\n───\nbody\n───\nfooter\n",
                "prompt_box_body",
                "body\n",
            ),
            (
                "above\n───\nbody\n───\nfooter\n",
                "after_last_horizontal_rule",
                "footer\n",
            ),
            (
                "marker\nold\n\nmiddle\nmarker\nnew\n",
                "bottom_non_empty_lines(2)",
                "marker\nnew\n",
            ),
            (
                "\nmarker\nold\n\nmiddle\nmarker\nnew\n",
                "top_non_empty_lines(2)",
                "\nmarker\nold\n",
            ),
        ] {
            assert_eq!(region(input(screen), spec), expected, "region={spec}");
        }
    }

    #[test]
    fn validation_rejects_bad_manifests() {
        for manifest in [
            "id = \"codex\"\n[[rules]]\nid = \"typo\"\nstate = \"working\"\ncontain = [\"Working\"]",
            "id = \"codex\"\n[[rules]]\nid = \"bad_region\"\nstate = \"working\"\nregion = \"after_last_promt_marker\"\ncontains = [\"Working\"]",
            "id = \"codex\"\n[[rules]]\nid = \"bad_regex\"\nstate = \"working\"\nregex = [\"[\"]",
            "id = \"codex\"\n[[rules]]\nid = \"bad_nested\"\nstate = \"working\"\nany = [{ line_regex = [\"[\"] }]",
            "id = \"codex\"\n[[rules]]\nid = \"bad_skip\"\nstate = \"idle\"\nskip_state_update = true\ncontains = [\"menu\"]",
            "id = \"codex\"\n[[rules]]\nid = \"bad_skip_visible\"\nstate = \"unknown\"\nskip_state_update = true\nvisible_blocker = true\ncontains = [\"menu\"]",
        ] {
            assert!(
                load(Agent::Codex, manifest).is_err(),
                "accepted:\n{manifest}"
            );
        }

        for count in ["0", "01", "+1", "65536"] {
            assert!(validate_region_name(&format!("top_non_empty_lines({count})")).is_err());
        }
    }

    #[test]
    fn bundled_manifests_read_real_screens() {
        let claude_permission = "\
 Bash command

   rm -rf build

 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, and don't ask again for rm commands in this project
   3. No, and tell Claude what to do differently (esc)
";
        let detection = detect(Agent::Claude, input(claude_permission));
        assert_eq!(detection.state, AgentState::Blocked);

        let claude_working = "\
✻ Thinking… (12s · ↑ 1.2k tokens · esc to interrupt)

────────────────────────────────────────
❯
────────────────────────────────────────
  ⏵⏵ accept edits on (shift+tab to cycle)
";
        assert_eq!(
            detect(Agent::Claude, input(claude_working)).state,
            AgentState::Working
        );

        let claude_idle = "\
● Done.

────────────────────────────────────────
❯
────────────────────────────────────────
  ? for shortcuts
";
        let detection = detect(Agent::Claude, input(claude_idle));
        assert_eq!(detection.state, AgentState::Idle);
        assert!(detection.visible_idle);

        let codex_title = DetectionInput {
            screen: "",
            osc_title: "⠋ project",
            osc_progress: "",
        };
        assert_eq!(detect(Agent::Codex, codex_title).state, AgentState::Working);
    }

    /// The dialogs herdr's newer rules read (#5192, #5174, #4959), from the screens in their
    /// comments.
    #[test]
    fn bundled_manifests_read_newer_dialogs() {
        let claude_named_question = "\
 Enter to select · ↑/↓ to navigate · Esc to cancel
──── my-session
  3 tasks (1 done, 1 in progress, 1 open)
  ◼ Port the picker
  ◻ Write the tests
  … +2 pending
";
        let detection = detect(Agent::Claude, input(claude_named_question));
        assert_eq!(detection.state, AgentState::Blocked);
        let answered = format!("{claude_named_question}● Done.\n❯ \n");
        assert_ne!(
            detect(Agent::Claude, input(&answered)).state,
            AgentState::Blocked
        );

        let codex_update = "\
  Update available · 0.160.0
  1. Update now
  2. Skip
  enter continue · esc skip
";
        let detection = detect(Agent::Codex, input(codex_update));
        assert_eq!(detection.state, AgentState::Blocked);
        let later = format!("{codex_update}newer output\n");
        assert_ne!(
            detect(Agent::Codex, input(&later)).state,
            AgentState::Blocked
        );

        let antigravity_question = "↑/↓ Navigate · enter Select · esc Skip\nesc to cancel\n";
        let detection = detect(Agent::Antigravity, input(antigravity_question));
        assert_eq!(detection.state, AgentState::Blocked);
        let antigravity_permission =
            "↑/↓ Navigate · tab Amend · ctrl+g edit/expand command\nesc to cancel\n";
        assert_eq!(
            detect(Agent::Antigravity, input(antigravity_permission)).state,
            AgentState::Blocked
        );
        let antigravity_slash_menu =
            "↑/↓ Navigate · enter Select · tab Complete\n? for shortcuts\n";
        assert_ne!(
            detect(Agent::Antigravity, input(antigravity_slash_menu)).state,
            AgentState::Blocked
        );
        let antigravity_working = "⠋ Reading files\n────────────\nesc to cancel\n";
        assert_eq!(
            detect(Agent::Antigravity, input(antigravity_working)).state,
            AgentState::Working
        );
    }
}
