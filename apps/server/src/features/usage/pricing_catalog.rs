use crate::shared::db_core::PricingRate;

pub(crate) const FREE_MODEL_NAMESPACES: &[&str] = &["cline-free/"];

pub(crate) const ZERO_RATE: PricingRate = PricingRate {
    input: 0.0,
    output: 0.0,
    cached: Some(0.0),
};

/// Local provider id -> models.dev upstream provider id.
pub(crate) const PROVIDER_ALIASES: &[(&str, &str)] = &[
    ("github", "github-copilot"),
    ("gh", "github-copilot"),
    ("glm", "zai"),
    ("glm-cn", "zhipuai"),
    ("claude", "anthropic"),
    ("cc", "anthropic"),
    ("gemini", "google"),
    ("gc", "google"),
    ("cx", "openai"),
    ("kimi", "moonshotai"),
    ("kimi-cn", "moonshotai-cn"),
    ("qwen", "alibaba"),
    ("qwen-cn", "alibaba-cn"),
    ("zhipu", "zhipuai"),
    ("hunyuan", "tencent"),
    ("doubao", "volcengine"),
    ("cloudflare-ai", "cloudflare-workers-ai"),
];

pub(crate) fn canonical_provider_alias(provider: &str) -> Option<&'static str> {
    PROVIDER_ALIASES
        .iter()
        .find(|(local, _)| local.eq_ignore_ascii_case(provider))
        .map(|(_, upstream)| *upstream)
}

pub(crate) fn is_free_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    FREE_MODEL_NAMESPACES.iter().any(|ns| lower.starts_with(ns))
}

/// Strips a leading vendor prefix (`"google/gemini-2.5-pro"` -> `"gemini-2.5-pro"`).
pub(crate) fn strip_vendor_prefix(model: &str) -> &str {
    model
        .rsplit_once('/')
        .map_or(model, |(_, tail)| tail)
        .trim()
}

