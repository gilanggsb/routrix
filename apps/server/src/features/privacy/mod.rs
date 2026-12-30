mod cache;
pub(crate) mod catalog;
pub(crate) mod chat_tool;
pub(crate) mod chat_update;
mod chat_update_rules;
pub mod custom_rules;
mod dedupe;
pub(crate) mod detector;
pub(crate) mod findings_api;
mod findings_repo;
pub mod guard;
pub(crate) mod handlers;
pub mod heuristic;
mod heuristic_prefix;
pub(crate) mod inference_gate;
pub mod key_override;
pub mod known;
pub mod ner;
pub(crate) mod ner_api;
mod ner_fallback;
pub mod pii;
mod pipeline;
mod pipeline_cached;
mod pipeline_shadow;
pub mod policy;
pub mod redact;
mod report;
pub mod restore;
pub mod retention;
pub(crate) mod rollup;
pub mod rule_controls;
pub mod rules;
pub(crate) mod rules_api;
mod scan;
mod stream_adapters;
pub mod stream_restore;
pub mod types;
pub mod walk;

#[cfg(test)]
mod bench_tests;
#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod chat_tool_tests;
#[cfg(test)]
mod chat_update_tests;
#[cfg(test)]
mod custom_rules_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod heuristic_tests;
#[cfg(test)]
mod image_tests;
#[cfg(test)]
mod known_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod redact_tests;
#[cfg(test)]
mod restore_tests;
#[cfg(test)]
mod rollup_tests;
#[cfg(test)]
mod rule_controls_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(test)]
mod stream_restore_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tool_id_tests;

pub use guard::{GuardError, GuardReason};
pub use pii::Detectors;
pub use pipeline::evaluate_request;
pub use redact::RedactionMap;
pub use report::{PrivacyReport, RedactionOutcome, Shadow};
pub use restore::{RestoreStats, restore_client_json};
pub use rules::RuleSet;
pub use scan::{mask_text, scan_request};
pub use stream_restore::StreamRestorer;
pub use types::{Category, FieldPath, Finding};

#[cfg(test)]
use pipeline::run_pipeline;
use scan::try_scan_findings;
#[cfg(test)]
use scan::{scan_all, scan_findings};
