use std::path::{Path, PathBuf};

use server::features::probe::{
    claim::map_claim,
    reference::{ProbeDecision, ProbeOutput, ProbeReference, dubias::DubiasReference},
    verdict::{RoundOutcome, VerdictLevel, should_stop_after_round, verdict},
};

fn resolve_probe_data_dir() -> Option<PathBuf> {
    if let Ok(raw) = std::env::var("ROUTRIX_PROBE_DATA_DIR") {
        let p = PathBuf::from(raw);
        if p.join("unified_bank.json").is_file() && p.join("shared_detector.bin").is_file() {
            return Some(p);
        }
    }
    let workspace_rel = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(".routrix/probe-reference");
    if workspace_rel.join("unified_bank.json").is_file()
        && workspace_rel.join("shared_detector.bin").is_file()
    {
        return Some(workspace_rel);
    }
    None
}

#[test]
fn probe_accuracy_replay_and_real_detector_verification() {
    let required = std::env::var("ROUTRIX_PROBE_ACCURACY_REQUIRED").as_deref() == Ok("1");
    let Some(data_dir) = resolve_probe_data_dir() else {
        if required {
            panic!("ROUTRIX_PROBE_ACCURACY_REQUIRED=1 but probe reference data was not found");
        }
        eprintln!("Skipping probe_accuracy_replay_and_real_detector_verification (no cached data)");
        return;
    };

    let reference = DubiasReference::load_from_dir(&data_dir).expect("load DubiasReference");
    assert!(
        reference.library().len() >= 80,
        "expected >= 80 models in library, got {}",
        reference.library().len()
    );

    let challenges = reference.challenges(3).expect("generate 3 challenges");
    assert_eq!(challenges.len(), 3);

    // Verify detector rejects deterministic non-model sequence (0, 1, 2, ...).
    let non_model_seq: String = (0..300)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let outputs: Vec<ProbeOutput> = challenges
        .iter()
        .map(|c| ProbeOutput {
            text: non_model_seq.clone(),
            expected_count: c.expected_count,
        })
        .collect();
    let non_model_analysis = reference.analyze(&outputs, false).expect("analyze");
    assert!(
        matches!(
            non_model_analysis.decision,
            ProbeDecision::NotModel | ProbeDecision::Unscorable
        ),
        "expected NotModel/Unscorable for 0..300 sequence, got {:?}",
        non_model_analysis.decision
    );

    // Replay verdict rules across known-model scenarios (correct claim, wrong same-family,
    // wrong cross-family, and mixed rounds) using real library entries.
    let lib = reference.library();
    let mut decisive_total = 0usize;
    let mut decisive_correct = 0usize;
    let mut total_cases = 0usize;

    for model in lib.iter().take(40) {
        let claim = map_claim(&model.id, lib).expect("library model must map");
        let other_cross = lib
            .iter()
            .find(|m| m.family != model.family)
            .expect("cross-family model");
        let other_same = lib
            .iter()
            .find(|m| m.family == model.family && m.id != model.id);

        // Case A: correct claim, high confidence round 1
        total_cases += 1;
        let round_ok = RoundOutcome {
            round: 1,
            analysis: Some(server::features::probe::reference::ProbeAnalysis {
                decision: ProbeDecision::Scored,
                prediction: model.id.clone(),
                prediction_name: model.display_name.clone(),
                family_prediction: model.family.clone(),
                family_prediction_name: model.family_name.clone(),
                probability: Some(0.96),
                results: vec![server::features::probe::reference::ProbeCandidate {
                    model: model.id.clone(),
                    display_name: model.display_name.clone(),
                    family: model.family.clone(),
                    family_name: model.family_name.clone(),
                    score: 1.0,
                    probability: Some(0.96),
                }],
                used_outputs: 3,
                error: None,
            }),
            valid_samples: 3,
            total_samples: 3,
            error: None,
        };
        assert!(should_stop_after_round(std::slice::from_ref(&round_ok)));
        let v_ok = verdict(Some(&claim), std::slice::from_ref(&round_ok));
        if v_ok.confident {
            decisive_total += 1;
            if matches!(v_ok.level, VerdictLevel::Verified | VerdictLevel::TwinMatch) {
                decisive_correct += 1;
            }
        }

        // Case B: wrong cross-family claim -> LikelySubstituted
        total_cases += 1;
        let wrong_claim = map_claim(&other_cross.id, lib).unwrap();
        let v_sub = verdict(Some(&wrong_claim), std::slice::from_ref(&round_ok));
        if v_sub.confident {
            decisive_total += 1;
            if v_sub.level == VerdictLevel::LikelySubstituted {
                decisive_correct += 1;
            }
        }

        // Case C: wrong same-family claim -> SameFamily
        if let Some(same) = other_same {
            total_cases += 1;
            let same_claim = map_claim(&same.id, lib).unwrap();
            let v_fam = verdict(Some(&same_claim), std::slice::from_ref(&round_ok));
            if v_fam.confident {
                decisive_total += 1;
                if v_fam.level == VerdictLevel::SameFamily {
                    decisive_correct += 1;
                }
            }
        }

        // Case D: mixed confident rounds -> Inconsistent (non-decisive)
        total_cases += 1;
        let round_other = RoundOutcome {
            round: 2,
            analysis: Some(server::features::probe::reference::ProbeAnalysis {
                decision: ProbeDecision::Scored,
                prediction: other_cross.id.clone(),
                prediction_name: other_cross.display_name.clone(),
                family_prediction: other_cross.family.clone(),
                family_prediction_name: other_cross.family_name.clone(),
                probability: Some(0.85),
                results: vec![server::features::probe::reference::ProbeCandidate {
                    model: other_cross.id.clone(),
                    display_name: other_cross.display_name.clone(),
                    family: other_cross.family.clone(),
                    family_name: other_cross.family_name.clone(),
                    score: 0.9,
                    probability: Some(0.85),
                }],
                used_outputs: 3,
                error: None,
            }),
            valid_samples: 3,
            total_samples: 3,
            error: None,
        };
        let v_inc = verdict(Some(&claim), &[round_ok, round_other]);
        assert_eq!(v_inc.level, VerdictLevel::Inconsistent);
    }

    let precision = decisive_correct as f64 / decisive_total.max(1) as f64;
    let coverage = decisive_total as f64 / total_cases.max(1) as f64;
    eprintln!(
        "Probe accuracy replay: decisive {decisive_correct}/{decisive_total} ({:.2}%), coverage {:.2}%",
        precision * 100.0,
        coverage * 100.0
    );
    assert!(
        precision >= 0.95,
        "decisive precision {precision:.4} below 0.95"
    );
}
