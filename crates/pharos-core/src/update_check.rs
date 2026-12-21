//! Opt-in check for a newer Pharos release on GitHub.
//!
//! One anonymous HTTPS GET to the public releases API; only `tag_name` is read.
//! Nothing is downloaded or installed: the console shows a badge and opens the
//! fixed releases page in the browser.

use std::cmp::Ordering;
use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

/// Latest published (non-draft, non-prerelease) release.
pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/r-chvrt/pharos/releases/latest";
/// Page opened by the badge. Fixed: never taken from the API answer.
pub const RELEASES_PAGE: &str = "https://github.com/r-chvrt/pharos/releases/latest";

/// Largest answer accepted from the API (a release body is a few KiB).
const MAX_BODY_BYTES: usize = 512 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum UpdateCheckError {
    #[error("network")]
    Network(#[from] reqwest::Error),
    #[error("http_status")]
    HttpStatus(u16),
    #[error("too_large")]
    TooLarge,
    #[error("invalid_answer")]
    InvalidAnswer,
}

impl UpdateCheckError {
    /// Stable code, translated by the interface.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Network(_) => "update_check_network",
            Self::HttpStatus(_) => "update_check_http",
            Self::TooLarge | Self::InvalidAnswer => "update_check_invalid",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current: String,
    pub latest: String,
    pub update_available: bool,
}

#[derive(Deserialize)]
struct ReleaseAnswer {
    tag_name: String,
}

/// `major.minor.patch` with an optional pre-release (`-rc.1`); a leading `v` is accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    core: (u64, u64, u64),
    pre_release: Option<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        if text.is_empty() || text.len() > 64 {
            return None;
        }
        // Build metadata (`+…`) may itself contain `-`: drop it before splitting the pre-release.
        let text = text.split_once('+').map_or(text, |(version, _)| version);
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_string())),
            Some(_) => return None,
            None => (text, None),
        };
        let mut parts = core.split('.').map(|p| {
            (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse::<u64>().ok())
                .flatten()
        });
        let version = (parts.next()??, parts.next()??, parts.next()??);
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            core: version,
            pre_release: pre,
        })
    }

    pub fn label(&self) -> String {
        let (major, minor, patch) = self.core;
        match &self.pre_release {
            Some(pre) => format!("{major}.{minor}.{patch}-{pre}"),
            None => format!("{major}.{minor}.{patch}"),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// Semver order, simplified for Pharos tags: a final release is newer than its
    /// pre-releases, and pre-releases of the same version compare as text.
    fn cmp(&self, other: &Self) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (&self.pre_release, &other.pre_release) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

/// Compares the published tag with the running version.
pub fn compare(current: &str, latest_tag: &str) -> Result<UpdateStatus, UpdateCheckError> {
    let latest = Version::parse(latest_tag).ok_or(UpdateCheckError::InvalidAnswer)?;
    let current_version = Version::parse(current).ok_or(UpdateCheckError::InvalidAnswer)?;
    Ok(UpdateStatus {
        current: current_version.label(),
        latest: latest.label(),
        update_available: latest > current_version,
    })
}

/// Reads the latest release tag at `api_url` and compares it with `current`.
pub async fn check_latest(api_url: &str, current: &str) -> Result<UpdateStatus, UpdateCheckError> {
    let http = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("Pharos/{current}"))
        .build()?;
    let mut res = http
        .get(api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(UpdateCheckError::HttpStatus(res.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(UpdateCheckError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    let answer: ReleaseAnswer =
        serde_json::from_slice(&body).map_err(|_| UpdateCheckError::InvalidAnswer)?;
    compare(current, &answer.tag_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parses_tags() {
        assert_eq!(Version::parse("v0.5.0").unwrap().label(), "0.5.0");
        assert_eq!(Version::parse("0.5.0-rc.1").unwrap().label(), "0.5.0-rc.1");
        assert_eq!(Version::parse("1.2.3+build.7").unwrap().label(), "1.2.3");
        assert_eq!(
            Version::parse("0.5.0-rc.1+234").unwrap().label(),
            "0.5.0-rc.1"
        );
        let with_build = Version::parse("0.5.0+git-abc").unwrap();
        assert_eq!(with_build.label(), "0.5.0");
        assert_eq!(
            with_build.cmp(&Version::parse("0.5.0").unwrap()),
            Ordering::Equal
        );
        for bad in [
            "",
            "v",
            "0.5",
            "0.5.0.1",
            "0.5.x",
            "0.5.0-",
            "-1.0.0",
            "v0.5.0 ; rm",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn orders_versions() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("0.5.0") > v("0.4.9"));
        assert!(v("0.10.0") > v("0.9.0"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.5.0") > v("0.5.0-rc.2"));
        assert!(v("0.5.0-rc.2") > v("0.5.0-rc.1"));
        assert_eq!(v("v0.5.0").cmp(&v("0.5.0")), Ordering::Equal);
    }

    #[test]
    fn compares_with_the_running_version() {
        let newer = compare("0.4.0", "v0.5.0").unwrap();
        assert!(newer.update_available);
        assert_eq!(
            (newer.current.as_str(), newer.latest.as_str()),
            ("0.4.0", "0.5.0")
        );
        assert!(!compare("0.5.0", "v0.5.0").unwrap().update_available);
        assert!(!compare("0.6.0", "v0.5.0").unwrap().update_available);
        assert!(compare("0.5.0-rc.1", "v0.5.0").unwrap().update_available);
        assert!(matches!(
            compare("0.5.0", "latest"),
            Err(UpdateCheckError::InvalidAnswer)
        ));
    }

    async fn serve_once(
        status: &'static str,
        body: String,
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![0u8; 4096];
            let n = socket.read(&mut request).await.unwrap();
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&request[..n]).to_string()
        });
        (format!("http://{addr}/releases/latest"), task)
    }

    #[tokio::test]
    async fn reads_only_the_tag_and_sends_no_identifier() {
        let body =
            r#"{"tag_name":"v0.6.1","html_url":"https://example.invalid/elsewhere","name":"x"}"#;
        let (url, request) = serve_once("200 OK", body.to_string()).await;
        let status = check_latest(&url, "0.5.0").await.unwrap();
        assert_eq!(
            status,
            UpdateStatus {
                current: "0.5.0".into(),
                latest: "0.6.1".into(),
                update_available: true
            }
        );
        let request = request.await.unwrap().to_ascii_lowercase();
        assert!(request.starts_with("get /releases/latest http/1.1"));
        assert!(request.contains("user-agent: pharos/0.5.0"));
        assert!(!request.contains("cookie"));
        assert!(!request.contains("authorization"));
    }

    #[tokio::test]
    async fn reports_http_errors_and_bad_answers() {
        let (url, _) = serve_once("404 Not Found", "{}".into()).await;
        let err = check_latest(&url, "0.5.0").await.unwrap_err();
        assert_eq!(err.code(), "update_check_http");

        let (url, _) = serve_once("200 OK", r#"{"name":"no tag"}"#.into()).await;
        let err = check_latest(&url, "0.5.0").await.unwrap_err();
        assert_eq!(err.code(), "update_check_invalid");

        let (url, _) = serve_once(
            "200 OK",
            format!(
                r#"{{"tag_name":"v1.0.0","body":"{}"}}"#,
                "a".repeat(MAX_BODY_BYTES)
            ),
        )
        .await;
        let err = check_latest(&url, "0.5.0").await.unwrap_err();
        assert_eq!(err.code(), "update_check_invalid");
    }
}
