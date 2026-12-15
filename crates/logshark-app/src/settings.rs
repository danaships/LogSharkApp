//! User settings: persisted as JSON in the platform config directory and
//! installed as a GPUI global. Views read them with [`get`]; changes go
//! through [`update`], which saves to disk.

use std::path::PathBuf;

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};

/// Default chart line width in logical pixels.
pub const DEFAULT_LINE_WIDTH: f32 = 1.25;
/// Line widths offered in the UI.
pub const LINE_WIDTHS: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
/// At most this many channels are auto-selected (the size of the trace palette).
pub const MAX_AUTO_CHANNELS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemePreference {
    /// Follow the operating system's light/dark appearance.
    System,
    #[default]
    Dark,
    Light,
}

/// How a gauge draws its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GaugeKind {
    #[default]
    Dial,
    Bar,
    Digital,
}

impl GaugeKind {
    pub fn next(self) -> Self {
        match self {
            GaugeKind::Dial => GaugeKind::Bar,
            GaugeKind::Bar => GaugeKind::Digital,
            GaugeKind::Digital => GaugeKind::Dial,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GaugeKind::Dial => "Dial",
            GaugeKind::Bar => "Bar",
            GaugeKind::Digital => "Digital",
        }
    }
}

/// A gauge in the bottom strip, bound to a channel by name. Gauges live for the
/// session only; they are not saved.
#[derive(Debug, Clone, PartialEq)]
pub struct GaugeSpec {
    pub channel: String,
    pub kind: GaugeKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSelect {
    /// Plot matching channels automatically when a log opens.
    pub enabled: bool,
    /// Tags, in plotting order. See [`select_channels`] for matching rules.
    pub tags: Vec<String>,
}

impl Default for AutoSelect {
    fn default() -> Self {
        Self {
            enabled: true,
            tags: ["RPM", "Engine Speed", "Boost", "AFR", "Lambda"]
                .map(String::from)
                .to_vec(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemePreference,
    /// Reopen the most recent log when LogShark starts without file arguments.
    pub reopen_last_log: bool,
    pub show_sidebar_on_start: bool,
    /// Trace stroke width in logical pixels.
    pub line_width: f32,
    /// Show the floating value readout next to the crosshair.
    pub show_readout: bool,
    pub auto_select: AutoSelect,
    /// Show the gauge strip under the chart.
    pub show_gauges: bool,
    /// Once a day, ask GitHub whether a newer release exists.
    pub check_for_updates: bool,
    /// A version the user chose to skip; its prompt isn't shown again.
    pub skipped_update: Option<String>,
    /// Unix time of the last successful update check.
    pub last_update_check: Option<u64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::Dark,
            reopen_last_log: false,
            show_sidebar_on_start: true,
            line_width: DEFAULT_LINE_WIDTH,
            show_readout: true,
            auto_select: AutoSelect::default(),
            show_gauges: true,
            check_for_updates: true,
            skipped_update: None,
            last_update_check: None,
        }
    }
}

impl Global for Settings {}

impl Settings {
    pub fn file() -> Option<PathBuf> {
        crate::recent::config_dir().map(|d| d.join("settings.json"))
    }

    /// Load from disk. A missing file gives defaults; a corrupt one gives
    /// defaults plus an error message for the UI.
    pub fn load() -> (Self, Option<String>) {
        let Some(path) = Self::file() else {
            return (Self::default(), None);
        };
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Settings>(&bytes) {
                Ok(s) => (s.sanitized(), None),
                Err(e) => (
                    Self::default(),
                    Some(format!("Settings file is invalid ({e}); using defaults")),
                ),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(e) => (
                Self::default(),
                Some(format!("Couldn't read settings ({e}); using defaults")),
            ),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::file() else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't save settings: {e}"))?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("Couldn't save settings: {e}"))
    }

    /// Clamp values a hand-edited file could put out of range.
    fn sanitized(mut self) -> Self {
        if !self.line_width.is_finite() {
            self.line_width = DEFAULT_LINE_WIDTH;
        }
        self.line_width = self.line_width.clamp(0.5, 4.0);
        let mut seen = Vec::new();
        self.auto_select.tags.retain(|t| {
            let key = t.trim().to_lowercase();
            if key.is_empty() || seen.contains(&key) {
                return false;
            }
            seen.push(key);
            true
        });
        self
    }

    /// Add a tag (trimmed, de-duplicated case-insensitively). Returns false if
    /// it was empty or already present.
    pub fn add_tag(&mut self, tag: &str) -> bool {
        let tag = tag.trim();
        if tag.is_empty()
            || self
                .auto_select
                .tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case(tag))
        {
            return false;
        }
        self.auto_select.tags.push(tag.to_string());
        true
    }
}

pub fn get(cx: &App) -> &Settings {
    cx.global::<Settings>()
}

/// Apply `f` to the settings, store them, and save to disk.
pub fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let mut s = get(cx).clone();
    f(&mut s);
    let result = s.save();
    cx.set_global(s);
    result
}

/// Pick channels for the auto-select tags, in tag order, without duplicates.
///
/// `names` holds `(display_name, original_name)` per channel. Matching is
/// case-insensitive against either name:
/// - A tag containing `*` or `?` is a wildcard pattern over the whole name and
///   selects **every** match (e.g. `Knock*`, `*Temp*`).
/// - Any other tag selects the **single best** match: an exact name, then a
///   name starting with the tag, then a whole-word match, then any substring.
///   So `Boost` picks "Boost" rather than "Boost Target".
pub fn select_channels(tags: &[String], names: &[(&str, &str)]) -> Vec<usize> {
    let lowered: Vec<(String, String)> = names
        .iter()
        .map(|(d, o)| (d.to_lowercase(), o.to_lowercase()))
        .collect();
    let mut out: Vec<usize> = Vec::new();
    for tag in tags {
        let tag = tag.trim().to_lowercase();
        if tag.is_empty() {
            continue;
        }
        if tag.contains(['*', '?']) {
            for (i, (d, o)) in lowered.iter().enumerate() {
                if (glob(&tag, d) || glob(&tag, o)) && !out.contains(&i) {
                    out.push(i);
                }
            }
        } else {
            let best = lowered
                .iter()
                .enumerate()
                .filter(|(i, _)| !out.contains(i))
                .filter_map(|(i, (d, o))| {
                    let score = match_score(&tag, d).max(match_score(&tag, o));
                    (score > 0).then_some((score, i))
                })
                // Highest score wins; ties go to the earlier channel.
                .min_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            if let Some((_, i)) = best {
                out.push(i);
            }
        }
        if out.len() >= MAX_AUTO_CHANNELS {
            out.truncate(MAX_AUTO_CHANNELS);
            break;
        }
    }
    out
}

fn match_score(tag: &str, name: &str) -> u8 {
    if name == tag {
        4
    } else if name.starts_with(tag) {
        3
    } else if name
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == tag)
    {
        2
    } else if name.contains(tag) {
        1
    } else {
        0
    }
}

