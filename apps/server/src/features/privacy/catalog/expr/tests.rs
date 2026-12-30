use std::collections::HashMap;

use super::funcs::entropy;
use super::{Expr, FindingCtx, Tokenizer};
use crate::features::privacy::catalog::catalog;

/// Filters that stay unsupported on purpose. They run as log-only.
/// `generic-api-key` needs a `map` closure with `#`, the mapbox rules need `fromBase64`
/// and closures, and `upstash-developer-api-key.1` needs `fromBase64`.
const EXPECTED_UNSUPPORTED: [&str; 4] = [
    "generic-api-key",
    "mapbox-api-token",
    "mapbox-secret-token",
    "upstash-developer-api-key.1",
];

/// Counts one token per `bytes_per_token` bytes, rounded up. 0 bytes is 0 tokens.
struct Fake(usize);

impl Tokenizer for Fake {
    fn count(&self, s: &str) -> usize {
        s.len().div_ceil(self.0.max(1))
    }
}

fn ctx(secret: &str) -> FindingCtx {
    FindingCtx {
        secret: secret.to_string(),
        matched: format!("key = {secret}"),
        line: format!("key = {secret}"),
        captures: HashMap::new(),
        ..FindingCtx::default()
    }
}

fn run(src: &str, secret: &str) -> bool {
    let expr = Expr::parse(src).unwrap_or_else(|e| panic!("`{src}` unsupported: {e}"));
    expr.eval(&ctx(secret), &Fake(4))
}

#[test]
fn parses_every_catalog_filter() {
    let c = catalog();
    let mut sources: Vec<(String, &str)> = c
        .rules
        .iter()
        .filter_map(|r| r.filter_src.as_deref().map(|s| (r.id.clone(), s)))
        .collect();
    sources.extend(c.global_filter_src().map(|s| ("<global>".to_string(), s)));
    let total = sources.len();
    let mut unsupported = Vec::new();
    for (id, src) in sources {
        if let Err(e) = Expr::parse(src) {
            println!("unsupported {id}: {e}");
            unsupported.push(id);
        }
    }
    println!("filters: {total}, unsupported: {}", unsupported.len());
    unsupported.sort();
    assert_eq!(unsupported, EXPECTED_UNSUPPORTED);
}

