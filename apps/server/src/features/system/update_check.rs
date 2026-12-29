//! Looks up the latest published release on GitHub. Runs only when the
//! dashboard asks; a successful answer is kept for a while.

use std::time::Duration;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::shared::outbound::{OutboundClient, OutboundRequest};

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/gilanggsb/routrix/releases/latest";
const RELEASE_NOTES_BASE: &str = "https://github.com/gilanggsb/routrix/releases/tag/";
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const CACHE_SECS: u64 = 10 * 60;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UpdateCheck {
    current: Option<&'static str>,
    latest: String,
    update_available: bool,
    notes_url: String,
}

#[derive(Debug)]
pub(super) enum CheckError {
    Unreachable,
    RateLimited,
    Status(u16),
    UnexpectedResponse,
}

impl CheckError {
    pub(super) fn status(&self) -> StatusCode {
        match self {
            Self::RateLimited => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::BAD_GATEWAY,
        }
    }

    /// Fixed text only: nothing from the upstream body reaches the dashboard.
    pub(super) fn message(&self) -> String {
        match self {
            Self::Unreachable => "Could not reach GitHub. Try again later.".to_owned(),
            Self::RateLimited => "GitHub rate limit reached. Try again later.".to_owned(),
            Self::Status(code) => {
                format!("GitHub answered HTTP {code}. No release information is available.")
            }
            Self::UnexpectedResponse => {
                "GitHub sent an unexpected release answer. Try again later.".to_owned()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    tag: String,
    version: [u64; 3],
}

impl Release {
    /// Accepts only `vX.Y.Z`, so the tag is safe to put in a URL.
    fn from_tag(tag: &str) -> Option<Self> {
        let version = parse_version(tag.strip_prefix('v')?)?;
        Some(Self {
            tag: tag.to_owned(),
            version,
        })
    }

    fn compare_with(&self, current: Option<&'static str>) -> UpdateCheck {
        let update_available = current
            .and_then(parse_version)
            .is_some_and(|current| self.version > current);
        UpdateCheck {
            current,
            latest: self.tag.trim_start_matches('v').to_owned(),
            update_available,
            notes_url: format!("{RELEASE_NOTES_BASE}{}", self.tag),
        }
    }
}

fn parse_version(version: &str) -> Option<[u64; 3]> {
    let mut numbers = version.split('.').map(|part| {
        let digits = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        digits.then(|| part.parse::<u64>().ok()).flatten()
    });
    let parsed = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(parsed)
}

pub(crate) struct UpdateChecker {
    url: String,
    /// Fetch time and release. Held across a fetch so parallel clicks ask GitHub once.
    cache: tokio::sync::Mutex<Option<(u64, Release)>>,
}

impl Default for UpdateChecker {
    fn default() -> Self {
        Self::new(LATEST_RELEASE_URL.to_owned())
    }
}

impl UpdateChecker {
    pub(crate) fn new(url: String) -> Self {
        Self {
            url,
            cache: tokio::sync::Mutex::new(None),
        }
    }

    pub(super) async fn check(
        &self,
        outbound: &OutboundClient,
        now_secs: u64,
        current: Option<&'static str>,
    ) -> Result<UpdateCheck, CheckError> {
        let mut cache = self.cache.lock().await;
        if let Some((fetched_at, release)) = cache.as_ref()
            && now_secs.saturating_sub(*fetched_at) < CACHE_SECS
        {
            return Ok(release.compare_with(current));
        }
        let release = self.fetch(outbound).await?;
        let result = release.compare_with(current);
        *cache = Some((now_secs, release));
        Ok(result)
    }

    async fn fetch(&self, outbound: &OutboundClient) -> Result<Release, CheckError> {
        #[derive(Deserialize)]
        struct LatestRelease {
            tag_name: String,
        }

        // GitHub requires a user agent. Nothing about the user or instance is sent.
        let request = OutboundRequest::get(self.url.clone())
            .with_headers(vec![
                (
                    "accept".to_owned(),
                    "application/vnd.github+json".to_owned(),
                ),
                ("user-agent".to_owned(), "routrix-update-check".to_owned()),
            ])
            .with_timeout(FETCH_TIMEOUT)
            .with_max_response_bytes(MAX_RESPONSE_BYTES);
        let response = outbound
            .execute(request)
            .await
            .map_err(|_| CheckError::Unreachable)?;
        match response.status {
            StatusCode::OK => {}
            StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
                return Err(CheckError::RateLimited);
            }
            status => return Err(CheckError::Status(status.as_u16())),
        }
        serde_json::from_slice::<LatestRelease>(&response.body)
            .ok()
            .and_then(|latest| Release::from_tag(&latest.tag_name))
            .ok_or(CheckError::UnexpectedResponse)
    }
}

#[cfg(test)]
mod tests {
    use super::Release;

    fn available(tag: &str, current: Option<&'static str>) -> bool {
        Release::from_tag(tag)
            .unwrap()
            .compare_with(current)
            .update_available
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(available("v0.10.0", Some("0.9.0")));
        assert!(available("v1.0.0", Some("0.99.99")));
        assert!(available("v1.2.10", Some("1.2.9")));
        assert!(!available("v1.2.3", Some("1.2.3")));
        assert!(!available("v0.9.0", Some("0.10.0")));
    }

    #[test]
    fn a_local_build_never_has_an_update() {
        assert!(!available("v9.9.9", None));
    }

    #[test]
    fn only_v_x_y_z_is_a_release_tag() {
        for tag in [
            "",
            "1.2.3",
            "v1.2",
            "v1.2.3.4",
            "vv1.2.3",
            "v1..3",
            "v+1.2.3",
            "v1.2.3-rc1",
            "v1.2.3 ",
            "v99999999999999999999.0.0",
            "latest",
        ] {
            assert_eq!(Release::from_tag(tag), None, "{tag}");
        }
    }
}
