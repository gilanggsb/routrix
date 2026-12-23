//! Upstream Match/NoMatch case suite (Betterleaks commit 774597e9).
//! The fixture is plain JSON made by `scripts/extract-betterleaks-cases.py`.

use std::collections::BTreeMap;

use regex::bytes::RegexBuilder;
use serde::Deserialize;

use super::catalog;

const FIXTURE: &str = include_str!("../../../../tests/fixtures/betterleaks-cases.json");
const REGEX_SIZE_LIMIT: usize = 10 * 1024 * 1024;

/// Pinned fixture counts. Update with the vendored catalog.
const EXPECTED_RULES_WITH_CASES: usize = 440;
const EXPECTED_MATCH_CASES: usize = 910;
const EXPECTED_NO_MATCH_CASES: usize = 782;
const EXPECTED_SKIPPED_COMPONENT: usize = 222;
const EXPECTED_SKIPPED_TOTAL: usize = 238;

/// Regex-only baseline (no keyword prefilter, no filters). T5 must close the gap.
const EXPECTED_MATCH_HITS: usize = 906;
const EXPECTED_NO_MATCH_HITS: usize = 201;
/// Rules with cases upstream but absent from the vendored TOML (not runnable).
const ORPHAN_RULES: [&str; 4] = [
    "cfxre-server-key",
    "neon-connection-uri",
    "square-secret",
    "trello-access-token",
];

#[derive(Deserialize)]
pub(crate) struct MatchCase {
    pub text: String,
    #[allow(dead_code)]
    pub secret: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct RuleCases {
    #[serde(rename = "match")]
    pub match_: Vec<MatchCase>,
    pub no_match: Vec<String>,
}

#[derive(Deserialize)]
struct Fixture {
    commit: String,
    rules: BTreeMap<String, RuleCases>,
    skipped: BTreeMap<String, usize>,
}

fn load_fixture() -> Fixture {
    serde_json::from_str(FIXTURE).expect("fixture parses")
}

pub(crate) fn load_cases() -> BTreeMap<String, RuleCases> {
    load_fixture().rules
}

#[test]
fn catalog_case_fixture_loads() {
    let fixture = load_fixture();
    let matches: usize = fixture.rules.values().map(|r| r.match_.len()).sum();
    let no_matches: usize = fixture.rules.values().map(|r| r.no_match.len()).sum();
    let skipped_total: usize = fixture.skipped.values().sum();
    println!(
        "cases: {} rules, {matches} match, {no_matches} no_match, skipped {skipped_total} {:?}",
        fixture.rules.len(),
        fixture.skipped
    );
    assert!(fixture.commit.starts_with("774597e9"));
    assert_eq!(fixture.rules.len(), EXPECTED_RULES_WITH_CASES);
    assert_eq!(matches, EXPECTED_MATCH_CASES);
    assert_eq!(no_matches, EXPECTED_NO_MATCH_CASES);
    assert_eq!(
        fixture.skipped.get("component_case"),
        Some(&EXPECTED_SKIPPED_COMPONENT)
    );
    assert_eq!(skipped_total, EXPECTED_SKIPPED_TOTAL);
    let ids: Vec<&str> = catalog().rules.iter().map(|r| r.id.as_str()).collect();
    let unknown: Vec<&String> = fixture
        .rules
        .keys()
        .filter(|k| !ids.contains(&k.as_str()))
        .collect();
    assert_eq!(unknown, ORPHAN_RULES, "cases for rules not in catalog");
}

#[test]
fn regex_only_baseline() {
    let cases = load_cases();
    let (mut match_hits, mut match_total) = (0, 0);
    let (mut no_match_hits, mut no_match_total) = (0, 0);
    for rule in &catalog().rules {
        let Some(rc) = cases.get(&rule.id) else {
            continue;
        };
        if rule.regex_src.is_empty() {
            match_total += rc.match_.len();
            no_match_total += rc.no_match.len();
            continue;
        }
        let re = RegexBuilder::new(&rule.regex_src)
            .unicode(false)
            .size_limit(REGEX_SIZE_LIMIT)
            .build()
            .unwrap_or_else(|e| panic!("{}: {e}", rule.id));
        match_total += rc.match_.len();
        no_match_total += rc.no_match.len();
        match_hits += rc
            .match_
            .iter()
            .filter(|c| re.is_match(c.text.as_bytes()))
            .count();
        no_match_hits += rc
            .no_match
            .iter()
            .filter(|t| re.is_match(t.as_bytes()))
            .count();
    }
    println!(
        "regex-only baseline: Match hit {match_hits}/{match_total}, NoMatch hit {no_match_hits}/{no_match_total}"
    );
    let orphan = |f: fn(&RuleCases) -> usize| -> usize {
        ORPHAN_RULES
            .iter()
            .filter_map(|id| cases.get(*id))
            .map(f)
            .sum()
    };
    assert_eq!(
        match_total + orphan(|r| r.match_.len()),
        EXPECTED_MATCH_CASES
    );
    assert_eq!(
        no_match_total + orphan(|r| r.no_match.len()),
        EXPECTED_NO_MATCH_CASES
    );
    assert_eq!(match_hits, EXPECTED_MATCH_HITS);
    assert_eq!(no_match_hits, EXPECTED_NO_MATCH_HITS);
}
