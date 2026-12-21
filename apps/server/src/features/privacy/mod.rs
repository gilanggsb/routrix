pub mod known;
pub mod pii;
pub mod policy;
pub mod types;
pub mod walk;

#[cfg(test)]
mod known_tests;
#[cfg(test)]
mod policy_tests;
#[cfg(test)]
mod tests;

pub use pii::Detectors;
pub use types::{Category, FieldPath, Finding};

use crate::translate::NormalizedChatRequest;

/// Scans every text field of a normalized request and returns findings in request order.
pub fn scan_request(req: &NormalizedChatRequest, detectors: &Detectors) -> Vec<Finding> {
    let mut findings = Vec::new();
    walk::walk_request(req, &mut |field, text| {
        for hit in detectors.scan_text(text) {
            findings.push(Finding {
                category: hit.category,
                rule_id: hit.rule_id,
                field: field.clone(),
                range: hit.range,
            });
        }
    });
    findings
}
