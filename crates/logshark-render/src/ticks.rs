//! Axis tick generation using 1/2/5 × 10ⁿ "nice" steps.

/// Ticks for one axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Ticks {
    pub step: f64,
    pub values: Vec<f64>,
}

/// Choose a nice step so that roughly `target` ticks fall within `[min, max]`.
pub fn nice_step(span: f64, target: usize) -> f64 {
    if !span.is_finite() || span <= 0.0 || target == 0 {
        return 1.0;
    }
    let raw = span / target as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let nice = if norm < 1.5 {
        1.0
    } else if norm < 3.0 {
        2.0
    } else if norm < 7.0 {
        5.0
    } else {
        10.0
    };
    nice * mag
}

/// Ticks inside `[min, max]` (inclusive, with float tolerance).
pub fn ticks(min: f64, max: f64, target: usize) -> Ticks {
    if !min.is_finite() || !max.is_finite() || max <= min {
        return Ticks {
            step: 1.0,
            values: if min.is_finite() { vec![min] } else { vec![] },
        };
    }
    let step = nice_step(max - min, target.max(1));
    let first = (min / step).ceil();
    let last = (max / step).floor();
    let count = ((last - first) as i64 + 1).clamp(0, 1000);
    let values = (0..count)
        .map(|i| {
            let v = (first + i as f64) * step;
            // Snap -0.0 and float noise.
            if v.abs() < step * 1e-9 { 0.0 } else { v }
        })
        .collect();
    Ticks { step, values }
}

/// Ticks for a pixel length, aiming for one label every `px_per_tick` pixels.
pub fn ticks_for_pixels(min: f64, max: f64, length_px: f32, px_per_tick: f32) -> Ticks {
    let target = ((length_px / px_per_tick.max(1.0)).floor() as usize).max(2);
    ticks(min, max, target)
}

/// Decimal places needed to show values spaced by `step` distinctly.
pub fn decimals_for_step(step: f64) -> usize {
    if !step.is_finite() || step <= 0.0 || step >= 1.0 {
        return 0;
    }
    (-step.log10().floor()).clamp(0.0, 9.0) as usize
}

/// Format a tick value for its axis step.
pub fn format_value(v: f64, step: f64) -> String {
    format!("{:.*}", decimals_for_step(step), v)
}

/// Format seconds as `m:ss.s` (or `h:mm:ss` for long logs), with sub-second
/// precision driven by `step`.
pub fn format_time(seconds: f64, step: f64) -> String {
    let neg = seconds < 0.0;
    let d = decimals_for_step(step).min(3);
    // Round first so 59.97 s at 0.1 precision becomes 1:00.0, not 0:60.0.
    let scale = 10f64.powi(d as i32);
    let s = (seconds.abs() * scale).round() / scale;
    let total_min = (s / 60.0).floor();
    let sec = s - total_min * 60.0;
    let sign = if neg { "-" } else { "" };
    let width = if d == 0 { 2 } else { d + 3 };
    if total_min >= 60.0 {
        let h = (total_min / 60.0).floor();
        let m = total_min - h * 60.0;
        format!("{sign}{h:.0}:{m:02.0}:{sec:0width$.d$}")
    } else {
        format!("{sign}{total_min:.0}:{sec:0width$.d$}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(10.0, 5), 2.0);
        assert_eq!(nice_step(100.0, 10), 10.0);
        assert_eq!(nice_step(7000.0, 6), 1000.0);
        assert!((nice_step(0.3, 6) - 0.05).abs() < 1e-12);
    }

    #[test]
    fn ticks_cover_range() {
        let t = ticks(0.0, 7000.0, 7);
        assert_eq!(
            t.values,
            vec![0.0, 1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0]
        );
        let t = ticks(-1.3, 1.3, 5);
        assert_eq!(t.values, vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
    }

    #[test]
    fn degenerate_ranges() {
        assert_eq!(ticks(5.0, 5.0, 5).values, vec![5.0]);
        assert!(ticks(f64::NAN, 1.0, 5).values.is_empty());
    }

    #[test]
    fn formats_time() {
        assert_eq!(format_time(65.25, 0.1), "1:05.3");
        assert_eq!(format_time(5.0, 1.0), "0:05");
        assert_eq!(format_time(3725.0, 5.0), "1:02:05");
        assert_eq!(format_time(119.98, 0.1), "2:00.0");
        assert_eq!(format_time(59.96, 0.1), "1:00.0");
    }

    #[test]
    fn formats_values() {
        assert_eq!(format_value(1.5, 0.5), "1.5");
        assert_eq!(format_value(2000.0, 500.0), "2000");
        assert_eq!(format_value(0.05, 0.01), "0.05");
    }

    proptest! {
        #[test]
        fn ticks_are_sorted_unique_and_inside(min in -1e6f64..1e6, span in 1e-6f64..1e6, target in 1usize..20) {
            let max = min + span;
            let t = ticks(min, max, target);
            prop_assert!(!t.values.is_empty() || span < t.step);
            prop_assert!(t.values.len() <= target * 3 + 2);
            for w in t.values.windows(2) {
                prop_assert!(w[1] > w[0]);
            }
            let eps = t.step * 1e-6;
            for v in &t.values {
                prop_assert!(*v >= min - eps && *v <= max + eps);
            }
            let labels: Vec<String> = t.values.iter().map(|v| format_value(*v, t.step)).collect();
            let mut dedup = labels.clone();
            dedup.dedup();
            prop_assert_eq!(labels.len(), dedup.len());
        }
    }
}
