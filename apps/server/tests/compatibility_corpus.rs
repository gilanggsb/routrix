#[path = "compatibility_corpus/contracts_combos_pricing.rs"]
mod contracts_combos_pricing;
#[path = "compatibility_corpus/contracts_core.rs"]
mod contracts_core;
#[path = "compatibility_corpus/contracts_infra.rs"]
mod contracts_infra;
#[path = "compatibility_corpus/contracts_providers.rs"]
mod contracts_providers;
#[path = "compatibility_corpus/contracts_v1_usage.rs"]
mod contracts_v1_usage;
#[path = "compatibility_corpus/helpers.rs"]
mod helpers;
#[path = "compatibility_corpus/manifest.rs"]
mod manifest;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
};

use axum::{Router, extract::connect_info::MockConnectInfo};
use server::{
    api::{ManualClock, production_router_with_outbound},
    db::Database,
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    outbound::{OutboundClient, StaticDnsResolver},
};

use contracts_combos_pricing::verify_combos_keys_aliases_and_pricing;
use contracts_core::{
    login_and_get_csrf, verify_health_and_removed_routes, verify_models_and_api_keys,
};
use contracts_infra::verify_settings_and_database_routes;
use contracts_providers::verify_providers_nodes_and_pools;
use contracts_v1_usage::{verify_usage_deletes_and_logout, verify_v1_public_endpoints};
use helpers::{parse_appendix_routes, test_auth_config, unique_dir};
use manifest::{RouteDisposition, all_route_dispositions};

const APPENDIX_MD: &str = include_str!("fixtures/API_ROUTE_APPENDIX.md");
const MATRIX_MD: &str = include_str!("../../../.grimoire/evidence/P5-176-route-cutover-matrix.md");

#[test]
fn compatibility_corpus_covers_all_177_routes_without_omissions() {
    let appendix = parse_appendix_routes(APPENDIX_MD);
    assert_eq!(appendix.len(), 177, "expected 177 routes in appendix");
    let appendix_set: BTreeSet<&str> = appendix.iter().map(String::as_str).collect();
    assert_eq!(appendix_set.len(), 177, "appendix contains duplicate paths");

    let mut manifest_map = BTreeMap::new();
    for (route, disposition, rationale) in all_route_dispositions() {
        assert!(!rationale.trim().is_empty(), "empty rationale for {route}");
        assert!(
            manifest_map
                .insert(route, (disposition, rationale))
                .is_none(),
            "duplicate route in manifest: {route}"
        );
    }

    let manifest_set: BTreeSet<&str> = manifest_map.keys().copied().collect();
    let missing: Vec<&&str> = appendix_set.difference(&manifest_set).collect();
    let extra: Vec<&&str> = manifest_set.difference(&appendix_set).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "177-route corpus drift detected: missing={missing:?}, extra={extra:?}"
    );
    assert_eq!(manifest_map.len(), 177);

    let counts = count_dispositions(&manifest_map);
    assert_eq!(counts, (36, 9, 132));
    verify_matrix_parity(&manifest_map);
}

fn count_dispositions(
    map: &BTreeMap<&'static str, (RouteDisposition, &'static str)>,
) -> (usize, usize, usize) {
    let count = |target| map.values().filter(|(d, _)| *d == target).count();
    (
        count(RouteDisposition::NativeVerified),
        count(RouteDisposition::IntentionalSecurityChange),
        count(RouteDisposition::DeferredOutOfCore),
    )
}

fn verify_matrix_parity(manifest_map: &BTreeMap<&'static str, (RouteDisposition, &'static str)>) {
    let mut matrix_map = BTreeMap::new();
    for line in MATRIX_MD.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('|').map(str::trim).collect();
        if cols.len() >= 6 && cols[1].parse::<usize>().is_ok() && cols[2].starts_with("/api/") {
            let disp = match cols[4] {
                "`NATIVE_VERIFIED`" => RouteDisposition::NativeVerified,
                "`INTENTIONAL_SECURITY_CHANGE`" => RouteDisposition::IntentionalSecurityChange,
                "`DEFERRED_OUT_OF_CORE`" => RouteDisposition::DeferredOutOfCore,
                other => panic!("unexpected disposition in matrix for {}: {other}", cols[2]),
            };
            assert!(
                matrix_map.insert(cols[2], disp).is_none(),
                "duplicate route in matrix: {}",
                cols[2]
            );
        }
    }
    assert_eq!(
        matrix_map.len(),
        176,
        "matrix must cover all 176 historical routes"
    );
    for (route, (expected, _)) in manifest_map {
        if *route == "/api/auth/password" {
            assert_eq!(*expected, RouteDisposition::NativeVerified);
            continue;
        }
        assert_eq!(
            matrix_map.get(route),
            Some(expected),
            "matrix mismatch for route {route}"
        );
    }
}

#[tokio::test]
async fn compatibility_corpus_enforces_all_native_contracts() {
    let root = unique_dir("contracts");
    fs::create_dir_all(&root).unwrap();
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [0x51u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let config = test_auth_config(&root);
    let clock = Arc::new(ManualClock::new(1_765_340_000));
    let dns = Arc::new(StaticDnsResolver::new(vec![(
        "api.example.test".to_owned(),
        vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
    )]));
    let outbound = Arc::new(OutboundClient::new(dns).unwrap());

    let router: Router = production_router_with_outbound(
        Some(config),
        Some(db.clone()),
        Some(keys.clone()),
        outbound,
        clock,
    )
    .layer(MockConnectInfo(
        "127.0.0.1:4410".parse::<SocketAddr>().unwrap(),
    ));

    verify_health_and_removed_routes(&router).await;
    let (cookie, csrf) = login_and_get_csrf(&router).await;
    verify_models_and_api_keys(&router, &db, &cookie, &csrf).await;
    verify_providers_nodes_and_pools(&router, &cookie, &csrf).await;
    verify_combos_keys_aliases_and_pricing(&router, &cookie, &csrf).await;
    verify_settings_and_database_routes(&router, &db, &cookie, &csrf).await;
    verify_v1_public_endpoints(&router).await;
    verify_usage_deletes_and_logout(&router, &db, &cookie, &csrf).await;

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
