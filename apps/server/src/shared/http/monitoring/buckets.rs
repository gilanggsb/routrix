use std::collections::VecDeque;

use super::MAX_BUCKETS;

/// Peak concurrent tracked response streams in each five-second bucket.
#[derive(Default)]
pub(super) struct ConcurrencyWindow {
    peaks: VecDeque<u32>,
    latest: Option<u64>,
    active_streams: u32,
}

impl ConcurrencyWindow {
    pub(super) fn start(&mut self, bucket: u64) {
        self.advance(bucket);
        self.active_streams += 1;
        if let Some(peak) = self.peaks.back_mut() {
            *peak = (*peak).max(self.active_streams);
        }
    }

    pub(super) fn finish(&mut self, bucket: u64) {
        self.advance(bucket);
        self.active_streams -= 1;
    }

    pub(super) fn snapshot(&mut self, bucket: u64) -> Vec<u32> {
        self.advance(bucket);
        self.peaks.iter().copied().collect()
    }

    fn advance(&mut self, bucket: u64) {
        let steps = self.latest.map_or(MAX_BUCKETS as u64, |latest| {
            bucket.saturating_sub(latest).min(MAX_BUCKETS as u64)
        }) as usize;
        if steps == 0 {
            return;
        }
        self.peaks
            .drain(..(self.peaks.len() + steps).saturating_sub(MAX_BUCKETS));
        self.peaks
            .extend(std::iter::repeat_n(self.active_streams, steps));
        self.latest = Some(bucket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_track_overlap_idle_gaps_and_window_expiry() {
        let mut window = ConcurrencyWindow::default();
        window.start(4);
        window.start(4);
        window.finish(4);
        window.finish(6);
        let snapshots = window.snapshot(8);
        assert_eq!(snapshots.len(), MAX_BUCKETS);
        assert_eq!(&snapshots[MAX_BUCKETS - 5..], &[2, 1, 1, 0, 0]);
        assert_eq!(
            window.snapshot(7),
            snapshots,
            "clock rollback must not duplicate a bucket"
        );
        assert_eq!(
            window.snapshot(8 + MAX_BUCKETS as u64),
            vec![0; MAX_BUCKETS]
        );
    }
}
