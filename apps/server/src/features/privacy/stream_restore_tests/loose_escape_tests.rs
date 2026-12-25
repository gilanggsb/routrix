use super::loose_tests::{json_escape_for_test, stream_parts};
use super::*;

// A bare placeholder right after a JSON escape (`\nRTX_EMAIL_1`) is a placeholder: the escape
// letter is not part of a word. Only for JSON text; plain text keeps the word boundary.

const ESCAPES: [&str; 8] = [r"\n", r"\t", r"\r", r"\b", r"\f", r#"\""#, r"\\", r"\/"];

fn email_json() -> String {
    json_escape_for_test(EMAIL)
}

#[test]
fn json_text_restores_a_bare_placeholder_after_each_escape() {
    let map = test_map();
    for escape in ESCAPES.iter().chain([&r"\u00e9", &r"\u00E9", &r"\u0041"]) {
        for id in ["RTX_EMAIL_1", "rtx_email_1"] {
            let got = map.restore_json_text(&format!("a{escape}{id} b"));
            same(got.text, format!("a{escape}{} b", email_json()), escape);
            same((got.restored, got.unresolved), (1, 0), "counted");
        }
    }
}

#[test]
fn json_text_keeps_even_backslash_runs_and_glued_words_literal() {
    let map = test_map();
    for input in [
        r"\\nRTX_EMAIL_1",
        r"\\\\nRTX_EMAIL_1",
        r"\\tRTX_EMAIL_1",
        r"\\u00e9RTX_EMAIL_1",
        "XRTX_EMAIL_1",
        r"nRTX_EMAIL_1",
        r"\u00zzRTX_EMAIL_1",
        r"\u00eRTX_EMAIL_1",
        r"\xRTX_EMAIL_1",
    ] {
        let got = map.restore_json_text(input);
        same(got.text, input.to_owned(), &format!("literal {input}"));
        same(got.restored, 0, "nothing restored");
    }
    // Odd run of three backslashes is an escaped backslash plus `\n`.
    let got = map.restore_json_text(r"\\\nRTX_EMAIL_1");
    same(got.text, format!(r"\\\n{}", email_json()), "odd run");
}

#[test]
fn plain_text_keeps_the_word_boundary_after_a_backslash_letter() {
    let map = test_map();
    for input in [r"\nRTX_EMAIL_1", r"\u00e9RTX_EMAIL_1"] {
        let got = map.restore_text(input);
        same(got.text, input.to_owned(), &format!("plain {input}"));
    }
}

#[test]
fn exact_forms_after_an_escape_are_unchanged() {
    let map = test_map();
    let got = map.restore_json_text(r"\n<RTX_EMAIL_1>");
    same(got.text, format!(r"\n{}", email_json()), "exact");
}

#[test]
fn stream_restores_after_each_escape_cut_at_every_byte() {
    let map = test_map();
    let mut texts: Vec<String> = ESCAPES
        .iter()
        .chain([&r"\u00e9", &r"\u00E9"])
        .map(|e| format!("a{e}RTX_EMAIL_1 b"))
        .collect();
    texts.extend(
        [
            r"\\nRTX_EMAIL_1 b",
            r"\\u00e9RTX_EMAIL_1 b",
            "XRTX_EMAIL_1 b",
            r"\\\nrtx_email_1 b",
        ]
        .map(String::from),
    );
    for format in FORMATS {
        for text in &texts {
            let want = map.restore_json_text(text).text;
            for cut in boundaries(text) {
                let (got, _) = stream_parts(format, Kind::Tool, &[&text[..cut], &text[cut..]]);
                same(got, want.clone(), &format!("{text} cut {cut}"));
            }
        }
    }
}

#[test]
fn stream_restores_after_an_escape_in_one_byte_frames() {
    let text = r"x\nRTX_EMAIL_1 y\u00e9rtx_email_1\\tRTX_EMAIL_1";
    let want = test_map().restore_json_text(text).text;
    let parts: Vec<&str> = (0..text.len())
        .filter(|i| text.is_char_boundary(*i))
        .map(|i| &text[i..i + 1])
        .collect();
    for format in FORMATS {
        let (got, stats) = stream_parts(format, Kind::Tool, &parts);
        same(got, want.clone(), "byte frames");
        same(stats.restored, 2, "two restored");
    }
}
