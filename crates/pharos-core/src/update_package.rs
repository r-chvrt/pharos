//! In-app update (option B): the latest stable GitHub release is the source of
//! truth. The package and `SHA256SUMS.txt` are taken from that release only, and
//! the package is kept only when its size and SHA-256 match the published line.
//!
//! Limit, accepted: this protects against a corrupted or truncated download, not
//! against a compromised GitHub release (package and checksums share one origin).
//! Nothing here installs anything: the console asks the user first and checks the
//! file again right before running it.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::{Client, Response, redirect};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use url::Url;

use crate::update_check::{LATEST_RELEASE_API, Version};

pub const SUMS_FILE: &str = "SHA256SUMS.txt";
/// Largest package accepted (the AppImage is about 90 MB).
pub const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_SUMS_BYTES: u64 = 64 * 1024;
const MAX_RELEASE_BYTES: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 5;
/// Release assets are served from these hosts after GitHub's redirect.
const GITHUB_ASSET_HOSTS: [&str; 2] = [
    "release-assets.githubusercontent.com",
    "objects.githubusercontent.com",
];
const GITHUB_DOWNLOAD_PREFIX: &str = "https://github.com/r-chvrt/pharos/releases/download/";

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("network")]
    Network(reqwest::Error),
    #[error("http_status")]
    HttpStatus(u16),
    #[error("invalid_answer")]
    InvalidAnswer,
    #[error("no_update")]
    NoUpdate,
    #[error("missing_package")]
    MissingPackage,
    #[error("duplicate")]
    Duplicate,
    #[error("bad_url")]
    BadUrl,
    #[error("bad_size")]
    BadSize,
    #[error("hash_mismatch")]
    HashMismatch,
    #[error("busy")]
    Busy,
    #[error("io")]
    Io(#[from] std::io::Error),
}

impl UpdateError {
    /// Stable code, translated by the interface (`errors.<code>`).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Network(_) => "update_network",
            Self::HttpStatus(_) => "update_http",
            Self::InvalidAnswer => "update_invalid",
            Self::NoUpdate => "update_no_update",
            Self::MissingPackage => "update_missing_package",
            Self::Duplicate => "update_duplicate",
            Self::BadUrl => "update_bad_url",
            Self::BadSize => "update_bad_size",
            Self::HashMismatch => "update_hash_mismatch",
            Self::Busy => "update_busy",
            Self::Io(_) => "update_io",
        }
    }
}

/// A refused redirect surfaces as a reqwest error: report it as a bad address.
fn net(err: reqwest::Error) -> UpdateError {
    if err.is_redirect() {
        UpdateError::BadUrl
    } else {
        UpdateError::Network(err)
    }
}

/// Package for the running installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageKind {
    /// Windows NSIS installer: launched, then Pharos quits.
    WindowsInstaller,
    /// Linux AppImage: replaced in place, then Pharos restarts.
    AppImage,
    /// Linux `.deb`: downloaded and checked only; installed by the user with apt.
    Deb,
}

impl PackageKind {
    /// Asset name published by the release workflow.
    pub fn file_name(self, version: &str) -> String {
        match self {
            Self::WindowsInstaller => format!("Pharos_{version}_x64-setup.exe"),
            Self::AppImage => format!("Pharos_{version}_amd64.AppImage"),
            Self::Deb => format!("Pharos_{version}_amd64.deb"),
        }
    }
}

/// Where the release is read and where downloads may come from.
#[derive(Debug, Clone)]
pub struct Source {
    pub release_api: String,
    /// Every asset URL must be exactly `<prefix><tag>/<name>`.
    pub download_prefix: String,
    /// Hosts allowed after a redirect.
    pub redirect_hosts: Vec<String>,
    /// HTTPS everywhere (off only for local tests).
    pub https_only: bool,
}

