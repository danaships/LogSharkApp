//! Per-frame geometry cost: decimate + build polylines for several traces of a
//! 1M-sample log, over a zoom sweep. This is the CPU work the chart does per
//! frame before handing paths to the GPU.
//!
//! ```text
//! cargo run -p logshark-render --release --example frame_geometry
//! ```

use std::time::Instant;

use logshark_render::geometry::{Mapping, padded, polylines, visible_range};
use logshark_render::pyramid::{MinMaxPyramid, decimate};

fn main() {
    const N: usize = 1_000_000;
    const TRACES: usize = 8;
    const COLUMNS: usize = 2560; // 1280 logical px at 2x
    const FRAMES: usize = 600;

    let time: Vec<f64> = (0..N).map(|i| i as f64 * 0.01).collect();
    let channels: Vec<Vec<f32>> = (0..TRACES)
        .map(|k| {
            (0..N)
                .map(|i| {
                    let t = i as f32 * 0.01;
                    (t * (0.05 + k as f32 * 0.01)).sin() * 100.0
                        + ((i * 2_654_435_761) % 1000) as f32 * 0.01
                })
                .collect()
        })
        .collect();

    let t_build = Instant::now();
    let pyramids: Vec<MinMaxPyramid> = channels.iter().map(|d| MinMaxPyramid::build(d)).collect();
    println!(
        "pyramid build: {:.1} ms for {TRACES} × {N} samples ({} KB each)",
        t_build.elapsed().as_secs_f64() * 1000.0,
        pyramids[0].memory_bytes() / 1024
    );

    let full = time[N - 1];
    let mut frame_ms = Vec::with_capacity(FRAMES);
    let mut vertices = 0usize;
    for f in 0..FRAMES {
        // Sweep from full view down to ~2 s and back, panning as we go.
        let phase = (f as f64 / FRAMES as f64 * std::f64::consts::TAU).cos() * 0.5 + 0.5;
        let span = 2.0 + (full - 2.0) * phase;
        let center = full * 0.5 + (f as f64 * 0.37).sin() * (full - span) * 0.5;
        let (t0, t1) = (center - span / 2.0, center + span / 2.0);

        let start = Instant::now();
        vertices = 0;
        for (data, p) in channels.iter().zip(&pyramids) {
            let (lo, hi) = visible_range(p, &time, data, t0, t1).unwrap_or((0.0, 1.0));
            let (y_min, y_max) = padded(f64::from(lo), f64::from(hi), 0.05);
            let m = Mapping {
                t0,
                t1,
                y_min,
                y_max,
                left: 0.0,
                top: 0.0,
                width: 1280.0,
                height: 400.0,
            };
            let env = decimate(p, &time, data, t0, t1, COLUMNS);
            vertices += polylines(&env, &m).iter().map(Vec::len).sum::<usize>();
        }
        frame_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    frame_ms.sort_by(f64::total_cmp);
    let pct = |p: f64| frame_ms[((frame_ms.len() - 1) as f64 * p) as usize];
    println!(
        "geometry per frame ({TRACES} traces, {COLUMNS} columns): p50 {:.2} ms, p95 {:.2} ms, p99 {:.2} ms, max {:.2} ms (~{vertices} vertices)",
        pct(0.5),
        pct(0.95),
        pct(0.99),
        pct(1.0)
    );
}
