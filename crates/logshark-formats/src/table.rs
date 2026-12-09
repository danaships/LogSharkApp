use std::ops::Range;

use rayon::prelude::*;

use crate::number::{Cell, parse_cell};
use crate::sniff::Dialect;
use crate::{ParseError, Progress, time};

/// Byte ranges of every line (without the line terminator). Empty lines kept so
/// indices stay meaningful for error messages.
pub fn split_lines(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 64 + 1);
    let mut start = 0;
    for nl in memchr::memchr_iter(b'\n', bytes) {
        let mut end = nl;
        if end > start && bytes[end - 1] == b'\r' {
            end -= 1;
        }
        out.push(start..end);
        start = nl + 1;
    }
    if start < bytes.len() {
        let mut end = bytes.len();
        if bytes[end - 1] == b'\r' {
            end -= 1;
        }
        out.push(start..end);
    }
    out
}

pub fn line_str<'a>(text: &'a str, r: &Range<usize>) -> &'a str {
    text.get(r.clone()).unwrap_or("")
}

/// Split one line into fields. Handles `"quoted, fields"`; the outer quotes
/// are removed but doubled quotes are not unescaped (see [`unquote`]).
pub fn fields(line: &str, delimiter: u8) -> Fields<'_> {
    Fields {
        line,
        pos: 0,
        delimiter,
        done: false,
    }
}

pub struct Fields<'a> {
    line: &'a str,
    pos: usize,
    delimiter: u8,
    done: bool,
}

impl<'a> Iterator for Fields<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.done {
            return None;
        }
        let bytes = self.line.as_bytes();
        let rest = &bytes[self.pos..];
        let lead = rest.iter().take_while(|b| **b == b' ').count();
        if rest.get(lead) == Some(&b'"') {
            let qstart = self.pos + lead + 1;
            let mut i = qstart;
            while i < bytes.len() {
                if bytes[i] == b'"' {
                    if bytes.get(i + 1) == Some(&b'"') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            let field = self.line.get(qstart..i).unwrap_or("");
            // Skip to next delimiter after the closing quote.
            match memchr::memchr(self.delimiter, &bytes[i.min(bytes.len())..]) {
                Some(off) => self.pos = i + off + 1,
                None => self.done = true,
            }
            return Some(field);
        }
        match memchr::memchr(self.delimiter, rest) {
            Some(off) => {
                let field = self.line.get(self.pos..self.pos + off).unwrap_or("");
                self.pos += off + 1;
                Some(field)
            }
            None => {
                self.done = true;
                Some(self.line.get(self.pos..).unwrap_or(""))
            }
        }
    }
}

pub fn unquote(field: &str) -> String {
    field.trim().replace("\"\"", "\"")
}

/// Parsed data for one source column.
#[derive(Debug, Clone)]
pub enum Column {
    Numeric(Vec<f32>),
    /// Mostly non-numeric; dropped from the log with a warning.
    Text,
    /// The resolved time column (stored separately in [`Columns::time`]).
    Time,
}

pub struct Columns {
    pub cells: Vec<Column>,
    /// Raw time values (in the column's own unit) when a time column was given.
    pub time: Option<Vec<f64>>,
    /// How many time cells were clock/date timestamps rather than numbers.
    pub clock_cells: usize,
    pub short_rows: usize,
    pub rows: usize,
}

struct Chunk {
    cols: Vec<Vec<f32>>,
    time: Vec<f64>,
    text: Vec<usize>,
    num: Vec<usize>,
    clock: usize,
    short_rows: usize,
}

const CHUNK_LINES: usize = 32 * 1024;

