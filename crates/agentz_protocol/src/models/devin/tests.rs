use super::*;

/// Devin 3000.17.16's `session/new` answer, recorded on an agentZ account with no prompt
/// sent (`design/devin-fusion/plan.md` §1).
fn model_choices() -> Vec<(String, String)> {
    let session: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../design/devin-fusion/session-new.json"
    ))
    .expect("session-new.json parses");
    session["configOptions"]
        .as_array()
        .expect("configOptions")
        .iter()
        .find(|option| option["id"] == "model")
        .expect("a model option")["options"]
        .as_array()
        .expect("options")
        .iter()
        .map(|option| {
            (
                option["value"].as_str().expect("value").to_string(),
                option["name"].as_str().expect("name").to_string(),
            )
        })
        .collect()
}

fn fusion() -> Fusion {
    Fusion::from_choices(&model_choices()).expect("Devin's list has pairings")
}

#[test]
fn every_value_parses() {
    let choices = model_choices();
    assert_eq!(choices.len(), 185);
    let (mut plain, mut fused) = (0, 0);
    for (value, _) in &choices {
        match parse(value) {
            DevinModel::Plain { family, .. } => {
                plain += 1;
                assert!(!family.is_empty(), "{value}");
            }
            DevinModel::Fusion {
                lead,
                lead_starts_at,
                sidekick,
            } => {
                fused += 1;
                assert!(!lead.is_empty() && !sidekick.is_empty(), "{value}");
                // Every lead id in Devin's list carries its starting effort.
                assert!(lead_starts_at.is_some(), "{value}");
            }
        }
    }
    assert_eq!((plain, fused), (67, 118));
}

#[test]
fn plain_values_split_family_and_starting_effort() {
    assert_eq!(
        parse("claude-opus-5-5-medium"),
        DevinModel::Plain {
            family: "claude-opus-5-5",
            starts_at: Some("medium")
        }
    );
    assert_eq!(
        parse("gpt-5-4-none"),
        DevinModel::Plain {
            family: "gpt-5-4",
            starts_at: Some("none")
        }
    );
    // Older ids carry no effort, and variants keep their suffix in the family.
    assert_eq!(
        parse("claude-opus-4-6"),
        DevinModel::Plain {
            family: "claude-opus-4-6",
            starts_at: None
        }
    );
    assert_eq!(
        parse("claude-opus-4-6-thinking-1m"),
        DevinModel::Plain {
            family: "claude-opus-4-6-thinking-1m",
            starts_at: None
        }
    );
    assert_eq!(
        parse("swe-2-medium-priority"),
        DevinModel::Plain {
            family: "swe-2-medium-priority",
            starts_at: None
        }
    );
    assert_eq!(
        parse("adaptive"),
        DevinModel::Plain {
            family: "adaptive",
            starts_at: None
        }
    );
}

#[test]
fn fusion_values_split_lead_and_sidekick() {
    assert_eq!(
        parse("fusion-claude-opus-5-5-medium-sidekick-swe-2-medium"),
        DevinModel::Fusion {
            lead: "claude-opus-5-5",
            lead_starts_at: Some("medium"),
            sidekick: "swe-2-medium"
        }
    );
    assert_eq!(
        parse("fusion-gemini-4-neon-high-sidekick-glm-5-2"),
        DevinModel::Fusion {
            lead: "gemini-4-neon",
            lead_starts_at: Some("high"),
            sidekick: "glm-5-2"
        }
    );
}

#[test]
fn malformed_fusion_values_read_as_plain() {
    for value in [
        "fusion",
        "fusion-",
        "fusion-claude-opus-5-5-medium",
        "fusion--sidekick-swe-2-medium",
        "fusion-claude-opus-5-5-medium-sidekick-",
        "fusion-a-sidekick-b-sidekick-c",
    ] {
        assert_eq!(
            parse(value),
            DevinModel::Plain {
                family: value,
                starts_at: None
            },
            "{value}"
        );
    }
}

#[test]
fn display_names_drop_the_effort_words() {
    for (name, shown) in [
        ("SWE-2.1 Medium", "SWE-2.1"),
        ("SWE-2 High", "SWE-2"),
        ("SWE-2 Medium Priority", "SWE-2 Priority"),
        ("SWE-2 Flash Medium Priority", "SWE-2 Flash Priority"),
        ("GLM-5.2 High", "GLM-5.2"),
        ("GLM-5.2 High 1M", "GLM-5.2 1M"),
        ("GPT-6.3 Astra High Thinking", "GPT-6.3 Astra"),
        ("GPT-5.6 Sol Low Thinking", "GPT-5.6 Sol"),
        ("Claude Fable 5.1 Low", "Claude Fable 5.1"),
        ("Gemini 4 Neon High", "Gemini 4 Neon"),
    ] {
        assert_eq!(display_name("any-value", name), shown, "{name}");
    }
}

#[test]
fn display_names_keep_variants_and_unknown_names() {
    for name in [
        "Claude Opus 5.5",
        "Claude Opus 4.6",
        "Claude Opus 4.6 Thinking",
        "Claude Opus 4.6 1M",
        "Claude Opus 4.6 Thinking 1M",
        "Adaptive",
        "Kimi K2.6",
        "Nemotron 3.5 Lightning",
        "SWE-2.1 Priority",
        "GPT-6 Luna",
    ] {
        assert_eq!(display_name("any-value", name), name, "{name}");
    }
}

