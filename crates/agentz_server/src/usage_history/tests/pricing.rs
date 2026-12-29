//! LiteLLM's prices as read, and what calls cost at them.

use agentz_protocol::usage_stats::ModelPrice;

use super::*;
use crate::usage_history::pricing::{ModelRate, price};
use crate::usage_history::{Speed, Tokens};

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn cost(model: &str, tokens: Tokens, speed: Speed) -> f64 {
    let table = rate_table();
    price(table.lookup(model), false, &tokens, speed, 1, None).cost
}

const MILLION_INPUT: Tokens = Tokens {
    input: 1_000_000,
    cache_read: 0,
    cache_write: 0,
    cache_write_1h: 0,
    output: 0,
    reasoning: 0,
};

#[test]
fn finds_models_by_their_names_as_agents_write_them() {
    let table = rate_table();
    let input = |model: &str| cost(model, MILLION_INPUT, Speed::Standard);
    // A date at the end, Claude's bracketed variants, and any case.
    assert!(close(input("claude-opus-4-5-20251101"), 5.0));
    assert!(close(input("Claude-Opus-4-5[1m]"), 5.0));
    // A bare name takes the maker's own price over a reseller's (under its 200k tier).
    let short = Tokens {
        input: 100_000,
        ..Tokens::default()
    };
    assert!(close(
        cost("claude-sonnet-4-5", short, Speed::Standard),
        0.3
    ));
    assert!(close(input("grok-code-fast-1"), 0.2));
    assert!(close(
        cost("anthropic/claude-sonnet-4-5", short, Speed::Standard),
        0.3
    ));
    // Routers' prefixes and effort suffixes price as the base model rather than as zero.
    assert!(close(input("devin/claude-opus-5-5"), 6.0));
    assert!(close(input("claude-opus-5-5-high"), 6.0));
    assert!(close(input("grok-4.7-build"), 0.3));
    assert!(close(input("grok-4.7-build-fast"), 0.3));
    assert!(close(input("gemini-4-neon-xhigh"), 0.4));
    assert!(close(input("gemini-4-neon-b"), 0.4));
    // Family names and placeholders aren't priced; a model without an output price isn't
    // listed, rather than priced too low.
    assert!(table.lookup("opus").is_none());
    assert!(table.lookup("<synthetic>").is_none());
    assert!(table.lookup("no-output-model").is_none());
    assert!(table.is_unlisted("swe-2"));
    assert!(!table.is_unlisted("sonnet"));
}

/// Resellers that disagree give a bare name no price, unless its maker publishes one.
#[test]
fn a_bare_name_takes_its_makers_price() {
    let price = |input: f64| serde_json::json!({"input_cost_per_token": input, "output_cost_per_token": input});
    let resellers = serde_json::json!({
        "reseller-a/glm-5.3": price(2e-6),
        "reseller-b/glm-5.3": price(3e-6),
    });
    assert!(RateTable::parse(&resellers).lookup("glm-5.3").is_none());
    let mut with_maker = resellers;
    with_maker["zai/glm-5.3"] = price(1e-6);
    let table = RateTable::parse(&with_maker);
    let rate = table.lookup("glm-5.3").expect("the maker's price");
    assert!(close(
        super::super::pricing::price(Some(rate), false, &MILLION_INPUT, Speed::Standard, 1, None)
            .cost,
        1.0
    ));
}

#[test]
fn bare_names_merge_resellers_complementary_prices() {
    let table = RateTable::parse(&serde_json::json!({
        "reseller-a/merged-model": {
            "input_cost_per_token": 1e-6,
            "output_cost_per_token": 2e-6,
            "input_cost_per_token_priority": 2e-6,
            "output_cost_per_token_priority": 4e-6
        },
        "reseller-b/merged-model": {
            "input_cost_per_token": 1e-6,
            "output_cost_per_token": 2e-6
        }
    }));
    let rate = table.lookup("merged-model").expect("the merged alias");
    assert!(close(
        price(Some(rate), false, &MILLION_INPUT, Speed::Fast, 1, None).cost,
        2.0
    ));
}

#[test]
fn prices_each_kind_of_token_at_its_rate() {
    let table = rate_table();
    let tokens = Tokens {
        input: 10,
        cache_read: 5000,
        cache_write: 1000,
        cache_write_1h: 600,
        output: 50,
        reasoning: 20,
    };
    let priced = price(
        table.lookup("claude-opus-4-5"),
        false,
        &tokens,
        Speed::Standard,
        1,
        None,
    );
    // 10 × $5 + 5,000 × $0.50 + 400 × $6.25 + 600 × $10 (an hour's) + 50 × $25, per
    // million; reasoning is inside output.
    assert!(close(priced.by_type.input, 0.000_05));
    assert!(close(priced.by_type.cache_read, 0.0025));
    assert!(close(priced.by_type.cache_write, 0.0085));
    assert!(close(priced.by_type.output, 0.001_25));
    assert!(close(priced.cost, 0.0123));
    // What the reads would have cost more as input.
    assert!(close(priced.cache_savings, 0.0225));
    assert_eq!(priced.unpriced_tokens, 0);
}

