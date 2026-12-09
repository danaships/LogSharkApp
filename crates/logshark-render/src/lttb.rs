//! Largest-Triangle-Three-Buckets downsampling (Steinarsson 2013).
//!
//! Used where visual shape matters more than exact extremes (sparklines).
//! NaN samples are skipped.

/// Downsample `(x, y)` to at most `threshold` points. Returns indices into the
/// input, in increasing order.
pub fn lttb_indices(x: &[f64], y: &[f32], threshold: usize) -> Vec<usize> {
    let valid: Vec<usize> = (0..x.len().min(y.len()))
        .filter(|&i| y[i].is_finite() && x[i].is_finite())
        .collect();
    let n = valid.len();
    if threshold >= n || threshold < 3 {
        return valid;
    }
    let mut out = Vec::with_capacity(threshold);
    out.push(valid[0]);
    let bucket = (n - 2) as f64 / (threshold - 2) as f64;
    let mut a = 0usize; // index into `valid`
    for i in 0..threshold - 2 {
        let start = ((i as f64 * bucket) as usize + 1).min(n - 1);
        let end = (((i + 1) as f64 * bucket) as usize + 1).min(n - 1);
        let next_start = end;
        let next_end = (((i + 2) as f64 * bucket) as usize + 1).min(n);
        let (mut avg_x, mut avg_y, mut cnt) = (0.0f64, 0.0f64, 0usize);
        for &j in &valid[next_start..next_end.max(next_start + 1).min(n)] {
            avg_x += x[j];
            avg_y += f64::from(y[j]);
            cnt += 1;
        }
        if cnt > 0 {
            avg_x /= cnt as f64;
            avg_y /= cnt as f64;
        }
        let (ax, ay) = (x[valid[a]], f64::from(y[valid[a]]));
        let mut best = start;
        let mut best_area = -1.0;
        for k in start..end.max(start + 1).min(n) {
            let (bx, by) = (x[valid[k]], f64::from(y[valid[k]]));
            let area = ((ax - avg_x) * (by - ay) - (ax - bx) * (avg_y - ay)).abs();
            if area > best_area {
                best_area = area;
                best = k;
            }
        }
        out.push(valid[best]);
        a = best;
    }
    if let Some(&last) = valid.last() {
        out.push(last);
    }
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_endpoints_and_peak() {
        let x: Vec<f64> = (0..1000).map(f64::from).collect();
        let mut y: Vec<f32> = vec![0.0; 1000];
        y[500] = 100.0;
        let idx = lttb_indices(&x, &y, 50);
        assert!(idx.len() <= 50);
        assert_eq!(idx.first(), Some(&0));
        assert_eq!(idx.last(), Some(&999));
        assert!(idx.contains(&500));
        assert!(idx.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn small_inputs_pass_through_without_nan() {
        let idx = lttb_indices(&[0.0, 1.0, 2.0], &[1.0, f32::NAN, 3.0], 10);
        assert_eq!(idx, vec![0, 2]);
    }
}