impl Source {
    pub fn github() -> Self {
        Self {
            release_api: LATEST_RELEASE_API.to_string(),
            download_prefix: GITHUB_DOWNLOAD_PREFIX.to_string(),
            redirect_hosts: GITHUB_ASSET_HOSTS.iter().map(|h| h.to_string()).collect(),
            https_only: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

/// Assets chosen in the release.
#[derive(Debug, Clone)]
pub struct Plan {
    pub version: String,
    pub package: ReleaseAsset,
    pub sums: ReleaseAsset,
}

/// A downloaded package whose size and SHA-256 matched the release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedUpdate {
    pub version: String,
    pub kind: PackageKind,
    pub file_name: String,
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
}

/// A tag is used in a URL and in a file name: plain characters only.
fn tag_is_safe(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn unique_asset(
    release: &Release,
    name: &str,
    source: &Source,
    max_size: u64,
) -> Result<ReleaseAsset, UpdateError> {
    let mut matches = release.assets.iter().filter(|asset| asset.name == name);
    let asset = matches.next().ok_or(UpdateError::MissingPackage)?;
    if matches.next().is_some() {
        return Err(UpdateError::Duplicate);
    }
    let expected = format!("{}{}/{}", source.download_prefix, release.tag_name, name);
    if asset.browser_download_url != expected {
        return Err(UpdateError::BadUrl);
    }
    if asset.size == 0 || asset.size > max_size {
        return Err(UpdateError::BadSize);
    }
    Ok(asset.clone())
}

/// Picks the package and the checksums of a newer stable release.
pub fn plan(
    release: &Release,
    current: &str,
    kind: PackageKind,
    source: &Source,
) -> Result<Plan, UpdateError> {
    if release.draft || release.prerelease || !tag_is_safe(&release.tag_name) {
        return Err(UpdateError::InvalidAnswer);
    }
    let latest = Version::parse(&release.tag_name).ok_or(UpdateError::InvalidAnswer)?;
    let running = Version::parse(current).ok_or(UpdateError::InvalidAnswer)?;
    if latest <= running {
        return Err(UpdateError::NoUpdate);
    }
    let version = latest.label();
    let package = unique_asset(
        release,
        &kind.file_name(&version),
        source,
        MAX_PACKAGE_BYTES,
    )?;
    let sums = unique_asset(release, SUMS_FILE, source, MAX_SUMS_BYTES)?;
    Ok(Plan {
        version,
        package,
        sums,
    })
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Expected SHA-256 of `file_name` in a `sha256sum` file (`<hash>  <name>` or
/// `<hash> *<name>`). Refused when a line is malformed, when the name appears
/// twice, or when its checksum is also given for another file.
pub fn expected_sha256(sums: &str, file_name: &str) -> Result<String, UpdateError> {
    let mut lines = Vec::new();
    for line in sums.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let (hash, rest) = line.split_once(' ').ok_or(UpdateError::InvalidAnswer)?;
        let name = rest
            .strip_prefix(' ')
            .or_else(|| rest.strip_prefix('*'))
            .ok_or(UpdateError::InvalidAnswer)?;
        if !is_sha256_hex(hash) || name.is_empty() {
            return Err(UpdateError::InvalidAnswer);
        }
        lines.push((hash.to_ascii_lowercase(), name));
    }
    let mut found = lines.iter().filter(|(_, name)| *name == file_name);
    let (hash, _) = found.next().ok_or(UpdateError::MissingPackage)?;
    if found.next().is_some() || lines.iter().filter(|(h, _)| h == hash).count() > 1 {
        return Err(UpdateError::Duplicate);
    }
    Ok(hash.clone())
}

fn host_allowed(url: &Url, hosts: &[String], https_only: bool) -> bool {
    let scheme_ok = url.scheme() == "https" || (!https_only && url.scheme() == "http");
    let no_credentials = url.username().is_empty() && url.password().is_none();
    let port_ok = !https_only || url.port().is_none();
    scheme_ok
        && no_credentials
        && port_ok
        && url
            .host_str()
            .is_some_and(|host| hosts.iter().any(|allowed| allowed == host))
}

fn redirect_policy(source: &Source) -> redirect::Policy {
    let hosts = source.redirect_hosts.clone();
    let https_only = source.https_only;
    redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if host_allowed(attempt.url(), &hosts, https_only) {
            attempt.follow()
        } else {
            attempt.error("redirect refused")
        }
    })
}

fn client(source: &Source, current: &str) -> Result<Client, UpdateError> {
    Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30 * 60))
        .user_agent(format!("Pharos/{current}"))
        .redirect(redirect_policy(source))
        .https_only(source.https_only)
        .build()
        .map_err(net)
}