/// ASCII case-insensitive glob matcher supporting `*` wildcards in O(n*m) without recursion.
pub(crate) fn glob_match_ascii_ci(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if pi < p.len() && p[pi].eq_ignore_ascii_case(&t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

pub(crate) fn resolve_provider_pricing(provider: &str, model: &str) -> Option<PricingRate> {
    let prov = provider.trim();
    let mdl = model.trim();
    if prov.is_empty() || mdl.is_empty() {
        return None;
    }
    PROVIDER_PRICING
        .iter()
        .find(|(p, m, _, _, _)| p.eq_ignore_ascii_case(prov) && m.eq_ignore_ascii_case(mdl))
        .map(|&(_, _, input, output, cached)| PricingRate {
            input,
            output,
            cached,
        })
}

pub(crate) fn resolve_canonical_or_pattern_pricing(model: &str) -> Option<PricingRate> {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return None;
    }
    let base = strip_vendor_prefix(trimmed);
    for candidate in [base, trimmed] {
        if let Some(&(_, input, output, cached)) = MODEL_PRICING
            .iter()
            .find(|(key, _, _, _)| key.eq_ignore_ascii_case(candidate))
        {
            return Some(PricingRate {
                input,
                output,
                cached,
            });
        }
    }
    PATTERN_PRICING
        .iter()
        .find(|(pat, _, _, _)| glob_match_ascii_ci(pat, base) || glob_match_ascii_ci(pat, trimmed))
        .map(|&(_, input, output, cached)| PricingRate {
            input,
            output,
            cached,
        })
}

/// Provider-specific pricing overrides (9router parity).
const PROVIDER_PRICING: &[(&str, &str, f64, f64, Option<f64>)] = &[
    ("gh", "gpt-5.3-codex", 1.75, 14.00, Some(0.175)),
    ("tokenrouter", "MiniMax-M3", 0.30, 1.20, Some(0.06)),
    (
        "tokenrouter",
        "anthropic/claude-fable-5",
        10.0,
        50.0,
        Some(1.0),
    ),
    (
        "tokenrouter",
        "anthropic/claude-haiku-4.5",
        1.0,
        5.0,
        Some(0.1),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-4.5",
        5.0,
        25.0,
        Some(0.5),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-4.6",
        5.0,
        25.0,
        Some(0.5),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-4.7",
        5.0,
        25.0,
        Some(0.5),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-4.7-fast",
        30.0,
        150.0,
        Some(3.0),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-4.8",
        5.0,
        25.0,
        Some(0.5),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-4.8-fast",
        10.0,
        50.0,
        Some(1.0),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-5",
        5.0,
        25.0,
        Some(0.5),
    ),
    (
        "tokenrouter",
        "anthropic/claude-opus-5-fast",
        10.0,
        50.0,
        Some(1.0),
    ),
    (
        "tokenrouter",
        "anthropic/claude-sonnet-4",
        3.0,
        15.0,
        Some(0.3),
    ),
    (
        "tokenrouter",
        "anthropic/claude-sonnet-4.5",
        3.0,
        15.0,
        Some(0.3),
    ),
    (
        "tokenrouter",
        "anthropic/claude-sonnet-4.6",
        3.0,
        15.0,
        Some(0.3),
    ),
    (
        "tokenrouter",
        "anthropic/claude-sonnet-5",
        2.0,
        10.0,
        Some(0.2),
    ),
    (
        "tokenrouter",
        "deepseek/deepseek-v3.2",
        0.26,
        0.38,
        Some(0.13),
    ),
    (
        "tokenrouter",
        "deepseek/deepseek-v4-flash",
        0.14,
        0.28,
        Some(0.0028),
    ),
    (
        "tokenrouter",
        "deepseek/deepseek-v4-pro",
        0.435,
        0.87,
        Some(0.003625),
    ),
    (
        "tokenrouter",
        "google/gemini-3-flash-preview",
        0.5,
        3.0,
        Some(0.05),
    ),
    (
        "tokenrouter",
        "google/gemini-3.1-pro-preview",
        2.0,
        12.0,
        Some(0.2),
    ),
    (
        "tokenrouter",
        "google/gemini-3.5-flash",
        1.5,
        9.0,
        Some(0.15),
    ),
    (
        "tokenrouter",
        "google/gemini-3.5-flash-lite",
        0.3,
        2.5,
        Some(0.03),
    ),
    (
        "tokenrouter",
        "google/gemini-3.6-flash",
        1.5,
        7.5,
        Some(0.15),
    ),
    ("tokenrouter", "minimax/minimax-m2.5", 0.3, 1.2, Some(0.03)),
    ("tokenrouter", "minimax/minimax-m2.7", 0.3, 1.2, Some(0.06)),
    ("tokenrouter", "moonshotai/kimi-k2.5", 0.6, 3.0, Some(0.1)),
    ("tokenrouter", "moonshotai/kimi-k2.6", 0.95, 4.0, Some(0.16)),
    (
        "tokenrouter",
        "moonshotai/kimi-k2.7-code",
        0.9286,
        3.8571,
        Some(0.1857),
    ),
    ("tokenrouter", "moonshotai/kimi-k3", 3.0, 15.0, Some(0.3)),
    ("tokenrouter", "openai/gpt-4o-mini", 0.15, 0.6, Some(0.075)),
    ("tokenrouter", "openai/gpt-5", 1.25, 10.0, Some(0.125)),
    ("tokenrouter", "openai/gpt-5-mini", 0.25, 2.0, Some(0.025)),
    ("tokenrouter", "openai/gpt-5.2", 1.75, 14.0, Some(0.175)),
    (
        "tokenrouter",
        "openai/gpt-5.3-codex",
        1.75,
        14.0,
        Some(0.175),
    ),
    ("tokenrouter", "openai/gpt-5.4", 2.5, 15.0, Some(0.25)),
    ("tokenrouter", "openai/gpt-5.4-mini", 0.75, 4.5, Some(0.075)),
    ("tokenrouter", "openai/gpt-5.4-nano", 0.2, 1.25, Some(0.02)),
    ("tokenrouter", "x-ai/grok-4.1-fast", 0.2, 0.5, Some(0.05)),
    ("tokenrouter", "z-ai/glm-4.7", 0.6, 2.2, Some(0.11)),
    ("tokenrouter", "z-ai/glm-5", 1.0, 3.2, Some(0.2)),
    ("tokenrouter", "z-ai/glm-5.3-free", 0.0, 0.0, Some(0.0)),
];

/// Canonical provider-agnostic model pricing ($ per 1M tokens, 9router parity).
const MODEL_PRICING: &[(&str, f64, f64, Option<f64>)] = &[
    // Anthropic / Claude
    ("claude-opus-4-6", 5.00, 25.00, Some(0.50)),
    ("claude-opus-4-5-20251101", 5.00, 25.00, Some(0.50)),
    ("claude-sonnet-4-6", 3.00, 15.00, Some(0.30)),
    ("claude-sonnet-4-5-20250929", 3.00, 15.00, Some(0.30)),
    ("claude-haiku-4-5-20251001", 1.00, 5.00, Some(0.10)),
    ("claude-sonnet-4-20250514", 3.00, 15.00, Some(1.50)),
    ("claude-opus-4-20250514", 15.00, 25.00, Some(7.50)),
    ("claude-3-5-sonnet-20241022", 3.00, 15.00, Some(1.50)),
    ("claude-3-5-sonnet", 3.00, 15.00, Some(1.50)),
    ("claude-3-5-haiku", 0.80, 4.00, Some(0.08)),
    ("claude-haiku-4.5", 0.50, 2.50, Some(0.05)),
    ("claude-opus-4", 15.00, 75.00, Some(1.50)),
    ("claude-opus-4.1", 5.00, 25.00, Some(0.50)),
    ("claude-opus-4.5", 5.00, 25.00, Some(0.50)),
    ("claude-opus-4.6", 5.00, 25.00, Some(0.50)),
    ("claude-opus-4-7", 5.00, 25.00, Some(0.50)),
    ("claude-opus-4-8", 5.00, 25.00, Some(0.50)),
    ("claude-opus-5", 5.00, 25.00, Some(0.50)),
    ("claude-opus-5-5", 4.00, 20.00, Some(0.20)),
    ("claude-sonnet-4", 3.00, 15.00, Some(0.30)),
    ("claude-sonnet-4.5", 3.00, 15.00, Some(0.30)),
    ("claude-sonnet-4.6", 3.00, 15.00, Some(0.30)),
    ("claude-sonnet-5", 2.00, 10.00, Some(0.20)),
    ("claude-sonnet-5-5", 2.00, 10.00, Some(0.10)),
    ("claude-haiku-5-5", 0.10, 0.50, Some(0.01)),
    ("claude-mythos-5", 10.00, 50.00, Some(1.00)),
    ("claude-fable-5", 10.00, 50.00, Some(1.00)),
    // OpenAI / GPT
    ("gpt-3.5-turbo", 0.50, 1.50, Some(0.25)),
    ("gpt-4", 2.50, 10.00, Some(1.25)),
    ("gpt-4-turbo", 10.00, 30.00, Some(5.00)),
    ("gpt-4o", 2.50, 10.00, Some(1.25)),
    ("gpt-4o-mini", 0.15, 0.60, Some(0.075)),
    ("gpt-4.1", 2.00, 8.00, Some(0.50)),
    ("gpt-4.1-mini", 0.40, 1.60, Some(0.10)),
    ("gpt-5", 1.25, 10.00, Some(0.625)),
    ("gpt-5-mini", 0.25, 2.00, Some(0.125)),
    ("gpt-5-codex", 1.25, 10.00, Some(0.625)),
    ("gpt-5.1", 1.25, 10.00, Some(0.625)),
    ("gpt-5.1-codex", 1.25, 10.00, Some(0.625)),
    ("gpt-5.1-codex-mini", 1.50, 6.00, Some(0.75)),
    ("gpt-5.1-codex-max", 8.00, 32.00, Some(4.00)),
    ("gpt-5.2", 1.75, 14.00, Some(0.175)),
    ("gpt-5.2-codex", 1.75, 14.00, Some(0.175)),
    ("gpt-5.3-codex", 1.75, 14.00, Some(0.175)),
    ("gpt-5.3-codex-spark", 3.00, 12.00, Some(0.30)),
    ("gpt-5.4", 2.50, 15.00, Some(0.25)),
    ("gpt-5.4-mini", 0.75, 4.50, Some(0.075)),
    ("gpt-5.6", 2.50, 15.00, Some(0.25)),
    ("gpt-5.6-luna", 1.00, 6.00, Some(0.10)),
    ("gpt-5.6-terra", 2.50, 15.00, Some(0.25)),
    ("gpt-5.6-sol", 5.00, 30.00, Some(0.50)),
    ("gpt-6-astra", 10.00, 50.00, Some(1.00)),
    ("gpt-6-sol", 2.00, 10.00, Some(0.20)),
    ("gpt-6-luna", 0.10, 0.50, Some(0.01)),
    ("gpt-6.1-sol", 2.00, 10.00, Some(0.10)),
    ("gpt-6.1-terra", 1.00, 5.00, Some(0.05)),
    ("o1", 15.00, 60.00, Some(7.50)),
    ("o1-mini", 3.00, 12.00, Some(1.50)),
    ("o3-mini", 1.10, 4.40, Some(0.55)),
    // Gemini
    ("gemini-3.8-flash", 1.50, 7.50, Some(0.15)),
    ("gemini-3.7-flash", 1.50, 7.50, Some(0.15)),
    ("gemini-3.6-flash", 1.50, 7.50, Some(0.15)),
    ("gemini-3.5-flash-lite", 0.30, 2.50, Some(0.03)),
    ("gemini-3.5-flash-high", 0.50, 3.00, Some(0.03)),
    ("gemini-3-flash-preview", 0.50, 3.00, Some(0.03)),
    ("gemini-3-pro-preview", 2.00, 12.00, Some(0.25)),
    ("gemini-3.1-pro-low", 2.00, 12.00, Some(0.25)),
    ("gemini-3.1-pro-high", 4.00, 18.00, Some(0.50)),
    ("gemini-3-flash", 0.50, 3.00, Some(0.03)),
    ("gemini-2.5-pro", 2.00, 12.00, Some(0.25)),
    ("gemini-2.5-flash", 0.30, 2.50, Some(0.03)),
    ("gemini-2.5-flash-lite", 0.15, 1.25, Some(0.015)),
    // Qwen / Kimi / DeepSeek / GLM / MiniMax / Grok / Muse / Misc
    ("qwen3-coder-plus", 1.00, 4.00, Some(0.50)),
    ("qwen3-coder-flash", 0.50, 2.00, Some(0.25)),
    ("kimi-k3", 3.00, 15.00, Some(0.30)),
    ("k3", 3.00, 15.00, Some(0.30)),
    ("kimi-k3.1-pro", 2.00, 10.00, Some(0.20)),
    ("kimi-k2.7-code", 0.95, 4.00, Some(0.19)),
    ("kimi-for-coding", 0.95, 4.00, Some(0.19)),
    ("kimi-k2", 1.00, 4.00, Some(0.50)),
    ("kimi-k2-thinking", 1.50, 6.00, Some(0.75)),
    ("kimi-k2.5", 1.20, 4.80, Some(0.60)),
    ("kimi-k2.6", 1.00, 4.00, Some(0.50)),
    ("kimi-latest", 1.00, 4.00, Some(0.50)),
    ("deepseek-chat", 0.14, 0.28, Some(0.0028)),
    ("deepseek-reasoner", 0.14, 0.28, Some(0.0028)),
    ("deepseek-r1", 0.14, 0.28, Some(0.0028)),
    ("deepseek-v3.2-chat", 0.14, 0.28, Some(0.0028)),
    ("deepseek-v3.2-reasoner", 0.14, 0.28, Some(0.0028)),
    ("deepseek-v4-flash", 0.14, 0.28, Some(0.0028)),
    ("deepseek-v4.1-flash", 0.14, 0.28, Some(0.0028)),
    ("deepseek-flash", 0.14, 0.28, Some(0.0028)),
    ("deepseek-v4-pro", 0.435, 0.87, Some(0.003625)),
    ("glm-4.6", 0.50, 2.00, Some(0.25)),
    ("glm-4.6v", 0.75, 3.00, Some(0.375)),
    ("glm-4.7", 0.75, 3.00, Some(0.375)),
    ("glm-5", 1.00, 4.00, Some(0.50)),
    ("MiniMax-M3", 0.30, 1.20, Some(0.06)),
    ("MiniMax-M2.1", 0.50, 2.00, Some(0.25)),
    ("MiniMax-M2.5", 0.50, 2.00, Some(0.25)),
    ("MiniMax-M2.7", 0.50, 2.00, Some(0.25)),
    ("grok-code-fast-1", 0.50, 2.00, Some(0.25)),
    ("muse-spark-1.3", 1.25, 4.25, Some(0.15)),
    ("muse-spark-1.2", 1.25, 4.25, Some(0.15)),
    ("muse-spark-1.1", 1.25, 4.25, Some(0.15)),
    ("auto", 2.00, 8.00, Some(1.00)),
    ("gpt-oss-120b-medium", 0.50, 2.00, Some(0.25)),
];

/// Glob pattern pricing fallback (first match wins, 9router parity).
const PATTERN_PRICING: &[(&str, f64, f64, Option<f64>)] = &[
    ("*-codex-xhigh", 10.00, 40.00, Some(5.00)),
    ("*-codex-high", 8.00, 32.00, Some(4.00)),
    ("*-codex-max", 8.00, 32.00, Some(4.00)),
    ("*-codex-mini-*", 1.50, 6.00, Some(0.75)),
    ("*-codex-mini", 1.50, 6.00, Some(0.75)),
    ("*-codex-spark", 3.00, 12.00, Some(0.30)),
    ("codex-*", 1.75, 14.00, Some(0.175)),
    ("*-codex", 1.75, 14.00, Some(0.175)),
    ("claude-opus-*", 5.00, 25.00, Some(0.50)),
    ("claude-sonnet-*", 3.00, 15.00, Some(0.30)),
    ("claude-haiku-*", 1.00, 5.00, Some(0.10)),
    ("claude-*", 3.00, 15.00, Some(0.30)),
    ("gemini-*-flash-lite*", 0.15, 1.25, Some(0.015)),
    ("gemini-*-flash*", 0.30, 2.50, Some(0.03)),
    ("gemini-*-pro*", 2.00, 12.00, Some(0.25)),
    ("gemini-4-hydrogen*", 1.50, 7.50, Some(0.075)),
    ("gemini-4-*", 2.00, 10.00, Some(0.10)),
    ("gemini-3-*", 0.50, 3.00, Some(0.03)),
    ("gemini-2.5-*", 0.30, 2.50, Some(0.03)),
    ("gemini-*", 0.50, 3.00, Some(0.03)),
    ("gpt-5.6-*", 2.50, 15.00, Some(0.25)),
    ("gpt-5.3-*", 1.75, 14.00, Some(0.175)),
    ("gpt-5.2-*", 1.75, 14.00, Some(0.175)),
    ("gpt-5.1-*", 1.25, 10.00, Some(0.625)),
    ("gpt-5*", 1.25, 10.00, Some(0.625)),
    ("gpt-4o-*", 0.15, 0.60, Some(0.075)),
    ("gpt-4*", 2.50, 10.00, Some(1.25)),
    ("o1-*", 3.00, 12.00, Some(1.50)),
    ("o3-*", 10.00, 40.00, Some(5.00)),
    ("o4-*", 2.00, 8.00, Some(1.00)),
    ("qwen*-coder-*", 1.00, 4.00, Some(0.50)),
    ("qwen*", 0.50, 2.00, Some(0.25)),
    ("kimi-*-thinking", 1.80, 7.20, Some(0.90)),
    ("kimi-k3*", 3.00, 15.00, Some(0.30)),
    ("kimi-k2*", 1.20, 4.80, Some(0.60)),
    ("kimi-*", 1.00, 4.00, Some(0.50)),
    ("deepseek-*", 0.14, 0.28, Some(0.0028)),
    ("glm-5*", 1.00, 4.00, Some(0.50)),
    ("glm-4*", 0.75, 3.00, Some(0.375)),
    ("glm-*", 0.50, 2.00, Some(0.25)),
    ("minimax-*", 0.50, 2.00, Some(0.25)),
    ("grok-*", 0.50, 2.00, Some(0.25)),
];