#[test]
fn fast_calls_and_long_prompts_cost_more() {
    // Claude's fast mode by its multiple, Codex's priority by its own prices.
    assert!(close(
        cost("claude-opus-4-5", MILLION_INPUT, Speed::Fast),
        30.0
    ));
    assert!(close(cost("gpt-5-codex", MILLION_INPUT, Speed::Fast), 2.5));
    // A prompt past 200k bills every token at the tier, its cache reads by the base ratio.
    let long = Tokens {
        input: 150_000,
        cache_read: 100_000,
        output: 1_000_000,
        ..Tokens::default()
    };
    let expected = 150_000.0 * 6e-6 + 100_000.0 * 6e-7 + 1_000_000.0 * 2.25e-5;
    assert!(close(
        cost("claude-sonnet-4-5", long, Speed::Standard),
        expected
    ));
    let short = Tokens {
        input: 150_000,
        ..Tokens::default()
    };
    assert!(close(
        cost("claude-sonnet-4-5", short, Speed::Standard),
        0.45
    ));
}

#[test]
fn a_reported_cost_wins_split_as_the_computed_one() {
    let table = rate_table();
    let tokens = Tokens {
        input: 1_000_000,
        output: 100_000,
        ..Tokens::default()
    };
    // Listed at $5 + $2.50.
    let priced = price(
        table.lookup("claude-opus-4-5"),
        false,
        &tokens,
        Speed::Standard,
        1,
        Some(15.0),
    );
    assert!(close(priced.cost, 15.0));
    assert!(close(priced.by_type.input, 10.0));
    assert!(close(priced.by_type.output, 5.0));
    // A model with no price keeps its reported cost, unsplit, and isn't unpriced.
    let priced = price(None, false, &tokens, Speed::Standard, 1, Some(0.5));
    assert!(close(priced.cost, 0.5));
    assert_eq!(priced.by_type.total(), 0.0);
    assert_eq!(priced.unpriced_tokens, 0);
    // Without one, its tokens are counted as unpriced and cost nothing.
    let priced = price(None, false, &tokens, Speed::Standard, 1, None);
    assert_eq!(priced.cost, 0.0);
    assert_eq!(priced.unpriced_tokens, 1_100_000);
}

#[test]
fn a_price_the_user_set_beats_the_list_and_a_reported_cost() {
    let table = rate_table();
    let set = ModelPrice::PerMillion {
        input: 1.0,
        output: 2.0,
        cache_read: None,
        cache_write: Some(4.0),
    };
    let rate = ModelRate::from_price(&set, &table).expect("a rate");
    let tokens = Tokens {
        input: 1_000_000,
        cache_read: 1_000_000,
        cache_write: 1_000_000,
        output: 1_000_000,
        ..Tokens::default()
    };
    let priced = price(Some(&rate), true, &tokens, Speed::Standard, 1, Some(99.0));
    // Cache reads cost what input does when no price was given for them.
    assert!(close(priced.cost, 1.0 + 1.0 + 4.0 + 2.0));
    let mapped = ModelRate::from_price(&ModelPrice::SameAs("claude-opus-4-5".into()), &table)
        .expect("the mapped model's rate");
    assert!(close(
        price(
            Some(&mapped),
            true,
            &MILLION_INPUT,
            Speed::Standard,
            1,
            None
        )
        .cost,
        5.0
    ));
}

#[test]
fn the_built_in_list_prices_the_agents_models() {
    let prices = crate::usage_history::price_list::PriceList::built_in();
    assert!(prices.table.len() > 100);
    for model in [
        "claude-opus-4-5-20251101",
        "gpt-5-codex",
        "grok-code-fast-1",
        "gemini-2.5-pro",
    ] {
        assert!(prices.table.lookup(model).is_some(), "{model} has no price");
    }
}

#[test]
fn a_fetched_list_keeps_only_its_prices() {
    let document = serde_json::json!({
        "sample_spec": {"max_tokens": "set to max"},
        "some-model": {
            "input_cost_per_token": 1e-6,
            "output_cost_per_token": 2e-6,
            "litellm_provider": "openai",
            "supports_vision": true,
            "provider_specific_entry": {"fast": 2}
        }
    });
    let kept = crate::usage_history::price_list::prices_only(document);
    assert_eq!(
        kept,
        serde_json::json!({"some-model": {
            "input_cost_per_token": 1e-6,
            "output_cost_per_token": 2e-6,
            "provider_specific_entry": {"fast": 2}
        }})
    );
}