/// The answer must be a success and come from the release or an allowed asset host.
fn check_response(res: &Response, source: &Source) -> Result<(), UpdateError> {
    let final_url = res.url();
    if !(final_url.as_str().starts_with(&source.download_prefix)
        || final_url.as_str() == source.release_api
        || host_allowed(final_url, &source.redirect_hosts, source.https_only))
    {
        return Err(UpdateError::BadUrl);
    }
    if !res.status().is_success() {
        return Err(UpdateError::HttpStatus(res.status().as_u16()));
    }
    Ok(())
}

async fn read_capped(mut res: Response, max: usize) -> Result<Vec<u8>, UpdateError> {
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(net)? {
        if body.len() + chunk.len() > max {
            return Err(UpdateError::BadSize);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn fetch_release(client: &Client, source: &Source) -> Result<Release, UpdateError> {
    let res = client
        .get(&source.release_api)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(net)?;
    check_response(&res, source)?;
    let body = read_capped(res, MAX_RELEASE_BYTES)
        .await
        .map_err(|err| match err {
            UpdateError::BadSize => UpdateError::InvalidAnswer,
            other => other,
        })?;
    serde_json::from_slice(&body).map_err(|_| UpdateError::InvalidAnswer)
}

async fn fetch_sums(
    client: &Client,
    source: &Source,
    asset: &ReleaseAsset,
) -> Result<String, UpdateError> {
    let res = client
        .get(&asset.browser_download_url)
        .send()
        .await
        .map_err(net)?;
    check_response(&res, source)?;
    let body = read_capped(res, asset.size as usize).await?;
    if body.len() as u64 != asset.size {
        return Err(UpdateError::BadSize);
    }
    String::from_utf8(body).map_err(|_| UpdateError::InvalidAnswer)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn part_path(dest: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    dest.with_file_name(format!("{name}.part"))
}

async fn download_into<F: FnMut(u64, u64)>(
    client: &Client,
    source: &Source,
    url: &str,
    size: u64,
    sha256: &str,
    part: &Path,
    progress: &mut F,
) -> Result<(), UpdateError> {
    let mut res = client.get(url).send().await.map_err(net)?;
    check_response(&res, source)?;
    if res.content_length().is_some_and(|len| len != size) {
        return Err(UpdateError::BadSize);
    }
    let mut file = tokio::fs::File::create(part).await?;
    let mut hasher = Sha256::new();
    let mut received = 0u64;
    while let Some(chunk) = res.chunk().await.map_err(net)? {
        received += chunk.len() as u64;
        if received > size {
            return Err(UpdateError::BadSize);
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        progress(received, size);
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);
    if received != size {
        return Err(UpdateError::BadSize);
    }
    if to_hex(&hasher.finalize()) != sha256 {
        return Err(UpdateError::HashMismatch);
    }
    Ok(())
}

/// Streams `url` to `dest`. The file only takes its final name when the size and
/// SHA-256 match; otherwise the partial file is deleted.
pub async fn download_verified<F: FnMut(u64, u64)>(
    client: &Client,
    source: &Source,
    url: &str,
    size: u64,
    sha256: &str,
    dest: &Path,
    mut progress: F,
) -> Result<(), UpdateError> {
    let part = part_path(dest);
    let result = download_into(client, source, url, size, sha256, &part, &mut progress).await;
    match result {
        Ok(()) => {
            tokio::fs::rename(&part, dest).await?;
            Ok(())
        }
        Err(err) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(err)
        }
    }
}

/// Reads the release, downloads its checksums and the package for `kind` into
/// `dir`, and keeps the package only if it matches.
pub async fn prepare_update<F: FnMut(u64, u64)>(
    source: &Source,
    current: &str,
    kind: PackageKind,
    dir: &Path,
    progress: F,
) -> Result<PreparedUpdate, UpdateError> {
    let client = client(source, current)?;
    let release = fetch_release(&client, source).await?;
    let plan = plan(&release, current, kind, source)?;
    let sums = fetch_sums(&client, source, &plan.sums).await?;
    let sha256 = expected_sha256(&sums, &plan.package.name)?;
    tokio::fs::create_dir_all(dir).await?;
    let path = dir.join(&plan.package.name);
    download_verified(
        &client,
        source,
        &plan.package.browser_download_url,
        plan.package.size,
        &sha256,
        &path,
        progress,
    )
    .await?;
    Ok(PreparedUpdate {
        version: plan.version,
        kind,
        file_name: plan.package.name,
        path,
        size: plan.package.size,
        sha256,
    })
}

/// Checks a file again (size and SHA-256), right before it is used.
pub fn verify_file(path: &Path, size: u64, sha256: &str) -> Result<(), UpdateError> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() != size {
        return Err(UpdateError::BadSize);
    }
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total += read as u64;
        if total > size {
            return Err(UpdateError::BadSize);
        }
        hasher.update(&buffer[..read]);
    }
    if total != size {
        return Err(UpdateError::BadSize);
    }
    if to_hex(&hasher.finalize()) != sha256 {
        return Err(UpdateError::HashMismatch);
    }
    Ok(())
}

fn sibling(target: &Path, suffix: &str, hidden: bool) -> Option<PathBuf> {
    let name = target.file_name()?.to_string_lossy().into_owned();
    let dot = if hidden { "." } else { "" };
    Some(target.with_file_name(format!("{dot}{name}{suffix}")))
}

/// Previous AppImage kept by [`replace_appimage`].
pub fn previous_appimage(target: &Path) -> Option<PathBuf> {
    sibling(target, ".old", false)
}

/// Replaces the running AppImage `target` with the verified `new_file`.
///
/// The copy is staged next to `target` (same file system, so the swap is a
/// rename), made executable and checked again. The current file is kept as
/// `<name>.old`; if the swap fails it is put back. Returns the backup path.
pub fn replace_appimage(
    target: &Path,
    new_file: &Path,
    size: u64,
    sha256: &str,
) -> Result<PathBuf, UpdateError> {
    let staged = sibling(target, ".new", true).ok_or(UpdateError::BadUrl)?;
    let backup = previous_appimage(target).ok_or(UpdateError::BadUrl)?;
    let staged_result = (|| {
        fs::copy(new_file, &staged)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
        }
        fs::File::open(&staged)?.sync_all()?;
        verify_file(&staged, size, sha256)
    })();
    if let Err(err) = staged_result {
        let _ = fs::remove_file(&staged);
        return Err(err);
    }
    if backup.exists() {
        fs::remove_file(&backup)?;
    }
    if let Err(err) = fs::rename(target, &backup) {
        let _ = fs::remove_file(&staged);
        return Err(err.into());
    }
    if let Err(err) = fs::rename(&staged, target) {
        let _ = fs::rename(&backup, target);
        let _ = fs::remove_file(&staged);
        return Err(err.into());
    }
    Ok(backup)
}

/// Single update operation at a time (download or install). Taken with an
/// atomic swap, so two simultaneous calls can never both get it; the flag is
/// released when the guard is dropped, on success, error or early return.
#[derive(Default)]
pub struct UpdateLock(AtomicBool);

impl UpdateLock {
    pub fn try_acquire(&self) -> Result<UpdateLockGuard<'_>, UpdateError> {
        if self.0.swap(true, Ordering::SeqCst) {
            return Err(UpdateError::Busy);
        }
        Ok(UpdateLockGuard(&self.0))
    }

    pub fn is_held(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Releases the [`UpdateLock`] when dropped.
#[must_use = "the lock is released as soon as the guard is dropped"]
pub struct UpdateLockGuard<'a>(&'a AtomicBool);

impl Drop for UpdateLockGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const PACKAGE: &[u8] = b"pharos package bytes";

    fn sha(bytes: &[u8]) -> String {
        to_hex(&Sha256::digest(bytes))
    }

    fn temp_dir(name: &str) -> PathBuf {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pharos-update-{}-{name}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn test_source(base: &str) -> Source {
        Source {
            release_api: format!("{base}/api/latest"),
            download_prefix: format!("{base}/download/"),
            redirect_hosts: vec!["127.0.0.1".into()],
            https_only: false,
        }
    }

    fn asset(source: &Source, tag: &str, name: &str, size: u64) -> ReleaseAsset {
        ReleaseAsset {
            name: name.into(),
            browser_download_url: format!("{}{tag}/{name}", source.download_prefix),
            size,
        }
    }

    fn release(source: &Source, extra: Vec<ReleaseAsset>) -> Release {
        let mut assets = vec![
            asset(source, "v0.8.0", "Pharos_0.8.0_amd64.deb", 100),
            asset(source, "v0.8.0", SUMS_FILE, 300),
        ];
        assets.extend(extra);
        Release {
            tag_name: "v0.8.0".into(),
            draft: false,
            prerelease: false,
            assets,
        }
    }

    #[test]
    fn package_names_match_the_release_workflow() {
        assert_eq!(
            PackageKind::WindowsInstaller.file_name("0.7.1"),
            "Pharos_0.7.1_x64-setup.exe"
        );
        assert_eq!(
            PackageKind::AppImage.file_name("0.7.1"),
            "Pharos_0.7.1_amd64.AppImage"
        );
        assert_eq!(
            PackageKind::Deb.file_name("0.7.1"),
            "Pharos_0.7.1_amd64.deb"
        );
    }

    #[test]
    fn plans_a_newer_stable_release() {
        let source = Source::github();
        let plan = plan(
            &release(&source, vec![]),
            "0.7.1",
            PackageKind::Deb,
            &source,
        )
        .unwrap();
        assert_eq!(plan.version, "0.8.0");
        assert_eq!(plan.package.name, "Pharos_0.8.0_amd64.deb");
        assert_eq!(plan.sums.name, SUMS_FILE);
    }

    #[test]
    fn refuses_unsafe_releases() {
        let source = Source::github();
        let code = |r: &Release, current: &str, kind: PackageKind| {
            plan(r, current, kind, &source).unwrap_err().code()
        };
        let base = release(&source, vec![]);
        assert_eq!(code(&base, "0.8.0", PackageKind::Deb), "update_no_update");
        assert_eq!(code(&base, "0.9.0", PackageKind::Deb), "update_no_update");
        assert_eq!(
            code(&base, "0.7.1", PackageKind::AppImage),
            "update_missing_package"
        );

        let mut pre = base.clone();
        pre.prerelease = true;
        assert_eq!(code(&pre, "0.7.1", PackageKind::Deb), "update_invalid");
        let mut draft = base.clone();
        draft.draft = true;
        assert_eq!(code(&draft, "0.7.1", PackageKind::Deb), "update_invalid");
        let mut odd_tag = base.clone();
        odd_tag.tag_name = "v0.8.0/../x".into();
        assert_eq!(code(&odd_tag, "0.7.1", PackageKind::Deb), "update_invalid");

        let twice = release(
            &source,
            vec![asset(&source, "v0.8.0", "Pharos_0.8.0_amd64.deb", 100)],
        );
        assert_eq!(code(&twice, "0.7.1", PackageKind::Deb), "update_duplicate");
        let sums_twice = release(&source, vec![asset(&source, "v0.8.0", SUMS_FILE, 300)]);
        assert_eq!(
            code(&sums_twice, "0.7.1", PackageKind::Deb),
            "update_duplicate"
        );

        for url in [
            "https://github.com/someone/pharos/releases/download/v0.8.0/Pharos_0.8.0_amd64.deb",
            "https://github.com/r-chvrt/pharos/releases/download/v0.7.1/Pharos_0.8.0_amd64.deb",
            "http://github.com/r-chvrt/pharos/releases/download/v0.8.0/Pharos_0.8.0_amd64.deb",
            "https://example.com/Pharos_0.8.0_amd64.deb",
        ] {
            let mut moved = base.clone();
            moved.assets[0].browser_download_url = url.into();
            assert_eq!(
                code(&moved, "0.7.1", PackageKind::Deb),
                "update_bad_url",
                "{url}"
            );
        }

        let mut empty = base.clone();
        empty.assets[0].size = 0;
        assert_eq!(code(&empty, "0.7.1", PackageKind::Deb), "update_bad_size");
        let mut huge = base.clone();
        huge.assets[0].size = MAX_PACKAGE_BYTES + 1;
        assert_eq!(code(&huge, "0.7.1", PackageKind::Deb), "update_bad_size");
        let mut huge_sums = base;
        huge_sums.assets[1].size = MAX_SUMS_BYTES + 1;
        assert_eq!(
            code(&huge_sums, "0.7.1", PackageKind::Deb),
            "update_bad_size"
        );
    }

    #[test]
    fn reads_the_published_checksums() {
        let a = "0a5cc55b72aa6605d2ebdb854098826b783b442ecdd0c762a599f490b6cd2fd6";
        let b = "f8d692b4b232c4eb05946e8d538c95156225479e05f85f24bfa5b69ad2d0614a";
        let sums = format!("{a}  Pharos_0.8.0_x64-setup.exe\n{b}  Pharos_0.8.0_amd64.deb\n");
        assert_eq!(expected_sha256(&sums, "Pharos_0.8.0_amd64.deb").unwrap(), b);
        let binary_mode = format!("{} *Pharos_0.8.0_amd64.deb\r\n", b.to_uppercase());
        assert_eq!(
            expected_sha256(&binary_mode, "Pharos_0.8.0_amd64.deb").unwrap(),
            b
        );
    }

    #[test]
    fn refuses_bad_checksum_files() {
        let a = "0a5cc55b72aa6605d2ebdb854098826b783b442ecdd0c762a599f490b6cd2fd6";
        let b = "f8d692b4b232c4eb05946e8d538c95156225479e05f85f24bfa5b69ad2d0614a";
        let name = "Pharos_0.8.0_amd64.deb";
        let code = |sums: String| expected_sha256(&sums, name).unwrap_err().code();
        assert_eq!(code(format!("{a}  other.exe\n")), "update_missing_package");
        assert_eq!(
            code(format!("{a}  {name}\n{b}  {name}\n")),
            "update_duplicate"
        );
        assert_eq!(
            code(format!("{a}  {name}\n{a}  {name}\n")),
            "update_duplicate"
        );
        assert_eq!(
            code(format!("{a}  {name}\n{a}  other.exe\n")),
            "update_duplicate"
        );
        assert_eq!(code(format!("{}  {name}\n", &a[..63])), "update_invalid");
        assert_eq!(code(format!("{a}{name}\n")), "update_invalid");
        assert_eq!(code(format!("{a} {name}\n")), "update_invalid");
        assert_eq!(code(format!("zz{}  {name}\n", &a[2..])), "update_invalid");
    }

    #[test]
    fn only_allowed_hosts_over_https() {
        let hosts = vec!["release-assets.githubusercontent.com".to_string()];
        let ok = |u: &str| host_allowed(&Url::parse(u).unwrap(), &hosts, true);
        assert!(ok("https://release-assets.githubusercontent.com/x"));
        assert!(!ok("http://release-assets.githubusercontent.com/x"));
        assert!(!ok("https://release-assets.githubusercontent.com:8443/x"));
        assert!(!ok(
            "https://user:pw@release-assets.githubusercontent.com/x"
        ));
        assert!(!ok("https://evil.example/x"));
        assert!(!ok(
            "https://release-assets.githubusercontent.com.evil.example/x"
        ));
    }

    type Route = (String, &'static str, String, Vec<u8>);

    /// Minimal HTTP server; `routes` gets the base URL and returns
    /// (path, status line, extra headers, body). Counts the connections.
    async fn serve(routes: impl FnOnce(&str) -> Vec<Route>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes = routes(&base);
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                counter.fetch_add(1, Ordering::SeqCst);
                let mut request = vec![0u8; 4096];
                let n = socket.read(&mut request).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..n]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
                let (status, headers, body) = routes
                    .iter()
                    .find(|(p, ..)| *p == path)
                    .map(|(_, s, h, b)| (*s, h.clone(), b.clone()))
                    .unwrap_or(("404 Not Found", String::new(), Vec::new()));
                let head = format!(
                    "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        (base, hits)
    }

    /// Serves a release whose checksums describe `PACKAGE` while the package
    /// route answers `served`.
    async fn release_server(served: Vec<u8>) -> String {
        let (base, _) = serve(|base| {
            let sums = format!("{}  Pharos_0.8.0_amd64.deb\n", sha(PACKAGE));
            let json = serde_json::json!({
                "tag_name": "v0.8.0",
                "assets": [
                    {
                        "name": "Pharos_0.8.0_amd64.deb",
                        "browser_download_url": format!("{base}/download/v0.8.0/Pharos_0.8.0_amd64.deb"),
                        "size": PACKAGE.len()
                    },
                    {
                        "name": SUMS_FILE,
                        "browser_download_url": format!("{base}/download/v0.8.0/{SUMS_FILE}"),
                        "size": sums.len()
                    }
                ]
            });
            vec![
                (
                    "/api/latest".to_string(),
                    "200 OK",
                    String::new(),
                    json.to_string().into_bytes(),
                ),
                (
                    format!("/download/v0.8.0/{SUMS_FILE}"),
                    "200 OK",
                    String::new(),
                    sums.into_bytes(),
                ),
                (
                    "/download/v0.8.0/Pharos_0.8.0_amd64.deb".to_string(),
                    "200 OK",
                    String::new(),
                    served,
                ),
            ]
        })
        .await;
        base
    }

    #[tokio::test]
    async fn downloads_and_keeps_a_matching_package() {
        let base = release_server(PACKAGE.to_vec()).await;
        let dir = temp_dir("ok");
        let mut last = (0, 0);
        let prepared = prepare_update(
            &test_source(&base),
            "0.7.1",
            PackageKind::Deb,
            &dir,
            |received, total| last = (received, total),
        )
        .await
        .unwrap();
        assert_eq!(prepared.version, "0.8.0");
        assert_eq!(prepared.file_name, "Pharos_0.8.0_amd64.deb");
        assert_eq!(prepared.sha256, sha(PACKAGE));
        assert_eq!(fs::read(&prepared.path).unwrap(), PACKAGE);
        assert_eq!(last, (PACKAGE.len() as u64, PACKAGE.len() as u64));
        verify_file(&prepared.path, prepared.size, &prepared.sha256).unwrap();
        assert!(!part_path(&prepared.path).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn refuses_and_deletes_a_package_with_another_checksum() {
        let mut tampered = PACKAGE.to_vec();
        tampered[0] ^= 1;
        let base = release_server(tampered).await;
        let dir = temp_dir("hash");
        let err = prepare_update(
            &test_source(&base),
            "0.7.1",
            PackageKind::Deb,
            &dir,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), "update_hash_mismatch");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "nothing kept");
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn refuses_a_package_of_another_size() {
        for served in [
            PACKAGE[..PACKAGE.len() - 1].to_vec(),
            [PACKAGE, b"x"].concat(),
        ] {
            let base = release_server(served).await;
            let dir = temp_dir("size");
            let err = prepare_update(
                &test_source(&base),
                "0.7.1",
                PackageKind::Deb,
                &dir,
                |_, _| {},
            )
            .await
            .unwrap_err();
            assert_eq!(err.code(), "update_bad_size");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "nothing kept");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[tokio::test]
    async fn refuses_a_redirect_to_another_host() {
        let (base, hits) = serve(|_| {
            vec![(
                "/download/v0.8.0/Pharos_0.8.0_amd64.deb".to_string(),
                "302 Found",
                "Location: http://outside.invalid/evil.deb\r\n".to_string(),
                Vec::new(),
            )]
        })
        .await;
        let source = test_source(&base);
        let client = client(&source, "0.7.1").unwrap();
        let dir = temp_dir("redirect");
        let dest = dir.join("Pharos_0.8.0_amd64.deb");
        let err = download_verified(
            &client,
            &source,
            &format!("{base}/download/v0.8.0/Pharos_0.8.0_amd64.deb"),
            PACKAGE.len() as u64,
            &sha(PACKAGE),
            &dest,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), "update_bad_url");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "the redirect was not followed"
        );
        assert!(!dest.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verify_file_detects_a_change_after_download() {
        let dir = temp_dir("verify");
        let path = dir.join("p.deb");
        fs::write(&path, PACKAGE).unwrap();
        verify_file(&path, PACKAGE.len() as u64, &sha(PACKAGE)).unwrap();
        let mut changed = PACKAGE.to_vec();
        changed[3] ^= 1;
        fs::write(&path, &changed).unwrap();
        assert_eq!(
            verify_file(&path, PACKAGE.len() as u64, &sha(PACKAGE))
                .unwrap_err()
                .code(),
            "update_hash_mismatch"
        );
        fs::write(&path, b"short").unwrap();
        assert_eq!(
            verify_file(&path, PACKAGE.len() as u64, &sha(PACKAGE))
                .unwrap_err()
                .code(),
            "update_bad_size"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replaces_an_appimage_and_keeps_the_previous_one() {
        let dir = temp_dir("appimage");
        let target = dir.join("Pharos.AppImage");
        let new_file = dir.join("download.AppImage");
        fs::write(&target, b"old version").unwrap();
        fs::write(&new_file, PACKAGE).unwrap();

        let backup =
            replace_appimage(&target, &new_file, PACKAGE.len() as u64, &sha(PACKAGE)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), PACKAGE);
        assert_eq!(fs::read(&backup).unwrap(), b"old version");
        assert_eq!(backup, dir.join("Pharos.AppImage.old"));
        assert!(!dir.join(".Pharos.AppImage.new").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }

        // The next update replaces the kept copy with the version it replaces.
        let newer = b"newer version".as_slice();
        fs::write(&new_file, newer).unwrap();
        replace_appimage(&target, &new_file, newer.len() as u64, &sha(newer)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), newer);
        assert_eq!(fs::read(&backup).unwrap(), PACKAGE);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_check_leaves_the_running_appimage_untouched() {
        let dir = temp_dir("appimage-bad");
        let target = dir.join("Pharos.AppImage");
        let new_file = dir.join("download.AppImage");
        fs::write(&target, b"old version").unwrap();
        fs::write(&new_file, b"tampered").unwrap();

        let err =
            replace_appimage(&target, &new_file, PACKAGE.len() as u64, &sha(PACKAGE)).unwrap_err();
        assert_eq!(err.code(), "update_bad_size");
        assert_eq!(fs::read(&target).unwrap(), b"old version");
        assert!(!dir.join("Pharos.AppImage.old").exists());
        assert!(!dir.join(".Pharos.AppImage.new").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_update_lock_refuses_a_second_holder_until_released() {
        let lock = UpdateLock::default();
        let first = lock.try_acquire().unwrap();
        assert!(matches!(lock.try_acquire(), Err(UpdateError::Busy)));
        assert_eq!(lock.try_acquire().err().unwrap().code(), "update_busy");
        drop(first);
        assert!(!lock.is_held());
        let _again = lock.try_acquire().unwrap();
        assert!(lock.is_held());
    }

    #[test]
    fn the_update_lock_is_released_on_an_error_path() {
        fn failing_install(lock: &UpdateLock) -> Result<(), UpdateError> {
            let _guard = lock.try_acquire()?;
            Err(UpdateError::BadSize)
        }
        let lock = UpdateLock::default();
        assert!(matches!(failing_install(&lock), Err(UpdateError::BadSize)));
        assert!(!lock.is_held());
    }

    #[test]
    fn only_one_of_many_concurrent_calls_gets_the_update_lock() {
        const CALLS: usize = 16;
        let lock = Arc::new(UpdateLock::default());
        let winners = Arc::new(AtomicUsize::new(0));
        let attempts = Arc::new(AtomicUsize::new(0));
        let start = Arc::new(std::sync::Barrier::new(CALLS));
        let threads: Vec<_> = (0..CALLS)
            .map(|_| {
                let lock = lock.clone();
                let (winners, attempts, start) = (winners.clone(), attempts.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    let guard = lock.try_acquire();
                    attempts.fetch_add(1, Ordering::SeqCst);
                    if let Ok(guard) = guard {
                        winners.fetch_add(1, Ordering::SeqCst);
                        // Hold the lock until every other call has tried.
                        while attempts.load(Ordering::SeqCst) < CALLS {
                            std::thread::yield_now();
                        }
                        drop(guard);
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(winners.load(Ordering::SeqCst), 1);
        assert!(!lock.is_held());
    }
}