#[test]
fn from_choices_lists_leads_and_sidekicks_in_devins_order() {
    let fusion = fusion();
    assert_eq!(
        fusion
            .leads
            .iter()
            .map(|lead| lead.id.as_str())
            .collect::<Vec<_>>(),
        [
            "claude-opus-5-5",
            "claude-fable-5-2",
            "claude-sonnet-5-5",
            "gpt-6-3-astra",
            "gpt-6-2-astra",
            "gpt-6-2-sol",
            "gemini-4-neon",
            "claude-fable-5-1",
            "gpt-5-6-sol",
            "claude-opus-5",
            "gpt-6-1-sol",
        ]
    );
    assert_eq!(fusion.leads[0].name, "Claude Opus 5.5");
    assert_eq!(fusion.leads[3].name, "GPT-6.3 Astra");
    assert_eq!(
        fusion
            .sidekicks
            .iter()
            .map(|sidekick| (sidekick.id.as_str(), sidekick.name.as_str()))
            .collect::<Vec<_>>(),
        [
            ("swe-2-medium", "SWE-2 Medium"),
            ("swe-2-1-medium", "SWE-2.1 Medium"),
            ("gpt-6-luna-high", "GPT-6 Luna High"),
            ("gpt-6-1-terra-high", "GPT-6.1 Terra High"),
            ("glm-5-2", "GLM-5.2 High"),
            ("gpt-5-6-sol-high", "GPT-5.6 Sol High"),
            ("gpt-6-2-sol-high", "GPT-6.2 Sol High"),
            ("swe-2-high", "SWE-2 High"),
            ("swe-2-flash-max", "SWE-2 Flash Max"),
            ("claude-sonnet-5-5-medium", "Claude Sonnet 5.5 Medium"),
            ("claude-haiku-5-5-medium", "Claude Haiku 5.5 Medium"),
        ]
    );
}

#[test]
fn every_pair_but_the_three_self_pairs_exists() {
    let fusion = fusion();
    assert_eq!(fusion.pairs.len(), 118);
    for lead in &fusion.leads {
        assert_eq!(
            fusion.sidekicks_for(&lead.id).count(),
            11 - usize::from(matches!(
                lead.id.as_str(),
                "claude-sonnet-5-5" | "gpt-6-2-sol" | "gpt-5-6-sol"
            )),
            "{}",
            lead.id
        );
    }
    // Devin makes no pairing of a model with itself.
    assert_eq!(
        fusion.value("claude-sonnet-5-5", "claude-sonnet-5-5-medium"),
        None
    );
    assert_eq!(fusion.value("gpt-6-2-sol", "gpt-6-2-sol-high"), None);
    assert_eq!(fusion.value("gpt-5-6-sol", "gpt-5-6-sol-high"), None);
}

#[test]
fn value_returns_the_recorded_id() {
    let fusion = fusion();
    assert_eq!(
        fusion.value("claude-opus-5-5", "swe-2-medium"),
        Some("fusion-claude-opus-5-5-medium-sidekick-swe-2-medium")
    );
    assert_eq!(
        fusion.value("gemini-4-neon", "claude-haiku-5-5-medium"),
        Some("fusion-gemini-4-neon-high-sidekick-claude-haiku-5-5-medium")
    );
    assert_eq!(fusion.value("claude-opus-5-5", "no-such"), None);
    assert_eq!(fusion.value("no-such", "swe-2-medium"), None);
}

#[test]
fn preferred_value_remembers_then_falls_back() {
    let fusion = fusion();
    let default = "fusion-claude-opus-5-5-medium-sidekick-swe-2-high";
    // A remembered sidekick the lead pairs with wins.
    assert_eq!(
        fusion.preferred_value("claude-opus-5-5", Some("gpt-6-luna-high"), Some(default)),
        Some("fusion-claude-opus-5-5-medium-sidekick-gpt-6-luna-high")
    );
    // A remembered sidekick this lead doesn't pair with gives way to the default's.
    assert_eq!(
        fusion.preferred_value(
            "claude-sonnet-5-5",
            Some("claude-sonnet-5-5-medium"),
            Some(default)
        ),
        Some("fusion-claude-sonnet-5-5-high-sidekick-swe-2-high")
    );
    // The default pairing's sidekick applies to another lead.
    assert_eq!(
        fusion.preferred_value("gpt-6-3-astra", None, Some(default)),
        Some("fusion-gpt-6-3-astra-high-sidekick-swe-2-high")
    );
    // A default whose sidekick the lead doesn't pair with, or a default that isn't a
    // pairing at all, leaves the lead's first pairing in Devin's order.
    let sonnet_sidekick = "fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium";
    assert_eq!(
        fusion.preferred_value("claude-sonnet-5-5", None, Some(sonnet_sidekick)),
        Some("fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium")
    );
    assert_eq!(
        fusion.preferred_value("gpt-6-1-sol", None, Some(default)),
        Some("fusion-gpt-6-1-sol-low-sidekick-swe-2-high")
    );
    assert_eq!(
        fusion.preferred_value("gpt-6-1-sol", None, Some("swe-2-high")),
        Some("fusion-gpt-6-1-sol-low-sidekick-swe-2-medium")
    );
    assert_eq!(
        fusion.preferred_value("gpt-6-1-sol", None, None),
        Some("fusion-gpt-6-1-sol-low-sidekick-swe-2-medium")
    );
    assert_eq!(
        fusion.preferred_value("no-such-lead", None, Some(default)),
        None
    );
}
