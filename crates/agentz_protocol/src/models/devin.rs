//! Devin's model grammar (`design/devin-fusion`, plan §3): a plain id is a family plus the
//! effort it starts on (`claude-opus-5-5-medium` starts at medium), and `fusion-<lead>
//! -sidekick-<sidekick>` pairs a lead with the fixed model and effort that does its reading,
//! editing, running and verifying. Thinking is the lead's effort; the sidekick's comes only
//! from which sidekick is chosen. [`Fusion`] folds a `model` select's pairings into its
//! leads, sidekicks and the pairs that exist, all in the agent's order. The tests are in
//! `devin/tests.rs`.

use serde::{Deserialize, Serialize};

/// Devin's effort words, in ids lowercase and in names capitalized.
const EFFORTS: [&str; 6] = ["none", "low", "medium", "high", "xhigh", "max"];
const EFFORT_NAMES: [&str; 6] = ["None", "Low", "Medium", "High", "XHigh", "Max"];

/// A Devin model value, read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevinModel<'a> {
    /// `claude-opus-5-5-medium`: the family, and the effort it starts on. A variant with its
    /// effort mid-id (`swe-2-medium-priority`, `glm-5-2-1m`) reads as a family of its own
    /// with no `starts_at`.
    Plain {
        family: &'a str,
        starts_at: Option<&'a str>,
    },
    /// `fusion-<lead>-sidekick-<sidekick>`: the lead's family, the effort it starts on, and
    /// the sidekick's value (`swe-2-medium`: fixed effort included).
    Fusion {
        lead: &'a str,
        lead_starts_at: Option<&'a str>,
        sidekick: &'a str,
    },
}

/// Splits a trailing `-<effort>` off a model id: `claude-opus-5-5-medium` is
/// (`claude-opus-5-5`, medium), `glm-5-2` is (`glm-5-2`, none).
fn split_effort(id: &str) -> (&str, Option<&str>) {
    for effort in EFFORTS {
        if let Some(family) = id
            .strip_suffix(effort)
            .and_then(|family| family.strip_suffix('-'))
        {
            if !family.is_empty() {
                return (family, Some(effort));
            }
        }
    }
    (id, None)
}

pub fn parse(value: &str) -> DevinModel<'_> {
    if let Some(rest) = value.strip_prefix("fusion-") {
        let mut parts = rest.splitn(2, "-sidekick-");
        let lead = parts.next().unwrap_or_default();
        let sidekick = parts.next().unwrap_or_default();
        if !lead.is_empty() && !sidekick.is_empty() && !sidekick.contains("-sidekick-") {
            let (lead, lead_starts_at) = split_effort(lead);
            return DevinModel::Fusion {
                lead,
                lead_starts_at,
                sidekick,
            };
        }
        // A malformed fusion id shows as a plain row, as any unknown value does.
        return DevinModel::Plain {
            family: value,
            starts_at: None,
        };
    }
    let (family, starts_at) = split_effort(value);
    DevinModel::Plain { family, starts_at }
}

/// `Fusion (<lead name> + <sidekick name>)` gives the two names, if it has that shape.
fn fusion_names(name: &str) -> Option<(&str, &str)> {
    let inner = name.strip_prefix("Fusion (")?.strip_suffix(')')?;
    inner.rsplit_once(" + ")
}

/// A name without its effort words ("SWE-2.1 Medium" → "SWE-2.1", "GPT-6.3 Astra High
/// Thinking" → "GPT-6.3 Astra", "GLM-5.2 High" → "GLM-5.2"): the user's pick shows no effort
/// in a name. " Priority" and " 1M" mark real variants and stay ("SWE-2 Medium Priority" →
/// "SWE-2 Priority", "GLM-5.2 High 1M" → "GLM-5.2 1M"), as does " Thinking" alone ("Claude
/// Opus 4.6 Thinking 1M").
pub fn display_name(_value: &str, name: &str) -> String {
    let variant = [" Priority", " 1M"]
        .into_iter()
        .find(|variant| name.ends_with(variant))
        .unwrap_or("");
    let stem = &name[..name.len() - variant.len()];
    let stem = stem.strip_suffix(" Thinking").unwrap_or(stem);
    if let Some((base, effort)) = stem.rsplit_once(' ')
        && !base.is_empty()
        && EFFORT_NAMES.contains(&effort)
    {
        return format!("{base}{variant}");
    }
    name.to_string()
}

/// A sidekick's name keeps its effort — "SWE-2 Medium" and "SWE-2 High" are different
/// sidekicks — and drops only Devin's redundant " Thinking" after it ("GPT-6 Luna High
/// Thinking" → "GPT-6 Luna High", as the design board shows them).
fn sidekick_display_name(name: &str) -> String {
    if let Some(stem) = name.strip_suffix(" Thinking")
        && let Some((_, effort)) = stem.rsplit_once(' ')
        && EFFORT_NAMES.contains(&effort)
    {
        return stem.to_string();
    }
    name.to_string()
}

