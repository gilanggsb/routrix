//! Per-model capability flags that the gateway cannot learn from the provider.

/// Whether the upstream model accepts image input.
///
/// Matches the model id the provider receives, case-insensitive, ignoring any
/// provider prefix such as `deepseek/` or `openrouter/x/`. Only known text-only
/// families return false. An unknown model is assumed to support vision: a wrong
/// "true" costs one upstream error that falls back, a wrong "false" silently
/// drops the user's image.
pub(crate) fn supports_vision(model: &str) -> bool {
    let id = model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase();
    let has_vl = id.contains("vl");
    let text_only = id.starts_with("gpt-3.5")
        || id.starts_with("o1-mini")
        || id.starts_with("o3-mini")
        || id.starts_with("text-embedding")
        // The deepseek-chat, -reasoner and -coder families have no vision variant.
        || (id.starts_with("deepseek") && !has_vl)
        || (id.starts_with("qwen") && id.contains("coder") && !has_vl);
    !text_only
}

#[cfg(test)]
mod tests {
    use super::supports_vision;

    #[test]
    fn text_only_families_have_no_vision() {
        for model in [
            "deepseek-chat",
            "deepseek-reasoner",
            "deepseek-coder",
            "deepseek-r1:7b",
            "gpt-3.5-turbo",
            "gpt-3.5-turbo-16k",
            "o1-mini",
            "o3-mini",
            "o3-mini-2025-01-31",
            "text-embedding-3-small",
            "qwen2.5-coder-32b",
            "qwen3-coder",
        ] {
            assert!(!supports_vision(model), "{model}");
        }
    }

    #[test]
    fn vision_models_and_unknown_models_support_vision() {
        for model in [
            "gpt-4o",
            "gpt-4.1",
            "o1",
            "o3",
            "claude-sonnet-4-5",
            "gemini-2.5-pro",
            "deepseek-vl2",
            "qwen2.5-vl-72b",
            "qwen-max",
            "some-future-model",
            "",
        ] {
            assert!(supports_vision(model), "{model}");
        }
    }

    #[test]
    fn provider_prefix_and_case_are_ignored() {
        assert!(!supports_vision("deepseek/deepseek-chat"));
        assert!(!supports_vision("openrouter/deepseek/DeepSeek-Chat"));
        assert!(!supports_vision("openai/GPT-3.5-turbo"));
        assert!(supports_vision("openrouter/qwen/Qwen2.5-VL-72B"));
        assert!(supports_vision("openai/gpt-4o"));
    }
}
