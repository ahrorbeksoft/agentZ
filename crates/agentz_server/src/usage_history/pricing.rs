//! Prices per token from LiteLLM's `model_prices_and_context_window.json`, read as t3code's
//! `usagePricing.ts` reads it, and what a model call costs at them. Costs are API-equivalent
//! estimates, not a bill.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use agentz_protocol::usage_stats::{CostByType, ModelPrice};
use regex::Regex;
use serde_json::{Map, Value};

use super::{Speed, Tokens};

/// Dollars per token.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TokenRates {
    input: f64,
    output: f64,
    cache_read: f64,
    cache_write: f64,
    /// Cache writes kept for an hour; the 5-minute rate where none is published.
    cache_write_1h: f64,
}

impl TokenRates {
    fn scaled(&self, multiple: f64) -> Self {
        Self {
            input: self.input * multiple,
            output: self.output * multiple,
            cache_read: self.cache_read * multiple,
            cache_write: self.cache_write * multiple,
            cache_write_1h: self.cache_write_1h * multiple,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct SpeedRates {
    standard: TokenRates,
    fast: Option<TokenRates>,
    ultrafast: Option<TokenRates>,
}

/// A request whose prompt passes `threshold` tokens bills every token at this tier.
#[derive(Clone, Debug, PartialEq)]
struct ContextTier {
    threshold: u64,
    rates: SpeedRates,
}

/// A model's prices. LiteLLM's flex and batch prices are left out: histories don't say
/// which requests used them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModelRate {
    rates: SpeedRates,
    /// By descending threshold.
    tiers: Vec<ContextTier>,
}

/// Every model's prices, by its name in lower case, with bare names for the vendors'
/// prefixed ones.
#[derive(Clone, Debug, Default)]
pub(crate) struct RateTable {
    rates: HashMap<String, ModelRate>,
}

/// The prefixes of the model makers' own APIs in LiteLLM, whose price beats a cloud's or a
/// reseller's for a bare name.
const FIRST_PARTY: [&str; 10] = [
    "anthropic",
    "deepseek",
    "gemini",
    "meta",
    "minimax",
    "mistral",
    "moonshot",
    "openai",
    "xai",
    "zai",
];

/// Placeholders that were never billed, and family names that don't say which generation.
const UNPRICEABLE: [&str; 6] = [
    "<synthetic>",
    "synthetic",
    "opus",
    "sonnet",
    "haiku",
    "fable",
];

static CONTEXT_TIER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^input_cost_per_token_above_(\d{1,7})k_tokens(?:_priority|_ultrafast)?$")
        .expect("a valid pattern")
});
static DATE_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-(?:\d{8}|\d{4}-\d{2}-\d{2})$").expect("a valid pattern"));
static VARIANT_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"-(?:build-fast|build|extra-low|xhigh|low|medium|high|tiered|control|thinking|agent|orchestrator|trial|[nrhk])$",
    )
    .expect("a valid pattern")
});
pub(super) static GEMINI3_AGENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^gemini-3-flash-(?:agent(?:-[ab])?|[ab])$").expect("a valid pattern")
});

fn number(entry: &Map<String, Value>, name: &str) -> Option<f64> {
    entry
        .get(name)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite())
}

/// A missing cache rate falls back to input's (or to the standard rates' ratio), and a
/// missing 1-hour write rate to the 5-minute one.
fn read_rates(
    entry: &Map<String, Value>,
    suffix: &str,
    standard: Option<&TokenRates>,
    output_fallback: Option<f64>,
) -> Option<TokenRates> {
    let input = number(entry, &format!("input_cost_per_token{suffix}"))?;
    let output = number(entry, &format!("output_cost_per_token{suffix}")).or(output_fallback)?;
    let cache_rate = |name: &str, field: fn(&TokenRates) -> f64, fallback: f64| {
        number(entry, &format!("{name}{suffix}")).unwrap_or_else(|| match standard {
            Some(standard) if standard.input > 0.0 => field(standard) / standard.input * input,
            _ => fallback,
        })
    };
    let cache_write = cache_rate(
        "cache_creation_input_token_cost",
        |rates| rates.cache_write,
        input,
    );
    Some(TokenRates {
        input,
        output,
        cache_read: cache_rate(
            "cache_read_input_token_cost",
            |rates| rates.cache_read,
            input,
        ),
        cache_write,
        cache_write_1h: cache_rate(
            "cache_creation_input_token_cost_above_1hr",
            |rates| rates.cache_write_1h,
            cache_write,
        ),
    })
}

