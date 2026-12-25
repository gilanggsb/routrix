//! Pure pricing math and the rate fallback chain. No I/O: callers pass the
//! overrides and synced catalog (normally from the cached `PricingTable`).

use std::collections::BTreeMap;

use crate::shared::db_core::PricingRate;

use super::pricing_catalog::{
    ZERO_RATE, canonical_provider_alias, is_free_model, resolve_canonical_or_pattern_pricing,
    resolve_provider_pricing, strip_vendor_prefix,
};

/// Computes USD cost from cache-inclusive `prompt_tokens`, `completion_tokens`, and `cached_tokens`.
pub(crate) fn compute_token_cost(
    rate: PricingRate,
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
) -> f64 {
    let prompt = prompt_tokens.max(0);
    let cached = cached_tokens.max(0).min(prompt);
    let non_cached_input = prompt - cached;
    let completion = completion_tokens.max(0);
    let cached_rate = rate.cached.unwrap_or(rate.input);
    let total = (non_cached_input as f64) * rate.input
        + (cached as f64) * cached_rate
        + (completion as f64) * rate.output;
    total / 1_000_000.0
}

/// Resolves a model's rate using the 9router-parity fallback chain:
/// 1. User overrides (`kv` scope `pricing`)
/// 2. Provider-specific static overrides (`PROVIDER_PRICING`)
/// 3. Free model namespaces (`cline-free/` -> `$0`)
/// 4. Synced `models.dev` catalog (`kv` scope `pricing_catalog`)
/// 5. Canonical provider-agnostic `MODEL_PRICING` (with vendor-prefix stripping)
/// 6. Glob `PATTERN_PRICING`
pub(crate) fn resolve_pricing_rate_with_catalog(
    overrides: &BTreeMap<String, PricingRate>,
    synced_catalog: &BTreeMap<String, PricingRate>,
    provider: &str,
    model: &str,
) -> Option<PricingRate> {
    let model_trimmed = model.trim();
    if model_trimmed.is_empty() {
        return None;
    }
    if let Some(rate) = resolve_map_rate(overrides, provider, model_trimmed, true) {
        return Some(rate);
    }
    if let Some(rate) = resolve_provider_pricing(provider, model_trimmed) {
        return Some(rate);
    }
    if is_free_model(model_trimmed) {
        return Some(ZERO_RATE);
    }
    if let Some(rate) = resolve_synced_catalog_rate(synced_catalog, provider, model_trimmed) {
        return Some(rate);
    }
    resolve_canonical_or_pattern_pricing(model_trimmed)
}

fn resolve_synced_catalog_rate(
    synced: &BTreeMap<String, PricingRate>,
    provider: &str,
    model: &str,
) -> Option<PricingRate> {
    if synced.is_empty() {
        return None;
    }
    let prov_lower = provider.trim().to_ascii_lowercase();
    let model_lower = model.to_ascii_lowercase();
    let base_lower = strip_vendor_prefix(model).to_ascii_lowercase();
    if !prov_lower.is_empty() {
        let direct = format!("{prov_lower}/{model_lower}");
        if let Some(rate) = synced.get(&direct) {
            return Some(*rate);
        }
        if let Some(alias) = canonical_provider_alias(&prov_lower) {
            let aliased = format!("{alias}/{base_lower}");
            if let Some(rate) = synced.get(&aliased) {
                return Some(*rate);
            }
        }
    }
    synced
        .get(&model_lower)
        .or_else(|| synced.get(&base_lower))
        .copied()
}

fn resolve_map_rate(
    rates: &BTreeMap<String, PricingRate>,
    provider: &str,
    model: &str,
    allow_prefix: bool,
) -> Option<PricingRate> {
    if rates.is_empty() {
        return None;
    }
    let prov_lower = provider.trim().to_ascii_lowercase();
    let model_lower = model.to_ascii_lowercase();
    let base_lower = strip_vendor_prefix(model).to_ascii_lowercase();
    let qualified = format!("{prov_lower}/{model_lower}");

    for candidate in [&qualified, &model_lower, &base_lower] {
        if let Some((_, rate)) = rates
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(candidate))
        {
            return Some(*rate);
        }
    }

    if !allow_prefix {
        return None;
    }

    rates
        .iter()
        .filter(|(key, _)| {
            let key_lower = key.to_ascii_lowercase();
            qualified.starts_with(&key_lower)
                || model_lower.starts_with(&key_lower)
                || base_lower.starts_with(&key_lower)
        })
        .max_by_key(|(key, _)| key.len())
        .map(|(_, rate)| *rate)
}
