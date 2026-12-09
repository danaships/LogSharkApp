use std::borrow::Cow;

pub struct Decoded<'a> {
    pub text: Cow<'a, str>,
    pub encoding: &'static str,
}

/// Decode bytes to text: BOM first, then UTF-8, then a statistical guess
/// (Windows-1252 and friends are common in EU tool exports).
pub fn decode(bytes: &[u8]) -> Decoded<'_> {
    if let Some((enc, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _) = enc.decode_without_bom_handling(&bytes[bom_len..]);
        return Decoded {
            text,
            encoding: enc.name(),
        };
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Decoded {
            text: Cow::Borrowed(s),
            encoding: "UTF-8",
        };
    }
    // UTF-16 without BOM: lots of NUL bytes in odd/even positions.
    let sample = &bytes[..bytes.len().min(4096)];
    let nul_even = sample.iter().step_by(2).filter(|b| **b == 0).count();
    let nul_odd = sample
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|b| **b == 0)
        .count();
    let half = sample.len() / 2;
    if half > 0 && nul_odd * 3 > half * 2 {
        let (text, _) = encoding_rs::UTF_16LE.decode_without_bom_handling(bytes);
        return Decoded {
            text,
            encoding: "UTF-16LE",
        };
    }
    if half > 0 && nul_even * 3 > half * 2 {
        let (text, _) = encoding_rs::UTF_16BE.decode_without_bom_handling(bytes);
        return Decoded {
            text,
            encoding: "UTF-16BE",
        };
    }
    let mut det = chardetng::EncodingDetector::new();
    det.feed(
        &bytes[..bytes.len().min(64 * 1024)],
        bytes.len() <= 64 * 1024,
    );
    let enc = det.guess(None, true);
    let (text, _) = enc.decode_without_bom_handling(bytes);
    Decoded {
        text,
        encoding: enc.name(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_is_borrowed() {
        let d = decode(b"a,b\n1,2\n");
        assert!(matches!(d.text, Cow::Borrowed(_)));
        assert_eq!(d.encoding, "UTF-8");
    }

    #[test]
    fn strips_utf8_bom() {
        let d = decode(b"\xEF\xBB\xBFTime,RPM\n");
        assert!(d.text.starts_with("Time"));
    }

    #[test]
    fn decodes_windows_1252_degree_sign() {
        // "IAT (\xB0C)" in Windows-1252.
        let d = decode(b"Time,IAT (\xB0C)\n0,20\n");
        assert!(d.text.contains("°C"), "got {:?}", d.text);
    }

    #[test]
    fn decodes_utf16le_with_bom() {
        let mut bytes = vec![0xFF, 0xFE];
        for c in "Time,RPM\n".encode_utf16() {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
        let d = decode(&bytes);
        assert_eq!(d.text, "Time,RPM\n");
    }
}