fn read_speeds(entry: &Map<String, Value>, standard: TokenRates, suffix: &str) -> SpeedRates {
    let fast_multiple = entry
        .get("provider_specific_entry")
        .and_then(|specific| specific.get("fast"))
        .and_then(Value::as_f64)
        .filter(|multiple| multiple.is_finite() && *multiple > 0.0);
    SpeedRates {
        standard,
        fast: match fast_multiple {
            Some(multiple) => Some(standard.scaled(multiple)),
            None => read_rates(entry, &format!("{suffix}_priority"), Some(&standard), None),
        },
        ultrafast: read_rates(entry, &format!("{suffix}_ultrafast"), Some(&standard), None),
    }
}

/// Fields a tier leaves out fall back to the base rates.
fn read_tiers(entry: &Map<String, Value>, base: &TokenRates) -> Vec<ContextTier> {
    let mut thresholds: Vec<u64> = entry
        .keys()
        .filter_map(|key| CONTEXT_TIER.captures(key)?.get(1)?.as_str().parse().ok())
        .collect();
    thresholds.sort_unstable_by(|a, b| b.cmp(a));
    thresholds.dedup();
    thresholds
        .into_iter()
        .map(|threshold| {
            let suffix = format!("_above_{threshold}k_tokens");
            let standard =
                read_rates(entry, &suffix, Some(base), Some(base.output)).unwrap_or(*base);
            ContextTier {
                threshold: threshold * 1000,
                rates: read_speeds(entry, standard, &suffix),
            }
        })
        .collect()
}

fn normalized(model: &str) -> String {
    model.trim().to_lowercase()
}

fn bare_name(key: &str) -> &str {
    key.rsplit_once('/').map_or(key, |(_, bare)| bare)
}

/// The base model a variant is billed closest to (t3code's Antigravity `rateModel`, with
/// the routers' suffixes Stats meets in other histories). Only a fallback after the exact
/// name, so a price published for the variant itself wins.
pub(super) fn rate_model_fallback(key: &str) -> Option<String> {
    if GEMINI3_AGENT.is_match(key) {
        return Some("gemini-3.5-flash".to_string());
    }
    match key {
        "gemini-3.7-flash-safety-le" => return Some("gemini-3.7-flash".to_string()),
        "gemini-pro-orchestrator-neon" => return Some("gemini-4-neon".to_string()),
        "gemini-pro-orchestrator-argon" | "gemini-pro-orchestrator-g1-pro" => {
            return Some("gemini-4-argon".to_string());
        }
        "gemini-pro-orchestrator" => return Some("gemini-4-carbon".to_string()),
        "gemini-3-flash" => return Some("gemini-3-flash-preview".to_string()),
        _ => {}
    }
    // Google's `-b` variants. Other makers' `-b` can be a size.
    if let Some(base) = key
        .strip_suffix("-b")
        .filter(|_| key.starts_with("gemini-"))
    {
        return Some(base.to_string());
    }
    let stripped = VARIANT_SUFFIX.replace(key, "");
    (stripped != key).then(|| stripped.into_owned())
}

fn merge_speeds(a: &SpeedRates, b: &SpeedRates) -> Option<SpeedRates> {
    if a.standard != b.standard {
        return None;
    }
    let merge_optional = |a: Option<TokenRates>, b: Option<TokenRates>| match (a, b) {
        (Some(a), Some(b)) if a != b => None,
        (Some(rates), _) | (_, Some(rates)) => Some(Some(rates)),
        (None, None) => Some(None),
    };
    Some(SpeedRates {
        standard: a.standard,
        fast: merge_optional(a.fast, b.fast)?,
        ultrafast: merge_optional(a.ultrafast, b.ultrafast)?,
    })
}

