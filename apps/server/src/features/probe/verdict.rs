use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{
    claim::ClaimMapping,
    reference::{ProbeAnalysis, ProbeDecision},
};

pub const SINGLE_ROUND_CONFIDENCE_THRESHOLD: f64 = 0.95;
pub const MULTI_ROUND_CONFIDENCE_THRESHOLD: f64 = 0.80;
pub const TWIN_VERSION_MARGIN: f64 = 0.15;
pub const MAX_PROBE_ROUNDS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictLevel {
    Verified,
    TwinMatch,
    SameFamily,
    LikelySubstituted,
    Inconsistent,
    Inconclusive,
    Unverifiable,
    Failed,
}

impl VerdictLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::TwinMatch => "twin_match",
            Self::SameFamily => "same_family",
            Self::LikelySubstituted => "likely_substituted",
            Self::Inconsistent => "inconsistent",
            Self::Inconclusive => "inconclusive",
            Self::Unverifiable => "unverifiable",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundOutcome {
    pub round: usize,
    pub analysis: Option<ProbeAnalysis>,
    pub valid_samples: usize,
    pub total_samples: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerdictResult {
    pub level: VerdictLevel,
    pub confident: bool,
    pub detected_model: Option<String>,
    pub detected_name: Option<String>,
    pub detected_family: Option<String>,
    pub confidence: Option<f64>,
    pub reason: String,
}

fn scorable_analysis(round: &RoundOutcome) -> Option<&ProbeAnalysis> {
    let analysis = round.analysis.as_ref()?;
    match analysis.decision {
        ProbeDecision::Scored | ProbeDecision::Partial if !analysis.results.is_empty() => {
            Some(analysis)
        }
        _ => None,
    }
}

fn top_probability(analysis: &ProbeAnalysis) -> Option<f64> {
    analysis
        .probability
        .or_else(|| analysis.results.first().and_then(|r| r.probability))
}

/// Returns `true` when the probe loop should stop after `rounds`.
pub fn should_stop_after_round(rounds: &[RoundOutcome]) -> bool {
    if rounds.len() >= MAX_PROBE_ROUNDS {
        return true;
    }
    if rounds.len() == 1
        && let Some(analysis) = scorable_analysis(&rounds[0])
        && top_probability(analysis).is_some_and(|p| p >= SINGLE_ROUND_CONFIDENCE_THRESHOLD)
    {
        return true;
    }
    if rounds.len() >= 2 {
        let mut model_counts: HashMap<&str, usize> = HashMap::new();
        for round in rounds {
            if let Some(analysis) = scorable_analysis(round)
                && top_probability(analysis).is_some_and(|p| p >= MULTI_ROUND_CONFIDENCE_THRESHOLD)
            {
                *model_counts
                    .entry(analysis.prediction.as_str())
                    .or_insert(0) += 1;
            }
        }
        // Stop early if 2 rounds agree >= 0.80 OR 2 rounds disagree with >= 0.80 each.
        if model_counts.values().any(|&c| c >= 2) || model_counts.len() >= 2 {
            return true;
        }
    }
    false
}

/// Computes the final verdict from the mapped claim and completed round outcomes.
pub fn verdict(claim: Option<&ClaimMapping>, rounds: &[RoundOutcome]) -> VerdictResult {
    let Some(claim) = claim else {
        return VerdictResult {
            level: VerdictLevel::Unverifiable,
            confident: false,
            detected_model: None,
            detected_name: None,
            detected_family: None,
            confidence: None,
            reason: "Claimed model is not in the reference library (closed-set scoring)."
                .to_owned(),
        };
    };

    let scorable: Vec<(&RoundOutcome, &ProbeAnalysis)> = rounds
        .iter()
        .filter_map(|r| scorable_analysis(r).map(|a| (r, a)))
        .collect();

    if scorable.is_empty() {
        let reason = rounds
            .iter()
            .find_map(|r| r.error.clone())
            .unwrap_or_else(|| {
                "All probe rounds failed or returned unscorable replies.".to_owned()
            });
        return VerdictResult {
            level: VerdictLevel::Failed,
            confident: false,
            detected_model: None,
            detected_name: None,
            detected_family: None,
            confidence: None,
            reason,
        };
    }

    // Collect rounds meeting the 0.80 threshold.
    let strong_rounds: Vec<&ProbeAnalysis> = scorable
        .iter()
        .filter_map(|(_, a)| {
            top_probability(a)
                .filter(|&p| p >= MULTI_ROUND_CONFIDENCE_THRESHOLD)
                .map(|_| *a)
        })
        .collect();

    // Check for disagreement among strong rounds.
    let mut counts: HashMap<&str, Vec<&ProbeAnalysis>> = HashMap::new();
    for a in &strong_rounds {
        counts.entry(a.prediction.as_str()).or_default().push(*a);
    }

    if counts.len() >= 2 {
        let best = strong_rounds
            .iter()
            .max_by(|a, b| {
                top_probability(a)
                    .unwrap_or(0.0)
                    .total_cmp(&top_probability(b).unwrap_or(0.0))
            })
            .copied();
        return VerdictResult {
            level: VerdictLevel::Inconsistent,
            confident: false,
            detected_model: best.map(|a| a.prediction.clone()),
            detected_name: best.map(|a| a.prediction_name.clone()),
            detected_family: best.map(|a| a.family_prediction.clone()),
            confidence: best.and_then(top_probability),
            reason:
                "Confident rounds pointed to different models (partial substitution or fallback)."
                    .to_owned(),
        };
    }

    // Determine if we have a decisive model:
    // either 1 round >= 0.95 (when single round, or if no other strong round contradicted it)
    // or >= 2 rounds >= 0.80 agreeing on the same model.
    let decisive_analysis: Option<&ProbeAnalysis> =
        if let Some((model, analyses)) = counts.iter().find(|(_, list)| list.len() >= 2) {
            let _ = model;
            analyses
                .iter()
                .max_by(|a, b| {
                    top_probability(a)
                        .unwrap_or(0.0)
                        .total_cmp(&top_probability(b).unwrap_or(0.0))
                })
                .copied()
        } else if rounds.len() == 1 {
            strong_rounds.first().copied().filter(|a| {
                top_probability(a).is_some_and(|p| p >= SINGLE_ROUND_CONFIDENCE_THRESHOLD)
            })
        } else {
            // Multiple rounds ran; check if a single round hit >= 0.95 and no other round contradicted.
            strong_rounds.iter().copied().find(|a| {
                top_probability(a).is_some_and(|p| p >= SINGLE_ROUND_CONFIDENCE_THRESHOLD)
            })
        };

    let Some(decisive) = decisive_analysis else {
        let best = scorable
            .iter()
            .map(|(_, a)| *a)
            .max_by(|a, b| {
                top_probability(a)
                    .unwrap_or(0.0)
                    .total_cmp(&top_probability(b).unwrap_or(0.0))
            })
            .unwrap();
        return VerdictResult {
            level: VerdictLevel::Inconclusive,
            confident: false,
            detected_model: Some(best.prediction.clone()),
            detected_name: Some(best.prediction_name.clone()),
            detected_family: Some(best.family_prediction.clone()),
            confidence: top_probability(best),
            reason: "Confidence threshold was not reached after 3 rounds.".to_owned(),
        };
    };

    let conf = top_probability(decisive);
    if decisive.prediction == claim.id {
        let is_twin = claim.via_alias || has_close_same_family_runner_up(decisive);
        let level = if is_twin {
            VerdictLevel::TwinMatch
        } else {
            VerdictLevel::Verified
        };
        let reason = if is_twin {
            "Detected model matches claim (alias or close same-family sibling).".to_owned()
        } else {
            "Detected model matches claimed identity.".to_owned()
        };
        return VerdictResult {
            level,
            confident: true,
            detected_model: Some(decisive.prediction.clone()),
            detected_name: Some(decisive.prediction_name.clone()),
            detected_family: Some(decisive.family_prediction.clone()),
            confidence: conf,
            reason,
        };
    }

    if decisive.family_prediction == claim.family {
        return VerdictResult {
            level: VerdictLevel::SameFamily,
            confident: true,
            detected_model: Some(decisive.prediction.clone()),
            detected_name: Some(decisive.prediction_name.clone()),
            detected_family: Some(decisive.family_prediction.clone()),
            confidence: conf,
            reason: format!(
                "Detected {} in the same family ({}) as claimed {}.",
                decisive.prediction_name, claim.family_name, claim.display_name
            ),
        };
    }

    VerdictResult {
        level: VerdictLevel::LikelySubstituted,
        confident: true,
        detected_model: Some(decisive.prediction.clone()),
        detected_name: Some(decisive.prediction_name.clone()),
        detected_family: Some(decisive.family_prediction.clone()),
        confidence: conf,
        reason: format!(
            "Detected {} ({}) instead of claimed {}.",
            decisive.prediction_name, decisive.family_prediction_name, claim.display_name
        ),
    }
}

fn has_close_same_family_runner_up(analysis: &ProbeAnalysis) -> bool {
    let (Some(first), Some(second)) = (analysis.results.first(), analysis.results.get(1)) else {
        return false;
    };
    if second.family != first.family {
        return false;
    }
    match (first.probability, second.probability) {
        (Some(p1), Some(p2)) => (p1 - p2).abs() < TWIN_VERSION_MARGIN,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::probe::reference::ProbeCandidate;

    fn claim(id: &str, family: &str, via_alias: bool) -> ClaimMapping {
        ClaimMapping {
            id: id.to_owned(),
            display_name: id.to_owned(),
            family: family.to_owned(),
            family_name: family.to_owned(),
            via_alias,
        }
    }

    fn round_with(
        round: usize,
        decision: ProbeDecision,
        top: (&str, &str, f64),
        second: Option<(&str, &str, f64)>,
    ) -> RoundOutcome {
        let mut results = vec![ProbeCandidate {
            model: top.0.to_owned(),
            display_name: top.0.to_owned(),
            family: top.1.to_owned(),
            family_name: top.1.to_owned(),
            score: 1.0,
            probability: Some(top.2),
        }];
        if let Some(s) = second {
            results.push(ProbeCandidate {
                model: s.0.to_owned(),
                display_name: s.0.to_owned(),
                family: s.1.to_owned(),
                family_name: s.1.to_owned(),
                score: 0.8,
                probability: Some(s.2),
            });
        }
        RoundOutcome {
            round,
            analysis: Some(ProbeAnalysis {
                decision,
                prediction: top.0.to_owned(),
                prediction_name: top.0.to_owned(),
                family_prediction: top.1.to_owned(),
                family_prediction_name: top.1.to_owned(),
                probability: Some(top.2),
                results,
                used_outputs: 3,
                error: None,
            }),
            valid_samples: 3,
            total_samples: 3,
            error: None,
        }
    }

    #[test]
    fn verdict_covers_all_eight_levels_and_thresholds() {
        let c = claim("gpt-4o", "gpt-4", false);

        // 1. Verified (>= 0.95 in round 1)
        let r1_verified = round_with(1, ProbeDecision::Scored, ("gpt-4o", "gpt-4", 0.95), None);
        assert!(should_stop_after_round(&[r1_verified.clone()]));
        let v = verdict(Some(&c), &[r1_verified]);
        assert_eq!(v.level, VerdictLevel::Verified);
        assert!(v.confident);

        // 2. TwinMatch (close runner-up in same family, or via_alias)
        let r1_twin = round_with(
            1,
            ProbeDecision::Scored,
            ("gpt-4o", "gpt-4", 0.85),
            Some(("gpt-4o-mini", "gpt-4", 0.75)),
        );
        let r2_twin = round_with(2, ProbeDecision::Scored, ("gpt-4o", "gpt-4", 0.82), None);
        assert!(!should_stop_after_round(&[r1_twin.clone()]));
        assert!(should_stop_after_round(&[r1_twin.clone(), r2_twin.clone()]));
        assert_eq!(
            verdict(Some(&c), &[r1_twin, r2_twin]).level,
            VerdictLevel::TwinMatch
        );
        assert_eq!(
            verdict(
                Some(&claim("gpt-4o", "gpt-4", true)),
                &[round_with(
                    1,
                    ProbeDecision::Scored,
                    ("gpt-4o", "gpt-4", 0.96),
                    None
                )]
            )
            .level,
            VerdictLevel::TwinMatch
        );

        // 3. SameFamily
        let r_fam = vec![
            round_with(
                1,
                ProbeDecision::Scored,
                ("gpt-4-turbo", "gpt-4", 0.81),
                None,
            ),
            round_with(
                2,
                ProbeDecision::Scored,
                ("gpt-4-turbo", "gpt-4", 0.80),
                None,
            ),
        ];
        assert!(should_stop_after_round(&r_fam));
        assert_eq!(verdict(Some(&c), &r_fam).level, VerdictLevel::SameFamily);

        // 4. LikelySubstituted
        let r_sub = vec![round_with(
            1,
            ProbeDecision::Scored,
            ("claude-3-5-sonnet", "claude-3.5", 0.97),
            None,
        )];
        assert_eq!(
            verdict(Some(&c), &r_sub).level,
            VerdictLevel::LikelySubstituted
        );

        // 5. Inconsistent (two strong rounds disagree)
        let r_inc = vec![
            round_with(1, ProbeDecision::Scored, ("gpt-4o", "gpt-4", 0.82), None),
            round_with(
                2,
                ProbeDecision::Scored,
                ("claude-3-5-sonnet", "claude-3.5", 0.81),
                None,
            ),
        ];
        assert!(should_stop_after_round(&r_inc));
        assert_eq!(verdict(Some(&c), &r_inc).level, VerdictLevel::Inconsistent);

        // 6. Inconclusive (3 rounds below 0.80)
        let r_low = vec![
            round_with(1, ProbeDecision::Scored, ("gpt-4o", "gpt-4", 0.79), None),
            round_with(2, ProbeDecision::Scored, ("gpt-4o", "gpt-4", 0.78), None),
            round_with(3, ProbeDecision::Scored, ("gpt-4o", "gpt-4", 0.75), None),
        ];
        assert!(should_stop_after_round(&r_low));
        let v_low = verdict(Some(&c), &r_low);
        assert_eq!(v_low.level, VerdictLevel::Inconclusive);
        assert!(!v_low.confident);

        // 7. Unverifiable (claim not in library)
        assert_eq!(verdict(None, &r_sub).level, VerdictLevel::Unverifiable);

        // 8. Failed (Unscorable / NotModel / error)
        let r_fail = vec![RoundOutcome {
            round: 1,
            analysis: Some(ProbeAnalysis {
                decision: ProbeDecision::NotModel,
                prediction: String::new(),
                prediction_name: String::new(),
                family_prediction: String::new(),
                family_prediction_name: String::new(),
                probability: None,
                results: Vec::new(),
                used_outputs: 0,
                error: Some("not model-like".to_owned()),
            }),
            valid_samples: 0,
            total_samples: 3,
            error: Some("not model-like".to_owned()),
        }];
        assert_eq!(verdict(Some(&c), &r_fail).level, VerdictLevel::Failed);
    }
}
