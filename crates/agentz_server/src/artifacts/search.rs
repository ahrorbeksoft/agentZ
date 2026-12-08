//! An artifact in plain words: the lines search looks through, and its card's preview.

use agentz_protocol::artifacts::{Artifact, ArtifactId, ArtifactKind, Design, TODAY};
use anyhow::Result;

use super::ArtifactStore;

impl ArtifactStore {
    /// Every artifact whose words hold all of the query's, with the line that does: a
    /// document's, or a design's topics, variants and comments (topic 5 A). A match in the
    /// title alone has no line.
    pub fn search(&self, query: &str) -> Vec<(ArtifactId, String)> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(str::to_lowercase)
            .filter(|word| !word.is_empty())
            .collect();
        if words.is_empty() {
            return Vec::new();
        }
        let holds = |text: &str| {
            let text = text.to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        let mut found = Vec::new();
        for artifact in &self.artifacts {
            let lines = self.words_of(artifact).unwrap_or_default();
            if let Some(line) = lines.iter().find(|line| holds(line)) {
                found.push((artifact.id.clone(), line.clone()));
            } else if holds(&artifact.title) || holds(&lines.join(" ")) {
                found.push((artifact.id.clone(), String::new()));
            }
        }
        found
    }

    /// The latest version's lines to search: a document's, or a design's words.
    fn words_of(&self, artifact: &Artifact) -> Result<Vec<String>> {
        let version = artifact.latest();
        match artifact.kind {
            ArtifactKind::Document => Ok(self
                .read_source(&artifact.id, version)?
                .lines()
                .map(|line| plain_line(line))
                .filter(|line| !line.is_empty())
                .collect()),
            ArtifactKind::Design => {
                let design = self.read_design(&artifact.id, version)?;
                let picks = self.read_picks(&artifact.id, version);
                let mut lines = Vec::new();
                if !design.intro.is_empty() {
                    lines.push(design.intro.clone());
                }
                for (index, topic) in design.topics.iter().enumerate() {
                    lines.push(format!("{}. {}", index + 1, topic.title));
                    if !topic.description.is_empty() {
                        lines.push(format!("{}: {}", topic.title, topic.description));
                    }
                    let variants = topic
                        .today
                        .iter()
                        .map(|today| (TODAY.to_string(), today))
                        .chain(
                            topic
                                .variants
                                .iter()
                                .map(|variant| (variant.name.clone(), variant)),
                        );
                    for (key, variant) in variants {
                        let label = topic.label(&key);
                        for text in [&variant.description, &variant.good, &variant.cost] {
                            if !text.is_empty() {
                                lines.push(format!("{label}: {text}"));
                            }
                        }
                        if variant.description.is_empty() {
                            lines.push(label);
                        }
                    }
                    for (key, comment) in &picks.topic(index).comments {
                        lines.push(format!("Comment on {}: {comment}", topic.short_label(key)));
                    }
                }
                Ok(lines)
            }
        }
    }
}

const MAX_PREVIEW_CHARS: usize = 280;

/// A document's first lines for its card, past a first heading that's its title.
pub(super) fn preview_of_document(source: &str, title: &str) -> String {
    let mut preview = String::new();
    for line in source.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("```") || line.starts_with('|') {
            if !preview.is_empty() && line.is_empty() {
                break;
            }
            continue;
        }
        if line.starts_with('#') {
            if preview.is_empty() {
                continue;
            }
            break;
        }
        let plain = plain_line(line);
        if plain.eq_ignore_ascii_case(title) {
            continue;
        }
        if !preview.is_empty() {
            preview.push(' ');
        }
        preview.push_str(&plain);
        if preview.chars().count() >= MAX_PREVIEW_CHARS {
            break;
        }
    }
    shorten(&preview)
}

pub(super) fn preview_of_design(design: &Design) -> String {
    let text = if design.intro.trim().is_empty() {
        design
            .topics
            .first()
            .map(|topic| topic.description.clone())
            .unwrap_or_default()
    } else {
        design.intro.clone()
    };
    shorten(text.trim())
}

fn shorten(text: &str) -> String {
    if text.chars().count() <= MAX_PREVIEW_CHARS {
        return text.to_string();
    }
    let mut short: String = text.chars().take(MAX_PREVIEW_CHARS).collect();
    short.push('…');
    short
}

/// A line of Markdown without its marks, for previews and search.
fn plain_line(line: &str) -> String {
    let line = line.trim();
    let line = line.trim_start_matches(['#', '>', ' ']);
    let line = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .unwrap_or(line);
    line.replace("**", "")
        .replace("__", "")
        .replace('`', "")
        .trim()
        .to_string()
}
