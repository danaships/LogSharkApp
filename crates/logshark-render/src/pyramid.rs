//! Min/max pyramid and per-pixel-column envelope decimation.
//!
//! For a viewport `[t0, t1]` rendered into `W` pixel columns, every column
//! gets the min, max, first and last valid sample that falls inside it. Drawing
//! a vertical min→max segment per column (joined by first/last) shows every
//! spike regardless of zoom level. Range min/max queries use a pyramid of
//! block extremes, so the cost per frame is `O(W · (B + log N))` independent of
//! how many samples are visible.

/// Samples per level-0 block.
const BLOCK: usize = 16;

/// Precomputed block extremes for one channel.
#[derive(Debug, Clone)]
pub struct MinMaxPyramid {
    /// `levels[k][j]` = (min, max) of samples `j*B*2^k .. (j+1)*B*2^k`.
    /// All-NaN blocks hold `(+inf, -inf)`.
    levels: Vec<Vec<(f32, f32)>>,
    len: usize,
}

impl MinMaxPyramid {
    pub fn build(data: &[f32]) -> Self {
        let mut levels = Vec::new();
        let base: Vec<(f32, f32)> = data
            .chunks(BLOCK)
            .map(|c| {
                c.iter()
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                        if v.is_finite() {
                            (lo.min(v), hi.max(v))
                        } else {
                            (lo, hi)
                        }
                    })
            })
            .collect();
        levels.push(base);
        while levels.last().is_some_and(|l| l.len() > 1) {
            let prev = levels.last().map(Vec::as_slice).unwrap_or(&[]);
            let next: Vec<(f32, f32)> = prev
                .chunks(2)
                .map(|p| {
                    p.iter()
                        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &(a, b)| {
                            (lo.min(a), hi.max(b))
                        })
                })
                .collect();
            levels.push(next);
        }
        Self {
            levels,
            len: data.len(),
        }
    }

    /// Approximate memory used, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.levels.iter().map(|l| l.len() * 8).sum()
    }

    /// (min, max) of valid samples in `data[start..end]`; `None` if all NaN/empty.
    pub fn range_min_max(&self, data: &[f32], start: usize, end: usize) -> Option<(f32, f32)> {
        let end = end.min(self.len).min(data.len());
        if start >= end {
            return None;
        }
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        let scan = |a: usize, b: usize, lo: &mut f32, hi: &mut f32| {
            for &v in &data[a..b] {
                if v.is_finite() {
                    *lo = lo.min(v);
                    *hi = hi.max(v);
                }
            }
        };
        let first_full = start.div_ceil(BLOCK);
        let last_full = end / BLOCK; // exclusive, in blocks
        if first_full >= last_full {
            scan(start, end, &mut lo, &mut hi);
        } else {
            scan(start, first_full * BLOCK, &mut lo, &mut hi);
            scan(last_full * BLOCK, end, &mut lo, &mut hi);
            // Greedy cover of full blocks [first_full, last_full) with the largest aligned levels.
            let mut b = first_full;
            while b < last_full {
                let mut k = 0;
                while k + 1 < self.levels.len() {
                    let span = 1usize << (k + 1);
                    if b.is_multiple_of(span) && b + span <= last_full {
                        k += 1;
                    } else {
                        break;
                    }
                }
                if let Some(&(a, c)) = self.levels.get(k).and_then(|l| l.get(b >> k)) {
                    lo = lo.min(a);
                    hi = hi.max(c);
                }
                b += 1usize << k;
            }
        }
        (lo <= hi).then_some((lo, hi))
    }
}

/// Extremes of one pixel column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvelopeColumn {
    pub min: f32,
    pub max: f32,
    /// First valid sample in the column (for joining to the previous column).
    pub first: f32,
    /// Last valid sample in the column (for joining to the next column).
    pub last: f32,
}

/// Decimated geometry for one trace in one viewport.
#[derive(Debug, Clone, PartialEq)]
pub enum Envelope {
    /// Few samples per pixel: draw the raw polyline. NaN values break the line.
    /// Includes one sample beyond each viewport edge for continuity.
    Points(Vec<(f64, f32)>),
    /// Many samples per pixel: one entry per pixel column (`None` = gap).
    Columns(Vec<Option<EnvelopeColumn>>),
}

