//! The catalog detector inside the rule set: ranges, actions, overlaps, multibyte text.

use serde_json::{Value, json};

use super::detect::{RULE_ID_PREFIX, widen};
use super::{is_log_only, scan_text};
use crate::features::privacy::known::KnownCredentials;
use crate::features::privacy::policy::{Action, PrivacyPolicy};
use crate::features::privacy::redact::redact_request;
use crate::features::privacy::rules::RuleSet;
use crate::features::privacy::types::Category;
use crate::features::privacy::{mask_text, scan_findings};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

const TOKEN: &str = "ghp_Zk3Qw8Lm2Xv9Rt5Yb7Nc4Hd6Jf1Sg0Pa8UeK";
/// Fixture text of `upstash-developer-api-key.1`, a rule whose filter is outside the subset.
const LOG_ONLY_TEXT: &str =
    "UPSTASH_DEVELOPER_API_KEY=\"dev@example.com:00000000-0000-0000-0000-000000000000\"";

fn request(content: &str) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "user".into(),
            content: ContentPart::from_text(content.into()),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
        }],
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

fn policy(categories: Value, custom: Value) -> PrivacyPolicy {
    PrivacyPolicy::from_value(&json!({
        "mode": "redact", "categories": categories, "customRules": custom
    }))
    .unwrap()
}

#[test]
fn finding_range_is_the_secret_value() {
    let text = format!("token: {TOKEN} ok");
    let hits: Vec<_> = scan_text(&text)
        .into_iter()
        .filter(|h| &*h.rule_id == "catalog-github-pat")
        .collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].category, Category::Secret);
    assert_eq!(&text[hits[0].range.clone()], TOKEN);
}

#[test]
fn short_or_unrelated_text_has_no_hits() {
    assert!(scan_text("ghp_short").is_empty());
    assert!(scan_text("nothing to see").is_empty());
}

#[test]
fn catalog_hit_is_redacted_blocked_or_kept_by_policy() {
    let text = format!("use {TOKEN} now");
    for (action, want) in [("redact", Action::Redact), ("block", Action::Block)] {
        let p = policy(json!({"secret": action}), json!([]));
        let rules = RuleSet::from_policy(&p);
        let findings = scan_findings(&request(&text), &rules, &KnownCredentials::default());
        assert_eq!(findings.len(), 1, "{action}");
        assert_eq!(p.action_for_finding(&findings[0]), Some(want), "{action}");
    }
}

#[test]
fn catalog_block_beats_a_weaker_custom_rule_on_the_same_span() {
    let custom = json!([{
        "id": "mine", "keywords": ["ghp_"], "regex": "ghp_[0-9A-Za-z]{36}",
        "category": "email", "enabled": true
    }]);
    // The catalog says block and the custom rule says redact: the block wins.
    let p = policy(
        json!({"secret": "block", "email": "redact"}),
        custom.clone(),
    );
    let rules = RuleSet::from_policy(&p);
    let text = format!("use {TOKEN} now");
    let findings = scan_findings(&request(&text), &rules, &KnownCredentials::default());
    assert_eq!(findings.len(), 1);
    assert_eq!(&*findings[0].rule_id, "catalog-github-pat");
    assert_eq!(p.action_for_finding(&findings[0]), Some(Action::Block));
    // The custom rule says block and the catalog says redact: the block still wins.
    let p = policy(json!({"secret": "redact", "email": "block"}), custom);
    let rules = RuleSet::from_policy(&p);
    let findings = scan_findings(&request(&text), &rules, &KnownCredentials::default());
    assert_eq!(findings.len(), 1);
    assert_eq!(&*findings[0].rule_id, "custom-mine");
    assert_eq!(p.action_for_finding(&findings[0]), Some(Action::Block));
}

#[test]
fn unsupported_rule_is_log_only() {
    assert!(is_log_only(&format!(
        "{RULE_ID_PREFIX}upstash-developer-api-key.1"
    )));
    // Its filter reads `fragment_raw` and match offsets, which now run.
    // Named exceptions: their filters run, but the rules stay log-only by design, because
    // they are multi-part (`components`) or a helper (`skipReport`). Redacting them alone
    // would ignore the pairing upstream requires.
    // Why: their components or skipReport flag keeps them log_only in prepare.rs.
    for id in [
        "generic-password",
        "github-legacy-oauth-client-id",
        "github-legacy-oauth-client-secret",
    ] {
        assert!(is_log_only(&format!("{RULE_ID_PREFIX}{id}")), "{id}");
    }
    assert!(!is_log_only(&format!(
        "{RULE_ID_PREFIX}box-api-access-token"
    )));
    assert!(!is_log_only("catalog-github-pat"));
    assert!(!is_log_only("custom-github-pat"));
    for mode in ["redact", "block"] {
        let p = PrivacyPolicy::from_value(&json!({"mode": mode})).unwrap();
        let rules = RuleSet::from_policy(&p);
        let mut req = request(LOG_ONLY_TEXT);
        let findings = scan_findings(&req, &rules, &KnownCredentials::default());
        let found = findings
            .iter()
            .find(|f| &*f.rule_id == "catalog-upstash-developer-api-key.1")
            .expect("the rule still reports");
        assert_eq!(p.action_for_finding(found), Some(Action::LogOnly), "{mode}");
        // Nothing is redacted and nothing blocks.
        let map = redact_request(&mut req, &findings, &p);
        assert!(map.is_empty(), "{mode}");
        assert_eq!(req.messages[0].text(), LOG_ONLY_TEXT);
    }
}

#[test]
fn catalog_match_next_to_multibyte_text() {
    let text = format!("\u{1F600}\u{e9}t\u{e9} {TOKEN}\u{e9}\u{4e2d}\u{6587}\u{1F600}");
    let hits = RuleSet::built_in().scan_text(&text);
    let hit = hits
        .iter()
        .find(|h| &*h.rule_id == "catalog-github-pat")
        .expect("token found");
    assert!(text.is_char_boundary(hit.range.start));
    assert!(text.is_char_boundary(hit.range.end));
    assert_eq!(&text[hit.range.clone()], TOKEN);
    for hit in &hits {
        assert!(text.get(hit.range.clone()).is_some(), "{}", hit.rule_id);
    }
    // A match that ends in the middle of a character takes the whole character.
    let word = "a\u{e9}b";
    assert_eq!(widen(word, 2..3), 1..3);
    assert_eq!(widen(word, 0..2), 0..3);
    assert_eq!(widen(word, 1..99), 1..4);
}

#[test]
fn error_body_masking_covers_catalog_hits() {
    let rules = RuleSet::built_in();
    let masked = mask_text(
        &format!("upstream said {TOKEN}"),
        &rules,
        &KnownCredentials::default(),
    );
    assert!(!masked.contains(TOKEN));
    assert!(masked.contains("[REDACTED:"));
}

#[test]
fn detector_survives_hostile_text() {
    let texts = [
        String::new(),
        "ghp_".repeat(5_000),
        "\u{1F600}".repeat(5_000),
        format!("{}{TOKEN}", "\n".repeat(10_000)),
        "\0".repeat(1_000) + "key",
    ];
    for text in texts {
        for hit in scan_text(&text) {
            assert!(text.get(hit.range).is_some());
        }
    }
}
