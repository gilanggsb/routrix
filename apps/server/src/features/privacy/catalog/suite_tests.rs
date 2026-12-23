//! The upstream Match/NoMatch suite run through the real detector (keywords, filters).
//! The regex-only baseline in `cases_tests` shows the gap these tests must close.

use std::collections::BTreeSet;

use super::cases_tests::load_cases;
use super::{RULE_ID_PREFIX, catalog, is_log_only, scan_text};

/// Match cases the detector misses, with the reason. Empty means every Match case is found.
const MISSED_MATCH: [(&str, &str); 0] = [];

/// Rules whose NoMatch cases may still hit, with the reason. Every one of them runs as
/// log-only (checked below), so none of these hits can redact or block.
const NO_MATCH_EXCEPTIONS: [(&str, &str); 10] = [
    (
        "artifactory-api-key",
        "multi-part rule (components); log-only",
    ),
    (
        "artifactory-reference-token",
        "multi-part rule (components); log-only",
    ),
    (
        "ebay-client-secret",
        "multi-part rule (components); log-only",
    ),
    (
        "upstash-redis-rest-token.1",
        "multi-part rule (components); log-only",
    ),
    (
        "artifactory-jfrog-url",
        "skipReport helper of a multi-part rule; log-only",
    ),
    (
        "ebay-client-id",
        "skipReport helper of a multi-part rule; log-only",
    ),
    (
        "box-api-access-token",
        "filter needs fragment_raw slices and match offsets; log-only",
    ),
    (
        "mapbox-api-token",
        "filter needs fromBase64 and closures; log-only",
    ),
    (
        "mapbox-secret-token",
        "filter needs fromBase64 and closures; log-only",
    ),
    (
        "upstash-developer-api-key.1",
        "filter needs fromBase64; log-only",
    ),
];

fn found_by(rule: &str, text: &str) -> bool {
    let id = format!("{RULE_ID_PREFIX}{rule}");
    scan_text(text).iter().any(|h| &*h.rule_id == id)
}

struct Outcome {
    match_total: usize,
    missed: Vec<(String, String)>,
    no_match_total: usize,
    leaked: Vec<(String, String)>,
}

fn run_suite() -> Outcome {
    let cases = load_cases();
    let mut out = Outcome {
        match_total: 0,
        missed: Vec::new(),
        no_match_total: 0,
        leaked: Vec::new(),
    };
    for rule in catalog().rules.iter().filter(|r| !r.regex_src.is_empty()) {
        let Some(rc) = cases.get(&rule.id) else {
            continue;
        };
        for case in &rc.match_ {
            out.match_total += 1;
            if !found_by(&rule.id, &case.text) {
                out.missed.push((rule.id.clone(), case.text.clone()));
            }
        }
        for text in &rc.no_match {
            out.no_match_total += 1;
            if found_by(&rule.id, text) {
                out.leaked.push((rule.id.clone(), text.clone()));
            }
        }
    }
    out
}

fn ids(pairs: &[(String, String)]) -> BTreeSet<&str> {
    pairs.iter().map(|(id, _)| id.as_str()).collect()
}

#[test]
fn catalog_suite_all_matches_hit_and_no_matches_clean() {
    let out = run_suite();
    println!(
        "suite: Match hit {}/{}, NoMatch dropped {}/{} (regex-only baseline: 906/906, 201 hit of 779)",
        out.match_total - out.missed.len(),
        out.match_total,
        out.no_match_total - out.leaked.len(),
        out.no_match_total,
    );
    for (id, text) in out.missed.iter().chain(&out.leaked) {
        println!(
            "exception candidate: {id} (log_only={}) {text:?}",
            is_log_only(&format!("{RULE_ID_PREFIX}{id}"))
        );
    }
    let allowed_missed: BTreeSet<&str> = MISSED_MATCH.iter().map(|(id, _)| *id).collect();
    let allowed_leaked: BTreeSet<&str> = NO_MATCH_EXCEPTIONS.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids(&out.missed), allowed_missed, "missed Match cases");
    assert_eq!(
        ids(&out.leaked),
        allowed_leaked,
        "NoMatch cases still found"
    );
    for id in allowed_leaked {
        assert!(
            is_log_only(&format!("{RULE_ID_PREFIX}{id}")),
            "{id} is an exception, so it must be log-only"
        );
    }
}