/// Below this many samples per pixel column, raw points are drawn instead.
const POINTS_THRESHOLD: f64 = 2.0;

/// Decimate `data` (sampled at `time`, ascending) for viewport `[t0, t1]`
/// rendered into `columns` pixel columns.
pub fn decimate(
    pyramid: &MinMaxPyramid,
    time: &[f64],
    data: &[f32],
    t0: f64,
    t1: f64,
    columns: usize,
) -> Envelope {
    let n = time.len().min(data.len());
    if n == 0 || columns == 0 || t1 <= t0 || !t0.is_finite() || !t1.is_finite() {
        return Envelope::Points(Vec::new());
    }
    let i0 = time[..n].partition_point(|&t| t < t0);
    let i1 = time[..n].partition_point(|&t| t <= t1);
    let visible = i1.saturating_sub(i0);
    if (visible as f64) / (columns as f64) <= POINTS_THRESHOLD {
        let a = i0.saturating_sub(1);
        let b = (i1 + 1).min(n);
        return Envelope::Points((a..b).map(|i| (time[i], data[i])).collect());
    }
    let dt = (t1 - t0) / columns as f64;
    let mut out = Vec::with_capacity(columns);
    let mut start = i0;
    for c in 0..columns {
        let col_end_t = t0 + dt * (c + 1) as f64;
        let end = if c + 1 == columns {
            i1
        } else {
            gallop(&time[..i1], start, col_end_t)
        };
        let col = pyramid
            .range_min_max(data, start, end)
            .and_then(|(min, max)| {
                let first = data[start..end].iter().copied().find(|v| v.is_finite())?;
                let last = data[start..end]
                    .iter()
                    .rev()
                    .copied()
                    .find(|v| v.is_finite())?;
                Some(EnvelopeColumn {
                    min,
                    max,
                    first,
                    last,
                })
            });
        out.push(col);
        start = end;
    }
    Envelope::Columns(out)
}