/// Two resellers often publish complementary parts of one price list: a missing speed or
/// tier fills from the other, while a different price for the same thing is a conflict.
fn merge_alias_rate(a: &ModelRate, b: &ModelRate) -> Option<ModelRate> {
    let rates = merge_speeds(&a.rates, &b.rates)?;
    let tiers = if a.tiers.is_empty() {
        b.tiers.clone()
    } else if b.tiers.is_empty() {
        a.tiers.clone()
    } else if a.tiers.len() == b.tiers.len() {
        a.tiers
            .iter()
            .zip(&b.tiers)
            .map(|(a, b)| {
                if a.threshold != b.threshold {
                    return None;
                }
                merge_speeds(&a.rates, &b.rates).map(|rates| ContextTier {
                    threshold: a.threshold,
                    rates,
                })
            })
            .collect::<Option<Vec<_>>>()?
    } else {
        return None;
    };
    Some(ModelRate { rates, tiers })
}

impl RateTable {
    /// The table in LiteLLM's document. Models without input and output prices are left out,
    /// rather than priced too low.
    pub fn parse(document: &Value) -> Self {
        let mut rates = HashMap::new();
        let Some(entries) = document.as_object() else {
            return Self::default();
        };
        for (name, entry) in entries {
            let Some(entry) = entry.as_object() else {
                continue;
            };
            let Some(standard) = read_rates(entry, "", None, None) else {
                continue;
            };
            let key = normalized(name);
            if key.is_empty() {
                continue;
            }
            rates.insert(
                key,
                ModelRate {
                    rates: read_speeds(entry, standard, ""),
                    tiers: read_tiers(entry, &standard),
                },
            );
        }

        // Bare names for prefixed ones, where their prices agree; the maker's own wins.
        let mut aliases: BTreeMap<String, (Option<ModelRate>, bool)> = BTreeMap::new();
        for (key, rate) in &rates {
            let slash = key.find('/');
            let alias = match slash {
                Some(_) => bare_name(key),
                // Only Bedrock's base id: its regional ones carry markups.
                None => key.strip_prefix("anthropic.").unwrap_or(key),
            };
            if alias.is_empty() || alias == key || rates.contains_key(alias) {
                continue;
            }
            let first_party = slash.is_some_and(|slash| FIRST_PARTY.contains(&&key[..slash]));
            match aliases.get_mut(alias) {
                None => {
                    aliases.insert(alias.to_string(), (Some(rate.clone()), first_party));
                }
                Some(held) if first_party && !held.1 => *held = (Some(rate.clone()), true),
                Some(held) if held.1 == first_party => {
                    held.0 = held
                        .0
                        .as_ref()
                        .and_then(|held| merge_alias_rate(held, rate));
                }
                Some(_) => {}
            }
        }
        for (alias, (rate, _)) in aliases {
            if let Some(rate) = rate {
                rates.insert(alias, rate);
            }
        }
        Self { rates }
    }

    pub fn len(&self) -> usize {
        self.rates.len()
    }

    /// A model's prices: its own name, else with its maker's prefix, else without a date
    /// at its end (`claude-…-20261101`). Claude's bracketed context variants price as the
    /// base model. A router's prefix (`devin/claude-…`) and an effort or routing suffix
    /// (`-high`, `-build`) fall back to the base model's price rather than none: Stats are
    /// API-equivalent estimates, and zero would hide the use altogether.
    pub fn lookup(&self, model: &str) -> Option<&ModelRate> {
        let key = normalized(model);
        let key = key.split_once('[').map_or(key.as_str(), |(base, _)| base);
        if bare_name(key).is_empty() || UNPRICEABLE.contains(&bare_name(key)) {
            return None;
        }
        let bare = bare_name(key);
        self.lookup_key(key)
            .or_else(|| (bare != key).then(|| self.lookup_key(bare)).flatten())
            .or_else(|| rate_model_fallback(key).and_then(|fallback| self.lookup_key(&fallback)))
            .or_else(|| rate_model_fallback(bare).and_then(|fallback| self.lookup_key(&fallback)))
    }

    fn lookup_key(&self, key: &str) -> Option<&ModelRate> {
        let find = |key: &str| {
            self.rates.get(key).or_else(|| {
                ["anthropic", "openai", "xai", "gemini"]
                    .iter()
                    .find_map(|maker| self.rates.get(&format!("{maker}/{key}")))
            })
        };
        find(key).or_else(|| {
            let undated = DATE_SUFFIX.replace(key, "");
            (undated != key).then(|| find(&undated)).flatten()
        })
    }

    /// A model the table should price but doesn't: a newer list may have it.
    pub fn is_unlisted(&self, model: &str) -> bool {
        let key = normalized(model);
        let bare = bare_name(key.split_once('[').map_or(key.as_str(), |(base, _)| base));
        !bare.is_empty() && !UNPRICEABLE.contains(&bare) && self.lookup(model).is_none()
    }
}

