mod install;
mod manifest;

use reqwest::{redirect::Policy, Client, Response, StatusCode, Url};
use serde::Serialize;
use std::{
    io::Write,
    sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const LATEST: &str = "https://github.com/LizzardKevin/VoXnip/releases/latest";
const LATEST_ASSETS: &str = "https://github.com/LizzardKevin/VoXnip/releases/latest/download";
const DOWNLOAD: &str = "https://github.com/LizzardKevin/VoXnip/releases/download";
const INVALID: &str = "invalid";
const RATE_LIMITED: &str = "rate_limited";
const UNAVAILABLE: &str = "unavailable";
const UNWRITABLE: &str = "unwritable";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Serialize, Clone, Debug)]
pub struct Status {
    pub state: String,
    pub version: String,
}

impl Status {
    fn new(state: &str, version: &str) -> Self {
        Self {
            state: state.into(),
            version: version.into(),
        }
    }
}

// Read only the canonical latest stable release redirect. This does not share
// the anonymous REST quota with other machines on the same network.
fn latest_version(location: &str) -> Result<&str> {
    let version = location
        .strip_prefix("https://github.com/LizzardKevin/VoXnip/releases/tag/v")
        .ok_or(INVALID)?;
    manifest::stable(version)?;
    Ok(version)
}

static RETRY_AT: AtomicU64 = AtomicU64::new(0);
static TARGET: OnceLock<Option<install::Target>> = OnceLock::new();
static PENDING: OnceLock<Status> = OnceLock::new();

/// Call at the very start of main, before the single-instance check.
pub fn initialize(current: &str, portable: bool, public_key: &str) {
    install::finish_if_requested(current, portable, public_key);
    TARGET.get_or_init(|| install::Target::running().ok());
}

pub fn pending_version() -> Option<String> {
    PENDING.get().map(|status| status.version.clone())
}

/// Check the official stable channel and stage a verified upgrade for next launch.
pub async fn check(
    current: &str,
    portable: bool,
    public_key: &str,
) -> std::result::Result<Status, String> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            BUSY_FLAG.store(false, std::sync::atomic::Ordering::Release);
        }
    }
    use std::sync::atomic::AtomicBool;
    static BUSY_FLAG: AtomicBool = AtomicBool::new(false);
    if BUSY_FLAG.swap(true, Ordering::Acquire) {
        return Err("busy".into());
    }
    let _reset = Reset;
    if let Some(status) = PENDING.get() {
        return Ok(status.clone());
    }
    if now() < RETRY_AT.load(Ordering::Relaxed) {
        return Err(RATE_LIMITED.into());
    }
    run(current, portable, public_key)
        .await
        .map_err(String::from)
}

fn allowed_cdn(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str() == Some("release-assets.githubusercontent.com")
}

fn client(policy: Policy) -> Result<Client> {
    Client::builder()
        .https_only(true)
        .redirect(policy)
        .user_agent("VoXnip-Updater")
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|_| UNAVAILABLE)
}

fn asset_redirect(name: &str, previous: &[Url], next: &Url) -> bool {
    let tagged = |url: &Url| {
        url.as_str()
            .strip_prefix(DOWNLOAD)
            .and_then(|s| s.strip_prefix("/v"))
            .and_then(|s| s.split_once('/'))
            .is_some_and(|(version, file)| manifest::stable(version).is_ok() && file == name)
    };
    let latest = |url: &Url| url.as_str() == format!("{LATEST_ASSETS}/{name}");
    match previous {
        [first] => latest(first) && (tagged(next) || allowed_cdn(next)),
        [first, second] => latest(first) && tagged(second) && allowed_cdn(next),
        _ => false,
    }
}

