use std::collections::BTreeMap;
use std::ops::Range;

use logshark_core::{Quantity, Unit};

use crate::ParseError;
use crate::number::is_numeric;
use crate::sniff::Dialect;
use crate::table::{fields, line_str, unquote};

/// One source column as described by the header.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSpec {
    /// Header cell exactly as written (outer quotes removed).
    pub original: String,
    /// Display name with any `(unit)` / `[unit]` suffix stripped, de-duplicated.
    pub name: String,
    pub unit: Unit,
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub columns: Vec<ColumnSpec>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub header_line: Option<usize>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub units_line: Option<usize>,
    pub first_data_line: usize,
    /// `key: value` pairs found above the header.
    pub meta: BTreeMap<String, String>,
}

const CONFIRM_ROWS: usize = 3;

/// Locate the header row, optional units row, preamble metadata and first data row.
pub fn locate(text: &str, lines: &[Range<usize>], dialect: &Dialect) -> Result<Layout, ParseError> {
    let ncols = dialect.columns;
    let row =
        |i: usize| -> Vec<&str> { fields(line_str(text, &lines[i]), dialect.delimiter).collect() };
    let numeric_frac = |cells: &[&str]| -> f64 {
        let non_empty: Vec<&&str> = cells.iter().filter(|c| !c.trim().is_empty()).collect();
        if non_empty.is_empty() {
            return 0.0;
        }
        non_empty
            .iter()
            .filter(|c| is_numeric(c, dialect.decimal_comma))
            .count() as f64
            / non_empty.len() as f64
    };
    let is_data = |i: usize| -> bool {
        let cells = row(i);
        cells.len() + 1 >= ncols && numeric_frac(&cells) >= 0.5
    };

    // First data line: a numeric-looking line confirmed by the next few non-empty lines.
    let non_empty: Vec<usize> = (0..lines.len())
        .filter(|&i| !line_str(text, &lines[i]).trim().is_empty())
        .collect();
    let mut first_data = None;
    for (k, &i) in non_empty.iter().enumerate() {
        if !is_data(i) {
            continue;
        }
        let confirm = non_empty[k + 1..].iter().take(CONFIRM_ROWS);
        let total = confirm.clone().count();
        let ok = confirm.filter(|&&j| is_data(j)).count();
        // Majority rule: a footer line right after the data must not hide it.
        if ok * 3 >= total * 2 {
            first_data = Some((k, i));
            break;
        }
    }
    let Some((data_k, first_data_line)) = first_data else {
        return Err(ParseError::NoHeader);
    };

    // Header / units: walk upward over non-empty, mostly-text lines of full width.
    let above: Vec<usize> = non_empty[..data_k].to_vec();
    let is_wide_text = |i: usize| {
        let cells = row(i);
        cells.len() + 1 >= ncols && cells.len() >= 2 && numeric_frac(&cells) < 0.5
    };
    let mut header_line = None;
    let mut units_line = None;
    if let Some(&last) = above.last()
        && is_wide_text(last)
    {
        let prev = above.len().checked_sub(2).map(|p| above[p]);
        match prev {
            Some(p) if is_wide_text(p) && looks_like_units_row(&row(last)) => {
                header_line = Some(p);
                units_line = Some(last);
            }
            _ => header_line = Some(last),
        }
    }

    let header_cells: Vec<String> = match header_line {
        Some(h) => row(h).into_iter().map(unquote).collect(),
        None => Vec::new(),
    };
    let units_cells: Vec<String> = match units_line {
        Some(u) => row(u).into_iter().map(unquote).collect(),
        None => Vec::new(),
    };

    let mut columns = Vec::with_capacity(ncols);
    for i in 0..ncols {
        let original = header_cells
            .get(i)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Column {}", i + 1));
        let (name, unit_str) = split_unit(&original);
        let unit = match (unit_str, units_cells.get(i).map(|s| strip_brackets(s))) {
            (Some(u), _) => Unit::parse(u),
            (None, Some(u)) if !u.is_empty() => Unit::parse(u),
            _ => Unit::none(),
        };
        let name = name.to_string();
        columns.push(ColumnSpec {
            original,
            name,
            unit,
        });
    }
    dedupe_names(&mut columns);

    let meta_end = header_line.unwrap_or(first_data_line);
    let mut meta = BTreeMap::new();
    for i in non_empty.iter().copied().take_while(|&i| i < meta_end) {
        let line = line_str(text, &lines[i]).trim();
        if let Some((k, v)) = split_meta(line, dialect.delimiter) {
            meta.insert(k, v);
        }
    }

    Ok(Layout {
        columns,
        header_line,
        units_line,
        first_data_line,
        meta,
    })
}