impl ModelRate {
    /// The prices a user set (Set Price): no tiers or speeds. `table` gives the model a
    /// price is mapped to.
    pub fn from_price(price: &ModelPrice, table: &RateTable) -> Option<Self> {
        match price {
            ModelPrice::PerMillion {
                input,
                output,
                cache_read,
                cache_write,
            } => {
                let per_token = |dollars: f64| dollars / 1_000_000.0;
                let cache_write = per_token(cache_write.unwrap_or(*input));
                Some(Self {
                    rates: SpeedRates {
                        standard: TokenRates {
                            input: per_token(*input),
                            output: per_token(*output),
                            cache_read: per_token(cache_read.unwrap_or(*input)),
                            cache_write,
                            cache_write_1h: cache_write,
                        },
                        fast: None,
                        ultrafast: None,
                    },
                    tiers: Vec::new(),
                })
            }
            ModelPrice::SameAs(model) => table.lookup(model).cloned(),
            ModelPrice::Unknown(_) => None,
        }
    }

    /// The rates a call is billed at: the tier its prompt passes (averaged over its calls,
    /// since tiers apply per request), at its speed where the tier has one.
    fn rates_for(&self, speed: Speed, tokens: &Tokens, calls: u32) -> &TokenRates {
        let prompt =
            (tokens.input + tokens.cache_read + tokens.cache_write) / u64::from(calls.max(1));
        let tier = self
            .tiers
            .iter()
            .find(|tier| prompt > tier.threshold)
            .map(|tier| &tier.rates);
        fn at_speed(rates: &SpeedRates, speed: Speed) -> Option<&TokenRates> {
            match speed {
                Speed::Standard => Some(&rates.standard),
                Speed::Fast => rates.fast.as_ref(),
                Speed::Ultrafast => rates.ultrafast.as_ref(),
            }
        }
        tier.and_then(|tier| at_speed(tier, speed))
            .or_else(|| at_speed(&self.rates, speed))
            .or(tier.map(|tier| &tier.standard))
            .unwrap_or(&self.rates.standard)
    }
}

/// What a call costs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Priced {
    pub cost: f64,
    pub by_type: CostByType,
    pub cache_savings: f64,
    /// Its tokens, when nothing priced it.
    pub unpriced_tokens: u64,
}

/// A call's cost at `rate`. A reported cost wins over the computed one, split by type as the
/// computed one is, unless the user set the model's price (`set`). Reasoning is inside
/// output, so it isn't added again.
pub(crate) fn price(
    rate: Option<&ModelRate>,
    set: bool,
    tokens: &Tokens,
    speed: Speed,
    calls: u32,
    reported: Option<f64>,
) -> Priced {
    let reported = reported.filter(|cost| !set && cost.is_finite());
    let Some(rate) = rate else {
        return match reported {
            Some(cost) => Priced {
                cost,
                ..Priced::default()
            },
            None => Priced {
                unpriced_tokens: tokens.total(),
                ..Priced::default()
            },
        };
    };
    let rates = rate.rates_for(speed, tokens, calls);
    let one_hour = tokens.cache_write_1h.min(tokens.cache_write);
    let listed = CostByType {
        input: tokens.input as f64 * rates.input,
        cache_read: tokens.cache_read as f64 * rates.cache_read,
        cache_write: (tokens.cache_write - one_hour) as f64 * rates.cache_write
            + one_hour as f64 * rates.cache_write_1h,
        output: tokens.output as f64 * rates.output,
    };
    let cache_savings = tokens.cache_read as f64 * (rates.input - rates.cache_read);
    let listed_cost = listed.total();
    match reported {
        Some(cost) if listed_cost <= 0.0 => Priced {
            cost,
            cache_savings,
            ..Priced::default()
        },
        Some(cost) => {
            let scale = cost / listed_cost;
            Priced {
                cost,
                by_type: CostByType {
                    input: listed.input * scale,
                    cache_read: listed.cache_read * scale,
                    cache_write: listed.cache_write * scale,
                    output: listed.output * scale,
                },
                cache_savings,
                unpriced_tokens: 0,
            }
        }
        None => Priced {
            cost: listed_cost,
            by_type: listed,
            cache_savings,
            unpriced_tokens: 0,
        },
    }
}
