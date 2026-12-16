use std::{
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use serde_json::json;
use server::{
    db::{Database, DbError, ProviderConnectionInput, ProviderNodeInput, ProxyPoolInput},
    keys::InMemoryKeyProvider,
    outbound::{
        OutboundClient, OutboundError, SequenceDnsResolver, StaticDnsResolver, validate_and_resolve,
    },
    security::{MAX_REDIRECTS, validate_url_literal},
};

fn unique_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-ssrf-integration-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[tokio::test]
async fn ssrf_blocks_all_forbidden_ip_classes_obfuscations_and_rebinding_without_loopback_bypass() {
    let resolver = Arc::new(StaticDnsResolver::new(vec![
        (
            "public.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        ),
        (
            "mixed-public-and-private.example".to_owned(),
            vec![
                IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
                IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5)),
            ],
        ),
        (
            "v6-ula.example".to_owned(),
            vec![IpAddr::V6("fd00::1".parse::<Ipv6Addr>().unwrap())],
        ),
        (
            "v6-mapped-loopback.example".to_owned(),
            vec![IpAddr::V6("::ffff:127.0.0.1".parse::<Ipv6Addr>().unwrap())],
        ),
    ]));

    // External integration target MUST never bypass loopback.
    for blocked in [
        "http://127.0.0.1/admin",
        "http://localhost/admin",
        "http://sub.localhost./admin",
        "http://[::1]/admin",
        "http://2130706433/",
        "http://0177.0.0.1/",
        "http://0x7f.0.0.1/",
        "http://169.254.169.254/latest/meta-data/",
        "http://100.64.0.1/",
        "http://[fe80::1]/",
        "http://[2001:db8::1]/",
        "https://user:pass@public.example/v1",
        "https://mixed-public-and-private.example/v1",
        "https://v6-ula.example/v1",
        "https://v6-mapped-loopback.example/v1",
        "https://unresolved.example/v1",
        "file:///etc/passwd",
        "gopher://public.example:70/",
    ] {
        assert_eq!(
            validate_and_resolve(blocked, resolver.as_ref())
                .await
                .unwrap_err(),
            OutboundError::UnsafeUrl,
            "allowed blocked URL {blocked}"
        );
    }

    let ok = validate_and_resolve("https://public.example:8443/v1/models", resolver.as_ref())
        .await
        .unwrap();
    assert_eq!(
        ok.pinned_addr,
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)), 8443)
    );
    assert_eq!(ok.host_header, "public.example:8443");
    assert_eq!(ok.server_name, "public.example");

    let client = OutboundClient::new(resolver).unwrap();
    assert_eq!(
        client
            .validate_target("http://127.0.0.1:8080/")
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );

    // SequenceDnsResolver simulates second-lookup rebinding into 169.254.169.254.
    let rebind_resolver = SequenceDnsResolver::new(vec![(
        "rebind.example".to_owned(),
        vec![
            vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
            vec![IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))],
        ],
    )]);
    assert!(
        validate_and_resolve("https://rebind.example/v1", &rebind_resolver)
            .await
            .is_ok()
    );
    assert_eq!(
        validate_and_resolve("https://rebind.example/v1", &rebind_resolver)
            .await
            .unwrap_err(),
        OutboundError::UnsafeUrl
    );
    assert_eq!(MAX_REDIRECTS, 5);
}

#[tokio::test]
async fn db_save_boundaries_and_literal_guard_stay_unified() {
    let root = unique_dir("db-boundaries");
    let keys = InMemoryKeyProvider::single(1, [77u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    assert!(validate_url_literal("http://127.0.0.1/").is_err());
    assert!(validate_url_literal("https://public.example/v1").is_ok());

    assert_eq!(
        db.upsert_provider_node(
            &keys,
            &ProviderNodeInput {
                id: "n1".to_owned(),
                node_type: "openai".to_owned(),
                name: "Local".to_owned(),
                data: json!({ "baseUrl": "http://127.0.0.1/v1" }),
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            }
        )
        .await
        .unwrap_err(),
        DbError::InvalidInput
    );

    assert_eq!(
        db.upsert_proxy_pool(
            &keys,
            &ProxyPoolInput {
                id: "p1".to_owned(),
                is_active: true,
                test_status: None,
                data: json!({ "proxies": [{ "url": "http://169.254.169.254/" }] }),
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            }
        )
        .await
        .unwrap_err(),
        DbError::InvalidInput
    );

    assert_eq!(
        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: "c1".to_owned(),
                provider: "openai-compatible".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Unsafe".to_owned(),
                email: None,
                priority: 0,
                is_active: true,
                data: json!({ "baseUrl": "http://[::1]/v1", "apiKey": "secret" }),
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            }
        )
        .await
        .unwrap_err(),
        DbError::InvalidInput
    );

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
