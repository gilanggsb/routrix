use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use super::super::monitoring_metadata::safe_model_display_name;
use super::{MAX_ACTIVE_REQUESTS, MAX_BUCKETS};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BucketHistory {
    pub(super) first_epoch: u64,
    pub(super) peaks: Vec<u32>,
    pub(super) models: Vec<ModelConcurrencySeries>,
    pub(super) gaps: Vec<bool>,
}

impl BucketHistory {
    pub(super) fn observations(&self) -> impl Iterator<Item = (u64, u32, bool)> + '_ {
        self.peaks
            .iter()
            .zip(&self.gaps)
            .enumerate()
            .filter_map(|(index, (&peak, &gap))| {
                (peak != 0 || gap).then_some((self.first_epoch + index as u64, peak, gap))
            })
    }

    pub(super) fn model_observations(&self, model: &str) -> impl Iterator<Item = (u64, u32)> + '_ {
        self.models
            .iter()
            .find(|series| series.model == model)
            .into_iter()
            .flat_map(|series| series.counts.iter().enumerate())
            .filter_map(|(index, &peak)| {
                (peak != 0).then_some((self.first_epoch + index as u64, peak))
            })
    }

    pub(super) fn valid(&self, current_epoch: u64) -> bool {
        let len = self.peaks.len();
        let valid_count = |count: &u32| *count <= MAX_ACTIVE_REQUESTS as u32;
        len <= MAX_BUCKETS
            && self.first_epoch <= current_epoch
            && (len == 0 || self.first_epoch.checked_add(len as u64 - 1) == Some(current_epoch))
            && self.gaps.len() == len
            && self.peaks.iter().all(valid_count)
            && self.models.len() <= MAX_MODEL_SERIES + 1
            && self
                .models
                .iter()
                .filter(|s| s.model != OTHER_MODEL_KEY)
                .count()
                <= MAX_MODEL_SERIES
            && self.models.windows(2).all(|w| w[0].model < w[1].model)
            && self.models.iter().all(|s| {
                (s.model == OTHER_MODEL_KEY || is_safe_model_key(&s.model))
                    && s.counts.len() == len
                    && s.counts
                        .iter()
                        .zip(&self.peaks)
                        .all(|(model, total)| model <= total)
            })
            && self
                .peaks
                .iter()
                .zip(&self.gaps)
                .all(|(&peak, &gap)| !gap || peak == 0)
    }

    pub(super) fn trim_bytes(&mut self, excess: &mut usize) {
        let len = self.peaks.len();
        let mut removed = 0;
        while *excess > 0 && removed < len {
            let comma = usize::from(removed + 1 < len);
            let before = self.first_epoch + removed as u64;
            let after = self.first_epoch + (removed + 1).min(len - 1) as u64;
            let epoch_growth =
                after.checked_ilog10().unwrap_or(0) - before.checked_ilog10().unwrap_or(0);
            let mut bytes = count_bytes(self.peaks[removed]) + comma;
            bytes += if self.gaps[removed] { 4 } else { 5 } + comma;
            for series in &self.models {
                bytes += count_bytes(series.counts[removed]) + comma;
            }
            *excess = excess.saturating_sub(bytes - epoch_growth as usize);
            removed += 1;
        }
        self.first_epoch += removed.min(len.saturating_sub(1)) as u64;
        self.peaks.drain(..removed);
        self.gaps.drain(..removed);
        for series in &mut self.models {
            series.counts.drain(..removed);
        }
    }
}

fn is_safe_model_key(model: &str) -> bool {
    safe_model_display_name(model).as_deref() == Some(model)
}

fn count_bytes(value: u32) -> usize {
    value.checked_ilog10().unwrap_or(0) as usize + 1
}

pub(super) const MAX_MODEL_SERIES: usize = 6;
pub(super) const OTHER_MODEL_KEY: &str = "other";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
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
    gaps: VecDeque<bool>,
    active_streams: u32,
    models: BTreeMap<String, ModelWindow>,
}

