use tokio::sync::watch;

use crate::shared::{
    db_core::{Database, DbError},
    http::ProductionState,
    outbound::OutboundClient,
};

use super::{
    claim::ClaimMapping,
    reference::{ProbeChallenge, ProbeOutput, ProbeReference},
    send::{
        ProbeTarget, Protocol, SampleDetailUpdate, SampleOutcome, SampleProgress, SampleState,
        send_probe_sample,
    },
    temp_key::TempProbeKey,
    verdict::{MAX_PROBE_ROUNDS, RoundOutcome, VerdictResult, should_stop_after_round, verdict},
};

pub const CHALLENGES_PER_ROUND: usize = 3;

#[derive(Debug, Clone)]
pub enum ProbeRunEvent {
    RoundStarted {
        round: usize,
        samples: Vec<SampleProgress>,
        prompts: Vec<String>,
    },
    SampleUpdated {
        round: usize,
        sample: SampleProgress,
        detail: SampleDetailUpdate,
    },
    RoundCompleted {
        round: usize,
        outcome: RoundOutcome,
    },
}

#[derive(Debug)]
pub struct ProbeRunResult {
    pub rounds: Vec<RoundOutcome>,
    pub verdict: VerdictResult,
    pub cancelled: bool,
    pub temp_key_name: Option<String>,
}