/// The returned file is temporary. Verify the publisher and payload before
/// persisting it. Dropping this future or the result discards any partial file.
pub async fn fetch_release_asset(
    name: &'static str,
    directory: &std::path::Path,
    limit: u64,
    mut progress: impl FnMut(u8) -> bool,
) -> Result<tempfile::TempPath> {
    if name.is_empty()
        || !name.starts_with("VoXnip-")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    {
        return Err(INVALID);
    }
    if now() < RETRY_AT.load(Ordering::Relaxed) {
        return Err(RATE_LIMITED);
    }
    let client = client(Policy::custom(move |attempt| {
        if asset_redirect(name, attempt.previous(), attempt.url()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    }))?;
    let mut response = client
        .get(format!("{LATEST_ASSETS}/{name}"))
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err("unpublished");
    }
    validate_response(&response)?;
    let length = response.content_length();
    if length.is_some_and(|n| n == 0 || n > limit) {
        return Err(INVALID);
    }
    let mut stage = tempfile::NamedTempFile::new_in(directory).map_err(|_| UNWRITABLE)?;
    let mut received = 0u64;
    let mut last = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        received = received.checked_add(chunk.len() as u64).ok_or(INVALID)?;
        if received > length.unwrap_or(limit) {
            return Err(INVALID);
        }
        stage.write_all(&chunk).map_err(|_| UNWRITABLE)?;
        let percent = (received.saturating_mul(100) / length.unwrap_or(limit)) as u8;
        if percent > last && !progress(percent) {
            return Err("cancelled");
        }
        last = percent;
    }
    if received == 0 || length.is_some_and(|n| n != received) {
        return Err(INVALID);
    }
    Ok(stage.into_temp_path())
}

async fn run(current: &str, portable: bool, public_key: &str) -> Result<Status> {
    let installed = manifest::stable(current)?;
    let client = client(Policy::custom(|attempt| {
        if attempt.previous().len() == 1
            && attempt.previous()[0].as_str().starts_with(DOWNLOAD)
            && allowed_cdn(attempt.url())
        {
            attempt.follow()
        } else {
            attempt.stop()
        }
    }))?;
    let response = client
        .get(LATEST)
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(Status::new("unpublished", current));
    }
    if !response.status().is_redirection() {
        validate_response(&response)?;
        return Err(INVALID);
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|h| h.to_str().ok())
        .ok_or(INVALID)?;
    let version = latest_version(location)?;
    if manifest::stable(version)? <= installed {
        return Ok(Status::new("current", current));
    }
    let fetch = |name: &str| client.get(format!("{DOWNLOAD}/v{version}/{name}")).send();
    let raw = limited(
        fetch("voxnip-update.json").await.map_err(|_| UNAVAILABLE)?,
        32768,
    )
    .await?;
    let signature = limited(
        fetch("voxnip-update.sig").await.map_err(|_| UNAVAILABLE)?,
        256,
    )
    .await?;
    let asset = manifest::verify(&raw, &signature, public_key, version, portable)
        .map_err(|_| "manifest_invalid")?;
    let target = TARGET.get().and_then(Option::as_ref).ok_or("location")?;
    let mut stage = target.stage().map_err(|_| UNWRITABLE)?;
    let mut response = fetch(&asset.name).await.map_err(|_| UNAVAILABLE)?;
    validate_response(&response)?;
    if response.content_length().is_some_and(|n| n != asset.size) {
        return Err("incomplete");
    }
    let mut remaining = asset.size;
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        remaining = remaining
            .checked_sub(chunk.len() as u64)
            .ok_or("incomplete")?;
        stage.write_all(&chunk).map_err(|_| UNWRITABLE)?;
    }
    if remaining != 0 {
        return Err("incomplete");
    }
    target.launch(stage, &asset, &raw, &signature)?;
    let status = Status::new("pending", version);
    let _ = PENDING.set(status.clone());
    Ok(status)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// GitHub uses an absolute UTC reset for exhausted quota and a relative delay
// for temporary throttling. A plain 403 can also mean access was refused.
fn retry_at(status: StatusCode, headers: &reqwest::header::HeaderMap, now: u64) -> Option<u64> {
    let number = |name: &str| headers.get(name)?.to_str().ok()?.parse::<u64>().ok();
    let exhausted = number("x-ratelimit-remaining") == Some(0);
    let delay = number("retry-after");
    if status != StatusCode::TOO_MANY_REQUESTS
        && !(status == StatusCode::FORBIDDEN && (exhausted || delay.is_some()))
    {
        return None;
    }
    let relative = delay.map(|seconds| now.saturating_add(seconds));
    let reset = number("x-ratelimit-reset").filter(|_| exhausted);
    Some(
        relative
            .max(reset)
            .filter(|t| *t > now)
            .unwrap_or_else(|| now.saturating_add(60)),
    )
}

fn validate_response(response: &Response) -> Result<()> {
    if let Some(time) = retry_at(response.status(), response.headers(), now()) {
        RETRY_AT.store(time, Ordering::Relaxed);
        return Err(RATE_LIMITED);
    }
    match response.status() {
        StatusCode::OK => Ok(()),
        StatusCode::NOT_FOUND => Err(INVALID),
        _ => Err(UNAVAILABLE),
    }
}

