//! Slices and the fragment fields (`fragment_raw`, match offsets).

use std::sync::Arc;

use super::{Expr, FindingCtx, Tokenizer};

struct Fake;

impl Tokenizer for Fake {
    fn count(&self, s: &str) -> usize {
        s.len().div_ceil(4)
    }
}

/// `fragment` with the match at `start..end` (characters).
fn frag(fragment: &str, start: usize, end: usize) -> FindingCtx {
    FindingCtx {
        fragment_raw: Arc::from(fragment),
        match_start: start,
        match_end: end,
        line_start: 0,
        line_end: fragment.chars().count(),
        ..FindingCtx::default()
    }
}

fn eval(src: &str, ctx: &FindingCtx) -> bool {
    Expr::parse(src)
        .unwrap_or_else(|e| panic!("`{src}` unsupported: {e}"))
        .eval(ctx, &Fake)
}

#[test]
fn string_slices() {
    let ctx = FindingCtx {
        secret: "abcdef".to_string(),
        ..FindingCtx::default()
    };
    for (src, want) in [
        (r#"finding["secret"][1:3] == "bc""#, true),
        (r#"finding["secret"][:2] == "ab""#, true),
        (r#"finding["secret"][4:] == "ef""#, true),
        (r#"finding["secret"][:] == "abcdef""#, true),
        (r#"finding["secret"][-2:] == "ef""#, true),
        (r#"finding["secret"][:-4] == "ab""#, true),
        (r#"finding["secret"][2:99] == "cdef""#, true),
        (r#"finding["secret"][99:] == """#, true),
        (r#"finding["secret"][-99:2] == "ab""#, true),
        (r#"finding["secret"][4:1] == """#, true),
        (r#"finding["secret"][1:3] == "bd""#, false),
    ] {
        assert_eq!(eval(src, &ctx), want, "{src}");
    }
}

#[test]
fn slices_count_characters_not_bytes() {
    let ctx = FindingCtx {
        secret: "a\u{e9}\u{1f600}z".to_string(),
        ..FindingCtx::default()
    };
    assert!(eval(r#"finding["secret"][1:3] == "é😀""#, &ctx));
    assert!(eval(r#"finding["secret"][2:] == "😀z""#, &ctx));
    assert!(eval(r#"len(finding["secret"][:99]) == 4"#, &ctx));
}

#[test]
fn list_slices() {
    let ctx = FindingCtx::default();
    assert!(eval(
        r#"join(split("a,b,c,d", ",")[1:3], "-") == "b-c""#,
        &ctx
    ));
    assert!(eval(
        r#"join(split("a,b,c", ",")[-2:], "-") == "b-c""#,
        &ctx
    ));
    assert!(eval(r#"len(split("a,b,c", ",")[5:]) == 0"#, &ctx));
    assert!(eval(r#"len(split("a,b,c", ",")[2:1]) == 0"#, &ctx));
}

#[test]
fn bad_slice_is_a_runtime_error_so_the_finding_is_kept() {
    let ctx = FindingCtx {
        secret: "abc".to_string(),
        ..FindingCtx::default()
    };
    // An error evaluates to false (keep), even under `!`.
    assert!(!eval(r#"finding["secret"][0.5:] == "abc""#, &ctx));
    assert!(!eval(r#"!(finding["secret"]["x":] == "abc")"#, &ctx));
    assert!(!eval(r#"1[0:1] == 1"#, &ctx));
}

#[test]
fn fragment_fields_are_readable() {
    let ctx = frag("one\ntwo secret=abc\nend", 12, 22);
    assert!(eval(r#"finding["match_start_idx"] == 12"#, &ctx));
    assert!(eval(r#"finding["match_end_idx"] == 22"#, &ctx));
    assert!(eval(r#"finding["match_line_start_idx"] == 0"#, &ctx));
    assert!(eval(r#"len(finding["fragment_raw"]) == 22"#, &ctx));
    assert!(eval(
        r#"finding["fragment_raw"][finding["match_start_idx"]:finding["match_end_idx"]] == "et=abc\nend""#,
        &ctx
    ));
    assert!(Expr::parse(r#"finding["match_start_idx"] > 1"#).is_ok_and(|e| e.needs_fragment()));
    assert!(Expr::parse(r#"finding["secret"] == "a""#).is_ok_and(|e| !e.needs_fragment()));
}

#[test]
fn match_offsets_past_the_fragment_do_not_panic() {
    let ctx = frag("short", 400, 900);
    let src = r#"finding["fragment_raw"][max(finding["match_start_idx"] - 8192, 0):finding["match_end_idx"] + 5] == "short""#;
    assert!(eval(src, &ctx));
}
