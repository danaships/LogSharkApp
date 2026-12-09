use serde::{Deserialize, Serialize};

/// Physical quantity a unit measures. Used for grouping, conversion and
/// auto-shared axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Quantity {
    Pressure,
    Temperature,
    /// Air/fuel ratio or lambda.
    Ratio,
    Speed,
    AngularSpeed,
    Angle,
    Percent,
    Time,
    Voltage,
    Current,
    MassFlow,
    Frequency,
    #[default]
    Unknown,
}

/// A unit as written in the log, plus what we could infer from it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Unit {
    /// Normalized display symbol (e.g. `psi`, `°C`, `rpm`). Empty when unknown.
    pub symbol: String,
    pub quantity: Quantity,
}

impl Unit {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.symbol.is_empty()
    }

    /// Parse a unit string as found in a header, e.g. `psi`, `deg F`, `°C`,
    /// `kPa`, `AFR`, `λ`, `%`, `rpm`, `ms`. Unknown strings are kept verbatim
    /// with [`Quantity::Unknown`].
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::none();
        }
        let key: String = trimmed
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        let (symbol, quantity) = match key.as_str() {
            "psi" | "psig" | "psia" => ("psi", Quantity::Pressure),
            "bar" | "barg" => ("bar", Quantity::Pressure),
            "mbar" | "hpa" => ("mbar", Quantity::Pressure),
            "kpa" | "kpag" => ("kPa", Quantity::Pressure),
            "inhg" => ("inHg", Quantity::Pressure),
            "°f" | "degf" | "f" | "ºf" | "deg.f" => ("°F", Quantity::Temperature),
            "°c" | "degc" | "c" | "ºc" | "deg.c" => ("°C", Quantity::Temperature),
            "k" | "kelvin" => ("K", Quantity::Temperature),
            "afr" | ":1" | "afr(gas)" => ("AFR", Quantity::Ratio),
            "λ" | "lambda" | "lam" => ("λ", Quantity::Ratio),
            "mph" => ("mph", Quantity::Speed),
            "km/h" | "kmh" | "kph" => ("km/h", Quantity::Speed),
            "rpm" | "1/min" | "u/min" => ("rpm", Quantity::AngularSpeed),
            "°" | "deg" | "degrees" | "°btdc" | "degbtdc" | "°crk" | "degcrk" => {
                ("°", Quantity::Angle)
            }
            "%" | "pct" | "percent" => ("%", Quantity::Percent),
            "s" | "sec" | "secs" | "seconds" => ("s", Quantity::Time),
            "ms" | "msec" | "millis" => ("ms", Quantity::Time),
            "us" | "µs" | "usec" => ("µs", Quantity::Time),
            "v" | "volts" | "volt" => ("V", Quantity::Voltage),
            "a" | "amps" => ("A", Quantity::Current),
            "g/s" | "gps" | "g/sec" => ("g/s", Quantity::MassFlow),
            "lb/min" | "lbs/min" => ("lb/min", Quantity::MassFlow),
            "kg/h" => ("kg/h", Quantity::MassFlow),
            "hz" => ("Hz", Quantity::Frequency),
            _ => {
                return Self {
                    symbol: trimmed.to_string(),
                    quantity: Quantity::Unknown,
                };
            }
        };
        Self {
            symbol: symbol.to_string(),
            quantity,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_units() {
        assert_eq!(Unit::parse("psi").quantity, Quantity::Pressure);
        assert_eq!(Unit::parse(" kPa ").symbol, "kPa");
        assert_eq!(Unit::parse("deg F").symbol, "°F");
        assert_eq!(Unit::parse("°C").quantity, Quantity::Temperature);
        assert_eq!(Unit::parse("RPM").symbol, "rpm");
        assert_eq!(Unit::parse("λ").quantity, Quantity::Ratio);
        assert_eq!(Unit::parse("msec").symbol, "ms");
    }

    #[test]
    fn keeps_unknown_units_verbatim() {
        let u = Unit::parse("counts");
        assert_eq!(u.symbol, "counts");
        assert_eq!(u.quantity, Quantity::Unknown);
        assert!(Unit::parse("  ").is_empty());
    }
}