async fn limited(mut response: Response, max: usize) -> Result<Vec<u8>> {
    validate_response(&response)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if bytes.len() + chunk.len() > max {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_respects_github_reset_without_masking_unpublished_or_forbidden() {
        let mut h = reqwest::header::HeaderMap::new();
        assert_eq!(retry_at(StatusCode::FORBIDDEN, &h, 100), None);
        assert_eq!(retry_at(StatusCode::TOO_MANY_REQUESTS, &h, 100), Some(160));
        h.insert("x-ratelimit-remaining", "0".parse().unwrap());
        h.insert("x-ratelimit-reset", "188".parse().unwrap());
        assert_eq!(retry_at(StatusCode::FORBIDDEN, &h, 100), Some(188));
        assert_eq!(retry_at(StatusCode::NOT_FOUND, &h, 100), None);
        assert_eq!(retry_at(StatusCode::OK, &h, 100), None);
        h.insert("retry-after", "120".parse().unwrap());
        assert_eq!(retry_at(StatusCode::FORBIDDEN, &h, 100), Some(220));
        h.insert("x-ratelimit-remaining", "1".parse().unwrap());
        assert_eq!(retry_at(StatusCode::FORBIDDEN, &h, 100), Some(220));
    }

    #[test]
    fn latest_must_redirect_to_a_canonical_stable_tag_in_this_repository() {
        let prefix = "https://github.com/LizzardKevin/VoXnip/releases/tag/";
        assert_eq!(latest_version(&format!("{prefix}v1.10.0")), Ok("1.10.0"));
        for tag in [
            "1.2.3",
            "v01.2.3",
            "v1.2.3-beta",
            "v1.2.3+build",
            "v1.2.3/evil",
            "v1.2.3?a",
            "v1.2.3#other",
        ] {
            assert_eq!(latest_version(&format!("{prefix}{tag}")), Err(INVALID));
        }
        for link in [
            "http://github.com/LizzardKevin/VoXnip/releases/tag/v1.2.3",
            "https://github.com/other/VoXnip/releases/tag/v1.2.3",
            "https://example.com/releases/tag/v1.2.3",
        ] {
            assert_eq!(latest_version(link), Err(INVALID));
        }
    }

    #[test]
    fn latest_assets_stay_on_the_same_stable_release_then_the_github_cdn() {
        let file = "VoXnip-X.vxplugin";
        let latest = Url::parse(&format!("{LATEST_ASSETS}/{file}")).unwrap();
        let tagged = Url::parse(&format!("{DOWNLOAD}/v0.1.0/{file}")).unwrap();
        let cdn =
            Url::parse("https://release-assets.githubusercontent.com/asset?token=abc").unwrap();
        let first = std::slice::from_ref(&latest);
        let both = [latest.clone(), tagged.clone()];
        assert!(asset_redirect(file, first, &tagged));
        assert!(asset_redirect(file, first, &cdn));
        assert!(asset_redirect(file, &both, &cdn));
        assert!(!asset_redirect(file, &both, &tagged));
        assert!(!asset_redirect("other", first, &cdn));
        for bad in [
            format!("{DOWNLOAD}/v1.0.0/other"),
            format!("{DOWNLOAD}/v1.0.0-beta/{file}"),
            format!("{DOWNLOAD}/v1.0.0/{file}?other"),
            format!("https://github.com/other/VoXnip/releases/download/v0.1.0/{file}"),
            "https://example.com/asset".into(),
        ] {
            let url = Url::parse(&bad).unwrap();
            assert!(!asset_redirect(file, first, &url));
            assert!(!asset_redirect(file, &both, &url));
            assert!(!asset_redirect(file, &[latest.clone(), url], &cdn));
        }
    }

    #[test]
    fn only_github_release_asset_redirects_are_allowed() {
        assert!(allowed_cdn(
            &Url::parse("https://release-assets.githubusercontent.com/path").unwrap()
        ));
        for url in [
            "http://release-assets.githubusercontent.com/path",
            "https://github.com/path",
            "https://release-assets.githubusercontent.com.evil.example/path",
            "https://release-assets.githubusercontent.com:8080/path",
            "https://example.com@release-assets.githubusercontent.com/path",
        ] {
            assert!(!allowed_cdn(&Url::parse(url).unwrap()));
        }
    }
}