#[derive(Default)]
struct ModelWindow {
    peaks: VecDeque<u32>,
    active: u32,
}

impl ConcurrencyWindow {
    pub(super) fn start(&mut self, bucket: u64, model_key: &str) -> String {
        self.advance(bucket);
        self.active_streams += 1;
        if let Some(peak) = self.peaks.back_mut() {
            *peak = (*peak).max(self.active_streams);
        }
        let key = self.resolve_bucket_key(model_key);
        let series = self
            .models
            .entry(key.clone())
            .or_insert_with(|| ModelWindow {
                peaks: VecDeque::from(vec![0; self.peaks.len()]),
                active: 0,
            });
        series.active += 1;
        if let Some(peak) = series.peaks.back_mut() {
            *peak = (*peak).max(series.active);
        }
        key
    }

    // Use the key assigned at start: a dedicated column may become available mid-stream.
    pub(super) fn finish(&mut self, bucket: u64, model_key: &str) {
        self.advance(bucket);
        self.active_streams = self.active_streams.saturating_sub(1);
        if let Some(series) = self.models.get_mut(model_key) {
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

    pub(super) fn clear_history(&mut self, bucket: u64) {
        self.peaks.clear();
        self.gaps.clear();
        self.latest = Some(self.latest.map_or(bucket, |latest| latest.max(bucket)));
        self.peaks.push_back(self.active_streams);
        self.gaps.push_back(false);
        self.models.retain(|_, series| series.active > 0);
        for series in self.models.values_mut() {
            series.peaks.clear();
            series.peaks.push_back(series.active);
        }
    }

    pub(super) fn gaps(&self) -> Vec<bool> {
        if self.gaps.iter().any(|&gap| gap) {
            self.gaps.iter().copied().collect()
        } else {
            Vec::new()
        }
    }

    pub(super) fn history(&mut self, bucket: u64) -> BucketHistory {
        self.advance(bucket);
        let skipped = self.latest.unwrap_or(bucket).saturating_sub(bucket) as usize;
        let end = self.peaks.len().saturating_sub(skipped);
        let len = end.min(bucket.saturating_add(1) as usize);
        let start = end - len;
        BucketHistory {
            first_epoch: bucket.saturating_sub(len.saturating_sub(1) as u64),
            peaks: self.peaks.iter().copied().skip(start).take(len).collect(),
            models: self
                .models
                .iter()
                .map(|(model, series)| ModelConcurrencySeries {
                    model: model.clone(),
                    counts: series.peaks.iter().copied().skip(start).take(len).collect(),
                })
                .collect(),
            gaps: self.gaps.iter().copied().skip(start).take(len).collect(),
        }
    }

    pub(super) fn restore(&mut self, saved: BucketHistory, bucket: u64, rolled_back: bool) {
        // Restore is a bootstrap operation: don't replace already tracked streams.
        if self.latest.is_some() {
            return;
        }
        let len = ((bucket + 1).min(MAX_BUCKETS as u64)) as usize;
        let first = bucket + 1 - len as u64;
        self.peaks = VecDeque::from(vec![0; len]);
        self.gaps = VecDeque::from(vec![true; len]);
        self.latest = Some(bucket);
        for (index, gap) in self.gaps.iter_mut().enumerate() {
            let Some(source) = (first + index as u64)
                .checked_sub(saved.first_epoch)
                .map(|n| n as usize)
            else {
                continue;
            };
            if rolled_back && index == len - 1 {
                continue;
            }
            if let Some(peak) = saved.peaks.get(source) {
                self.peaks[index] = *peak;
                *gap = saved.gaps[source];
                for series in &saved.models {
                    let item =
                        self.models
                            .entry(series.model.clone())
                            .or_insert_with(|| ModelWindow {
                                peaks: VecDeque::from(vec![0; len]),
                                active: 0,
                            });
                    item.peaks[index] = series.counts[source];
                }
            }
        }
        // The currently open bucket can now receive observations from this process.
        if let Some(gap) = self.gaps.back_mut() {
            *gap = false;
        }
    }

    fn resolve_bucket_key(&self, model_key: &str) -> String {
        if !is_safe_model_key(model_key) {
            return OTHER_MODEL_KEY.to_owned();
        }
        if self.models.contains_key(model_key)
            || self
                .models
                .keys()
                .filter(|key| key.as_str() != OTHER_MODEL_KEY)
                .count()
                < MAX_MODEL_SERIES
        {
            model_key.to_owned()
        } else {
            OTHER_MODEL_KEY.to_owned()
        }
    }

    pub(super) fn advance(&mut self, bucket: u64) {
        let steps = self.latest.map_or(MAX_BUCKETS as u64, |latest| {
            bucket.saturating_sub(latest).min(MAX_BUCKETS as u64)
        }) as usize;
        if steps == 0 {
            return;
        }
        Self::push_steps(&mut self.peaks, self.active_streams, steps);
        Self::push_steps(&mut self.gaps, false, steps);
        for series in self.models.values_mut() {
            Self::push_steps(&mut series.peaks, series.active, steps);
        }
        self.models
            .retain(|_, w| w.active > 0 || w.peaks.iter().any(|&v| v > 0));
        self.latest = Some(bucket);
    }

    fn push_steps<T: Copy>(deque: &mut VecDeque<T>, fill: T, steps: usize) {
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

    #[test]
    fn unknown_safe_model_gets_own_series_and_seventh_goes_to_other() {
        let mut window = ConcurrencyWindow::default();
        let assigned = window.start(10, "vendor/custom-model");
        assert_eq!(assigned, "vendor/custom-model");
        window.finish(10, &assigned);

        for name in [
            "model-two",
            "model-three",
            "model-four",
            "model-five",
            "model-six",
        ] {
            assert_eq!(window.start(10, name), name);
        }
        assert_eq!(window.start(10, "model-seven"), OTHER_MODEL_KEY);
        assert_eq!(window.start(10, "model-eight"), OTHER_MODEL_KEY);
        assert_eq!(
            window.start(10, "vendor/custom-model"),
            "vendor/custom-model"
        );

        let history = window.history(10);
        assert!(history.valid(10));
        assert_eq!(history.models.len(), MAX_MODEL_SERIES + 1);
        assert!(
            history
                .models
                .iter()
                .any(|s| s.model == "vendor/custom-model")
        );
        let other = history
            .models
            .iter()
            .find(|s| s.model == OTHER_MODEL_KEY)
            .unwrap();
        assert_eq!(other.counts.last(), Some(&2));
    }

    #[test]
    fn unsafe_model_names_route_to_other_and_fail_history_validation() {
        let too_long = "m".repeat(97);
        let unsafe_names = [
            "",
            "has space",
            " padded",
            "padded ",
            "line\nbreak",
            "sk-secret-key",
            "SK-UPPER",
            "Bearer token",
            "bearer-token",
            too_long.as_str(),
        ];

        let mut window = ConcurrencyWindow::default();
        for name in unsafe_names {
            assert_eq!(
                window.start(5, name),
                OTHER_MODEL_KEY,
                "expected other for {name:?}"
            );
            window.finish(5, OTHER_MODEL_KEY);
        }
        let (_, per_model) = window.snapshot(5);
        assert_eq!(per_model.len(), 1);
        assert_eq!(per_model[0].model, OTHER_MODEL_KEY);
        assert_eq!(per_model[0].counts.last(), Some(&1));

        for name in unsafe_names {
            let history = BucketHistory {
                first_epoch: 5,
                peaks: vec![1],
                models: vec![ModelConcurrencySeries {
                    model: name.to_owned(),
                    counts: vec![1],
                }],
                gaps: vec![false],
            };
            assert!(!history.valid(5), "expected invalid history for {name:?}");
        }
    }
}
