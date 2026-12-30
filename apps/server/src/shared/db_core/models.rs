use std::fmt;

use serde_json::Value;

use crate::shared::security::REDACTED;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConnectionInput {
    pub id: String,
    pub provider: String,
    pub auth_type: String,
    pub name: String,
    pub email: Option<String>,
    pub priority: i64,
    pub is_active: bool,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProviderConnectionRecord {
    pub id: String,
    pub provider: String,
    pub auth_type: String,
    pub name: String,
    pub email: Option<String>,
    pub priority: i64,
    pub is_active: bool,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

impl fmt::Debug for ProviderConnectionRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderConnectionRecord")
            .field("id", &self.id)
            .field("provider", &self.provider)
            .field("name", &self.name)
            .field("data", &REDACTED)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderNodeInput {
    pub id: String,
    pub node_type: String,
    pub name: String,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProviderNodeRecord {
    pub id: String,
    pub node_type: String,
    pub name: String,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

impl fmt::Debug for ProviderNodeRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderNodeRecord")
            .field("id", &self.id)
            .field("node_type", &self.node_type)
            .field("name", &self.name)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyPoolInput {
    pub id: String,
    pub is_active: bool,
    pub test_status: Option<String>,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ProxyPoolRecord {
    pub id: String,
    pub is_active: bool,
    pub test_status: Option<String>,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

impl fmt::Debug for ProxyPoolRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProxyPoolRecord")
            .field("id", &self.id)
            .field("is_active", &self.is_active)
            .field("test_status", &self.test_status)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct RequestDetailRecord {
    pub id: String,
    pub timestamp: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub connection_id: Option<String>,
    pub status: i64,
    pub data: Value,
}

impl fmt::Debug for RequestDetailRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RequestDetailRecord")
            .field("id", &self.id)
            .field("timestamp", &self.timestamp)
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("status", &self.status)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ApiKeyInput {
    pub id: String,
    pub plaintext_key: String,
    pub name: String,
    pub machine_id: Option<String>,
    pub is_active: bool,
    pub created_at: String,
    pub access_restricted: bool,
    pub access_allow: Option<String>,
}

impl fmt::Debug for ApiKeyInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ApiKeyInput")
            .field("id", &self.id)
            .field("plaintext_key", &REDACTED)
            .field("name", &self.name)
            .field("is_active", &self.is_active)
            .field("access_restricted", &self.access_restricted)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyAccessRecord {
    pub id: String,
    pub name: String,
    pub is_active: bool,
    pub access_restricted: bool,
    pub access_allow: Option<String>,
    pub daily_token_limit: Option<i64>,
    pub monthly_token_limit: Option<i64>,
    pub lifetime_token_limit: Option<i64>,
    pub rpm_limit: Option<i64>,
    pub concurrent_limit: Option<i64>,
    /// Raw JSON of the per-key privacy override. `None` means the global policy.
    pub privacy_policy: Option<String>,
}

impl ApiKeyAccessRecord {
    pub fn allows_model(&self, model: &str) -> bool {
        if !self.access_restricted {
            return true;
        }
        let Some(raw_allow) = self.access_allow.as_deref() else {
            return false;
        };
        let trimmed = raw_allow.trim();
        if trimmed.is_empty() {
            return false;
        }
        let patterns: Vec<String> = if trimmed.starts_with('[') {
            serde_json::from_str::<Vec<String>>(trimmed).unwrap_or_default()
        } else {
            trimmed
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        patterns
            .iter()
            .any(|pattern| wildcard_match(pattern.trim(), model))
    }
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut match_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            match_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn default_provider_base_url(provider: &str) -> Option<&'static str> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" | "openai-responses" | "openai-compatible" => Some("https://api.openai.com/v1"),
        "claude" | "anthropic" => Some("https://api.anthropic.com/v1"),
        "openrouter" => Some("https://openrouter.ai/api/v1"),
        "gemini" => Some("https://generativelanguage.googleapis.com/v1beta/openai"),
        "nvidia" => Some("https://integrate.api.nvidia.com/v1"),
        "groq" => Some("https://api.groq.com/openai/v1"),
        "cerebras" => Some("https://api.cerebras.ai/v1"),
        "byteplus" => Some("https://ark.ap-southeast.bytepluses.com/api/coding/v3"),
        "huggingface" => Some("https://router.huggingface.co/v1"),
        "ollama" => Some("https://ollama.com/v1"),
        "deepseek" => Some("https://api.deepseek.com"),
        "xai" => Some("https://api.x.ai/v1"),
        "mistral" => Some("https://api.mistral.ai/v1"),
        "together" => Some("https://api.together.xyz/v1"),
        "fireworks" => Some("https://api.fireworks.ai/inference/v1"),
        "perplexity" => Some("https://api.perplexity.ai"),
        "cohere" => Some("https://api.cohere.ai/v1"),
        "nebius" => Some("https://api.studio.nebius.ai/v1"),
        "sambanova" => Some("https://api.sambanova.ai/v1"),
        "siliconflow" => Some("https://api.siliconflow.com/v1"),
        "alicode-intl" => Some("https://coding-intl.dashscope.aliyuncs.com/v1"),
        "venice" => Some("https://api.venice.ai/api/v1"),
        "vercel-ai-gateway" => Some("https://ai-gateway.vercel.sh/v1"),
        "glm" => Some("https://api.z.ai/api/paas/v4"),
        "minimax" => Some("https://api.minimax.io/v1"),
        "kimi" => Some("https://api.moonshot.ai/v1"),
        "chutes" => Some("https://llm.chutes.ai/v1"),
        "hyperbolic" => Some("https://api.hyperbolic.xyz/v1"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::default_provider_base_url;

    #[test]
    fn default_provider_base_url_covers_builtin_catalog_case_insensitively() {
        let cases = [
            ("openai", "https://api.openai.com/v1"),
            ("openai-responses", "https://api.openai.com/v1"),
            ("openai-compatible", "https://api.openai.com/v1"),
            ("claude", "https://api.anthropic.com/v1"),
            ("anthropic", "https://api.anthropic.com/v1"),
            ("OpenRouter", "https://openrouter.ai/api/v1"),
            (
                "gemini",
                "https://generativelanguage.googleapis.com/v1beta/openai",
            ),
            ("nvidia", "https://integrate.api.nvidia.com/v1"),
            ("groq", "https://api.groq.com/openai/v1"),
            ("cerebras", "https://api.cerebras.ai/v1"),
            (
                "byteplus",
                "https://ark.ap-southeast.bytepluses.com/api/coding/v3",
            ),
            ("huggingface", "https://router.huggingface.co/v1"),
            ("ollama", "https://ollama.com/v1"),
            ("DEEPSEEK", "https://api.deepseek.com"),
            ("xai", "https://api.x.ai/v1"),
            ("mistral", "https://api.mistral.ai/v1"),
            ("together", "https://api.together.xyz/v1"),
            ("fireworks", "https://api.fireworks.ai/inference/v1"),
            ("perplexity", "https://api.perplexity.ai"),
            ("cohere", "https://api.cohere.ai/v1"),
            ("nebius", "https://api.studio.nebius.ai/v1"),
            ("sambanova", "https://api.sambanova.ai/v1"),
            ("siliconflow", "https://api.siliconflow.com/v1"),
            (
                "alicode-intl",
                "https://coding-intl.dashscope.aliyuncs.com/v1",
            ),
            ("venice", "https://api.venice.ai/api/v1"),
            ("vercel-ai-gateway", "https://ai-gateway.vercel.sh/v1"),
            ("glm", "https://api.z.ai/api/paas/v4"),
            ("minimax", "https://api.minimax.io/v1"),
            ("kimi", "https://api.moonshot.ai/v1"),
            ("chutes", "https://llm.chutes.ai/v1"),
            ("hyperbolic", "https://api.hyperbolic.xyz/v1"),
        ];
        for (provider, expected) in cases {
            assert_eq!(
                default_provider_base_url(provider),
                Some(expected),
                "unexpected default base URL for {provider}"
            );
        }
        assert_eq!(default_provider_base_url("unknown-custom-provider"), None);
    }
}
