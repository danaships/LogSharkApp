use logshark_core::{Quantity, Unit};

use crate::ParseError;
use crate::header::ColumnSpec;
use crate::number::{Cell, parse_cell};

/// Find the column most likely to hold time, by name.
pub fn find_time_column(cols: &[ColumnSpec]) -> Option<usize> {
    const EXACT: [&str; 14] = [
        "time",
        "timestamp",
        "time stamp",
        "offset",
        "elapsed",
        "elapsed time",
        "seconds",
        "sec",
        "secs",
        "log time",
        "time(s)",
        "t",
        "zeit",
        "interval",
    ];
    const BLOCK: [&str; 8] = [
        "inj", "timing", "dwell", "open", "pulse", "ign", "cam", "spark",
    ];
    let norm = |c: &ColumnSpec| c.name.trim().to_lowercase();
    if let Some(i) = cols.iter().position(|c| EXACT.contains(&norm(c).as_str())) {
        return Some(i);
    }
    cols.iter().position(|c| {
        let n = norm(c);
        (n.starts_with("time") || n.ends_with(" time") || n.ends_with("timestamp"))
            && !BLOCK.iter().any(|b| n.contains(b))
    })
}

/// Parse a time cell: a plain number, `hh:mm:ss(.fff)`, `mm:ss(.fff)`, or
/// `yyyy-mm-dd[T ]hh:mm:ss(.fff)`. Returns `(value, is_clock)`; clock values are
/// seconds since midnight (plus days since 1970 for full dates).
pub fn parse_time_cell(raw: &str, decimal_comma: bool) -> Option<(f64, bool)> {
    match parse_cell(raw, decimal_comma) {
        Cell::Num(v) => return Some((v, false)),
        Cell::Empty => return None,
        Cell::Text => {}
    }
    let s = raw.trim().trim_end_matches('Z');
    let (date, clock) = match s.split_once(['T', ' ']) {
        Some((d, c)) if d.contains('-') || d.contains('/') => (Some(d), c),
        _ => (None, s),
    };
    let secs = parse_clock(clock, decimal_comma)?;
    let days = match date {
        Some(d) => days_from_civil(d)?,
        None => 0,
    };
    Some((days as f64 * 86_400.0 + secs, true))
}

fn parse_clock(s: &str, decimal_comma: bool) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    let num = |p: &str| match parse_cell(p, decimal_comma) {
        Cell::Num(v) => Some(v),
        _ => None,
    };
    match parts.as_slice() {
        [h, m, sec] => Some(num(h)? * 3600.0 + num(m)? * 60.0 + num(sec)?),
        [m, sec] => Some(num(m)? * 60.0 + num(sec)?),
        _ => None,
    }
}

/// Days since 1970-01-01 for `yyyy-mm-dd` or `yyyy/mm/dd`.
fn days_from_civil(d: &str) -> Option<i64> {
    let mut it = d.split(['-', '/']);
    let y: i64 = it.next()?.trim().parse().ok()?;
    let m: i64 = it.next()?.trim().parse().ok()?;
    let day: i64 = it.next()?.trim().parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || y < 1000 {
        return None;
    }
    // Howard Hinnant's algorithm.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub struct TimeInfo {
    /// Seconds from the first sample, monotonically non-decreasing.
    pub time: Vec<f64>,
    pub warnings: Vec<String>,
}

/// Turn raw time values into seconds-from-start, repairing gaps and resets.
pub fn resolve(
    spec: Option<&ColumnSpec>,
    raw: Option<Vec<f64>>,
    clock_cells: usize,
    rows: usize,
) -> Result<TimeInfo, ParseError> {
    let mut warnings = Vec::new();
    let (Some(spec), Some(mut t)) = (spec, raw) else {
        warnings.push("No time column found; using sample index (1 row = 1 s)".into());
        return Ok(TimeInfo {
            time: (0..rows).map(|i| i as f64).collect(),
            warnings,
        });
    };

    let valid = t.iter().filter(|v| v.is_finite()).count();
    if valid * 2 < t.len() {
        return Err(ParseError::TimeBase(format!(
            "time column '{}' is mostly empty or unreadable",
            spec.original
        )));
    }

    // Scale to seconds.
    let is_clock = clock_cells * 2 > valid;
    let scale = if is_clock {
        1.0
    } else {
        match unit_scale(&spec.unit) {
            Some(s) => s,
            None => {
                let name = spec.name.to_lowercase();
                let says_ms =
                    name.contains("ms") || name.contains("msec") || name.contains("milli");
                let dt = logshark_core::median_interval(&t);
                if says_ms || dt.is_some_and(|d| d > 2.0) {
                    warnings.push(format!(
                        "Time column '{}' has no unit; assumed milliseconds",
                        spec.original
                    ));
                    1e-3
                } else {
                    1.0
                }
            }
        }
    };
    if scale != 1.0 {
        t.iter_mut().for_each(|v| *v *= scale);
    }

    fill_missing(&mut t);
    let resets = make_monotonic(&mut t);
    if resets > 0 {
        warnings.push(format!(
            "Time went backwards {resets} time(s); later samples were shifted to keep time continuous"
        ));
    }
    let start = t.first().copied().unwrap_or(0.0);
    t.iter_mut().for_each(|v| *v -= start);
    Ok(TimeInfo { time: t, warnings })
}

