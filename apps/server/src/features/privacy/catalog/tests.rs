use regex::bytes::RegexBuilder;

use super::{catalog, load};

/// Pinned from the vendored commit 774597e9. Update with the catalog.
const EXPECTED_RULES: usize = 509;
const EXPECTED_RULE_FILTERS: usize = 459;
const EXPECTED_COMPONENT_RULES: usize = 47;
const EXPECTED_PATH_ONLY_RULES: usize = 1;
/// Compiled size limit per catalog regex, in bytes.
const REGEX_SIZE_LIMIT: usize = 10 * 1024 * 1024;

#[test]
fn catalog_loads_all_rules() {
    let c = catalog();
    let filters = c.rules.iter().filter(|r| r.filter_src.is_some()).count();
    println!(
        "catalog: {} rules, {} rule filters, global filter {}, {} parse errors",
        c.rules.len(),
        filters,
        c.global_filter_src().is_some(),
        c.parse_errors.len()
    );
    assert!(c.parse_errors.is_empty(), "{:?}", c.parse_errors);
    assert_eq!(c.rules.len(), EXPECTED_RULES);
    assert_eq!(filters, EXPECTED_RULE_FILTERS);
    assert!(c.global_filter_src().is_some());
}

#[test]
fn every_catalog_regex_compiles_in_ascii_mode() {
    let mut failures = Vec::new();
    let mut empty = 0;
    for rule in &catalog().rules {
        if rule.regex_src.is_empty() {
            empty += 1;
            continue;
        }
        let built = RegexBuilder::new(&rule.regex_src)
            .unicode(false)
            .size_limit(REGEX_SIZE_LIMIT)
            .build();
        if let Err(e) = built {
            failures.push(format!("{}: {e}", rule.id));
        }
    }
    println!("regex failures: {}, path-only: {empty}", failures.len());
    assert!(failures.is_empty(), "{failures:#?}");
    assert_eq!(empty, EXPECTED_PATH_ONLY_RULES);
}

#[test]
fn component_rules_are_flagged() {
    let c = catalog();
    let count = c.rules.iter().filter(|r| r.has_components).count();
    assert_eq!(count, EXPECTED_COMPONENT_RULES);
    let adobe = c.rules.iter().find(|r| r.id == "adobe-client-secret");
    assert!(adobe.is_some_and(|r| r.has_components));
    let github = c.rules.iter().find(|r| r.id == "github-pat");
    assert!(github.is_some_and(|r| !r.has_components));
}

#[test]
fn malformed_entry_is_reported_by_id() {
    let text = "[[rules]]\nid = \"good\"\nregex = 'a'\n\n[[rules]]\nid = \"bad\"\nkeywords = 5\n";
    let parsed = load::parse(text);
    assert_eq!(parsed.rules.len(), 1);
    assert_eq!(parsed.parse_errors.len(), 1);
    assert!(parsed.parse_errors[0].starts_with("bad:"));
}

#[test]
fn broken_toml_does_not_panic() {
    let parsed = load::parse("[[rules");
    assert!(parsed.rules.is_empty());
    assert_eq!(parsed.parse_errors.len(), 1);
}