/// A pairing's two display names from its choice name ("Fusion (Claude Opus 5.5 Medium +
/// SWE-2 High Thinking)" → ("Claude Opus 5.5", "SWE-2 High")), for the chip and the pickers.
pub fn pairing_names(name: &str) -> Option<(String, String)> {
    let (lead, sidekick) = fusion_names(name)?;
    Some((display_name("", lead), sidekick_display_name(sidekick)))
}

/// A fusion lead or sidekick as capabilities list it (`{id, name}`): a lead's id is its
/// family, a sidekick's its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
}

/// The fusion pairings in a `model` select: the leads and sidekicks in the agent's order,
/// and which pairs exist. A pair maps to the value the agent sent, never a rebuilt one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fusion {
    pub leads: Vec<Model>,
    pub sidekicks: Vec<Model>,
    /// (lead index, sidekick index) → the ACP value, in the agent's order.
    pairs: Vec<(usize, usize, String)>,
}

impl Fusion {
    /// Reads the `fusion-` values out of a model select's `(value, name)` choices. `None`
    /// when there are no pairings, so a Devin without fusion (or any agent) stays plain.
    pub fn from_choices(choices: &[(String, String)]) -> Option<Fusion> {
        let mut fusion = Fusion::default();
        for (value, name) in choices {
            let DevinModel::Fusion { lead, sidekick, .. } = parse(value) else {
                continue;
            };
            let (lead_name, sidekick_name) = pairing_names(name)
                .unwrap_or_else(|| (display_name(lead, lead), sidekick_display_name(sidekick)));
            let lead = fusion
                .leads
                .iter()
                .position(|model| model.id == lead)
                .unwrap_or_else(|| {
                    fusion.leads.push(Model {
                        id: lead.to_string(),
                        name: lead_name,
                    });
                    fusion.leads.len() - 1
                });
            let sidekick = fusion
                .sidekicks
                .iter()
                .position(|model| model.id == sidekick)
                .unwrap_or_else(|| {
                    fusion.sidekicks.push(Model {
                        id: sidekick.to_string(),
                        name: sidekick_name,
                    });
                    fusion.sidekicks.len() - 1
                });
            fusion.pairs.push((lead, sidekick, value.clone()));
        }
        (!fusion.pairs.is_empty()).then_some(fusion)
    }

    /// The ACP value of a pairing, by lead family and sidekick id (`None` for a pair Devin
    /// doesn't make: a model never leads or follows itself).
    pub fn value(&self, lead: &str, sidekick: &str) -> Option<&str> {
        let lead = self.leads.iter().position(|model| model.id == lead)?;
        let sidekick = self
            .sidekicks
            .iter()
            .position(|model| model.id == sidekick)?;
        self.pairs
            .iter()
            .find(|(l, s, _)| *l == lead && *s == sidekick)
            .map(|(_, _, value)| value.as_str())
    }

    /// Drops every pair whose value `shown` rejects: what remains is what the pickers list
    /// — the leads and sidekicks keep their names for menus and errors.
    pub fn retain_values(&mut self, shown: impl Fn(&str) -> bool) {
        self.pairs.retain(|(_, _, value)| shown(value));
    }

    /// The sidekicks a lead pairs with, in the agent's order.
    pub fn sidekicks_for<'a>(&'a self, lead: &'a str) -> impl Iterator<Item = &'a Model> + 'a {
        self.leads
            .iter()
            .position(|model| model.id == lead)
            .into_iter()
            .flat_map(move |lead| {
                self.pairs
                    .iter()
                    .filter_map(move |(l, s, _)| (*l == lead).then_some(&self.sidekicks[*s]))
            })
    }

    /// The pairing a lead row picks (3 C): the account's remembered sidekick when the lead
    /// pairs with it, else the default pairing's sidekick when it does, else the lead's
    /// first pairing in the agent's order. `default` is a full fusion value.
    pub fn preferred_value(
        &self,
        lead: &str,
        remembered: Option<&str>,
        default: Option<&str>,
    ) -> Option<&str> {
        if let Some(value) = remembered.and_then(|sidekick| self.value(lead, sidekick)) {
            return Some(value);
        }
        if let Some(DevinModel::Fusion { sidekick, .. }) = default.map(parse) {
            if let Some(value) = self.value(lead, sidekick) {
                return Some(value);
            }
        }
        let lead = self.leads.iter().position(|model| model.id == lead)?;
        self.pairs
            .iter()
            .find(|(l, _, _)| *l == lead)
            .map(|(_, _, value)| value.as_str())
    }
}

#[cfg(test)]
mod tests;
