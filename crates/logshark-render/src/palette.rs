//! Trace colors tuned for the dark background `#0E1013`.
//!
//! The order interleaves hues so that the first N colors are maximally
//! distinct (the first 8 follow the Okabe–Ito colorblind-safe set adapted for
//! dark backgrounds). Pure reds and ambers are reserved for warnings and never
//! assigned to regular traces (enforced by tests).

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u32);

impl Rgb {
    pub const fn r(self) -> u8 {
        (self.0 >> 16) as u8
    }
    pub const fn g(self) -> u8 {
        (self.0 >> 8) as u8
    }
    pub const fn b(self) -> u8 {
        self.0 as u8
    }

    /// Hue in degrees, `0.0..360.0`.
    pub fn hue(self) -> f32 {
        let (r, g, b) = (
            self.r() as f32 / 255.0,
            self.g() as f32 / 255.0,
            self.b() as f32 / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        if d == 0.0 {
            return 0.0;
        }
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h * 60.0
    }

    /// WCAG relative luminance.
    pub fn luminance(self) -> f32 {
        let lin = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r()) + 0.7152 * lin(self.g()) + 0.0722 * lin(self.b())
    }

    /// WCAG contrast ratio against another color.
    pub fn contrast(self, other: Rgb) -> f32 {
        let (a, b) = (self.luminance(), other.luminance());
        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }
}

/// 12 trace colors, in assignment order.
pub const TRACES: [Rgb; 12] = [
    Rgb(0x3DD6F5), // cyan (brand accent family)
    Rgb(0xF2C14E), // gold
    Rgb(0x7A8CFF), // periwinkle blue
    Rgb(0x5BD49A), // mint green
    Rgb(0xE07BE0), // orchid
    Rgb(0xC9E265), // lime
    Rgb(0x4FA3FF), // azure
    Rgb(0xFF9EC4), // pink
    Rgb(0x9AE6D9), // aqua
    Rgb(0xB08CFF), // violet
    Rgb(0xD9C7A0), // sand
    Rgb(0x8FD14F), // green
];

/// Reserved: knock / over-limit. Never used for traces.
pub const WARNING_RED: Rgb = Rgb(0xFF4D4F);
/// Reserved: caution / approaching limit. Never used for traces.
pub const WARNING_AMBER: Rgb = Rgb(0xFF9F1A);

/// Trace color for the n-th channel added to a workspace.
pub fn trace(n: usize) -> Rgb {
    TRACES[n % TRACES.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG: Rgb = Rgb(0x0E1013);

    #[test]
    fn traces_are_readable_on_dark_background() {
        for c in TRACES {
            assert!(
                c.contrast(BG) >= 4.5,
                "{:06X} contrast {}",
                c.0,
                c.contrast(BG)
            );
        }
    }

    #[test]
    fn traces_avoid_reserved_warning_hues() {
        for c in TRACES {
            let h = c.hue();
            // Warm, saturated red/orange band 0–40° and 345–360° is reserved.
            let sat = {
                let max = c.r().max(c.g()).max(c.b()) as f32;
                let min = c.r().min(c.g()).min(c.b()) as f32;
                if max == 0.0 { 0.0 } else { (max - min) / max }
            };
            let in_band = !(40.0..345.0).contains(&h);
            assert!(!(in_band && sat > 0.5), "{:06X} hue {h} sat {sat}", c.0);
        }
    }

    #[test]
    fn traces_are_unique() {
        for (i, a) in TRACES.iter().enumerate() {
            for b in &TRACES[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn trace_wraps() {
        assert_eq!(trace(0), trace(12));
    }
}
