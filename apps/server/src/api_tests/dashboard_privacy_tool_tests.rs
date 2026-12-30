//! Dashboard chat privacy tools: opt-in on the server, alone or with the usage tools.

use axum::{
    body::to_bytes,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::routes;

use super::{
    dashboard_usage_tool_tests::{
        Fixture, approval_fixture, final_wire, finish, fixture, hits, pause, text_wire,
        tool_call_wire,
    },
    helpers::{PASSWORD, authed_request, cookie_from, csrf_for, login},
};

async fn set_access(f: &Fixture, setting: &str, on: bool) {
    let patch = json!({ setting: on });
    f.db.patch_settings(patch.as_object().unwrap())
        .await
        .unwrap();
}

/// A fixture with both global settings set.
async fn privacy_fixture(
    name: &str,
    key_byte: u8,
    answers: Vec<String>,
    usage: bool,
    privacy: bool,
) -> Fixture {
    let f = fixture(name, key_byte, answers, usage).await;
    set_access(&f, "chatPrivacyAccess", privacy).await;
    f
}

/// Sends one dashboard turn. `flags` is merged into the request body.
async fn post(f: &Fixture, cookie: &str, flags: Value, stream: bool) -> (StatusCode, String) {
    let csrf = csrf_for(&f.router, cookie).await;
    let mut body = json!({"model": "openai/m", "stream": stream,
        "messages": [{"role": "user", "content": "what does the privacy mode do?"}]});
    for (key, value) in flags.as_object().unwrap() {
        body[key] = value.clone();
    }
    let request = authed_request(
        Method::POST,
        routes::DASHBOARD_CHAT_COMPLETIONS,
        cookie,
        &csrf,
        &body.to_string(),
    );
    let response = f.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn chat(f: &Fixture, flags: Value, stream: bool) -> (StatusCode, String) {
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    post(f, &cookie, flags, stream).await
}

/// The names of the tools in one upstream request.
fn offered(sent: &str) -> Vec<String> {
    let body = sent.split_once("\r\n\r\n").expect("an HTTP request").1;
    let body: Value = serde_json::from_str(body).unwrap();
    body["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .map(|tool| tool["function"]["name"].as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn attach_privacy_off_offers_no_tools() {
    let answers = vec![final_wire("Plain.")];
    let f = privacy_fixture("privacy-tool-flag-off", 131, answers, false, true).await;
    let (status, text) = chat(&f, json!({"attachPrivacy": false}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("Plain."));
    let sent = hits(&f);
    assert_eq!(sent.len(), 1);
    assert!(offered(&sent[0]).is_empty());
    assert!(!sent[0].contains("attachPrivacy"));
    finish(f).await;
}

#[tokio::test]
async fn attach_privacy_ignored_when_setting_off() {
    let answers = vec![final_wire("Plain.")];
    let f = privacy_fixture("privacy-tool-setting-off", 132, answers, true, false).await;
    let (status, text) = chat(&f, json!({"attachPrivacy": true}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("Plain."));
    let sent = hits(&f);
    assert_eq!(sent.len(), 1);
    assert!(offered(&sent[0]).is_empty());
    assert!(!sent[0].contains("attachPrivacy"));
    finish(f).await;
}

#[tokio::test]
async fn privacy_tools_are_offered_and_run() {
    let answers = vec![
        tool_call_wire("privacy_settings", "{}"),
        final_wire("It is off."),
    ];
    let f = privacy_fixture("privacy-tool-loop", 133, answers, false, true).await;
    let (status, text) = chat(&f, json!({"attachPrivacy": true}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("It is off."));
    let sent = hits(&f);
    assert_eq!(sent.len(), 2);
    assert_eq!(
        offered(&sent[0]),
        ["privacy_guide", "privacy_settings", "privacy_update"]
    );
    assert!(sent[1].contains("customRulesCount"), "{}", sent[1]);
    assert!(!sent[0].contains("attachPrivacy"));
    finish(f).await;
}

#[tokio::test]
async fn privacy_status_frames_name_their_source() {
    let answers = vec![
        tool_call_wire("privacy_guide", r#"{"topic":"modes"}"#),
        text_wire(&["Done."]),
    ];
    let f = privacy_fixture("privacy-tool-frame", 134, answers, false, true).await;
    let (status, text) = chat(&f, json!({"attachPrivacy": true}), true).await;
    assert_eq!(status, StatusCode::OK);
    for state in ["running", "done"] {
        let frame = format!(
            r#""routrix":{{"name":"privacy_guide","source":"privacy","status":"{state}","type":"tool"}}"#
        );
        assert!(text.contains(&frame), "{text}");
    }
    finish(f).await;
}

#[tokio::test]
async fn usage_and_privacy_tools_work_together() {
    let answers = vec![
        tool_call_wire("privacy_settings", "{}"),
        tool_call_wire("usage_stats", r#"{"period":"all"}"#),
        text_wire(&["Both."]),
    ];
    let f = privacy_fixture("privacy-tool-both", 135, answers, true, true).await;
    let flags = json!({"attachUsage": true, "attachPrivacy": true});
    let (status, text) = chat(&f, flags, true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("Both."));
    assert!(text.contains(r#""name":"privacy_settings","source":"privacy","status":"done""#));
    // Usage frames keep their old shape.
    assert!(text.contains(r#""routrix":{"name":"usage_stats","status":"done","type":"tool"}"#));
    let sent = hits(&f);
    assert_eq!(sent.len(), 3);
    let names = offered(&sent[0]);
    for name in ["usage_stats", "privacy_guide", "privacy_settings"] {
        assert!(names.iter().any(|offered| offered == name), "{names:?}");
    }
    finish(f).await;
}

#[tokio::test]
async fn privacy_only_turn_cannot_run_usage_tools() {
    let answers = vec![
        tool_call_wire("usage_stats", r#"{"period":"all"}"#),
        final_wire("Sorry."),
    ];
    let f = privacy_fixture("privacy-tool-no-usage", 136, answers, true, true).await;
    let (status, _) = chat(&f, json!({"attachPrivacy": true}), false).await;
    assert_eq!(status, StatusCode::OK);
    let sent = hits(&f);
    assert!(!offered(&sent[0]).iter().any(|name| name == "usage_stats"));
    assert!(sent[1].contains("unknown tool"), "{}", sent[1]);
    finish(f).await;
}

#[tokio::test]
async fn usage_only_turn_cannot_run_privacy_tools() {
    let answers = vec![
        tool_call_wire("privacy_settings", "{}"),
        final_wire("Sorry."),
    ];
    let f = privacy_fixture("privacy-tool-no-privacy", 137, answers, true, true).await;
    let (status, _) = chat(&f, json!({"attachUsage": true}), false).await;
    assert_eq!(status, StatusCode::OK);
    let sent = hits(&f);
    assert!(sent[1].contains("unknown tool"), "{}", sent[1]);
    assert!(!sent[1].contains("customRulesCount"), "{}", sent[1]);
    finish(f).await;
}

#[tokio::test]
async fn privacy_access_does_not_keep_an_error_approval_alive() {
    let (f, _) = approval_fixture("privacy-tool-approval", 138, true).await;
    set_access(&f, "chatPrivacyAccess", true).await;
    let cookie = cookie_from(&login(&f.router, PASSWORD).await);
    let frame = pause(&f, &cookie).await;
    set_access(&f, "chatUsageAccess", false).await;
    let flags = json!({"attachUsage": true, "attachPrivacy": true,
        "approveError": {"token": frame["token"], "allow": true}});
    let (status, _) = post(&f, &cookie, flags, false).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(hits(&f).len(), 1);
    finish(f).await;
}
