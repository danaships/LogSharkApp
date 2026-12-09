//! Log parsers and format auto-detection.
//!
//! Entry points: [`parse_bytes`] for in-memory data and [`load_path`] for files.
//! Parsing reports progress through [`Progress`] and can be cancelled.
//!
//! Current scope: generic delimited text (CSV/TSV/semicolon/pipe) with
//! delimiter sniffing, preamble + header + optional units-row detection, unit
//! extraction, decimal commas, legacy encodings and time columns in s/ms/µs or
//! clock timestamps. Tool-specific profiles arrive in milestone 6.

mod decode;
mod error;
mod header;
mod number;
mod progress;
mod sniff;
mod table;
mod time;

use std::path::Path;

use logshark_core::{Channel, ChannelId, Log, LogId, SourceInfo};

pub use error::ParseError;
pub use header::split_unit;
pub use progress::Progress;
pub use sniff::Dialect;

/// Parse a log file from disk.
pub fn load_path(path: &Path, id: LogId, progress: &Progress) -> Result<Log, ParseError> {
    let bytes = std::fs::read(path).map_err(|e| ParseError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    let mut log = parse_bytes(&bytes, id, progress)?;
    log.source.path = Some(path.to_path_buf());
    Ok(log)
}

/// Parse a delimited-text log from bytes using auto-detection.
pub fn parse_bytes(bytes: &[u8], id: LogId, progress: &Progress) -> Result<Log, ParseError> {
    progress.set_total(bytes.len() as u64);
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(ParseError::Empty);
    }
    let decoded = decode::decode(bytes);
    let text = decoded.text.as_ref();
    progress.check_cancel()?;

    let lines = table::split_lines(text);
    let dialect = sniff::sniff(text, &lines).ok_or(ParseError::NoDelimiter)?;
    let layout = header::locate(text, &lines, &dialect)?;
    progress.check_cancel()?;

    let ncols = layout.columns.len();
    let time_col = time::find_time_column(&layout.columns);
    let data_lines = &lines[layout.first_data_line..];
    let parsed = table::parse_columns(text, data_lines, &dialect, ncols, time_col, progress)?;

    let mut warnings = Vec::new();
    if decoded.encoding != "UTF-8" {
        warnings.push(format!("Decoded as {}", decoded.encoding));
    }
    if parsed.short_rows > 0 {
        warnings.push(format!(
            "{} row(s) had fewer cells than the header; missing cells left empty",
            parsed.short_rows
        ));
    }

    let time_info = time::resolve(
        time_col.and_then(|i| layout.columns.get(i)),
        parsed.time,
        parsed.clock_cells,
        parsed.rows,
    )?;
    warnings.extend(time_info.warnings);

    let mut channels = Vec::with_capacity(ncols);
    for (spec, column) in layout.columns.iter().zip(parsed.cells) {
        match column {
            table::Column::Numeric(data) => {
                let id = ChannelId(channels.len() as u32);
                channels.push(Channel::new(
                    id,
                    spec.original.clone(),
                    spec.name.clone(),
                    spec.unit.clone(),
                    data,
                ));
            }
            table::Column::Text => {
                warnings.push(format!("Skipped text column '{}'", spec.original));
            }
            table::Column::Time => {}
        }
    }
    if channels.is_empty() {
        return Err(ParseError::NoNumericColumns);
    }

    let source = SourceInfo {
        path: None,
        format: "Generic CSV".into(),
        encoding: decoded.encoding.into(),
        file_size: bytes.len() as u64,
        warnings,
    };
    progress.finish();
    Log::new(id, source, time_info.time, channels, layout.meta).map_err(ParseError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use logshark_core::Quantity;

    fn parse(s: &str) -> Result<Log, ParseError> {
        parse_bytes(s.as_bytes(), LogId(0), &Progress::new())
    }

    #[test]
    fn parses_basic_csv() {
        let log =
            parse("Time (s),RPM,Boost (psi)\n0.0,1000,1.5\n0.1,1100,\n0.2,1200,2.5\n").unwrap();
        assert_eq!(log.rows(), 3);
        assert_eq!(log.channels.len(), 2);
        assert_eq!(log.time, vec![0.0, 0.1, 0.2]);
        let boost = &log.channels[1];
        assert_eq!(boost.display_name, "Boost");
        assert_eq!(boost.unit.quantity, Quantity::Pressure);
        assert!(boost.data[1].is_nan());
        assert!(log.source.warnings.is_empty(), "{:?}", log.source.warnings);
    }

    #[test]
    fn parses_european_semicolon_csv() {
        let log = parse(
            "Zeit;Drehzahl;Ladedruck [mbar]\n0,00;850;1013,2\n0,05;900;1020,5\n0,10;950;1030,0\n",
        )
        .unwrap();
        assert_eq!(log.rows(), 3);
        assert!((log.time[1] - 0.05).abs() < 1e-12);
        assert!((log.channels[1].data[0] - 1013.2).abs() < 1e-3);
        assert_eq!(log.channels[1].unit.symbol, "mbar");
    }

    #[test]
    fn skips_text_columns_and_footer() {
        let log = parse(
            "Time,Mode,RPM\n0,Open Loop,1000\n1,Closed Loop,1100\n2,Closed Loop,1200\nEnd of log\n",
        )
        .unwrap();
        assert_eq!(log.rows(), 3);
        assert_eq!(log.channels.len(), 1);
        assert!(log.source.warnings.iter().any(|w| w.contains("Mode")));
    }

    #[test]
    fn reports_errors_instead_of_panicking() {
        assert_eq!(parse("").unwrap_err(), ParseError::Empty);
        assert!(parse("just some prose\nwithout data\n").is_err());
        assert!(parse("Time,RPM\n").is_err());
    }

    #[test]
    fn cancellation_is_reported() {
        let p = Progress::new();
        p.cancel();
        let r = parse_bytes(b"Time,RPM\n0,1\n1,2\n2,3\n", LogId(0), &p);
        assert_eq!(r.unwrap_err(), ParseError::Cancelled);
    }

    proptest::proptest! {
        #[test]
        fn never_panics_on_arbitrary_bytes(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..2048)) {
            let _ = parse_bytes(&bytes, LogId(0), &Progress::new());
        }

        #[test]
        fn never_panics_on_csvish_text(s in "[0-9a-z,;\\t\\.\\-\" \\n:()]{0,800}") {
            let _ = parse(&s);
        }
    }
}
