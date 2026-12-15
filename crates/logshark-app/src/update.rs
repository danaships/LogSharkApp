//! Checking GitHub for a newer LogShark release.
//!
//! The check asks the GitHub API for the latest published release of the repo
//! in Cargo.toml (`repository`), compares its tag with this build's version and,
//! if newer, picks the download for this platform. It never downloads or
//! installs anything itself: the UI opens the download in the browser.
//!
//! Set `LOGSHARK_UPDATE_URL` to point the check at another URL (for testing).

use std::time::Duration;

use serde::Deserialize;

/// Version of this build.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// How often the automatic check runs.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const TIMEOUT: Duration = Duration::from_secs(10);

/// A semantic version. Pre-release versions sort before their release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl Version {
    /// Parse `1.2.3`, `v1.2.3` or `1.2.3-beta.1` (build metadata ignored).
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split('+').next().unwrap_or(s);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            _ => (s, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_newer_than(&self, other: &Version) -> bool {
        let a = (self.major, self.minor, self.patch);
        let b = (other.major, other.minor, other.patch);
        if a != b {
            return a > b;
        }
        // Same numbers: a release is newer than its pre-release.
        match (&self.pre, &other.pre) {
            (None, Some(_)) => true,
            (Some(x), Some(y)) => x > y,
            _ => false,
        }
    }
}

/// `https://github.com/owner/repo(.git)` → `("owner", "repo")`.
pub fn repo_slug(url: &str) -> Option<(String, String)> {
    let rest = url
        .trim()
        .trim_end_matches('/')
        .strip_prefix("https://github.com/")?;
    let mut it = rest.split('/');
    let owner = it.next().filter(|s| !s.is_empty())?;
    let repo = it.next().filter(|s| !s.is_empty())?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    if owner == "your-username" {
        return None; // unconfigured template value
    }
    Some((owner.to_string(), repo.to_string()))
}

/// GitHub API URL for the latest release of this app's repository.
pub fn latest_release_url() -> Option<String> {
    if let Ok(url) = std::env::var("LOGSHARK_UPDATE_URL") {
        return Some(url);
    }
    let (owner, repo) = repo_slug(env!("CARGO_PKG_REPOSITORY"))?;
    Some(format!(
        "https://api.github.com/repos/{owner}/{repo}/releases/latest"
    ))
}

#[derive(Debug, Deserialize)]
struct ApiRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Debug, Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// A release newer than this build.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    /// Version without the leading `v`, e.g. `0.3.0`.
    pub version: String,
    /// The release page (notes and every download).
    pub page_url: String,
    /// The download for this platform, if the release has one.
    pub download_url: Option<String>,
}

/// Asset-name marker for this platform, matching the release workflow.
pub fn platform_marker() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x86_64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x86_64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("macos-arm64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("macos-x86_64")
    } else {
        None
    }
}

/// Interpret the API response: `Ok(Some(update))` if it's newer than `current`.
pub fn evaluate(
    json: &str,
    current: &str,
    platform: Option<&str>,
) -> Result<Option<Update>, String> {
    let release: ApiRelease =
        serde_json::from_str(json).map_err(|e| format!("Unexpected response from GitHub ({e})"))?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let latest = Version::parse(&release.tag_name)
        .ok_or_else(|| format!("Latest release tag '{}' isn't a version", release.tag_name))?;
    let current =
        Version::parse(current).ok_or_else(|| format!("Bad current version '{current}'"))?;
    if !latest.is_newer_than(&current) {
        return Ok(None);
    }
    let download_url = platform.and_then(|marker| {
        release
            .assets
            .iter()
            .find(|a| a.name.contains(marker) && !a.name.ends_with(".txt"))
            .map(|a| a.browser_download_url.clone())
    });
    let version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    Ok(Some(Update {
        version,
        page_url: release.html_url,
        download_url,
    }))
}

/// Ask GitHub for the latest release. Blocking: run on a background thread.
pub fn check() -> Result<Option<Update>, String> {
    let url = latest_release_url()
        .ok_or_else(|| "This build has no GitHub repository configured".to_string())?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    let mut response = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &format!("LogShark/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => "No published release found on GitHub yet".to_string(),
            ureq::Error::StatusCode(403) | ureq::Error::StatusCode(429) => {
                "GitHub is rate-limiting update checks; try again later".to_string()
            }
            other => format!("Couldn't reach GitHub ({other})"),
        })?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Couldn't read GitHub's response ({e})"))?;
    evaluate(&body, CURRENT_VERSION, platform_marker())
}

