#[path = "manifest_auth_cli.rs"]
mod manifest_auth_cli;
#[path = "manifest_models_oauth.rs"]
mod manifest_models_oauth;
#[path = "manifest_providers_proxy.rs"]
mod manifest_providers_proxy;
#[path = "manifest_telemetry_v1.rs"]
mod manifest_telemetry_v1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RouteDisposition {
    NativeVerified,
    IntentionalSecurityChange,
    DeferredOutOfCore,
}

pub(super) fn all_route_dispositions() -> Vec<(&'static str, RouteDisposition, &'static str)> {
    let mut all = Vec::with_capacity(176);
    all.extend_from_slice(manifest_auth_cli::ENTRIES);
    all.extend_from_slice(manifest_models_oauth::ENTRIES);
    all.extend_from_slice(manifest_providers_proxy::ENTRIES);
    all.extend_from_slice(manifest_telemetry_v1::ENTRIES);
    all
}
