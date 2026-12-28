pub(crate) mod breakdown_repo;
pub(crate) mod catalog_parse;
pub(crate) mod catalog_sync;
pub(crate) mod chat_approval;
#[allow(dead_code)] // used by the dashboard chat tool loop (T2)
pub(crate) mod chat_tool;
#[cfg(test)]
mod chat_tool_tests;
pub(crate) mod context_windows;
pub(crate) mod handlers;
pub(crate) mod key_usage;
pub(crate) mod pricing;
pub(crate) mod pricing_cache;
pub(crate) mod pricing_catalog;
pub(crate) mod pricing_resolve;
pub(crate) mod repo;
pub(crate) mod stream;

pub(crate) use catalog_sync::{PricingSyncCoordinator, spawn_pricing_sync_scheduler};
pub(crate) use handlers::{
    pricing_delete_route, pricing_get_route, pricing_patch_route, pricing_sync_get_route,
    pricing_sync_post_route, usage_breakdown_route, usage_get_route, usage_history_route,
    usage_request_details_options_route, usage_request_details_route, usage_stats_route,
};
pub(crate) use key_usage::rebuild_api_key_usage;
pub(crate) use repo::{
    insert_request_detail_row, insert_usage_daily_row, insert_usage_history_row,
};
pub(crate) use stream::usage_stream_route;
