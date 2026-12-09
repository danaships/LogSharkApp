//! Parse-time harness.
//!
//! ```text
//! cargo run -p gen-samples --release -- --large
//! cargo run -p logshark-formats --release --example parse_timing -- samples/large_1m.csv
//! ```

use std::time::Instant;

use logshark_core::LogId;
use logshark_formats::{Progress, load_path};

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: parse_timing <log file> [runs]");
        std::process::exit(2);
    };
    let runs: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    let mut times = Vec::with_capacity(runs);
    for run in 0..runs {
        let start = Instant::now();
        match load_path(std::path::Path::new(&path), LogId(0), &Progress::new()) {
            Ok(log) => {
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                times.push(ms);
                println!(
                    "run {run}: {ms:.0} ms — {} rows × {} channels, {:.1} MB",
                    log.rows(),
                    log.channels.len(),
                    log.source.file_size as f64 / 1e6
                );
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
    }
    times.sort_by(f64::total_cmp);
    if let Some(best) = times.first() {
        println!(
            "best {best:.0} ms, median {:.0} ms on {} threads",
            times[times.len() / 2],
            rayon_threads()
        );
    }
}

fn rayon_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}
