use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{Channel, ChannelId};

/// Identifies a loaded log within a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LogId(pub u32);

/// Where a log came from and how it was read.
#[derive(Debug, Clone, Default)]
pub struct SourceInfo {
    pub path: Option<PathBuf>,
    /// Human-readable name of the detected format (e.g. "Generic CSV").
    pub format: String,
    pub encoding: String,
    pub file_size: u64,
    /// Non-fatal problems found while parsing, shown to the user.
    pub warnings: Vec<String>,
}

#[derive(Debug, Error, PartialEq)]
pub enum TimeBaseError {
    #[error("channel '{name}' has {got} samples but the log has {expected} rows")]
    LengthMismatch {
        name: String,
        got: usize,
        expected: usize,
    },
    #[error("log has no rows")]
    Empty,
}

/// A loaded log: a shared time vector plus columnar channels.
#[derive(Debug, Clone)]
pub struct Log {
    pub id: LogId,
    pub source: SourceInfo,
    /// Seconds from log start; monotonically non-decreasing.
    pub time: Vec<f64>,
    pub channels: Vec<Channel>,
    pub meta: BTreeMap<String, String>,
}

impl Log {
    /// Build a log, validating that every channel matches the time vector.
    pub fn new(
        id: LogId,
        source: SourceInfo,
        time: Vec<f64>,
        channels: Vec<Channel>,
        meta: BTreeMap<String, String>,
    ) -> Result<Self, TimeBaseError> {
        if time.is_empty() {
            return Err(TimeBaseError::Empty);
        }
        for ch in &channels {
            if ch.data.len() != time.len() {
                return Err(TimeBaseError::LengthMismatch {
                    name: ch.original_name.clone(),
                    got: ch.data.len(),
                    expected: time.len(),
                });
            }
        }
        Ok(Self {
            id,
            source,
            time,
            channels,
            meta,
        })
    }

    pub fn rows(&self) -> usize {
        self.time.len()
    }

    pub fn channel(&self, id: ChannelId) -> Option<&Channel> {
        self.channels.get(id.0 as usize)
    }

    /// Total duration in seconds.
    pub fn duration(&self) -> f64 {
        match (self.time.first(), self.time.last()) {
            (Some(a), Some(b)) => b - a,
            _ => 0.0,
        }
    }

    /// Time range `(start, end)` in seconds.
    pub fn time_range(&self) -> (f64, f64) {
        (
            self.time.first().copied().unwrap_or(0.0),
            self.time.last().copied().unwrap_or(0.0),
        )
    }

    /// Median sample interval, in seconds. `None` for logs with < 2 rows.
    pub fn median_interval(&self) -> Option<f64> {
        median_interval(&self.time)
    }

    /// Sample rate in Hz derived from the median interval.
    pub fn sample_rate_hz(&self) -> Option<f64> {
        self.median_interval()
            .filter(|dt| *dt > 0.0)
            .map(|dt| 1.0 / dt)
    }

    /// Index of the last sample with `time <= t` (clamped to valid range).
    pub fn index_at(&self, t: f64) -> usize {
        index_at(&self.time, t)
    }

    /// Linearly interpolated value of `channel` at time `t`. Returns `None`
    /// outside the log or when a neighbouring sample is missing.
    pub fn value_at(&self, channel: ChannelId, t: f64) -> Option<f32> {
        let ch = self.channel(channel)?;
        interpolate(&self.time, &ch.data, t)
    }
}

/// Median of successive differences, estimated from at most ~10k intervals.
pub fn median_interval(time: &[f64]) -> Option<f64> {
    if time.len() < 2 {
        return None;
    }
    let step = (time.len() / 10_000).max(1);
    let mut diffs: Vec<f64> = time
        .windows(2)
        .step_by(step)
        .map(|w| w[1] - w[0])
        .filter(|d| d.is_finite())
        .collect();
    if diffs.is_empty() {
        return None;
    }
    let mid = diffs.len() / 2;
    let (_, m, _) = diffs.select_nth_unstable_by(mid, f64::total_cmp);
    Some(*m)
}

/// Index of the last sample with `time[i] <= t`, clamped to `0..len`.
pub fn index_at(time: &[f64], t: f64) -> usize {
    let p = time.partition_point(|&x| x <= t);
    p.saturating_sub(1)
}

/// Linear interpolation of `data` sampled at `time`.
pub fn interpolate(time: &[f64], data: &[f32], t: f64) -> Option<f32> {
    let first = *time.first()?;
    let last = *time.last()?;
    if !(first..=last).contains(&t) {
        return None;
    }
    let i = index_at(time, t);
    let v0 = *data.get(i)?;
    if i + 1 >= time.len() || time[i] == t {
        return v0.is_finite().then_some(v0);
    }
    let v1 = *data.get(i + 1)?;
    if !v0.is_finite() || !v1.is_finite() {
        return None;
    }
    let (t0, t1) = (time[i], time[i + 1]);
    if t1 <= t0 {
        return Some(v0);
    }
    let a = ((t - t0) / (t1 - t0)) as f32;
    Some(v0 + (v1 - v0) * a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Unit;

    fn sample_log() -> Log {
        let time = vec![0.0, 0.1, 0.2, 0.3];
        let ch = Channel::new(
            ChannelId(0),
            "RPM",
            "RPM",
            Unit::parse("rpm"),
            vec![1000.0, 2000.0, f32::NAN, 4000.0],
        );
        Log::new(
            LogId(0),
            SourceInfo::default(),
            time,
            vec![ch],
            BTreeMap::new(),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    #[allow(clippy::panic)]
    fn interpolates_between_samples() {
        let log = sample_log();
        let v = log.value_at(ChannelId(0), 0.05);
        assert!(matches!(v, Some(x) if (x - 1500.0).abs() < 1e-3));
        assert_eq!(log.value_at(ChannelId(0), 0.0), Some(1000.0));
        assert_eq!(log.value_at(ChannelId(0), 0.3), Some(4000.0));
    }

    #[test]
    #[allow(clippy::panic)]
    fn missing_neighbour_yields_none() {
        let log = sample_log();
        assert_eq!(log.value_at(ChannelId(0), 0.15), None);
        assert_eq!(log.value_at(ChannelId(0), 0.5), None);
        assert_eq!(log.value_at(ChannelId(0), -0.1), None);
    }

    #[test]
    #[allow(clippy::panic)]
    fn sample_rate_from_median() {
        let log = sample_log();
        let hz = log.sample_rate_hz().unwrap_or_default();
        assert!((hz - 10.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_length_mismatch() {
        let ch = Channel::new(ChannelId(0), "A", "A", Unit::none(), vec![1.0]);
        let err = Log::new(
            LogId(0),
            SourceInfo::default(),
            vec![0.0, 1.0],
            vec![ch],
            BTreeMap::new(),
        );
        assert!(matches!(err, Err(TimeBaseError::LengthMismatch { .. })));
    }
}
