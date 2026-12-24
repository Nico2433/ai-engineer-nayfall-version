//! The Claude models and their prices.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Claude models: capabilities and prices (dollars per million tokens)

/// `cache_write` is the 5-minute rate; 1-hour writes cost 2x input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

pub struct ModelInfo {
    pub key: &'static str,
    pub id: &'static str,
    pub label: &'static str,
    pub updates: bool,
    pub fallback: bool,
    pub price: Price,
    /// Prompts over 100K tokens cost this instead.
    pub long_prompt: Option<Price>,
}

/// The price table's version (dollars per million tokens as published; bump it with any price or model change).
pub const PRICES_VERSION: &str = "2026-12-23";

pub const MODEL_INFO: [ModelInfo; 3] = [
    ModelInfo {
        key: "sonnet",
        id: "claude-sonnet-5-6",
        label: "Claude Sonnet 5.6 (recommended)",
        updates: true,
        fallback: true,
        price: Price {
            input: 2.0,
            output: 10.0,
            cache_read: 0.1,
            cache_write: 2.5,
        },
        long_prompt: None,
    },
    ModelInfo {
        key: "haiku",
        id: "claude-haiku-5-5",
        label: "Claude Haiku 5.5 (by far the cheapest, less capable)",
        updates: false,
        fallback: false,
        price: Price {
            input: 0.1,
            output: 0.5,
            cache_read: 0.01,
            cache_write: 0.125,
        },
        long_prompt: Some(Price {
            input: 0.5,
            output: 2.5,
            cache_read: 0.05,
            cache_write: 0.625,
        }),
    },
    ModelInfo {
        key: "opus",
        id: "claude-opus-5-6",
        label: "Claude Opus 5.6 (smartest, about twice Sonnet's price)",
        updates: true,
        fallback: true,
        price: Price {
            input: 4.0,
            output: 20.0,
            cache_read: 0.2,
            cache_write: 5.0,
        },
        long_prompt: None,
    },
];

/// Models that can still answer: an older conversation's, and those a refusal falls back to. (input, output, cache read,
/// 5 minute write)
const ALSO_ANSWERS: [(&str, [f64; 4]); 5] = [
    ("claude-sonnet-5-5", [2.0, 10.0, 0.1, 2.5]),
    ("claude-sonnet-5", [2.0, 10.0, 0.2, 2.5]),
    ("claude-opus-5-5", [4.0, 20.0, 0.2, 5.0]),
    ("claude-opus-5", [5.0, 25.0, 0.5, 6.25]),
    ("claude-opus-4-8", [5.0, 25.0, 0.5, 6.25]),
];

/// The prices for a reply of `model` to a prompt of `prompt` tokens (the configured model's when it isn't known).
fn price_of(model: &str, fallback: &str, prompt: f64) -> Price {
    if let Some((_, [input, output, cache_read, cache_write])) =
        ALSO_ANSWERS.into_iter().find(|(id, _)| *id == model)
    {
        return Price {
            input,
            output,
            cache_read,
            cache_write,
        };
    }
    let entry = MODEL_INFO
        .iter()
        .find(|m| m.id == model)
        .unwrap_or_else(|| model_info(fallback));
    match entry.long_prompt {
        Some(p) if prompt > 100_000.0 => p,
        _ => entry.price,
    }
}

pub fn model_info(key: &str) -> &'static ModelInfo {
    MODEL_INFO
        .iter()
        .find(|m| m.key == key)
        .unwrap_or(&MODEL_INFO[0])
}

pub(super) const HOUR_WRITE: f64 = 2.0;

/// Estimated dollars for one response. `model` is the id that answered (it can differ after a fallback).
pub fn cost_of(model: &str, fallback: &str, usage: Option<&Value>) -> f64 {
    let Some(usage) = usage.filter(|u| u.is_object()) else {
        return 0.0;
    };
    let n = |v: &Value| v.as_f64().unwrap_or(0.0);
    let input = n(&usage["input_tokens"]);
    let output = n(&usage["output_tokens"]);
    let cache_read = n(&usage["cache_read_input_tokens"]);
    let cache_write = n(&usage["cache_creation_input_tokens"]);
    let prompt = input + cache_read + cache_write;
    let price = price_of(model, fallback, prompt);
    let hour_write = n(&usage["cache_creation"]["ephemeral_1h_input_tokens"]).min(cache_write);
    (input * price.input
        + output * price.output
        + cache_read * price.cache_read
        + (cache_write - hour_write) * price.cache_write
        + hour_write * price.input * HOUR_WRITE)
        / 1_000_000.0
}