/// Case-sensitive glob over chars (callers lowercase both sides).
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<(&'static str, &'static str)> {
        vec![
            ("Engine Speed", "Engine Speed (rpm)"),
            ("Boost Target", "Boost Target (psi)"),
            ("Boost", "Boost (psi)"),
            ("AFR", "AFR"),
            ("Knock Retard Cyl 1", "Knock Retard Cyl 1"),
            ("Knock Retard Cyl 2", "Knock Retard Cyl 2"),
            ("IAT", "IAT (°F)"),
            ("Coolant Temp", "Coolant Temp (°F)"),
        ]
    }

    fn tags(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn exact_beats_prefix() {
        assert_eq!(select_channels(&tags(&["boost"]), &names()), vec![2]);
    }

    #[test]
    fn keeps_tag_order_and_skips_misses() {
        let got = select_channels(&tags(&["AFR", "nonexistent", "Engine Speed"]), &names());
        assert_eq!(got, vec![3, 0]);
    }

    #[test]
    fn whole_word_and_substring() {
        assert_eq!(select_channels(&tags(&["speed"]), &names()), vec![0]);
        assert_eq!(select_channels(&tags(&["olan"]), &names()), vec![7]);
    }

    #[test]
    fn matches_original_name() {
        assert_eq!(select_channels(&tags(&["(rpm)"]), &names()), vec![0]);
    }

    #[test]
    fn wildcard_selects_all_matches() {
        assert_eq!(select_channels(&tags(&["knock*"]), &names()), vec![4, 5]);
        assert_eq!(
            select_channels(&tags(&["*temp*", "iat"]), &names()),
            vec![7, 6]
        );
    }

    #[test]
    fn no_duplicates_when_tags_overlap() {
        // Second "boost" tag takes the next-best unused match.
        let got = select_channels(&tags(&["Boost", "Boost"]), &names());
        assert_eq!(got, vec![2, 1]);
        let got = select_channels(&tags(&["knock*", "Knock Retard Cyl 1"]), &names());
        assert_eq!(got, vec![4, 5]);
    }

    #[test]
    fn glob_basics() {
        assert!(glob("a*c", "abbbc"));
        assert!(glob("a?c", "abc"));
        assert!(!glob("a?c", "ac"));
        assert!(glob("*", ""));
        assert!(!glob("knock*", "iat"));
    }

    #[test]
    fn settings_round_trip_and_tolerate_missing_fields() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), s);
        // Older/partial files fill in defaults.
        let partial: Settings = serde_json::from_str(r#"{"line_width": 2.0}"#).unwrap();
        assert_eq!(partial.line_width, 2.0);
        assert!(partial.auto_select.enabled);
    }

    #[test]
    fn ignores_gauges_saved_by_older_versions() {
        let s: Settings =
            serde_json::from_str(r#"{"gauges": [{"channel": "RPM", "kind": "Dial"}]}"#).unwrap();
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn sanitizes_bad_values() {
        let s: Settings = serde_json::from_str(
            r#"{"line_width": 99.0, "auto_select": {"enabled": true, "tags": ["RPM", " rpm ", ""]}}"#,
        )
        .unwrap();
        let s = s.sanitized();
        assert_eq!(s.line_width, 4.0);
        assert_eq!(s.auto_select.tags, vec!["RPM".to_string()]);
    }

    #[test]
    fn add_tag_dedupes() {
        let mut s = Settings::default();
        assert!(!s.add_tag("rpm"));
        assert!(!s.add_tag("   "));
        assert!(s.add_tag("Knock*"));
        assert_eq!(
            s.auto_select.tags.last().map(String::as_str),
            Some("Knock*")
        );
    }
}