/// Seconds since the Unix epoch, for the once-a-day check.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether the automatic check is due.
pub fn check_due(last_check: Option<u64>, now: u64) -> bool {
    last_check.is_none_or(|last| now.saturating_sub(last) >= CHECK_INTERVAL_SECS || last > now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn parses_versions() {
        assert_eq!(
            v("v1.2.3"),
            Version {
                major: 1,
                minor: 2,
                patch: 3,
                pre: None
            }
        );
        assert_eq!(v("0.3").patch, 0);
        assert_eq!(v("1.0.0-beta.2+build5").pre.as_deref(), Some("beta.2"));
        assert!(Version::parse("latest").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
    }

    #[test]
    fn compares_versions() {
        assert!(v("0.3.0").is_newer_than(&v("0.2.0")));
        assert!(v("0.10.0").is_newer_than(&v("0.9.9")));
        assert!(v("1.0.0").is_newer_than(&v("1.0.0-rc.1")));
        assert!(!v("0.2.0").is_newer_than(&v("0.2.0")));
        assert!(!v("0.1.9").is_newer_than(&v("0.2.0")));
    }

    #[test]
    fn parses_repo_urls() {
        assert_eq!(
            repo_slug("https://github.com/danaships/LogSharkApp"),
            Some(("danaships".into(), "LogSharkApp".into()))
        );
        assert_eq!(
            repo_slug("https://github.com/a/b.git/"),
            Some(("a".into(), "b".into()))
        );
        assert_eq!(repo_slug("https://github.com/your-username/logshark"), None);
        assert_eq!(repo_slug("https://example.com/a/b"), None);
    }

    const RELEASE: &str = r#"{
        "tag_name": "v0.3.0",
        "html_url": "https://github.com/danaships/LogSharkApp/releases/tag/v0.3.0",
        "draft": false, "prerelease": false,
        "assets": [
            {"name": "LogShark-0.3.0-linux-x86_64.tar.gz", "browser_download_url": "https://x/linux.tar.gz"},
            {"name": "LogShark-0.3.0-windows-x86_64.zip", "browser_download_url": "https://x/windows.zip"},
            {"name": "SHA256SUMS.txt", "browser_download_url": "https://x/sums.txt"}
        ]
    }"#;

    #[test]
    fn finds_newer_release_and_platform_download() {
        let u = evaluate(RELEASE, "0.2.0", Some("windows-x86_64"))
            .unwrap()
            .unwrap();
        assert_eq!(u.version, "0.3.0");
        assert_eq!(u.download_url.as_deref(), Some("https://x/windows.zip"));
        let u = evaluate(RELEASE, "0.2.0", Some("macos-arm64"))
            .unwrap()
            .unwrap();
        assert_eq!(u.download_url, None, "falls back to the release page");
    }

    #[test]
    fn no_update_when_current_or_ahead() {
        assert_eq!(evaluate(RELEASE, "0.3.0", None).unwrap(), None);
        assert_eq!(evaluate(RELEASE, "0.4.0-dev", None).unwrap(), None);
    }

    #[test]
    fn ignores_prereleases_and_rejects_garbage() {
        let pre = RELEASE.replace(r#""prerelease": false"#, r#""prerelease": true"#);
        assert_eq!(evaluate(&pre, "0.2.0", None).unwrap(), None);
        assert!(evaluate("not json", "0.2.0", None).is_err());
        assert!(evaluate(r#"{"tag_name":"nightly","html_url":"x"}"#, "0.2.0", None).is_err());
    }

    #[test]
    fn daily_schedule() {
        assert!(check_due(None, 1_000));
        assert!(!check_due(Some(1_000), 1_000 + 3_600));
        assert!(check_due(Some(1_000), 1_000 + CHECK_INTERVAL_SECS));
        assert!(check_due(Some(9_999_999), 1_000), "clock went backwards");
    }
}
