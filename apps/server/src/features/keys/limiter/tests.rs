use super::*;
use std::{
    sync::{Arc, Barrier, mpsc},
    thread,
    time::Duration,
};

fn policy(rpm: Option<u64>, concurrent: Option<u64>) -> Policy {
    Policy { rpm, concurrent }
}

async fn admit(
    limiter: &dyn Limiter,
    key: &str,
    policy: Policy,
    seconds: u64,
) -> Result<Permit, AdmissionError> {
    limiter
        .admit(key, policy, Duration::from_secs(seconds))
        .await
}

#[tokio::test]
async fn rolling_boundary_isolation_and_denied_do_not_count() {
    let limiter = MemoryLimiter::default();
    let p = policy(Some(2), Some(1));
    let mut first = admit(&limiter, "a", p, 100).await.unwrap();
    assert!(matches!(
        admit(&limiter, "a", p, 101).await,
        Err(AdmissionError::Concurrent)
    ));
    admit(&limiter, "b", p, 101)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
    first.release().await.unwrap();
    admit(&limiter, "a", p, 102)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
    assert!(matches!(
        admit(&limiter, "a", p, 159).await,
        Err(AdmissionError::Rpm { .. })
    ));
    admit(&limiter, "a", p, 160)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
}

#[tokio::test]
async fn updates_unlimited_and_idempotent_release_preserve_state() {
    let limiter = MemoryLimiter::default();
    let mut first = admit(&limiter, "a", policy(None, None), 1).await.unwrap();
    let second = admit(&limiter, "a", policy(None, None), 1).await.unwrap();
    assert!(matches!(
        admit(&limiter, "a", policy(None, Some(1)), 2).await,
        Err(AdmissionError::Concurrent)
    ));
    first.release().await.unwrap();
    first.release().await.unwrap();
    assert!(matches!(
        admit(&limiter, "a", policy(None, Some(1)), 2).await,
        Err(AdmissionError::Concurrent)
    ));
    drop(second);
    assert!(matches!(
        admit(&limiter, "a", policy(Some(2), None), 2).await,
        Err(AdmissionError::Rpm { .. })
    ));
    admit(&limiter, "a", policy(None, Some(1)), 2)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_admission_is_atomic() {
    let limiter: Arc<dyn Limiter> = Arc::new(MemoryLimiter::default());
    let barrier = Arc::new(tokio::sync::Barrier::new(32));
    let mut tasks = Vec::new();
    for _ in 0..32 {
        let limiter = limiter.clone();
        let barrier = barrier.clone();
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            admit(&*limiter, "a", policy(Some(7), None), 1).await
        }));
    }
    let mut count = 0;
    for task in tasks {
        if task.await.unwrap().is_ok() {
            count += 1;
        }
    }
    assert_eq!(count, 7);
}

#[tokio::test]
async fn reduced_rpm_waits_for_the_first_event_below_the_limit() {
    let limiter = MemoryLimiter::default();
    for second in [0, 10, 20, 30, 40] {
        admit(&limiter, "a", policy(None, None), second)
            .await
            .unwrap()
            .release()
            .await
            .unwrap();
    }
    assert!(matches!(
        admit(&limiter, "a", policy(Some(2), None), 50).await,
        Err(AdmissionError::Rpm { retry_after }) if retry_after == Duration::from_secs(40)
    ));
    assert!(
        admit(&limiter, "a", policy(Some(2), None), 90)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn reduced_rpm_handles_simultaneous_expirations() {
    let limiter = MemoryLimiter::default();
    for second in [0, 10, 10, 10, 40] {
        drop(
            admit(&limiter, "a", policy(None, None), second)
                .await
                .unwrap(),
        );
    }
    assert!(matches!(
        admit(&limiter, "a", policy(Some(2), None), 50).await,
        Err(AdmissionError::Rpm { retry_after }) if retry_after == Duration::from_secs(20)
    ));
    assert!(
        admit(&limiter, "a", policy(Some(2), None), 70)
            .await
            .is_ok()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_concurrent_admission_allows_only_one_slot() {
    let limiter: Arc<dyn Limiter> = Arc::new(MemoryLimiter::default());
    let barrier = Arc::new(tokio::sync::Barrier::new(32));
    let mut tasks = Vec::new();
    for _ in 0..32 {
        let limiter = limiter.clone();
        let barrier = barrier.clone();
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            admit(&*limiter, "a", policy(None, Some(1)), 1).await
        }));
    }
    let mut permits = Vec::new();
    for task in tasks {
        if let Ok(permit) = task.await.unwrap() {
            permits.push(permit);
        }
    }
    assert_eq!(permits.len(), 1);
}

#[tokio::test]
async fn expired_history_is_reclaimed_from_ordered_front() {
    let limiter = MemoryLimiter::default();
    for _ in 0..1024 {
        admit(&limiter, "a", policy(None, None), 0)
            .await
            .unwrap()
            .release()
            .await
            .unwrap();
    }
    admit(&limiter, "a", policy(None, None), 59)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
    assert!(limiter.history_capacity("a") >= 1025);
    assert!(
        matches!(admit(&limiter, "a", policy(Some(1), None), 60).await, Err(AdmissionError::Rpm { retry_after }) if retry_after == Duration::from_secs(59))
    );
    assert!(limiter.history_capacity("a") < 1025);
    admit(&limiter, "a", policy(Some(1), None), 119)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drop_does_not_block_on_limiter_mutex_and_restores_once_after_contention() {
    let limiter = Arc::new(MemoryLimiter::default());
    let permit = admit(&*limiter, "a", policy(None, Some(1)), 1)
        .await
        .unwrap();
    let entered = Arc::new(Barrier::new(2));
    let leave = Arc::new(Barrier::new(2));
    let held = limiter.clone();
    let held_entered = entered.clone();
    let held_leave = leave.clone();
    let holder = thread::spawn(move || held.hold_lock(&held_entered, &held_leave));
    entered.wait();

    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        drop(permit);
        sender.send(()).unwrap();
    });
    receiver.recv_timeout(Duration::from_millis(100)).unwrap();
    leave.wait();
    holder.join().unwrap();
    admit(&*limiter, "a", policy(None, Some(1)), 1)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
    assert!(
        admit(&*limiter, "a", policy(None, Some(1)), 1)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn eviction_keeps_recent_and_active_entries() {
    let limiter = MemoryLimiter::default();
    admit(&limiter, "stale", policy(None, None), 0)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
    let active = admit(&limiter, "active", policy(None, None), 1)
        .await
        .unwrap();
    admit(&limiter, "recent", policy(None, None), 59)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
    limiter.evict_idle(Duration::from_secs(61)).unwrap();
    assert_eq!(limiter.entry_count(), 2);
    assert!(matches!(
        admit(&limiter, "active", policy(None, Some(1)), 61).await,
        Err(AdmissionError::Concurrent)
    ));
    assert!(matches!(
        admit(&limiter, "recent", policy(Some(1), None), 61).await,
        Err(AdmissionError::Rpm { .. })
    ));
    drop(active);
    limiter.evict_idle(Duration::from_secs(120)).unwrap();
    assert_eq!(limiter.entry_count(), 0);
}
