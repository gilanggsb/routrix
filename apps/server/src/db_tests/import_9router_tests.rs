use std::fs;

use serde_json::json;

use crate::{
    db::{Database, DbError},
    keys::InMemoryKeyProvider,
    security::REDACTED,
    translate::FormatLabel,
};

use super::unique_dir;

#[tokio::test]
async fn import_database_supports_9router_db_json_and_prefix_routing() {
    let root = unique_dir("p12-import-9router");
    let keys = InMemoryKeyProvider::single(1, [19u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate().await.unwrap();

    let nine_router_doc = json!({
        "settings": {
            "password": "$2b$10$legacybcryptplaceholder",
            "mitmSudoEncrypted": "untrusted-remote-mitm",
            "fallbackStrategy": "round-robin",
            "requireApiKey": true
        },
        "providerConnections": [
            {
                "id": "conn-weize",
                "provider": "openai-compatible-chat-5963",
                "authType": "apikey",
                "name": "premkey",
                "email": null,
                "priority": 1,
                "isActive": true,
                "apiKey": "plain-weize-secret",
                "providerSpecificData": {
                    "prefix": "weize",
                    "apiType": "chat",
                    "baseUrl": "https://weizerouter.web.id/v1",
                    "connectionProxyEnabled": false,
                    "connectionProxyUrl": "",
                    "connectionNoProxy": ""
                },
                "createdAt": "2026-10-15T01:29:01.427Z",
                "updatedAt": "2026-12-10T09:36:36.586Z"
            },
            {
                "id": "conn-wrclaude",
                "provider": "anthropic-compatible-38f1",
                "authType": "apikey",
                "name": "prod",
                "email": null,
                "priority": 1,
                "isActive": true,
                "apiKey": "plain-claude-secret",
                "providerSpecificData": {
                    "prefix": "wrclaude",
                    "baseUrl": "https://weizerouter.web.id/v1",
                    "connectionProxyEnabled": false,
                    "connectionProxyUrl": ""
                },
                "createdAt": "2026-11-10T07:49:14.496Z",
                "updatedAt": "2026-11-11T02:07:07.069Z"
            },
            {
                "id": "conn-disabled",
                "provider": "openai-compatible-chat-dead",
                "authType": "apikey",
                "name": "disabled",
                "email": null,
                "priority": 1,
                "isActive": false,
                "apiKey": "plain-inactive-secret",
                "providerSpecificData": {
                    "prefix": "ont",
                    "baseUrl": "https://api.ontoken.id/v1"
                },
                "createdAt": "2026-12-08T07:00:36.898Z",
                "updatedAt": "2026-12-09T14:16:55.659Z"
            }
        ],
        "providerNodes": [
            {
                "id": "openai-compatible-chat-5963",
                "type": "openai-compatible",
                "name": "Weize Router",
                "prefix": "weize",
                "apiType": "chat",
                "baseUrl": "https://weizerouter.web.id/v1",
                "createdAt": "2026-10-15T01:28:26.295Z",
                "updatedAt": "2026-10-15T01:28:26.295Z"
            }
        ],
        "proxyPools": [],
        "apiKeys": [
            {
                "id": "key-mac",
                "key": "sk-legacy-client-key",
                "name": "MacHost",
                "machineId": "machine-1",
                "isActive": true,
                "createdAt": "2026-07-13T00:41:10.298Z",
                "access": { "restricted": true, "allow": ["Fast", "weize/*"] }
            }
        ],
        "combos": [
            {
                "id": "combo-fast",
                "name": "Fast",
                "kind": null,
                "models": ["weize/wz/deepseek-v4.1-flash", "ont/deepseek-v4.1-flash-1017"],
                "createdAt": "2026-07-13T00:38:26.467Z",
                "updatedAt": "2026-11-26T06:54:44.775Z"
            }
        ],
        "modelAliases": { "quick": "Fast" },
        "customModels": [
            {
                "providerAlias": "openai-compatible-chat-5963",
                "id": "wz/deepseek-v4.1-flash",
                "type": "llm",
                "name": "wz/deepseek-v4.1-flash"
            }
        ],
        "pricing": {
            "wz/deepseek-v4.1-flash": { "input": 0.4, "output": 1.2 }
        }
    });

    db.set_mitm_sudo_encrypted_for_test("local-mitm-secret")
        .await
        .unwrap();
    db.import_database(&keys, &nine_router_doc).await.unwrap();

    let projected = db.get_settings_projected().await.unwrap();
    assert!(projected.get("password").is_none());
    assert_eq!(projected["mitmSudoConfigured"], true);
    assert_eq!(projected["fallbackStrategy"], "round-robin");

    let redacted_conns = db.list_provider_connections_redacted().await.unwrap();
    assert_eq!(redacted_conns.len(), 3);
    let weize_redacted = redacted_conns
        .iter()
        .find(|c| c.id == "conn-weize")
        .unwrap();
    assert_eq!(weize_redacted.data["apiKey"], REDACTED);
    assert_eq!(
        weize_redacted.data["baseUrl"],
        "https://weizerouter.web.id/v1"
    );

    let access = db
        .resolve_api_key_for_request(&keys, "sk-legacy-client-key")
        .await
        .unwrap()
        .unwrap();
    assert!(access.access_restricted);
    assert!(access.allows_model("Fast"));
    assert!(!access.allows_model("blocked/model"));

    let candidates = db
        .resolve_execution_candidates(&keys, "quick")
        .await
        .unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].connection_id, "conn-weize");
    assert_eq!(candidates[0].upstream_model, "wz/deepseek-v4.1-flash");
    assert_eq!(candidates[0].base_url, "https://weizerouter.web.id/v1");
    assert_eq!(candidates[0].api_key.as_deref(), Some("plain-weize-secret"));
    assert_eq!(candidates[0].format, FormatLabel::OpenAi);

    let claude_candidates = db
        .resolve_execution_candidates(&keys, "wrclaude/claude-opus-5")
        .await
        .unwrap();
    assert_eq!(claude_candidates.len(), 1);
    assert_eq!(claude_candidates[0].connection_id, "conn-wrclaude");
    assert_eq!(claude_candidates[0].upstream_model, "claude-opus-5");
    assert_eq!(claude_candidates[0].format, FormatLabel::Claude);

    let models = db.list_available_model_ids().await.unwrap();
    assert!(models.contains(&"Fast".to_owned()));
    assert!(models.contains(&"quick".to_owned()));
    assert!(models.contains(&"wz/deepseek-v4.1-flash".to_owned()));

    let custom_entries = db.list_custom_model_entries().await.unwrap();
    assert_eq!(custom_entries.len(), 1);
    assert_eq!(custom_entries[0]["rawId"], "wz/deepseek-v4.1-flash");
    assert_eq!(
        custom_entries[0]["scopedId"],
        "weize/wz/deepseek-v4.1-flash"
    );
    assert_eq!(custom_entries[0]["prefix"], "weize");
    assert_eq!(custom_entries[0]["providerName"], "Weize Router");

    // Strict export/re-import roundtrip still works on the migrated DB.
    let exported = db.export_database(&keys).await.unwrap();
    db.import_database(&keys, &exported).await.unwrap();

    // SSRF check rejects private baseUrl inside 9router payload atomically.
    let mut ssrf_doc = nine_router_doc.clone();
    ssrf_doc["providerConnections"][0]["providerSpecificData"]["baseUrl"] =
        json!("http://127.0.0.1:9999/v1");
    assert_eq!(
        db.import_database(&keys, &ssrf_doc).await,
        Err(DbError::InvalidInput)
    );
    // SSRF check also rejects enabled private connectionProxyUrl whether data.proxyUrl is absent or set.
    let mut ssrf_proxy_doc = nine_router_doc.clone();
    ssrf_proxy_doc["providerConnections"][0]["providerSpecificData"]["connectionProxyEnabled"] =
        json!(true);
    ssrf_proxy_doc["providerConnections"][0]["providerSpecificData"]["connectionProxyUrl"] =
        json!("http://127.0.0.1:8080");
    assert_eq!(
        db.import_database(&keys, &ssrf_proxy_doc).await,
        Err(DbError::InvalidInput)
    );
    ssrf_proxy_doc["providerConnections"][0]["proxyUrl"] = json!("https://proxy.example.com:8443");
    assert_eq!(
        db.import_database(&keys, &ssrf_proxy_doc).await,
        Err(DbError::InvalidInput)
    );

    // Blank/whitespace apiKeys[].key in 9router payload fails atomically.
    let mut empty_key_doc = nine_router_doc.clone();
    empty_key_doc["apiKeys"][0]["key"] = json!("   ");
    assert_eq!(
        db.import_database(&keys, &empty_key_doc).await,
        Err(DbError::InvalidInput)
    );

    // Existing live rows remain intact after rejected imports.
    assert_eq!(db.list_combos().await.unwrap().len(), 1);

    // Unrecognized non-9router payload still returns UnsupportedVersion.
    assert_eq!(
        db.import_database(&keys, &json!({ "unknown": true })).await,
        Err(DbError::UnsupportedVersion)
    );

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
