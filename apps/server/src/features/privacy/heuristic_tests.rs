//! Key-shape heuristic tests. Every key is a fake value made by a seeded generator.

use std::collections::HashMap;

use super::heuristic::{RULE_ID, scan_text};
use super::known::KnownCredentials;
use super::policy::{Action, Mode, PrivacyPolicy};
use super::rules::RuleSet;
use super::{Category, run_pipeline};
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

/// Fake random text from a fixed seed (xorshift), so tests never hold a real key.
fn fake(alphabet: &str, len: usize, seed: u64) -> String {
    let chars: Vec<char> = alphabet.chars().collect();
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            chars[(state % chars.len() as u64) as usize]
        })
        .collect()
}

const ALNUM: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
const HEX: &str = "0123456789abcdef";

fn hits(text: &str) -> Vec<String> {
    scan_text(text)
        .into_iter()
        .map(|hit| text[hit.range].to_owned())
        .collect()
}

#[test]
fn catches_vendor_key_shapes() {
    let keys = [
        format!("sk-ont-{}", fake(HEX, 48, 1)),
        format!("wz-ut-{}", fake(ALNUM, 32, 2)),
        format!("sk-proj-{}", fake(ALNUM, 40, 3)),
        format!("ghp_{}", fake(ALNUM, 36, 4)),
        format!("xyz_live_{}", fake(ALNUM, 24, 5)),
    ];
    for key in keys {
        let text = format!("use {key} for the call");
        assert_eq!(hits(&text), vec![key.clone()], "shape {}", &key[..6]);
        let hit = &scan_text(&text)[0];
        assert_eq!(hit.category, Category::Secret);
        assert_eq!(&*hit.rule_id, RULE_ID);
    }
}

#[test]
fn catches_a_key_after_an_equals_sign_and_a_quote() {
    let key = format!("sk-ont-{}", fake(HEX, 48, 6));
    assert_eq!(hits(&format!("API_KEY={key}")), vec![key.clone()]);
    assert_eq!(hits(&format!("\"token\": \"{key}\"")), vec![key]);
}

#[test]
fn ignores_things_that_only_look_like_keys() {
    let sha = fake(HEX, 40, 7);
    let uuid = "550e8400-e29b-41d4-a716-446655440000";
    let blob = fake(ALNUM, 200, 8);
    let samples = [
        "get_live_status_handler".to_owned(),
        "some_really_long_snake_case_identifier_name_here_ok".to_owned(),
        "a-very-long-kebab-case-identifier-without-any-digits-in-it".to_owned(),
        "my_internationalization_configuration".to_owned(),
        format!("id {uuid} end"),
        format!("commit {sha} end"),
        "node_modules/@scope/some-package-name/dist/index.js".to_owned(),
        "class=\"flex items-center justify-between bg-blue-500 hover:bg-blue-600\"".to_owned(),
        "https://example.com/blog/how-to-build-a-production-grade-rust-service-in-2026".to_owned(),
        format!("data:image/png;base64,{blob}+/{blob}=="),
        format!("see /usr/lib/ab-{}/x", fake(ALNUM, 30, 9)),
        "ab-12345678901234567890".to_owned(),
        "ab-aaaaaaaaaaaaaaaaaaaaaaaa1".to_owned(),
    ];
    for sample in samples {
        assert!(hits(&sample).is_empty(), "false positive in {sample}");
    }
}

#[test]
fn catches_separators_inside_the_random_part() {
    let multi = format!("sk-proj-{}-{}", fake(ALNUM, 24, 20), fake(ALNUM, 20, 21));
    let snake = format!("wz_live_{}-{}", fake(ALNUM, 17, 22), fake(ALNUM, 14, 23));
    for key in [multi, snake] {
        assert_eq!(hits(&format!("use {key} now")), vec![key.clone()]);
    }
}

#[test]
fn separated_words_and_ids_stay_clean() {
    let samples = [
        "my-component-v2-release-candidate-build-2024-final".to_owned(),
        "snake_case_function_name_with_many_parts_and_v2_suffix".to_owned(),
        "see /docs/getting-started-with-the-api-v2-reference-guide-2024 now".to_owned(),
        "https://example.com/posts/how-to-use-rust-2024-edition-features-today".to_owned(),
        "build-20241201-20241202-20241203".to_owned(),
    ];
    for sample in samples {
        assert!(hits(&sample).is_empty(), "false positive in {sample}");
    }
}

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

fn secret_block_policy() -> PrivacyPolicy {
    PrivacyPolicy {
        mode: Mode::LogOnly,
        categories: HashMap::from([
            (Category::Secret, Action::Block),
            (Category::Email, Action::Block),
        ]),
        custom_rules: Vec::new(),
        controls: Default::default(),
        on_guard_failure: Default::default(),
        ner: Default::default(),
    }
}

fn run(policy: &PrivacyPolicy, content: &str) -> (super::RedactionOutcome, NormalizedChatRequest) {
    let mut req = request(content);
    let outcome = run_pipeline(
        policy,
        &RuleSet::from_policy(policy),
        &KnownCredentials::default(),
        &mut req,
        std::time::Instant::now(),
    );
    (outcome, req)
}

#[test]
fn heuristic_only_hit_under_secret_block_is_redacted_not_blocked() {
    let key = format!("sk-ont-{}", fake(HEX, 48, 10));
    let (outcome, req) = run(&secret_block_policy(), &format!("key {key} here"));
    assert!(!outcome.report.blocked);
    assert!(outcome.report.guard_error.is_none());
    assert_eq!(outcome.report.redacted, 1);
    assert_eq!(
        outcome.report.findings.get("secret:heuristic-key-shape"),
        Some(&1)
    );
    assert!(!req.messages[0].text().contains(&key));
}

#[test]
fn a_real_block_hit_still_blocks_next_to_a_heuristic_hit() {
    let key = format!("wz-ut-{}", fake(ALNUM, 32, 11));
    let (outcome, _) = run(
        &secret_block_policy(),
        &format!("mail dev@corp-test.id key {key}"),
    );
    assert!(outcome.report.blocked);
    assert_eq!(outcome.report.blocked_types, vec!["email"]);
}

#[test]
fn rule_set_scan_finds_the_heuristic_hit() {
    let key = format!("ghp_{}", fake(ALNUM, 36, 12));
    let found = RuleSet::built_in().scan_text(&format!("t {key}"));
    assert!(found.iter().any(|h| &*h.rule_id == RULE_ID));
}

#[test]
fn one_megabyte_scan_stays_fast() {
    let unit = "fn get_live_status_handler() { let node = a-very-long-kebab-case-name; } \
                see https://example.com/blog/some-post-title-here and 550e8400-e29b-41d4-a716-446655440000. ";
    let text = unit.repeat(1_048_576 / unit.len() + 1);
    let started = std::time::Instant::now();
    let found = scan_text(&text);
    let elapsed = started.elapsed();
    assert!(found.is_empty());
    assert!(elapsed.as_millis() < 200, "took {elapsed:?}");
}
