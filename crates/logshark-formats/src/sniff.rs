use std::ops::Range;

use crate::number;
use crate::table::{fields, line_str};

/// Detected text dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dialect {
    pub delimiter: u8,
    pub decimal_comma: bool,
    /// Most common field count in the data region.
    pub columns: usize,
}

const CANDIDATES: [u8; 4] = *b",;\t|";
const SAMPLE_LINES: usize = 200;

/// Pick the delimiter whose field counts are most consistent and whose fields
/// look most numeric across the sampled data region.
pub fn sniff(text: &str, lines: &[Range<usize>]) -> Option<Dialect> {
    let sample: Vec<&str> = lines
        .iter()
        .map(|r| line_str(text, r))
        .filter(|l| !l.trim().is_empty())
        .take(SAMPLE_LINES)
        .collect();
    if sample.is_empty() {
        return None;
    }
    // Data usually dominates the tail of the sample; skip preamble-heavy head.
    let tail_start = sample.len() / 3;
    let tail = &sample[tail_start..];

    let mut best: Option<(f64, Dialect)> = None;
    for &d in &CANDIDATES {
        let counts: Vec<usize> = tail.iter().map(|l| fields(l, d).count()).collect();
        let Some(mode) = mode(&counts) else { continue };
        if mode < 2 {
            continue;
        }
        let consistent = counts.iter().filter(|&&c| c == mode).count() as f64 / counts.len() as f64;

        let decimal_comma = d != b',' && prefers_decimal_comma(tail, d);
        let (mut num, mut total) = (0usize, 0usize);
        for l in tail {
            for f in fields(l, d) {
                if f.trim().is_empty() {
                    continue;
                }
                total += 1;
                if number::is_numeric(f, decimal_comma) {
                    num += 1;
                }
            }
        }
        let numeric = if total == 0 {
            0.0
        } else {
            num as f64 / total as f64
        };
        // Slight preference for more columns breaks ties between equally clean candidates.
        let score = consistent * (0.25 + numeric) * (1.0 + (mode as f64).ln() * 0.01);
        let dialect = Dialect {
            delimiter: d,
            decimal_comma,
            columns: mode,
        };
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, dialect));
        }
    }
    best.map(|(_, d)| d)
}

fn prefers_decimal_comma(lines: &[&str], delimiter: u8) -> bool {
    let (mut comma, mut dot) = (0usize, 0usize);
    for l in lines {
        for f in fields(l, delimiter) {
            let f = f.trim();
            let digits_around = |sep: char| {
                f.split_once(sep).is_some_and(|(a, b)| {
                    let a = a.trim_start_matches(['-', '+']);
                    !a.is_empty()
                        && !b.is_empty()
                        && a.bytes().all(|c| c.is_ascii_digit())
                        && b.bytes().all(|c| c.is_ascii_digit())
                })
            };
            if digits_around(',') {
                comma += 1;
            } else if digits_around('.') {
                dot += 1;
            }
        }
    }
    comma > dot
}

fn mode(values: &[usize]) -> Option<usize> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mut best = None;
    let mut best_n = 0;
    let mut i = 0;
    while i < sorted.len() {
        let v = sorted[i];
        let n = sorted[i..].iter().take_while(|&&x| x == v).count();
        if n > best_n || (n == best_n && best.is_some_and(|b| v > b)) {
            best = Some(v);
            best_n = n;
        }
        i += n;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::split_lines;

    fn sniff_str(s: &str) -> Dialect {
        sniff(s, &split_lines(s)).unwrap()
    }

    #[test]
    fn detects_comma() {
        let d = sniff_str("Time,RPM,Boost\n0.0,1000,1.5\n0.1,1100,1.6\n");
        assert_eq!(d.delimiter, b',');
        assert!(!d.decimal_comma);
        assert_eq!(d.columns, 3);
    }

    #[test]
    fn detects_semicolon_with_decimal_comma() {
        let d = sniff_str("Time;RPM;Boost\n0,00;1000;1,5\n0,10;1100;1,6\n0,20;1200;1,7\n");
        assert_eq!(d.delimiter, b';');
        assert!(d.decimal_comma);
    }

    #[test]
    fn detects_tab() {
        let d = sniff_str("Time\tRPM\n0\t1000\n1\t2000\n");
        assert_eq!(d.delimiter, b'\t');
    }

    #[test]
    fn tolerates_preamble() {
        let s =
            "Log created by Tool v1\nVehicle: Car\n\nTime,RPM,Boost\n0,1,2\n1,2,3\n2,3,4\n3,4,5\n";
        assert_eq!(sniff_str(s).delimiter, b',');
    }
}