/// First index `>= from` with `time[i] >= t`, searching outward from `from`.
/// Column boundaries are close together, so this touches only nearby memory
/// (a plain binary search over the whole tail thrashes the cache).
fn gallop(time: &[f64], from: usize, t: f64) -> usize {
    let n = time.len();
    if from >= n || time[from] >= t {
        return from.min(n);
    }
    let mut lo = from; // time[lo] < t
    let mut step = 1;
    let mut hi = from + 1;
    while hi < n && time[hi] < t {
        lo = hi;
        step *= 2;
        hi = from + step;
    }
    let hi = hi.min(n);
    lo + 1 + time[lo + 1..hi].partition_point(|&x| x < t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn gallop_matches_partition_point() {
        let time: Vec<f64> = (0..1000).map(|i| (i / 3) as f64).collect();
        for from in [0usize, 1, 5, 500, 998, 999, 1000] {
            for t in [-1.0, 0.0, 0.5, 10.0, 166.0, 332.9, 333.0, 400.0] {
                let expect =
                    from.min(time.len()) + time[from.min(time.len())..].partition_point(|&x| x < t);
                assert_eq!(gallop(&time, from, t), expect, "from {from} t {t}");
            }
        }
    }

    fn naive(data: &[f32], a: usize, b: usize) -> Option<(f32, f32)> {
        let v: Vec<f32> = data[a..b]
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .collect();
        if v.is_empty() {
            return None;
        }
        Some((
            v.iter().copied().fold(f32::INFINITY, f32::min),
            v.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        ))
    }

    #[test]
    fn single_spike_survives_million_points() {
        let n = 1_000_000;
        let time: Vec<f64> = (0..n).map(|i| i as f64 * 0.01).collect();
        let mut data = vec![0.0f32; n];
        data[654_321] = 99.0;
        data[123_457] = -42.0;
        let p = MinMaxPyramid::build(&data);
        let env = decimate(&p, &time, &data, 0.0, time[n - 1], 800);
        let Envelope::Columns(cols) = env else {
            panic!("expected columns")
        };
        assert_eq!(cols.len(), 800);
        let max = cols
            .iter()
            .flatten()
            .map(|c| c.max)
            .fold(f32::MIN, f32::max);
        let min = cols
            .iter()
            .flatten()
            .map(|c| c.min)
            .fold(f32::MAX, f32::min);
        assert_eq!(max, 99.0);
        assert_eq!(min, -42.0);
    }

    #[test]
    fn zoomed_in_returns_points_with_edge_samples() {
        let time: Vec<f64> = (0..100).map(f64::from).collect();
        let data: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let p = MinMaxPyramid::build(&data);
        let Envelope::Points(pts) = decimate(&p, &time, &data, 10.5, 20.5, 500) else {
            panic!("expected points")
        };
        assert_eq!(pts.first(), Some(&(10.0, 10.0)));
        assert_eq!(pts.last(), Some(&(21.0, 21.0)));
    }

    #[test]
    fn all_nan_columns_are_gaps() {
        let time: Vec<f64> = (0..10_000).map(f64::from).collect();
        let mut data: Vec<f32> = vec![1.0; 10_000];
        data[..5_000].fill(f32::NAN);
        let p = MinMaxPyramid::build(&data);
        let Envelope::Columns(cols) = decimate(&p, &time, &data, 0.0, 9_999.0, 100) else {
            panic!("expected columns")
        };
        assert!(cols[..49].iter().all(Option::is_none));
        assert!(cols[51..].iter().all(Option::is_some));
    }

    #[test]
    fn degenerate_inputs_are_empty() {
        let p = MinMaxPyramid::build(&[]);
        assert_eq!(
            decimate(&p, &[], &[], 0.0, 1.0, 10),
            Envelope::Points(vec![])
        );
        let p = MinMaxPyramid::build(&[1.0]);
        assert_eq!(
            decimate(&p, &[0.0], &[1.0], 1.0, 0.0, 10),
            Envelope::Points(vec![])
        );
    }

    proptest! {
        #[test]
        fn range_query_matches_naive(
            data in proptest::collection::vec(prop_oneof![9 => -1e6f32..1e6, 1 => Just(f32::NAN)], 1..3000),
            a in 0usize..3000, len in 0usize..3000,
        ) {
            let p = MinMaxPyramid::build(&data);
            let a = a % data.len();
            let b = (a + len).min(data.len());
            prop_assert_eq!(p.range_min_max(&data, a, b), naive(&data, a, b));
        }

        #[test]
        fn envelope_preserves_viewport_extremes(
            data in proptest::collection::vec(prop_oneof![9 => -1e3f32..1e3, 1 => Just(f32::NAN)], 2..5000),
            from in 0.0f64..1.0, span in 0.01f64..1.0, columns in 1usize..400,
        ) {
            let n = data.len();
            let time: Vec<f64> = (0..n).map(|i| i as f64).collect();
            let t0 = from * n as f64;
            let t1 = (t0 + span * n as f64).min(n as f64);
            prop_assume!(t1 > t0);
            let p = MinMaxPyramid::build(&data);
            let i0 = time.partition_point(|&t| t < t0);
            let i1 = time.partition_point(|&t| t <= t1);
            let expected = naive(&data, i0, i1.max(i0));
            let got = match decimate(&p, &time, &data, t0, t1, columns) {
                Envelope::Columns(cols) => {
                    let v: Vec<_> = cols.into_iter().flatten().collect();
                    (!v.is_empty()).then(|| (
                        v.iter().map(|c| c.min).fold(f32::INFINITY, f32::min),
                        v.iter().map(|c| c.max).fold(f32::NEG_INFINITY, f32::max),
                    ))
                }
                Envelope::Points(pts) => {
                    // Points include one edge sample on each side; restrict to the viewport.
                    let inside: Vec<f32> = pts.iter()
                        .filter(|(t, v)| *t >= t0 && *t <= t1 && v.is_finite())
                        .map(|(_, v)| *v).collect();
                    (!inside.is_empty()).then(|| (
                        inside.iter().copied().fold(f32::INFINITY, f32::min),
                        inside.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                    ))
                }
            };
            prop_assert_eq!(got, expected);
        }
    }
}
