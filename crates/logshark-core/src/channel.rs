use serde::{Deserialize, Serialize};

use crate::{Category, Unit};

/// Index of a channel within its [`crate::Log`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChannelId(pub u32);

/// Where a channel's data came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Origin {
    File,
    Math { expression: String },
}

/// Summary statistics, computed once at load time over valid (non-NaN) samples.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChannelStats {
    pub min: f32,
    pub max: f32,
    pub mean: f64,
    pub valid: usize,
}

impl ChannelStats {
    pub fn compute(data: &[f32]) -> Self {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum = 0.0f64;
        let mut valid = 0usize;
        for &v in data {
            if v.is_finite() {
                min = min.min(v);
                max = max.max(v);
                sum += f64::from(v);
                valid += 1;
            }
        }
        if valid == 0 {
            return Self {
                min: f32::NAN,
                max: f32::NAN,
                mean: f64::NAN,
                valid: 0,
            };
        }
        Self {
            min,
            max,
            mean: sum / valid as f64,
            valid,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.valid == 0
    }
}

/// One logged signal. `data.len()` always equals the owning log's row count.
#[derive(Debug, Clone)]
pub struct Channel {
    pub id: ChannelId,
    /// Name exactly as it appeared in the source file. Always kept.
    pub original_name: String,
    /// Name shown in the UI (original name with the unit suffix stripped).
    pub display_name: String,
    pub unit: Unit,
    pub category: Category,
    pub data: Vec<f32>,
    pub stats: ChannelStats,
    pub origin: Origin,
}

impl Channel {
    pub fn new(
        id: ChannelId,
        original_name: impl Into<String>,
        display_name: impl Into<String>,
        unit: Unit,
        data: Vec<f32>,
    ) -> Self {
        let display_name = display_name.into();
        let category = Category::infer(&display_name, unit.quantity);
        let stats = ChannelStats::compute(&data);
        Self {
            id,
            original_name: original_name.into(),
            display_name,
            unit,
            category,
            data,
            stats,
            origin: Origin::File,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_ignore_nan() {
        let s = ChannelStats::compute(&[1.0, f32::NAN, 3.0, -2.0]);
        assert_eq!(s.min, -2.0);
        assert_eq!(s.max, 3.0);
        assert_eq!(s.valid, 3);
        assert!((s.mean - 0.666_666).abs() < 1e-4);
    }

    #[test]
    fn stats_all_nan_is_empty() {
        let s = ChannelStats::compute(&[f32::NAN, f32::NAN]);
        assert!(s.is_empty());
        assert!(s.min.is_nan());
    }
}