/// Parse data lines into columns, in parallel chunks. Lines with no numeric
/// cell at all (footers, repeated headers) are skipped.
pub fn parse_columns(
    text: &str,
    lines: &[Range<usize>],
    dialect: &Dialect,
    ncols: usize,
    time_col: Option<usize>,
    progress: &Progress,
) -> Result<Columns, ParseError> {
    let chunks: Vec<Result<Chunk, ParseError>> = lines
        .par_chunks(CHUNK_LINES)
        .map(|chunk| {
            progress.check_cancel()?;
            let out = parse_chunk(text, chunk, dialect, ncols, time_col);
            let bytes: usize = chunk.iter().map(|r| r.len() + 1).sum();
            progress.add(bytes as u64);
            Ok(out)
        })
        .collect();

    let mut rows = 0;
    let mut parts = Vec::with_capacity(chunks.len());
    for c in chunks {
        let c = c?;
        rows += c.time.len().max(c.cols.first().map_or(0, Vec::len));
        parts.push(c);
    }
    if rows == 0 {
        return Err(ParseError::NoRows);
    }

    let mut text_counts = vec![0usize; ncols];
    let mut num_counts = vec![0usize; ncols];
    let mut clock_cells = 0;
    let mut short_rows = 0;
    let mut cols: Vec<Vec<f32>> = (0..ncols).map(|_| Vec::with_capacity(rows)).collect();
    let mut time = time_col.map(|_| Vec::with_capacity(rows));
    for part in parts {
        for (i, c) in part.cols.into_iter().enumerate() {
            if let Some(dst) = cols.get_mut(i) {
                dst.extend_from_slice(&c);
            }
        }
        if let Some(t) = time.as_mut() {
            t.extend_from_slice(&part.time);
        }
        for i in 0..ncols {
            text_counts[i] += part.text[i];
            num_counts[i] += part.num[i];
        }
        clock_cells += part.clock;
        short_rows += part.short_rows;
    }

    let cells = cols
        .into_iter()
        .enumerate()
        .map(|(i, data)| {
            if Some(i) == time_col {
                Column::Time
            } else if text_counts[i] > num_counts[i] {
                Column::Text
            } else {
                Column::Numeric(data)
            }
        })
        .collect();

    Ok(Columns {
        cells,
        time,
        clock_cells,
        short_rows,
        rows,
    })
}

fn parse_chunk(
    text: &str,
    lines: &[Range<usize>],
    dialect: &Dialect,
    ncols: usize,
    time_col: Option<usize>,
) -> Chunk {
    let mut cols: Vec<Vec<f32>> = (0..ncols)
        .map(|_| Vec::with_capacity(lines.len()))
        .collect();
    let mut time = Vec::with_capacity(if time_col.is_some() { lines.len() } else { 0 });
    let mut text_c = vec![0usize; ncols];
    let mut num_c = vec![0usize; ncols];
    let mut clock = 0;
    let mut short_rows = 0;
    let mut row = vec![f32::NAN; ncols];
    let mut text_hits: Vec<usize> = Vec::with_capacity(ncols);

    for r in lines {
        let line = line_str(text, r);
        if line.trim().is_empty() {
            continue;
        }
        row.fill(f32::NAN);
        let mut any_num = false;
        let mut n = 0;
        let mut t = f64::NAN;
        text_hits.clear();
        for (i, f) in fields(line, dialect.delimiter).enumerate().take(ncols) {
            n = i + 1;
            if Some(i) == time_col {
                match time::parse_time_cell(f, dialect.decimal_comma) {
                    Some((v, is_clock)) => {
                        t = v;
                        any_num = true;
                        if is_clock {
                            clock += 1;
                        }
                    }
                    None => text_hits.push(i),
                }
                continue;
            }
            match parse_cell(f, dialect.decimal_comma) {
                Cell::Num(v) => {
                    row[i] = v as f32;
                    any_num = true;
                }
                Cell::Empty => {}
                Cell::Text => text_hits.push(i),
            }
        }
        if !any_num {
            continue;
        }
        if n < ncols {
            short_rows += 1;
        }
        for &i in &text_hits {
            text_c[i] += 1;
        }
        for (i, v) in row.iter().enumerate() {
            if v.is_finite() {
                num_c[i] += 1;
            }
            cols[i].push(*v);
        }
        if time_col.is_some() {
            if let Some(tc) = time_col.filter(|tc| t.is_finite() && *tc < ncols) {
                num_c[tc] += 1;
            }
            time.push(t);
        }
    }
    Chunk {
        cols,
        time,
        text: text_c,
        num: num_c,
        clock,
        short_rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_lines_with_crlf() {
        let s = "a\r\nb\n\nc";
        let lines: Vec<&str> = split_lines(s).iter().map(|r| line_str(s, r)).collect();
        assert_eq!(lines, vec!["a", "b", "", "c"]);
    }

    #[test]
    fn splits_quoted_fields() {
        let f: Vec<&str> = fields(r#"1,"Boost, psi",3"#, b',').collect();
        assert_eq!(f, vec!["1", "Boost, psi", "3"]);
        let f: Vec<&str> = fields("a,,b,", b',').collect();
        assert_eq!(f, vec!["a", "", "b", ""]);
    }
}
