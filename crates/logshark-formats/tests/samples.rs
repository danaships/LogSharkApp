//! Parse every committed sample log end to end.

use std::path::PathBuf;

use logshark_core::{LogId, Quantity};
use logshark_formats::{Progress, load_path};

fn sample(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples")
        .join(name)
}

#[test]
fn street_session_us_csv() {
    let log = load_path(&sample("street_session.csv"), LogId(0), &Progress::new()).unwrap();
    assert_eq!(log.rows(), 12_000);
    assert_eq!(log.channels.len(), 14);
    assert!((log.sample_rate_hz().unwrap() - 20.0).abs() < 1e-6);
    let boost = log
        .channels
        .iter()
        .find(|c| c.display_name == "Boost")
        .unwrap();
    assert_eq!(boost.unit.quantity, Quantity::Pressure);
    // Synthetic dropouts in AFR become NaN, never zero.
    let afr = log
        .channels
        .iter()
        .find(|c| c.display_name == "AFR")
        .unwrap();
    assert!(afr.stats.valid < log.rows());
    assert!(afr.stats.min > 9.0);
    assert_eq!(
        log.meta.get("Vehicle").map(String::as_str),
        Some("Synthetic Turbo I4")
    );
    assert!(log.source.warnings.is_empty(), "{:?}", log.source.warnings);
}

#[test]
fn euro_semicolon_decimal_comma() {
    let log = load_path(&sample("euro_semicolon.csv"), LogId(0), &Progress::new()).unwrap();
    assert_eq!(log.rows(), 6_000);
    assert!((log.sample_rate_hz().unwrap() - 50.0).abs() < 1e-6);
    let lambda = log
        .channels
        .iter()
        .find(|c| c.display_name == "Lambda")
        .unwrap();
    assert!(lambda.stats.min > 0.6 && lambda.stats.max < 1.6);
    let iat = log
        .channels
        .iter()
        .find(|c| c.display_name.starts_with("Ansaug"))
        .unwrap();
    assert_eq!(iat.unit.symbol, "°C");
}

#[test]
fn tsv_with_units_row_and_ms_time() {
    let log = load_path(&sample("timestamped_ms.tsv"), LogId(0), &Progress::new()).unwrap();
    assert_eq!(log.rows(), 4_000);
    assert_eq!(log.time[0], 0.0, "time is rebased to start at zero");
    assert!((log.sample_rate_hz().unwrap() - 25.0).abs() < 1e-6);
    let map = log
        .channels
        .iter()
        .find(|c| c.display_name == "MAP")
        .unwrap();
    assert_eq!(map.unit.symbol, "kPa");
}

#[test]
fn pull_is_monotonic() {
    let log = load_path(&sample("pull_3rd_gear.csv"), LogId(0), &Progress::new()).unwrap();
    assert!(log.time.windows(2).all(|w| w[1] >= w[0]));
}

#[test]
fn missing_file_is_an_error_not_a_panic() {
    let err = load_path(&sample("does-not-exist.csv"), LogId(0), &Progress::new()).unwrap_err();
    assert!(err.to_string().contains("Couldn't read"));
}