fn unit_scale(unit: &Unit) -> Option<f64> {
    if unit.quantity != Quantity::Time {
        return None;
    }
    match unit.symbol.as_str() {
        "s" => Some(1.0),
        "ms" => Some(1e-3),
        "µs" => Some(1e-6),
        _ => None,
    }
}

/// Interpolate NaN time cells from finite neighbours (extrapolate at ends).
fn fill_missing(t: &mut [f64]) {
    if t.iter().all(|v| v.is_finite()) {
        return;
    }
    let dt = logshark_core::median_interval(t)
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(1.0);
    let Some(first) = t.iter().position(|v| v.is_finite()) else {
        return;
    };
    for i in (0..first).rev() {
        t[i] = t[i + 1] - dt;
    }
    let mut last = first;
    for i in first + 1..t.len() {
        if t[i].is_finite() {
            let gap = i - last;
            if gap > 1 {
                let step = (t[i] - t[last]) / gap as f64;
                for k in 1..gap {
                    t[last + k] = t[last] + step * k as f64;
                }
            }
            last = i;
        }
    }
    for i in last + 1..t.len() {
        t[i] = t[i - 1] + dt;
    }
}

/// Shift samples after each backwards jump so time is non-decreasing.
/// A drop of roughly one day is treated as a midnight rollover.
fn make_monotonic(t: &mut [f64]) -> usize {
    let dt = logshark_core::median_interval(t)
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0);
    let mut offset = 0.0;
    let mut resets = 0;
    let mut prev_raw = match t.first() {
        Some(v) => *v,
        None => return 0,
    };
    for v in t.iter_mut().skip(1) {
        let raw = *v;
        if raw < prev_raw {
            let drop = prev_raw - raw;
            offset += if (drop - 86_400.0).abs() < 3_600.0 {
                86_400.0
            } else {
                drop + dt
            };
            resets += 1;
        }
        prev_raw = raw;
        *v = raw + offset;
    }
    resets
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, unit: &str) -> ColumnSpec {
        ColumnSpec {
            original: name.into(),
            name: name.into(),
            unit: Unit::parse(unit),
        }
    }

    #[test]
    fn finds_time_columns() {
        let cols = vec![spec("RPM", ""), spec("Time", "s")];
        assert_eq!(find_time_column(&cols), Some(1));
        let cols = vec![spec("Injector Time", "ms"), spec("Log Time", "")];
        assert_eq!(find_time_column(&cols), Some(1));
        let cols = vec![spec("Ignition Timing", "")];
        assert_eq!(find_time_column(&cols), None);
    }

    #[test]
    fn parses_clock_cells() {
        assert_eq!(parse_time_cell("1.5", false), Some((1.5, false)));
        assert_eq!(parse_time_cell("00:01:02.5", false), Some((62.5, true)));
        assert_eq!(parse_time_cell("01:02,5", true), Some((62.5, true)));
        let (a, _) = parse_time_cell("2024-03-01 12:00:00", false).unwrap();
        let (b, _) = parse_time_cell("2024-03-01T12:00:01.5Z", false).unwrap();
        assert!((b - a - 1.5).abs() < 1e-9);
        assert_eq!(parse_time_cell("abc", false), None);
    }

    #[test]
    fn converts_ms_and_rebases() {
        let info = resolve(
            Some(&spec("Time", "ms")),
            Some(vec![1000.0, 1010.0, 1020.0]),
            0,
            3,
        )
        .unwrap();
        for (got, want) in info.time.iter().zip([0.0, 0.01, 0.02]) {
            assert!((got - want).abs() < 1e-12, "{:?}", info.time);
        }
    }

    #[test]
    fn assumes_ms_for_large_steps_without_unit() {
        let info = resolve(Some(&spec("Time", "")), Some(vec![0.0, 20.0, 40.0]), 0, 3).unwrap();
        assert!((info.time[2] - 0.04).abs() < 1e-12);
        assert_eq!(info.warnings.len(), 1);
    }

    #[test]
    fn repairs_resets_and_gaps() {
        let raw = vec![0.0, 0.1, f64::NAN, 0.3, 0.0, 0.1];
        let info = resolve(Some(&spec("Time", "s")), Some(raw), 0, 6).unwrap();
        assert!(
            info.time.windows(2).all(|w| w[1] >= w[0]),
            "{:?}",
            info.time
        );
        assert!((info.time[2] - 0.2).abs() < 1e-9);
        assert!(info.warnings.iter().any(|w| w.contains("backwards")));
    }

    #[test]
    fn handles_midnight_rollover() {
        let raw = vec![86_399.0, 86_399.5, 0.0, 0.5];
        let info = resolve(Some(&spec("Time", "s")), Some(raw), 4, 4).unwrap();
        assert!((info.time[2] - 1.0).abs() < 1e-9, "{:?}", info.time);
    }

    #[test]
    fn falls_back_to_index() {
        let info = resolve(None, None, 0, 3).unwrap();
        assert_eq!(info.time, vec![0.0, 1.0, 2.0]);
    }
}