#[test]
fn catalog_never_uses_fails_token_efficiency() {
    let c = catalog();
    let all = c.rules.iter().filter_map(|r| r.filter_src.as_deref());
    let global = c.global_filter_src();
    for src in all.chain(global) {
        assert!(!src.contains("failsTokenEfficiency"));
    }
    let err = Expr::parse(r#"failsTokenEfficiency(finding["secret"])"#).unwrap_err();
    assert!(err.0.contains("failsTokenEfficiency"), "{err}");
}

#[test]
fn entropy_matches_go_values() {
    let cases = [
        ("", 0.0),
        ("aaaa", 0.0),
        ("ab", 1.0),
        ("abcd", 2.0),
        ("aab", 0.918_295_834_054_489_6),
        ("abcdefghijklmnop", 4.0),
        // Two bytes (C3 A9), counted per byte like Go.
        ("\u{e9}", 1.0),
        ("AKIAIOSFODNN7EXAMPLE", 3.684_183_719_779_188_7),
        (
            "ghp_16C7e42F292c6912E7710c838347Ae178B4a",
            4.143_942_707_918_268,
        ),
    ];
    for (input, want) in cases {
        let got = entropy(input);
        assert!((got - want).abs() < 1e-12, "{input:?}: {got} vs {want}");
    }
    assert!(run(r#"entropy(finding["secret"]) < 1.5"#, "ab"));
    assert!(!run(r#"entropy(finding["secret"]) <= 1.5"#, "abcd"));
}

#[test]
fn matches_any_and_contains_any() {
    let any = r#"matchesAny(finding["secret"], [`^abc`, "xyz$"])"#;
    assert!(run(any, "abcdef"));
    assert!(run(any, "wxyz"));
    assert!(!run(any, "nope"));
    assert!(!run(r#"matchesAny(finding["secret"], [])"#, "abc"));
    // A list value matches when any item does.
    assert!(run(
        r#"matchesAny(split(finding["secret"], ","), ["^b$"])"#,
        "a,b"
    ));
    let contains = r#"containsAny(finding["secret"], ["FOO", "bar"])"#;
    assert!(run(contains, "xxFoOxx"));
    assert!(run(contains, "BAR"));
    assert!(!run(contains, "baz"));
    assert!(!run(r#"containsAny(finding["secret"], [])"#, "baz"));
    assert!(run(
        r#"startsWithAny(finding["secret"], ["ab", "cd"])"#,
        "cdx"
    ));
    assert!(!run(r#"startsWithAny(finding["secret"], ["ab"])"#, "AB"));
    assert!(run(
        r#"findMatch(finding["secret"], "[a-z]+") == "abc""#,
        "123abc45"
    ));
    assert!(run(
        r#"findMatch(finding["secret"], "[a-z]+") == """#,
        "123"
    ));
}

#[test]
fn unknown_function_is_unsupported() {
    for src in [
        r#"nope(finding["secret"])"#,
        r#"validate(finding["secret"])"#,
        r#"fromBase64(finding["secret"])"#,
        r#"finding["no_such_field"] contains "x""#,
        r#"finding["secret"][:] matches y"#,
        "unknownVar",
        r#"matchesAny(finding["secret"], ["(unclosed"])"#,
        r#"finding["secret"] matches "[""#,
        r#"entropy(finding["secret"], 1)"#,
        r#"finding["secret"] == "a" and true"#,
        "",
        "(",
        r#""unterminated"#,
    ] {
        assert!(Expr::parse(src).is_err(), "`{src}` should be unsupported");
    }
}

#[test]
fn language_basics() {
    assert!(run(r#"finding["secret"] == "abc""#, "abc"));
    assert!(run(r#"finding.secret != "abc""#, "abd"));
    assert!(run(r#"!(1 > 2) && (2 >= 2 || false)"#, ""));
    assert!(run(
        r#"lower(finding["secret"]) endsWith "-vector.x.io""#,
        "A-VECTOR.X.IO"
    ));
    assert!(run(
        r#"finding["secret"] startsWith "ab" && finding["secret"] contains "c""#,
        "abc"
    ));
    assert!(run(r#"finding["secret"] matches "^[a-c]+$""#, "abc"));
    assert!(run("len(\"h\u{e9}llo\") == 5", ""));
    assert!(run(r#"max(1, 5, 3) == 5 && min(4, 2) == 2"#, ""));
    assert!(run(r#"replace("aaa", "a", "b", 2) == "bba""#, ""));
    assert!(run(r#"replace("aaa", "a", "b") == "bbb""#, ""));
    assert!(run(
        r#"split("a.b.c", ".")[1] == "b" && split("a.b", ".")[-1] == "b""#,
        ""
    ));
    assert!(run(r#"join(["a", "b"], "-") == "a-b""#, ""));
    assert!(run(r#"setConfidence("low")"#, ""));
    assert!(run(r#"attributes["path"] == """#, ""));
    let src = "// comment\nlet n = len(finding[\"secret\"]);\nlet _ = setConfidence(\"low\");\nn > 2 ? true : false";
    assert!(run(src, "abc"));
    assert!(!run(src, "ab"));
    let with_captures = Expr::parse(r#"finding["captures"]["k"] == "v""#).unwrap();
    let mut c = ctx("x");
    c.captures.insert("k".into(), "v".into());
    assert!(with_captures.eval(&c, &Fake(1)));
    assert!(!with_captures.eval(&ctx("x"), &Fake(1)));
}

#[test]
fn token_ratio_uses_the_tokenizer() {
    let src = r#"tokenRatio(finding["secret"]) >= 2.5"#;
    let expr = Expr::parse(src).unwrap();
    // 8 bytes: 2 tokens -> 4.0, 8 tokens -> 1.0.
    assert!(expr.eval(&ctx("abcdefgh"), &Fake(4)));
    assert!(!expr.eval(&ctx("abcdefgh"), &Fake(1)));
    // Zero tokens give ratio 0, so the filter is false (no division by zero).
    assert!(!expr.eval(&ctx(""), &Fake(4)));
    // Short values lose CR and LF before counting: "ab\r\ncd" -> 4 bytes, 1 token.
    let ratio = Expr::parse(r#"tokenRatio(finding["secret"]) == 4"#).unwrap();
    assert!(ratio.eval(&ctx("ab\r\ncd"), &Fake(4)));
}

#[test]
fn global_filter_drops_placeholders_only() {
    let global = Expr::parse(catalog().global_filter_src().unwrap()).unwrap();
    assert!(global.eval(&ctx("true"), &Fake(4)));
    assert!(global.eval(&ctx("aaaaaaaa"), &Fake(4)));
    assert!(!global.eval(&ctx("ghp_16C7e42F292c6912E7710c838347Ae178B4a"), &Fake(4)));
}

#[test]
fn eval_never_panics() {
    let nasty = [
        "",
        "a",
        "\0\0",
        "\u{e9}\u{1f600}",
        "\r\n",
        &"x".repeat(100_000),
        &"a,".repeat(5_000),
    ];
    let sources = [
        r#"split(finding["secret"], ",")[0] == "a""#,
        r#"split(finding["secret"], ",")[99999] == "a""#,
        r#"split(finding["secret"], ",")[-99999] == "a""#,
        r#"split(finding["secret"], "")[1e300] == "a""#,
        r#"len(finding["secret"]) > 99999999999999999999999999999999"#,
        r#"max(1e308 + 1e308, 1) > 0"#,
        r#"replace(finding["secret"], "", "x", 1e300) == "x""#,
        r#"replace(finding["secret"], "", "x", -5) == "x""#,
        r#"tokenRatio(finding["secret"]) < 1e999"#,
        r#"entropy(1) < 1"#,
        r#"finding["secret"] + 1"#,
        r#"finding["secret"] < 1"#,
        r#"1 ? true : false"#,
        r#"!"x""#,
        r#"max() > 1"#,
        r#"finding["secret"][99999:] == "a""#,
        r#"finding["secret"][-99999:99999] == "a""#,
        r#"finding["secret"][5:2] == "a""#,
        r#"finding["secret"][1e300:] == "a""#,
        r#"finding["secret"][0.5:] == "a""#,
        r#"finding["fragment_raw"][finding["match_start_idx"]:99999] == "a""#,
        r#"split(finding["secret"], ",")[1:99999] == []"#,
        r#"1[0:1] == 1"#,
    ];
    for src in sources {
        // Unsupported at parse time is fine too. A panic is not.
        if let Ok(expr) = Expr::parse(src) {
            for input in nasty {
                let _ = expr.eval(&ctx(input), &Fake(0));
            }
        }
    }
    // Every supported catalog filter must survive hostile input, with zero tokens.
    let c = catalog();
    let all = c.rules.iter().filter_map(|r| r.filter_src.as_deref());
    for src in all.chain(c.global_filter_src()) {
        if let Ok(expr) = Expr::parse(src) {
            for input in nasty {
                let _ = expr.eval(&ctx(input), &Fake(0));
            }
        }
    }
}

#[test]
fn runtime_errors_keep_the_finding() {
    // An error is "not dropped", even when the rest would be true.
    assert!(!run(r#"split("a", ",")[5] == "x" || true"#, ""));
    assert!(!run(r#"entropy(1) < 1"#, ""));
    assert!(!run(r#"len(finding["secret"])"#, "abc"));
}

#[test]
fn deep_and_long_input_is_unsupported_not_a_crash() {
    let deep = format!("{}true{}", "(".repeat(5_000), ")".repeat(5_000));
    assert!(Expr::parse(&deep).is_err());
    let nots = format!("{}true", "!".repeat(5_000));
    assert!(Expr::parse(&nots).is_err());
    let chain = vec!["true"; 3_000].join(" || ");
    assert!(Expr::parse(&chain).is_err());
    assert!(Expr::parse(&"a".repeat(300_000)).is_err());
}

#[test]
fn go_regex_quirks_are_accepted() {
    // Go reads these `{` as plain characters; so do we.
    assert!(run(
        r#"finding["secret"] matches "^\\$(?:\\d+|{\\d+})$""#,
        "${12}"
    ));
    assert!(run(r#"finding["secret"] matches "^{{[^}]+}}$""#, "{{a}}"));
    assert!(run(r#"finding["secret"] matches "^a{2,3}$""#, "aaa"));
    assert!(run(r#"finding["secret"] matches "^[[]x[]]$""#, "[x]"));
    assert!(run(r#"finding["secret"] matches "^[[:digit:]]+$""#, "123"));
}
