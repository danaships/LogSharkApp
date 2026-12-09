/// Classification of a single cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cell {
    Num(f64),
    Empty,
    Text,
}

/// Parse one numeric cell. Accepts surrounding whitespace, `+`/`-`, exponents,
/// decimal commas (when `decimal_comma`), and common boolean words.
pub fn parse_cell(raw: &str, decimal_comma: bool) -> Cell {
    let s = raw.trim();
    if s.is_empty() {
        return Cell::Empty;
    }
    let bytes = s.as_bytes();
    let parsed = if decimal_comma && memchr::memchr(b',', bytes).is_some() {
        let mut buf = [0u8; 64];
        if bytes.len() > buf.len() {
            return Cell::Text;
        }
        for (dst, &src) in buf.iter_mut().zip(bytes) {
            *dst = if src == b',' { b'.' } else { src };
        }
        lexical_core::parse::<f64>(&buf[..bytes.len()]).ok()
    } else {
        let b = bytes.strip_prefix(b"+").unwrap_or(bytes);
        lexical_core::parse::<f64>(b).ok()
    };
    if let Some(v) = parsed {
        return Cell::Num(v);
    }
    match s.to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "active" => Cell::Num(1.0),
        "off" | "false" | "no" | "inactive" => Cell::Num(0.0),
        "nan" | "-" | "--" | "n/a" | "na" | "null" | "none" | "---" => Cell::Empty,
        _ => Cell::Text,
    }
}

pub fn is_numeric(raw: &str, decimal_comma: bool) -> bool {
    matches!(parse_cell(raw, decimal_comma), Cell::Num(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_numbers() {
        assert_eq!(parse_cell(" 12.5 ", false), Cell::Num(12.5));
        assert_eq!(parse_cell("-3", false), Cell::Num(-3.0));
        assert_eq!(parse_cell("+3", false), Cell::Num(3.0));
        assert_eq!(parse_cell("1e3", false), Cell::Num(1000.0));
        assert_eq!(parse_cell("12,5", true), Cell::Num(12.5));
        assert_eq!(parse_cell("12,5", false), Cell::Text);
    }

    #[test]
    fn classifies_non_numbers() {
        assert_eq!(parse_cell("", false), Cell::Empty);
        assert_eq!(parse_cell("N/A", false), Cell::Empty);
        assert_eq!(parse_cell("ON", false), Cell::Num(1.0));
        assert_eq!(parse_cell("Closed Loop", false), Cell::Text);
    }
}