/// Executes a full probe run (up to 3 rounds of 3 challenges each), managing temporary
/// gateway keys for `Provider` / `Model` targets and ensuring cleanup on all exit paths.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_probe_run(
    state: &ProductionState,
    db: &Database,
    outbound: &OutboundClient,
    reference: &dyn ProbeReference,
    target: &ProbeTarget,
    protocol: Protocol,
    claim: Option<&ClaimMapping>,
    now_secs: u64,
    mut cancel_rx: watch::Receiver<bool>,
    on_event: &(dyn Fn(ProbeRunEvent) + Send + Sync),
) -> Result<ProbeRunResult, DbError> {
    let temp_key = if let Some(gateway_model) = target.gateway_model_name() {
        let (_, keys) = state.persistence().map_err(|_| DbError::InvalidInput)?;
        Some(TempProbeKey::create(db, keys.as_ref(), &gateway_model, now_secs).await?)
    } else {
        None
    };

    let temp_key_name = temp_key.as_ref().map(|k| k.name().to_owned());
    let gateway_key_str = temp_key.as_ref().map(|k| k.plaintext_key().to_owned());

    let run_res = run_rounds_loop(
        state,
        outbound,
        reference,
        target,
        protocol,
        claim,
        gateway_key_str.as_deref(),
        &mut cancel_rx,
        on_event,
    )
    .await;

    // Always clean up the temporary key regardless of success, error, or cancellation.
    if let Some(key) = temp_key {
        let _ = key.cleanup().await;
    }

    let (rounds, cancelled) = run_res;
    let final_verdict = verdict(claim, &rounds);
    Ok(ProbeRunResult {
        rounds,
        verdict: final_verdict,
        cancelled,
        temp_key_name,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_rounds_loop(
    state: &ProductionState,
    outbound: &OutboundClient,
    reference: &dyn ProbeReference,
    target: &ProbeTarget,
    protocol: Protocol,
    _claim: Option<&ClaimMapping>,
    gateway_key: Option<&str>,
    cancel_rx: &mut watch::Receiver<bool>,
    on_event: &(dyn Fn(ProbeRunEvent) + Send + Sync),
) -> (Vec<RoundOutcome>, bool) {
    let mut rounds = Vec::with_capacity(MAX_PROBE_ROUNDS);

    for round_idx in 1..=MAX_PROBE_ROUNDS {
        if *cancel_rx.borrow() {
            return (rounds, true);
        }

        let challenges: Vec<ProbeChallenge> = match reference.challenges(CHALLENGES_PER_ROUND) {
            Ok(c) => c,
            Err(err) => {
                rounds.push(RoundOutcome {
                    round: round_idx,
                    analysis: None,
                    valid_samples: 0,
                    total_samples: CHALLENGES_PER_ROUND,
                    error: Some(err.to_string()),
                });
                break;
            }
        };

        let initial_samples: Vec<SampleProgress> = challenges
            .iter()
            .enumerate()
            .map(|(index, c)| SampleProgress {
                index,
                state: SampleState::Queued,
                parsed_count: 0,
                expected_count: c.expected_count,
                error: None,
            })
            .collect();
        let prompts: Vec<String> = challenges.iter().map(|c| c.prompt.clone()).collect();
        on_event(ProbeRunEvent::RoundStarted {
            round: round_idx,
            samples: initial_samples,
            prompts,
        });

        let sample_futures = challenges.iter().enumerate().map(|(idx, challenge)| {
            send_probe_sample(
                state,
                outbound,
                target,
                protocol,
                gateway_key,
                idx,
                challenge,
                move |sample: SampleProgress, detail: SampleDetailUpdate| {
                    on_event(ProbeRunEvent::SampleUpdated {
                        round: round_idx,
                        sample,
                        detail,
                    });
                },
            )
        });

        let outcomes: Vec<SampleOutcome> = tokio::select! {
            _ = cancel_rx.changed(), if !*cancel_rx.borrow() => {
                return (rounds, true);
            }
            res = futures_util_join_all(sample_futures) => res,
        };

        let valid_samples = outcomes
            .iter()
            .filter(|o| o.state == SampleState::Complete && !o.text.trim().is_empty())
            .count();

        let outputs: Vec<ProbeOutput> = outcomes
            .iter()
            .map(|o| ProbeOutput {
                text: if o.state == SampleState::Complete {
                    o.text.clone()
                } else {
                    String::new()
                },
                expected_count: o.expected_count,
            })
            .collect();

        let round_outcome = if valid_samples == 0 {
            let err = outcomes
                .iter()
                .find_map(|o| o.error.clone())
                .unwrap_or_else(|| "All samples in this round failed.".to_owned());
            RoundOutcome {
                round: round_idx,
                analysis: None,
                valid_samples: 0,
                total_samples: outcomes.len(),
                error: Some(err),
            }
        } else {
            match reference.analyze(&outputs, false) {
                Ok(analysis) => {
                    let err = analysis.error.clone();
                    RoundOutcome {
                        round: round_idx,
                        analysis: Some(analysis),
                        valid_samples,
                        total_samples: outcomes.len(),
                        error: err,
                    }
                }
                Err(err) => RoundOutcome {
                    round: round_idx,
                    analysis: None,
                    valid_samples,
                    total_samples: outcomes.len(),
                    error: Some(err.to_string()),
                },
            }
        };

        on_event(ProbeRunEvent::RoundCompleted {
            round: round_idx,
            outcome: round_outcome.clone(),
        });
        rounds.push(round_outcome);

        if should_stop_after_round(&rounds) {
            break;
        }
    }

    (rounds, false)
}

async fn futures_util_join_all<I, F, T>(iter: I) -> Vec<T>
where
    I: IntoIterator<Item = F>,
    F: std::future::Future<Output = T>,
{
    let mut futs: Vec<F> = iter.into_iter().collect();
    // CHALLENGES_PER_ROUND is 3; poll all 3 concurrently via tokio::join! or JoinSet.
    if futs.len() == 3 {
        let f2 = futs.pop().unwrap();
        let f1 = futs.pop().unwrap();
        let f0 = futs.pop().unwrap();
        let (r0, r1, r2) = tokio::join!(f0, f1, f2);
        return vec![r0, r1, r2];
    }
    let mut out = Vec::with_capacity(futs.len());
    for f in futs {
        out.push(f.await);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        net::{IpAddr, Ipv4Addr},
        path::PathBuf,
        sync::{Arc, Mutex},
    };

    use serde_json::json;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use crate::shared::{
        console_log::console_log,
        db_core::{Database, ProviderConnectionInput},
        http::{Clock, ManualClock, SystemClock, production_state_with_outbound},
        keys::InMemoryKeyProvider,
        outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver},
    };

    use super::*;
    use crate::features::probe::{
        reference::{LibraryModel, ProbeAnalysis, ProbeCandidate, ProbeDecision, ReferenceError},
        send::{SendError, fetch_custom_models},
    };

    struct FakeReference {
        library: Vec<LibraryModel>,
    }

    impl ProbeReference for FakeReference {
        fn version(&self) -> &str {
            "fake-ref-v1"
        }

        fn library(&self) -> &[LibraryModel] {
            &self.library
        }

        fn challenges(&self, n: usize) -> Result<Vec<ProbeChallenge>, ReferenceError> {
            Ok((0..n)
                .map(|i| ProbeChallenge {
                    id: format!("c-{i}"),
                    expected_count: 5,
                    prompt: "Give me 5 random numbers".to_owned(),
                })
                .collect())
        }

        fn analyze(
            &self,
            outputs: &[ProbeOutput],
            _strict: bool,
        ) -> Result<ProbeAnalysis, ReferenceError> {
            let valid = outputs.iter().filter(|o| !o.text.trim().is_empty()).count();
            Ok(ProbeAnalysis {
                decision: ProbeDecision::Scored,
                prediction: "gpt-4o".to_owned(),
                prediction_name: "GPT-4o".to_owned(),
                family_prediction: "gpt-4".to_owned(),
                family_prediction_name: "GPT-4".to_owned(),
                probability: Some(0.97),
                results: vec![ProbeCandidate {
                    model: "gpt-4o".to_owned(),
                    display_name: "GPT-4o".to_owned(),
                    family: "gpt-4".to_owned(),
                    family_name: "GPT-4".to_owned(),
                    score: 1.0,
                    probability: Some(0.97),
                }],
                used_outputs: valid,
                error: None,
            })
        }
    }

    fn http_resp(status: &str, ct: &str, body: &[u8]) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let mut out = head.into_bytes();
        out.extend_from_slice(body);
        out
    }

    async fn spawn_upstream_mock() -> (u16, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(Mutex::new(Vec::new()));
        let hits_clone = Arc::clone(&hits);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let hits_inner = Arc::clone(&hits_clone);
                tokio::spawn(async move {
                    let mut buf = [0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    hits_inner.lock().unwrap().push(req.clone());

                    let resp = if req.starts_with("GET ") && req.contains("/models") {
                        let body = serde_json::to_vec(&json!({
                            "data": [{"id": "gpt-4o", "owned_by": "openai"}]
                        }))
                        .unwrap();
                        http_resp("200 OK", "application/json", &body)
                    } else if req.contains("/messages") {
                        let sse = "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"1 2 3 4 5\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n";
                        http_resp("200 OK", "text/event-stream", sse.as_bytes())
                    } else if req.contains("/responses") {
                        let sse = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"1 2 3 4 5\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n";
                        http_resp("200 OK", "text/event-stream", sse.as_bytes())
                    } else {
                        let sse = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"1 2 3 4 5\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                        http_resp("200 OK", "text/event-stream", sse.as_bytes())
                    };
                    let _ = socket.write_all(&resp).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (port, hits, handle)
    }

    async fn setup_test_state(
        port: u16,
    ) -> (ProductionState, Database, Arc<OutboundClient>, PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-probe-run-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        let kp = Arc::new(InMemoryKeyProvider::single(1, [3u8; 32]).unwrap());
        let db = Database::open(&dir).await.unwrap();
        db.migrate(kp.as_ref()).await.unwrap();

        let provider_base = format!("http://upstream.example:{port}/v1");
        db.upsert_provider_connection(
            kp.as_ref(),
            &ProviderConnectionInput {
                id: "prov-1".to_owned(),
                provider: "openai-compatible-chat-prov1".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Test Provider".to_owned(),
                email: None,
                priority: 1,
                is_active: true,
                data: json!({
                    "apiKey": "sk-provider-secret",
                    "baseUrl": provider_base,
                    "prefix": "testprov",
                    "models": ["gpt-4o"]
                }),
                created_at: "2026-12-31T00:00:00Z".to_owned(),
                updated_at: "2026-12-31T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        db.set_alias("my-alias", "testprov/gpt-4o").await.unwrap();

        let resolver = Arc::new(StaticDnsResolver::new(vec![(
            "upstream.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![port],
        ));

        let state = production_state_with_outbound(
            None,
            Some(Arc::new(db.clone())),
            Some(kp),
            Arc::clone(&outbound),
            Arc::new(SystemClock),
        );

        (state, db, outbound, dir)
    }

    /// Sends all five numbers plus half a frame, then leaves the socket open.
    async fn spawn_stalled_upstream() -> (u16, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 8192];
                    let _ = socket.read(&mut buf).await;
                    let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"1, 2, 3, 4, 5, \"}}]}\n\ndata: {\"cho";
                    let _ = socket.write_all(resp.as_bytes()).await;
                    std::future::pending::<()>().await;
                });
            }
        });
        (port, handle)
    }

    #[tokio::test]
    async fn sample_completes_once_it_has_enough_numbers() {
        let (port, server) = spawn_stalled_upstream().await;
        let (state, db, outbound, dir) = setup_test_state(port).await;
        let reference = FakeReference { library: vec![] };
        let targets = [
            ProbeTarget::Provider {
                provider_id: "prov-1".to_owned(),
                prefix: "testprov".to_owned(),
                model: "gpt-4o".to_owned(),
            },
            ProbeTarget::Custom {
                base_url: format!("http://upstream.example:{port}/v1"),
                api_key: "sk-custom-stalled".to_owned(),
                model: "gpt-4o".to_owned(),
            },
        ];

        let clock = ManualClock::new(1_798_675_200);
        for target in &targets {
            let (_tx, rx) = watch::channel(false);
            let run = execute_probe_run(
                &state,
                &db,
                &outbound,
                &reference,
                target,
                Protocol::ChatCompletions,
                None,
                clock.now(),
                rx,
                &|_| {},
            );
            let res = tokio::time::timeout(std::time::Duration::from_secs(10), run)
                .await
                .unwrap_or_else(|_| panic!("stream left open blocked the run: {target:?}"))
                .unwrap();
            let analysis = res.rounds[0].analysis.as_ref().unwrap();
            assert_eq!(analysis.used_outputs, 3, "{target:?}");
        }

        server.abort();
        let _ = fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn fetch_custom_models_and_three_paths_by_three_protocols() {
        let (port, _hits, server) = spawn_upstream_mock().await;
        let (state, db, outbound, dir) = setup_test_state(port).await;
        let custom_secret = "sk-custom-probe-secret-never-logged";
        let base_url = format!("http://upstream.example:{port}/v1");

        // 1. Fetch custom models
        let models = fetch_custom_models(&outbound, &base_url, custom_secret)
            .await
            .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gpt-4o");

        // SSRF check on loopback literal
        let ssrf_err = fetch_custom_models(&outbound, "http://127.0.0.1:8080/v1", custom_secret)
            .await
            .unwrap_err();
        assert!(matches!(ssrf_err, SendError::SsrfBlocked));

        let reference = FakeReference {
            library: vec![LibraryModel {
                id: "gpt-4o".to_owned(),
                display_name: "GPT-4o".to_owned(),
                family: "gpt-4".to_owned(),
                family_name: "GPT-4".to_owned(),
            }],
        };
        let claim = ClaimMapping {
            id: "gpt-4o".to_owned(),
            display_name: "GPT-4o".to_owned(),
            family: "gpt-4".to_owned(),
            family_name: "GPT-4".to_owned(),
            via_alias: false,
        };

        let targets = vec![
            ProbeTarget::Provider {
                provider_id: "prov-1".to_owned(),
                prefix: "testprov".to_owned(),
                model: "gpt-4o".to_owned(),
            },
            ProbeTarget::Model {
                model: "my-alias".to_owned(),
            },
            ProbeTarget::Custom {
                base_url,
                api_key: custom_secret.to_owned(),
                model: "gpt-4o".to_owned(),
            },
        ];

        let protocols = [
            Protocol::ChatCompletions,
            Protocol::Responses,
            Protocol::Messages,
        ];

        let clock = ManualClock::new(1_798_675_200);
        for target in &targets {
            for protocol in protocols {
                let (_tx, rx) = watch::channel(false);
                let res = execute_probe_run(
                    &state,
                    &db,
                    &outbound,
                    &reference,
                    target,
                    protocol,
                    Some(&claim),
                    clock.now(),
                    rx,
                    &|event| match event {
                        ProbeRunEvent::RoundStarted { prompts, .. } => {
                            for p in prompts {
                                assert!(!p.contains(custom_secret));
                            }
                        }
                        ProbeRunEvent::SampleUpdated { detail, .. } => {
                            assert!(!detail.text.contains(custom_secret));
                            assert!(!detail.text.contains("Bearer "));
                        }
                        ProbeRunEvent::RoundCompleted { .. } => {}
                    },
                )
                .await
                .unwrap();
                assert!(!res.cancelled);
                assert_eq!(res.rounds.len(), 1);
                assert_eq!(
                    res.verdict.level,
                    crate::features::probe::verdict::VerdictLevel::Verified,
                    "failed for {:?} / {:?}",
                    target,
                    protocol
                );
            }
        }

        // Verify no temp keys remain and custom_secret never appears in DB or console logs.
        assert!(db.list_probe_api_keys().await.unwrap().is_empty());
        let sqlite_bytes = fs::read(dir.join("db").join("data.sqlite")).unwrap();
        let sqlite_lossy = String::from_utf8_lossy(&sqlite_bytes);
        assert!(!sqlite_lossy.contains(custom_secret));
        let logs = console_log().snapshot();
        for entry in logs {
            assert!(!entry.message.contains(custom_secret));
        }

        server.abort();
        let _ = fs::remove_dir_all(&dir);
    }
}
