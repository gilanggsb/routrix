use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0)
    }
}

#[derive(Debug)]
pub struct ManualClock {
    now: AtomicU64,
}

impl ManualClock {
    pub fn new(now: u64) -> Self {
        Self {
            now: AtomicU64::new(now),
        }
    }

    pub fn set(&self, now: u64) {
        self.now.store(now, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> u64 {
        self.now.load(Ordering::SeqCst)
    }
}

pub(crate) fn utc_date_parts(secs: u64) -> (i64, u64, u64) {
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m, d)
}

fn days_from_civil(year: i64, month: u64, day: u64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

pub(crate) fn seconds_until_next_utc_day(secs: u64) -> u64 {
    (86_400 - (secs % 86_400)).max(1)
}

pub(crate) fn seconds_until_next_utc_month(secs: u64) -> u64 {
    let (year, month, _) = utc_date_parts(secs);
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let next_start_secs = (days_from_civil(next_year, next_month, 1) as u64).saturating_mul(86_400);
    next_start_secs.saturating_sub(secs).max(1)
}

pub(crate) fn format_epoch_utc(secs: u64) -> (String, String) {
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let (year, m, d) = utc_date_parts(secs);

    let date = format!("{year:04}-{m:02}-{d:02}");
    let iso = format!("{date}T{hour:02}:{minute:02}:{second:02}Z");
    (date, iso)
}

/// Parses `YYYY-MM-DDTHH:MM:SSZ` (or with fractional seconds) into UTC epoch seconds.
pub(crate) fn parse_epoch_utc(iso: &str) -> Option<u64> {
    let s = iso.trim().strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut d_parts = date.split('-');
    let year: i64 = d_parts.next()?.parse().ok()?;
    let month: u64 = d_parts.next()?.parse().ok()?;
    let day: u64 = d_parts.next()?.parse().ok()?;
    if d_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let time_no_frac = time.split('.').next().unwrap_or(time);
    let mut t_parts = time_no_frac.split(':');
    let hour: u64 = t_parts.next()?.parse().ok()?;
    let minute: u64 = t_parts.next()?.parse().ok()?;
    let second: u64 = t_parts.next()?.parse().ok()?;
    if t_parts.next().is_some() || hour >= 24 || minute >= 60 || second >= 60 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    Some((days as u64).saturating_mul(86_400) + hour * 3_600 + minute * 60 + second)
}
