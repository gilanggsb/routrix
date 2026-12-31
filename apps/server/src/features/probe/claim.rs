use std::collections::HashMap;

use super::reference::LibraryModel;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimMapping {
    pub id: String,
    pub display_name: String,
    pub family: String,
    pub family_name: String,
    pub via_alias: bool,
}

fn alias_table() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("chatgpt-4o-latest", "gpt-4o"),
        ("gpt-4o-latest", "gpt-4o"),
        ("gpt-4-turbo-preview", "gpt-4-turbo"),
        ("claude-3-5-sonnet-latest", "claude-3-5-sonnet"),
        ("claude-3.5-sonnet", "claude-3-5-sonnet"),
        ("claude-3-7-sonnet-latest", "claude-3-7-sonnet"),
        ("claude-3.7-sonnet", "claude-3-7-sonnet"),
        ("claude-3-5-haiku-latest", "claude-3-5-haiku"),
        ("claude-3.5-haiku", "claude-3-5-haiku"),
        ("claude-sonnet-4-0", "claude-sonnet-4"),
        ("claude-opus-4-0", "claude-opus-4"),
        ("claude-sonnet-4-5", "claude-4-5-sonnet"),
        ("claude-opus-4-5", "claude-4-5-opus"),
        ("deepseek-chat", "deepseek-v3"),
        ("deepseek-reasoner", "deepseek-r1"),
    ])
}

/// Strips provider prefix (`openai/gpt-4o` -> `gpt-4o`), `:tier` suffix, and trailing
/// date tags (`-20241022` or `-2024-08-06`).
pub fn normalize_model_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_provider = trimmed.rsplit('/').next().unwrap_or(trimmed).trim();
    let without_colon = without_provider
        .split(':')
        .next()
        .unwrap_or(without_provider)
        .trim();
    let lower = without_colon.to_ascii_lowercase();
    strip_trailing_date(&lower)
}

fn strip_trailing_date(s: &str) -> String {
    // Match `-YYYY-MM-DD` (11 chars) at end
    if s.len() > 11 {
        let split_at = s.len() - 11;
        let suffix = &s[split_at..];
        let bytes = suffix.as_bytes();
        if bytes[0] == b'-'
            && bytes[5] == b'-'
            && bytes[8] == b'-'
            && bytes[1..5].iter().all(u8::is_ascii_digit)
            && bytes[6..8].iter().all(u8::is_ascii_digit)
            && bytes[9..11].iter().all(u8::is_ascii_digit)
        {
            return s[..split_at].to_owned();
        }
    }
    // Match `-YYYYMMDD` (9 chars) at end
    if s.len() > 9 {
        let split_at = s.len() - 9;
        let suffix = &s[split_at..];
        let bytes = suffix.as_bytes();
        if bytes[0] == b'-' && bytes[1..].iter().all(u8::is_ascii_digit) {
            return s[..split_at].to_owned();
        }
    }
    s.to_owned()
}

pub fn map_claim(name: &str, library: &[LibraryModel]) -> Option<ClaimMapping> {
    let trimmed = name.trim();
    if trimmed.is_empty() || library.is_empty() {
        return None;
    }

    let raw_no_provider = trimmed.rsplit('/').next().unwrap_or(trimmed).trim();
    let raw_lower = raw_no_provider.to_ascii_lowercase();

    // 1. Exact ID match (after stripping provider prefix)
    if let Some(m) = library
        .iter()
        .find(|m| m.id.to_ascii_lowercase() == raw_lower)
    {
        return Some(ClaimMapping {
            id: m.id.clone(),
            display_name: m.display_name.clone(),
            family: m.family.clone(),
            family_name: m.family_name.clone(),
            via_alias: false,
        });
    }

    // 2. Normalized ID match (date/tag stripped)
    let normalized = normalize_model_name(trimmed);
    if let Some(m) = library
        .iter()
        .find(|m| m.id.to_ascii_lowercase() == normalized)
    {
        return Some(ClaimMapping {
            id: m.id.clone(),
            display_name: m.display_name.clone(),
            family: m.family.clone(),
            family_name: m.family_name.clone(),
            via_alias: false,
        });
    }

    // 3. Alias table lookup
    let aliases = alias_table();
    if let Some(&target_id) = aliases
        .get(raw_lower.as_str())
        .or_else(|| aliases.get(normalized.as_str()))
        && let Some(m) = library
            .iter()
            .find(|m| m.id.to_ascii_lowercase() == target_id)
    {
        return Some(ClaimMapping {
            id: m.id.clone(),
            display_name: m.display_name.clone(),
            family: m.family.clone(),
            family_name: m.family_name.clone(),
            via_alias: true,
        });
    }

    // 4. Display name match
    if let Some(m) = library.iter().find(|m| {
        let dn = m.display_name.to_ascii_lowercase();
        dn == raw_lower || dn == normalized
    }) {
        return Some(ClaimMapping {
            id: m.id.clone(),
            display_name: m.display_name.clone(),
            family: m.family.clone(),
            family_name: m.family_name.clone(),
            via_alias: true,
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_library() -> Vec<LibraryModel> {
        vec![
            LibraryModel {
                id: "gpt-4o".to_owned(),
                display_name: "GPT-4o".to_owned(),
                family: "gpt-4".to_owned(),
                family_name: "GPT-4".to_owned(),
            },
            LibraryModel {
                id: "claude-3-5-sonnet".to_owned(),
                display_name: "Claude 3.5 Sonnet".to_owned(),
                family: "claude-3.5".to_owned(),
                family_name: "Claude 3.5".to_owned(),
            },
            LibraryModel {
                id: "deepseek-v3".to_owned(),
                display_name: "DeepSeek V3".to_owned(),
                family: "deepseek".to_owned(),
                family_name: "DeepSeek".to_owned(),
            },
        ]
    }

    #[test]
    fn maps_exact_prefix_date_and_aliases() {
        let lib = sample_library();

        let m1 = map_claim("gpt-4o", &lib).unwrap();
        assert_eq!(m1.id, "gpt-4o");
        assert!(!m1.via_alias);

        let m2 = map_claim("openai/gpt-4o-2024-08-06", &lib).unwrap();
        assert_eq!(m2.id, "gpt-4o");
        assert!(!m2.via_alias);

        let m3 = map_claim("anthropic/claude-3-5-sonnet-20241022", &lib).unwrap();
        assert_eq!(m3.id, "claude-3-5-sonnet");
        assert!(!m3.via_alias);

        let m4 = map_claim("chatgpt-4o-latest", &lib).unwrap();
        assert_eq!(m4.id, "gpt-4o");
        assert!(m4.via_alias);

        let m5 = map_claim("deepseek/deepseek-chat:free", &lib).unwrap();
        assert_eq!(m5.id, "deepseek-v3");
        assert!(m5.via_alias);

        assert!(map_claim("unknown-custom-model", &lib).is_none());
    }
}
