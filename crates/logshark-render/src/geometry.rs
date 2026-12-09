//! Map decimated envelopes into screen-space polylines.
//!
//! Shared by the on-screen chart and offscreen export so both draw identical
//! geometry. Coordinates are logical pixels; `y` grows downward.

use crate::pyramid::{Envelope, MinMaxPyramid};

/// Linear mapping from (time, value) to plot-area pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapping {
    pub t0: f64,
    pub t1: f64,
    pub y_min: f64,
    pub y_max: f64,
    /// Plot-area origin (top-left) and size, in pixels.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Mapping {
    pub fn x(&self, t: f64) -> f32 {
        let span = self.t1 - self.t0;
        if span <= 0.0 {
            return self.left;
        }
        self.left + (((t - self.t0) / span) as f32) * self.width
    }

    pub fn y(&self, v: f64) -> f32 {
        let span = self.y_max - self.y_min;
        if span <= 0.0 {
            return self.top + self.height * 0.5;
        }
        self.top + self.height - (((v - self.y_min) / span) as f32) * self.height
    }

    /// Inverse of [`Mapping::x`].
    pub fn t_at(&self, x: f32) -> f64 {
        if self.width <= 0.0 {
            return self.t0;
        }
        self.t0 + f64::from((x - self.left) / self.width) * (self.t1 - self.t0)
    }
}

