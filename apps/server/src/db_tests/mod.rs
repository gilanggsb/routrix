mod compatibility_crud_tests;
mod import_9router_tests;
mod migrations_import_tests;
mod migrations_v9_tests;
mod policy_usage_tests;
mod pricing_cache_tests;
mod privacy_retention_tests;
mod privacy_rollup_tests;
mod proxy_pricing_tests;
mod security_rotation_tests;
mod usage_sanitization_tests;

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) fn unique_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-db-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&dir);
    dir
}
