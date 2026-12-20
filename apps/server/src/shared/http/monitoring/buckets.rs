use std::collections::{BTreeMap, VecDeque};

use serde::Serialize;

use super::MAX_BUCKETS;

pub(super) const MAX_MODEL_SERIES: usize = 6;
pub(super) const OTHER_MODEL_KEY: &str = "other";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModelConcurrencySeries {
    pub model: String,
    pub counts: Vec<u32>,
}

/// Peak concurrent tracked response streams in each five-second bucket,
/// tracked globally and broken down per allowlisted model.
#[derive(Default)]
pub(super) struct ConcurrencyWindow {
    peaks: VecDeque<u32>,
    latest: Option<u64>,
    active_streams: u32,
    models: BTreeMap<String, ModelWindow>,
}

#[derive(Default)]
struct ModelWindow {
    peaks: VecDeque<u32>,
    active: u32,
}

impl ConcurrencyWindow {
    pub(super) fn start(&mut self, bucket: u64, model_key: &str) {
        self.advance(bucket);
        self.active_streams += 1;
        if let Some(peak) = self.peaks.back_mut() {
            *peak = (*peak).max(self.active_streams);
        }
        let key = self.resolve_bucket_key(model_key);
        let series = self.models.entry(key).or_insert_with(|| ModelWindow {
            peaks: VecDeque::from(vec![0; self.peaks.len()]),
            active: 0,
        });
        series.active += 1;
        if let Some(peak) = series.peaks.back_mut() {
            *peak = (*peak).max(series.active);
        }
    }

    pub(super) fn finish(&mut self, bucket: u64, model_key: &str) {
        self.advance(bucket);
        self.active_streams = self.active_streams.saturating_sub(1);
        let target_key = if self.models.contains_key(model_key) {
            model_key
        } else {
            OTHER_MODEL_KEY
        };
        if let Some(series) = self.models.get_mut(target_key) {
            series.active = series.active.saturating_sub(1);
        }
    }

    pub(super) fn snapshot(&mut self, bucket: u64) -> (Vec<u32>, Vec<ModelConcurrencySeries>) {
        self.advance(bucket);
        let total = self.peaks.iter().copied().collect();
        let per_model = self
            .models
            .iter()
            .filter(|(_, w)| w.active > 0 || w.peaks.iter().any(|&v| v > 0))
            .map(|(model, w)| ModelConcurrencySeries {
                model: model.clone(),
                counts: w.peaks.iter().copied().collect(),
            })
            .collect();
        (total, per_model)
    }

    fn resolve_bucket_key(&self, model_key: &str) -> String {
        if self.models.contains_key(model_key) || self.models.len() < MAX_MODEL_SERIES {
            model_key.to_owned()
        } else {
            OTHER_MODEL_KEY.to_owned()
        }
    }

    fn advance(&mut self, bucket: u64) {
        let steps = self.latest.map_or(MAX_BUCKETS as u64, |latest| {
            bucket.saturating_sub(latest).min(MAX_BUCKETS as u64)
        }) as usize;
        if steps == 0 {
            return;
        }
        Self::push_steps(&mut self.peaks, self.active_streams, steps);
        for series in self.models.values_mut() {
            Self::push_steps(&mut series.peaks, series.active, steps);
        }
        self.models
            .retain(|_, w| w.active > 0 || w.peaks.iter().any(|&v| v > 0));
        self.latest = Some(bucket);
    }

    fn push_steps(deque: &mut VecDeque<u32>, fill: u32, steps: usize) {
        deque.drain(..(deque.len() + steps).saturating_sub(MAX_BUCKETS));
        deque.extend(std::iter::repeat_n(fill, steps));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_track_overlap_idle_gaps_and_window_expiry() {
        let mut window = ConcurrencyWindow::default();
        window.start(4, "gpt-4o");
        window.start(4, "claude-3-5-sonnet");
        window.finish(4, "gpt-4o");
        window.finish(6, "claude-3-5-sonnet");
        let (snapshots, per_model) = window.snapshot(8);
        assert_eq!(snapshots.len(), MAX_BUCKETS);
        assert_eq!(&snapshots[MAX_BUCKETS - 5..], &[2, 1, 1, 0, 0]);
        assert_eq!(per_model.len(), 2);
        let gpt = per_model.iter().find(|s| s.model == "gpt-4o").unwrap();
        assert_eq!(&gpt.counts[MAX_BUCKETS - 5..], &[1, 0, 0, 0, 0]);
        assert_eq!(
            window.snapshot(7).0,
            snapshots,
            "clock rollback must not duplicate a bucket"
        );
        let (expired, expired_models) = window.snapshot(8 + MAX_BUCKETS as u64);
        assert_eq!(expired, vec![0; MAX_BUCKETS]);
        assert!(expired_models.is_empty());
    }
}