/// `"Boost (psi)"` → `("Boost", Some("psi"))`; also `[unit]`.
pub fn split_unit(header: &str) -> (&str, Option<&str>) {
    let h = header.trim();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if h.ends_with(close)
            && let Some(start) = h.rfind(open)
        {
            let unit = h[start + 1..h.len() - 1].trim();
            let name = h[..start].trim_end();
            if !name.is_empty() && !unit.is_empty() && unit.len() <= 16 {
                return (name, Some(unit));
            }
        }
    }
    (h, None)
}

fn strip_brackets(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('(')
        .and_then(|x| x.strip_suffix(')'))
        .or_else(|| s.strip_prefix('[').and_then(|x| x.strip_suffix(']')))
        .unwrap_or(s)
        .trim()
}

fn looks_like_units_row(cells: &[&str]) -> bool {
    let non_empty: Vec<&str> = cells
        .iter()
        .map(|c| strip_brackets(c))
        .filter(|c| !c.is_empty())
        .collect();
    if non_empty.is_empty() {
        return true;
    }
    let known = non_empty
        .iter()
        .filter(|c| Unit::parse(c).quantity != Quantity::Unknown)
        .count();
    let short = non_empty.iter().filter(|c| c.chars().count() <= 8).count();
    known * 3 >= non_empty.len() && short * 4 >= non_empty.len() * 3
}

fn dedupe_names(cols: &mut [ColumnSpec]) {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for c in cols.iter_mut() {
        let n = seen.entry(c.name.to_lowercase()).or_insert(0);
        *n += 1;
        if *n > 1 {
            c.name = format!("{} ({})", c.name, n);
        }
    }
}

fn split_meta(line: &str, delimiter: u8) -> Option<(String, String)> {
    let line = line.trim_matches(|c: char| c == '"' || c.is_whitespace());
    if let Some((k, v)) = line.split_once(':') {
        let (k, v) = (
            k.trim(),
            v.trim().trim_matches(char::from(delimiter)).trim(),
        );
        if !k.is_empty() && k.len() <= 64 && !v.is_empty() {
            return Some((k.to_string(), v.to_string()));
        }
    }
    let mut f = fields(line, delimiter)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let k = f.next()?;
    let v: Vec<&str> = f.collect();
    if v.is_empty() || k.len() > 64 {
        return None;
    }
    Some((k.trim_end_matches(':').to_string(), v.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sniff::sniff;
    use crate::table::split_lines;

    fn layout(s: &str) -> Layout {
        let lines = split_lines(s);
        let d = sniff(s, &lines).unwrap();
        locate(s, &lines, &d).unwrap()
    }

    #[test]
    fn extracts_units_from_header() {
        let l = layout("Time (s),Boost (psi),RPM [rpm],Knock\n0,1,2,3\n1,2,3,4\n2,3,4,5\n");
        assert_eq!(l.header_line, Some(0));
        assert_eq!(l.first_data_line, 1);
        assert_eq!(l.columns[1].name, "Boost");
        assert_eq!(l.columns[1].unit.symbol, "psi");
        assert_eq!(l.columns[2].unit.symbol, "rpm");
        assert!(l.columns[3].unit.is_empty());
    }

    #[test]
    fn detects_units_row_and_preamble() {
        let s = "Device: Logger X\nFirmware: 1.2\n\nTime,Boost,IAT,RPM\ns,psi,°F,rpm\n0,1,2,3\n1,2,3,4\n2,3,4,5\n";
        let l = layout(s);
        assert_eq!(l.header_line, Some(3));
        assert_eq!(l.units_line, Some(4));
        assert_eq!(l.first_data_line, 5);
        assert_eq!(l.columns[2].unit.symbol, "°F");
        assert_eq!(l.meta.get("Device").map(String::as_str), Some("Logger X"));
    }

    #[test]
    fn synthesizes_names_without_header() {
        let l = layout("0,1\n1,2\n2,3\n");
        assert_eq!(l.header_line, None);
        assert_eq!(l.columns[0].name, "Column 1");
    }

    #[test]
    fn dedupes_names() {
        let l = layout("Time,AFR,AFR\n0,1,2\n1,2,3\n2,3,4\n");
        assert_eq!(l.columns[2].name, "AFR (2)");
    }

    #[test]
    fn split_unit_cases() {
        assert_eq!(split_unit("Boost (psi)"), ("Boost", Some("psi")));
        assert_eq!(split_unit("RPM"), ("RPM", None));
        assert_eq!(split_unit("(x)"), ("(x)", None));
    }
}
