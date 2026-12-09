use serde::{Deserialize, Serialize};

use crate::units::Quantity;

/// Channel grouping used by the channel browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Category {
    Engine,
    Boost,
    Fueling,
    Ignition,
    Temps,
    Other,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Engine,
        Category::Boost,
        Category::Fueling,
        Category::Ignition,
        Category::Temps,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Engine => "Engine",
            Category::Boost => "Boost",
            Category::Fueling => "Fueling",
            Category::Ignition => "Ignition",
            Category::Temps => "Temps",
            Category::Other => "Other",
        }
    }

    /// Best-effort classification from a channel name and its unit quantity.
    pub fn infer(name: &str, quantity: Quantity) -> Category {
        let n = name.to_ascii_lowercase();
        let has = |keys: &[&str]| keys.iter().any(|k| n.contains(k));

        if has(&[
            "temp",
            "iat",
            "ect",
            "egt",
            "coolant",
            "charge air",
            "temperatur",
        ]) || quantity == Quantity::Temperature
        {
            return Category::Temps;
        }
        if has(&[
            "knock", "timing", "ignition", "spark", "advance", "kr ", "ign ", "zünd", "zuend",
            "klopf",
        ]) {
            return Category::Ignition;
        }
        if has(&[
            "afr",
            "lambda",
            "fuel",
            "injector",
            "inj ",
            "stft",
            "ltft",
            "trim",
            "ethanol",
            "e85",
            "rail",
            "hpfp",
            "lpfp",
            "o2",
            "wideband",
            "kraftstoff",
            "einspritz",
        ]) || quantity == Quantity::Ratio
        {
            return Category::Fueling;
        }
        if has(&[
            "boost",
            "wastegate",
            "wgdc",
            "turbo",
            "map",
            "manifold",
            "baro",
            "tmap",
            "ladedruck",
        ]) || quantity == Quantity::Pressure
        {
            return Category::Boost;
        }
        if has(&[
            "rpm",
            "engine speed",
            "engspd",
            "throttle",
            "tps",
            "pedal",
            "load",
            "torque",
            "speed",
            "gear",
            "maf",
            "airflow",
            "cam",
            "vvt",
            "vanos",
            "drehzahl",
            "drossel",
            "geschwindigkeit",
            "gang",
            "last",
        ]) || quantity == Quantity::Speed
            || quantity == Quantity::AngularSpeed
        {
            return Category::Engine;
        }
        Category::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_common_channels() {
        assert_eq!(
            Category::infer("Engine Speed", Quantity::Unknown),
            Category::Engine
        );
        assert_eq!(
            Category::infer("Boost", Quantity::Pressure),
            Category::Boost
        );
        assert_eq!(Category::infer("AFR", Quantity::Unknown), Category::Fueling);
        assert_eq!(
            Category::infer("Knock Retard Cyl 1", Quantity::Unknown),
            Category::Ignition
        );
        assert_eq!(Category::infer("IAT", Quantity::Unknown), Category::Temps);
        assert_eq!(
            Category::infer("Zündwinkel", Quantity::Angle),
            Category::Ignition
        );
        assert_eq!(
            Category::infer("Drosselklappe", Quantity::Percent),
            Category::Engine
        );
        assert_eq!(
            Category::infer("Battery Voltage", Quantity::Voltage),
            Category::Other
        );
    }
}