/// Polylines (each at least one point) for a trace. Gaps split polylines.
pub fn polylines(env: &Envelope, m: &Mapping) -> Vec<Vec<[f32; 2]>> {
    let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut cur: Vec<[f32; 2]> = Vec::new();
    // Clamp far-off-screen values so tessellation stays numerically sane.
    let clamp_y = |y: f32| y.clamp(m.top - m.height * 4.0, m.top + m.height * 5.0);
    match env {
        Envelope::Points(pts) => {
            for &(t, v) in pts {
                if v.is_finite() {
                    cur.push([m.x(t), clamp_y(m.y(f64::from(v)))]);
                } else if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
        }
        Envelope::Columns(cols) => {
            let n = cols.len().max(1) as f32;
            for (c, col) in cols.iter().enumerate() {
                match col {
                    Some(col) => {
                        let x = m.left + (c as f32 + 0.5) / n * m.width;
                        let y = |v: f32| clamp_y(m.y(f64::from(v)));
                        cur.push([x, y(col.first)]);
                        // Visit the extreme farther from `first` last-but-one so the
                        // vertical stroke covers min..max without backtracking twice.
                        let (a, b) = if (col.first - col.min).abs() < (col.first - col.max).abs() {
                            (col.min, col.max)
                        } else {
                            (col.max, col.min)
                        };
                        cur.push([x, y(a)]);
                        cur.push([x, y(b)]);
                        cur.push([x, y(col.last)]);
                    }
                    None => {
                        if !cur.is_empty() {
                            out.push(std::mem::take(&mut cur));
                        }
                    }
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    // Drop consecutive duplicates to keep paths small.
    for line in &mut out {
        line.dedup_by(|a, b| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01);
    }
    out
}

/// One filled bar per pixel column: `[x, y_top, width, height]`.
///
/// Used for dense envelopes instead of stroking a polyline: each bar spans the
/// column's min..max *and* the previous column's last value, so adjacent bars
/// always connect. Bars are at least `min_thickness` tall so flat stretches stay
/// visible. GPUs draw these as instanced quads with no tessellation, which is
/// what keeps 1M-sample traces at 60 fps.
pub fn column_bars(
    cols: &[Option<crate::pyramid::EnvelopeColumn>],
    m: &Mapping,
    min_thickness: f32,
) -> Vec<[f32; 4]> {
    let n = cols.len().max(1) as f32;
    let w = m.width / n;
    let clamp_y = |y: f32| y.clamp(m.top - 2.0, m.top + m.height + 2.0);
    let mut out = Vec::with_capacity(cols.len());
    let mut prev_last: Option<f32> = None;
    for (c, col) in cols.iter().enumerate() {
        let Some(col) = col else {
            prev_last = None;
            continue;
        };
        let (mut lo, mut hi) = (col.min, col.max);
        if let Some(p) = prev_last {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        prev_last = Some(col.last);
        let y_top = clamp_y(m.y(f64::from(hi)));
        let y_bot = clamp_y(m.y(f64::from(lo)));
        let mut h = y_bot - y_top;
        let mut top = y_top;
        if h < min_thickness {
            top -= (min_thickness - h) / 2.0;
            h = min_thickness;
        }
        out.push([m.left + c as f32 * w, top, w, h]);
    }
    out
}

/// Visible (min, max) of `data` for `t0..=t1`, using the pyramid.
pub fn visible_range(
    pyramid: &MinMaxPyramid,
    time: &[f64],
    data: &[f32],
    t0: f64,
    t1: f64,
) -> Option<(f32, f32)> {
    let i0 = time.partition_point(|&t| t < t0);
    let i1 = time.partition_point(|&t| t <= t1);
    // Include one neighbour on each side so lines entering the view are in range.
    pyramid.range_min_max(data, i0.saturating_sub(1), (i1 + 1).min(data.len()))
}

/// Pad a value range for display; flat ranges get a symmetric margin.
pub fn padded(min: f64, max: f64, frac: f64) -> (f64, f64) {
    if !(min.is_finite() && max.is_finite()) {
        return (0.0, 1.0);
    }
    let span = max - min;
    if span <= f64::EPSILON * max.abs().max(1.0) {
        let m = (min.abs() * 0.05).max(1.0);
        return (min - m, max + m);
    }
    (min - span * frac, max + span * frac)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pyramid::{EnvelopeColumn, decimate};

    fn mapping() -> Mapping {
        Mapping {
            t0: 0.0,
            t1: 10.0,
            y_min: 0.0,
            y_max: 100.0,
            left: 10.0,
            top: 20.0,
            width: 100.0,
            height: 50.0,
        }
    }

    #[test]
    fn maps_and_inverts() {
        let m = mapping();
        assert_eq!(m.x(0.0), 10.0);
        assert_eq!(m.x(10.0), 110.0);
        assert_eq!(m.y(0.0), 70.0);
        assert_eq!(m.y(100.0), 20.0);
        assert!((m.t_at(60.0) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn nan_splits_point_polylines() {
        let env = Envelope::Points(vec![(0.0, 1.0), (1.0, 2.0), (2.0, f32::NAN), (3.0, 4.0)]);
        let lines = polylines(&env, &mapping());
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), 2);
        assert_eq!(lines[1].len(), 1);
    }

    #[test]
    fn column_envelope_spans_min_to_max() {
        let col = EnvelopeColumn {
            min: 0.0,
            max: 100.0,
            first: 50.0,
            last: 50.0,
        };
        let env = Envelope::Columns(vec![Some(col), None, Some(col)]);
        let m = mapping();
        let lines = polylines(&env, &m);
        assert_eq!(lines.len(), 2);
        let ys: Vec<f32> = lines[0].iter().map(|p| p[1]).collect();
        assert!(ys.contains(&m.y(0.0)) && ys.contains(&m.y(100.0)));
    }

    #[test]
    fn decimated_spike_reaches_screen() {
        let n = 200_000;
        let time: Vec<f64> = (0..n).map(|i| i as f64 * 0.001).collect();
        let mut data = vec![10.0f32; n];
        data[123_456] = 90.0;
        let p = MinMaxPyramid::build(&data);
        let m = Mapping {
            t1: time[n - 1],
            ..mapping()
        };
        let env = decimate(&p, &time, &data, m.t0, m.t1, 100);
        let top = polylines(&env, &m)
            .iter()
            .flatten()
            .map(|p| p[1])
            .fold(f32::MAX, f32::min);
        assert!((top - m.y(90.0)).abs() < 1e-3);
    }

    #[test]
    fn column_bars_connect_and_have_min_thickness() {
        let m = mapping();
        let flat = EnvelopeColumn {
            min: 50.0,
            max: 50.0,
            first: 50.0,
            last: 50.0,
        };
        let high = EnvelopeColumn {
            min: 90.0,
            max: 90.0,
            first: 90.0,
            last: 90.0,
        };
        let bars = column_bars(&[Some(flat), Some(high), None, Some(flat)], &m, 1.5);
        assert_eq!(bars.len(), 3);
        // Flat column still visible.
        assert!((bars[0][3] - 1.5).abs() < 1e-6);
        // Second bar reaches back down to the first column's last value.
        let (top, bot) = (bars[1][1], bars[1][1] + bars[1][3]);
        assert!(top <= m.y(90.0) + 1e-3 && bot >= m.y(50.0) - 1e-3);
        // After a gap, no connection is drawn.
        assert!((bars[2][3] - 1.5).abs() < 1e-6);
        // Bars tile the plot width.
        assert!((bars[0][2] - m.width / 4.0).abs() < 1e-6);
    }

    #[test]
    fn padding() {
        assert_eq!(padded(0.0, 10.0, 0.1), (-1.0, 11.0));
        assert_eq!(padded(5.0, 5.0, 0.1), (4.0, 6.0));
        assert_eq!(padded(f64::NAN, 1.0, 0.1), (0.0, 1.0));
    }
}
