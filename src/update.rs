//! Self-update from the latest GitHub release.
//!
//! Flow: [`check`] asks the GitHub API for the latest release. If its version is newer than
//! the running one and it carries an asset for this platform plus a signed checksum list, the
//! UI offers it. [`download_and_install`] then:
//!
//! 1. downloads `SHA256SUMS.txt` and `SHA256SUMS.txt.sig` and verifies the Ed25519 signature
//!    with the public key compiled into the app (`assets/update-public-key.pem`);
//! 2. downloads the platform asset and checks its SHA-256 against the signed list;
//! 3. replaces the installed app in place.
//!
//! The asset name contains the release tag, so an older signed checksum list cannot vouch for
//! a newer tag (no replay or downgrade). Installation never asks for elevated rights: if the
//! install location is not writable by the current user, the update fails with a message and
//! the UI offers the release page instead.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// GitHub repository that publishes releases.
pub const REPO: &str = "Raphael-Penning/rapidpost";
/// Bundle identifier written by `scripts/bundle-macos.sh`.
pub const BUNDLE_ID: &str = "io.github.raphael-penning.rapidpost";
/// Name of the checksum list and its detached signature in every release.
pub const SUMS_NAME: &str = "SHA256SUMS.txt";
pub const SIG_NAME: &str = "SHA256SUMS.txt.sig";

/// Public key (SubjectPublicKeyInfo PEM) that signs `SHA256SUMS.txt`. The release workflow
/// verifies each signature against this same file before publishing.
const PUBLIC_KEY_PEM: &str = include_str!("../assets/update-public-key.pem");

/// Upper bounds for downloads; real assets are far smaller.
const MAX_ASSET_BYTES: u64 = 256 * 1024 * 1024;
const MAX_SUMS_BYTES: u64 = 64 * 1024;
const MAX_SIG_BYTES: u64 = 1024;
const MAX_API_BYTES: u64 = 2 * 1024 * 1024;

/// Prefix for leftovers next to the installed app (staging dirs, moved-aside old versions).
const LEFTOVER_PREFIX: &str = ".rapidpost-update-";

/// A newer release that can be installed on this platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    /// Release page, offered when the automatic install is not possible.
    pub page_url: String,
    asset: Asset,
    sums: Asset,
    sig: Asset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asset {
    name: String,
    url: String,
    size: u64,
}

/// Result of a successful install: what to start to run the new version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub version: Version,
    pub relaunch: PathBuf,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("CARGO_PKG_VERSION is valid semver")
}

/// `false` when the user disabled the startup check with `RAPIDPOST_NO_UPDATE_CHECK`.
pub fn check_enabled() -> bool {
    std::env::var_os("RAPIDPOST_NO_UPDATE_CHECK").is_none_or(|v| v.is_empty())
}

/// Release asset for this platform and tag, as built by `.github/workflows/release.yml`.
pub fn platform_asset_name(tag: &str) -> Option<String> {
    if cfg!(target_os = "macos") {
        Some(format!("RapidPost-{tag}-macos-universal.zip"))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(format!("rapidpost-{tag}-linux-x86_64.tar.gz"))
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(format!("RapidPost-{tag}-windows-x86_64.zip"))
    } else {
        None
    }
}

/// API endpoint for the latest release. `RAPIDPOST_UPDATE_FEED` overrides it (used by tests and
/// mirrors); the signature check below still applies, so the override cannot inject updates.
fn feed_url() -> (String, bool) {
    match std::env::var("RAPIDPOST_UPDATE_FEED") {
        Ok(url) if !url.is_empty() => (url, true),
        _ => (
            format!("https://api.github.com/repos/{REPO}/releases/latest"),
            false,
        ),
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("RapidPost/", env!("CARGO_PKG_VERSION"), " (self-update)"))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
}

/// Asks the release feed for a newer version. `Ok(None)` means up to date, or the newest
/// release has no signed asset for this platform.
pub async fn check() -> Result<Option<Release>, String> {
    let (url, overridden) = feed_url();
    let response = client()?
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Update check failed: HTTP {}", response.status()));
    }
    let body = read_capped(response, MAX_API_BYTES).await?;
    let release: GhRelease =
        serde_json::from_slice(&body).map_err(|e| format!("Update check failed: {e}"))?;
    Ok(select_release(release, &current_version(), !overridden))
}

/// Picks the release apart; `None` unless it is newer, final and fully signed for this platform.
fn select_release(release: GhRelease, current: &Version, strict_urls: bool) -> Option<Release> {
    if release.draft || release.prerelease {
        return None;
    }
    let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
    if !version.pre.is_empty() || version <= *current {
        return None;
    }
    let asset_name = platform_asset_name(&release.tag_name)?;
    let download_prefix = format!("https://github.com/{REPO}/releases/download/");
    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .filter(|a| !strict_urls || a.browser_download_url.starts_with(&download_prefix))
            .map(|a| Asset {
                name: a.name.clone(),
                url: a.browser_download_url.clone(),
                size: a.size,
            })
    };
    let asset = find(&asset_name)?;
    if asset.size > MAX_ASSET_BYTES {
        return None;
    }
    Some(Release {
        version,
        page_url: release.html_url.clone(),
        sums: find(SUMS_NAME)?,
        sig: find(SIG_NAME)?,
        asset,
        tag: release.tag_name,
    })
}

/// Upper bound for all downloads together, so a stalled server cannot keep the install
/// pending. Installation itself is not cancelled once it started.
const DOWNLOAD_DEADLINE: Duration = Duration::from_secs(15 * 60);

/// Downloads and verifies `release`, then installs it. Blocking file work runs off the async
/// runtime.
pub async fn download_and_install(release: Release) -> Result<Installed, String> {
    let archive = tokio::time::timeout(DOWNLOAD_DEADLINE, fetch_verified(&release))
        .await
        .unwrap_or_else(|_| Err("Update download timed out. Try again later.".to_string()))?;
    let tag = release.tag.clone();
    let version = release.version.clone();
    tokio::task::spawn_blocking(move || install(&archive, &tag))
        .await
        .map_err(|e| format!("Update failed: {e}"))?
        .map(|relaunch| Installed { version, relaunch })
}

/// Downloads the signed checksum list and the platform asset; returns the asset once its
/// SHA-256 matches the signed list.
async fn fetch_verified(release: &Release) -> Result<Vec<u8>, String> {
    let client = client()?;
    let sums = download(&client, &release.sums, MAX_SUMS_BYTES).await?;
    let sig = download(&client, &release.sig, MAX_SIG_BYTES).await?;
    let expected = verified_digest(&sums, &sig, &public_key()?, &release.asset.name)?;
    let archive = download(&client, &release.asset, MAX_ASSET_BYTES).await?;
    check_digest(&archive, &expected)?;
    Ok(archive)
}

async fn download(client: &reqwest::Client, asset: &Asset, cap: u64) -> Result<Vec<u8>, String> {
    let response = client
        .get(&asset.url)
        .send()
        .await
        .map_err(|e| format!("Download of {} failed: {e}", asset.name))?;
    if !response.status().is_success() {
        return Err(format!(
            "Download of {} failed: HTTP {}",
            asset.name,
            response.status()
        ));
    }
    read_capped(response, cap).await
}

async fn read_capped(mut response: reqwest::Response, cap: u64) -> Result<Vec<u8>, String> {
    if response.content_length().is_some_and(|len| len > cap) {
        return Err("Download is larger than allowed".to_string());
    }
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Download failed: {e}"))?
    {
        if out.len() as u64 + chunk.len() as u64 > cap {
            return Err("Download is larger than allowed".to_string());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Verification
// ---------------------------------------------------------------------------

/// DER prefix of an Ed25519 SubjectPublicKeyInfo; the raw 32-byte key follows it.
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

fn public_key() -> Result<VerifyingKey, String> {
    #[cfg(feature = "update-e2e")]
    if let Ok(pem) = std::env::var("RAPIDPOST_UPDATE_TEST_KEY") {
        return parse_public_key_pem(&pem);
    }
    parse_public_key_pem(PUBLIC_KEY_PEM)
}

/// Parses an Ed25519 public key in SubjectPublicKeyInfo PEM form (`openssl pkey -pubout`).
pub fn parse_public_key_pem(pem: &str) -> Result<VerifyingKey, String> {
    let b64: String = pem
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("-----"))
        .collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("Invalid public key: {e}"))?;
    let raw: [u8; 32] = der
        .strip_prefix(&ED25519_SPKI_PREFIX[..])
        .and_then(|k| k.try_into().ok())
        .ok_or("Invalid public key: not an Ed25519 key")?;
    VerifyingKey::from_bytes(&raw).map_err(|e| format!("Invalid public key: {e}"))
}

/// Verifies the base64 Ed25519 signature over `sums` and returns the SHA-256 the signed list
/// gives for `asset_name`.
pub fn verified_digest(
    sums: &[u8],
    sig: &[u8],
    key: &VerifyingKey,
    asset_name: &str,
) -> Result<[u8; 32], String> {
    let sig_text = std::str::from_utf8(sig).map_err(|_| "Invalid update signature".to_string())?;
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(sig_text.trim())
        .map_err(|_| "Invalid update signature".to_string())?;
    let signature = Signature::from_slice(&sig_bytes).map_err(|_| "Invalid update signature".to_string())?;
    key.verify(sums, &signature)
        .map_err(|_| "Update signature does not match: the download was rejected".to_string())?;
    let text = std::str::from_utf8(sums).map_err(|_| "Invalid checksum list".to_string())?;
    digest_for(text, asset_name)
}

/// Finds the single `sha256sum` line for `name` (text or binary mode).
fn digest_for(sums: &str, name: &str) -> Result<[u8; 32], String> {
    let mut found = None;
    for line in sums.lines() {
        let Some((hash, rest)) = line.split_once(' ') else {
            continue;
        };
        let file = rest
            .strip_prefix(' ')
            .or_else(|| rest.strip_prefix('*'))
            .unwrap_or(rest);
        if file != name {
            continue;
        }
        if found.is_some() {
            return Err(format!("Checksum list names {name} twice"));
        }
        let mut digest = [0u8; 32];
        hex::decode_to_slice(hash, &mut digest).map_err(|_| format!("Invalid checksum for {name}"))?;
        found = Some(digest);
    }
    found.ok_or_else(|| format!("Checksum list has no entry for {name}"))
}

fn check_digest(data: &[u8], expected: &[u8; 32]) -> Result<(), String> {
    if Sha256::digest(data).as_slice() == expected {
        Ok(())
    } else {
        Err("Checksum mismatch: the download was rejected".to_string())
    }
}

// ---------------------------------------------------------------------------
// Installation
// ---------------------------------------------------------------------------

fn no_write_access(dir: &Path, err: std::io::Error) -> String {
    format!(
        "Cannot write to {} ({err}). Install the update manually from the release page.",
        dir.display()
    )
}

/// Creates a fresh staging directory next to the installed app, so the final rename stays on
/// one volume. Fails cleanly when the user lacks write access (no elevation is attempted).
fn staging_dir(parent: &Path) -> Result<PathBuf, String> {
    let dir = parent.join(format!("{LEFTOVER_PREFIX}{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&dir).map_err(|e| no_write_access(parent, e))?;
    Ok(dir)
}

/// Removes staging directories and moved-aside old versions from an earlier update. Only
/// entries with our prefix are touched, and symlinks are removed, never followed.
pub fn cleanup_leftovers() {
    if let Some(dir) = install_parent() {
        cleanup_dir(&dir);
    }
}

fn cleanup_dir(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(LEFTOVER_PREFIX) {
            continue;
        }
        let path = entry.path();
        let _ = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(_) => continue,
        };
    }
}

/// Directory that contains the installed app (the `.app` bundle on macOS, the executable
/// elsewhere).
fn install_parent() -> Option<PathBuf> {
    install_target().ok()?.parent().map(Path::to_path_buf)
}

/// What the update replaces: the `.app` bundle on macOS, the executable elsewhere.
fn install_target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| format!("Cannot locate the running app: {e}"))?;
    if cfg!(target_os = "macos") {
        bundle_of(&exe).ok_or_else(|| {
            "RapidPost is not running from an app bundle. Install the update manually.".to_string()
        })
    } else {
        Ok(exe)
    }
}

/// `/X/RapidPost.app` for `/X/RapidPost.app/Contents/MacOS/<exe>`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

/// Swaps `new` into `target` with two renames; `target` is moved to `aside` first and restored
/// if the second rename fails. Both paths must be on the same volume.
fn swap_into_place(new: &Path, target: &Path, aside: &Path) -> Result<(), String> {
    let parent = target.parent().unwrap_or(Path::new("."));
    std::fs::rename(target, aside).map_err(|e| no_write_access(parent, e))?;
    if let Err(e) = std::fs::rename(new, target) {
        if let Err(restore) = std::fs::rename(aside, target) {
            // Leave the old copy where it is: the caller keeps the staging dir in this case.
            return Err(format!(
                "Update failed ({e}) and the previous version could not be put back ({restore}). \
                 It is at {}; move it to {} by hand.",
                aside.display(),
                target.display()
            ));
        }
        return Err(no_write_access(parent, e));
    }
    Ok(())
}

/// Removes the staging dir after a failed install, unless the previous version still lives in
/// it because it could not be restored.
fn discard_staging(staging: &Path, target: &Path) {
    if std::fs::symlink_metadata(target).is_ok() {
        let _ = std::fs::remove_dir_all(staging);
    }
}

fn aside_path(staging: &Path, target: &Path) -> PathBuf {
    // Inside the staging dir: cleanup on the next start removes old version and staging at once.
    staging.join(format!(
        "old-{}",
        target.file_name().unwrap_or_default().to_string_lossy()
    ))
}

#[cfg(target_os = "macos")]
fn install(archive: &[u8], _tag: &str) -> Result<PathBuf, String> {
    let bundle = install_target()?;
    let parent = bundle
        .parent()
        .ok_or("App bundle has no parent directory")?
        .to_path_buf();
    let staging = staging_dir(&parent)?;
    let result = install_macos(archive, &bundle, &staging);
    if result.is_err() {
        discard_staging(&staging, &bundle);
    }
    result.map(|()| bundle)
}

#[cfg(target_os = "macos")]
fn install_macos(archive: &[u8], bundle: &Path, staging: &Path) -> Result<(), String> {
    use std::process::Command;

    let zip = staging.join("update.zip");
    std::fs::write(&zip, archive).map_err(|e| format!("Update failed: {e}"))?;
    let unpacked = staging.join("unpacked");
    run(Command::new("/usr/bin/ditto")
        .arg("-x")
        .arg("-k")
        .arg(&zip)
        .arg(&unpacked))?;
    let _ = std::fs::remove_file(&zip);
    let new_bundle = unpacked.join("RapidPost.app");
    let meta = std::fs::symlink_metadata(&new_bundle)
        .map_err(|_| "Update archive has no RapidPost.app".to_string())?;
    if !meta.is_dir() {
        return Err("Update archive has no RapidPost.app".to_string());
    }
    let plist = new_bundle.join("Contents/Info.plist");
    let id = plist_value(&plist, "CFBundleIdentifier")?;
    if id != BUNDLE_ID {
        return Err(format!("Update has unexpected bundle identifier {id}"));
    }
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&new_bundle))?;
    swap_into_place(&new_bundle, bundle, &aside_path(staging, bundle))
}

#[cfg(target_os = "macos")]
fn plist_value(plist: &Path, key: &str) -> Result<String, String> {
    let out = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(plist)
        .output()
        .map_err(|e| format!("Update failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("Update has no {key}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(target_os = "macos")]
fn run(cmd: &mut std::process::Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("Update failed: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Update failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Linux and Windows: the archive holds one executable at a known path.
#[cfg(not(target_os = "macos"))]
fn install(archive: &[u8], tag: &str) -> Result<PathBuf, String> {
    let exe = install_target()?;
    let parent = exe
        .parent()
        .ok_or("Executable has no parent directory")?
        .to_path_buf();
    let binary = extract_binary(archive, tag)?;
    let staging = staging_dir(&parent)?;
    let new = staging.join("new");
    let result = write_executable(&new, &binary)
        .and_then(|()| swap_into_place(&new, &exe, &aside_path(&staging, &exe)));
    if result.is_err() {
        discard_staging(&staging, &exe);
    }
    result.map(|()| exe)
}

#[cfg(not(target_os = "macos"))]
fn write_executable(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    let mut file = options.open(path).map_err(|e| format!("Update failed: {e}"))?;
    file.write_all(data)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("Update failed: {e}"))
}

#[cfg(target_os = "linux")]
fn extract_binary(archive: &[u8], tag: &str) -> Result<Vec<u8>, String> {
    let wanted = format!("rapidpost-{tag}-linux-x86_64/rapidpost");
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar
        .entries()
        .map_err(|e| format!("Invalid update archive: {e}"))?
    {
        let entry = entry.map_err(|e| format!("Invalid update archive: {e}"))?;
        let path = entry.path().map_err(|e| format!("Invalid update archive: {e}"))?;
        let name = path.to_string_lossy();
        if name.trim_start_matches("./") == wanted && entry.header().entry_type().is_file() {
            return read_entry(entry);
        }
    }
    Err(format!("Update archive has no {wanted}"))
}

#[cfg(windows)]
fn extract_binary(archive: &[u8], tag: &str) -> Result<Vec<u8>, String> {
    let wanted = format!("RapidPost-{tag}-windows-x86_64/RapidPost.exe");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))
        .map_err(|e| format!("Invalid update archive: {e}"))?;
    for i in 0..zip.len() {
        let file = zip
            .by_index(i)
            .map_err(|e| format!("Invalid update archive: {e}"))?;
        // Compress-Archive may write backslashes.
        if file.is_file() && file.name().is_ok_and(|n| n.replace('\\', "/") == wanted) {
            return read_entry(file);
        }
    }
    Err(format!("Update archive has no {wanted}"))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn extract_binary(_archive: &[u8], _tag: &str) -> Result<Vec<u8>, String> {
    Err("Automatic updates are not supported on this platform".to_string())
}

#[allow(dead_code)]
fn read_entry(entry: impl Read) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    entry
        .take(MAX_ASSET_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("Invalid update archive: {e}"))?;
    if out.len() as u64 > MAX_ASSET_BYTES {
        return Err("Update archive entry is too large".to_string());
    }
    Ok(out)
}

/// Starts the installed new version. The caller exits the running app afterwards.
pub fn relaunch(path: &Path) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.arg("-n").arg(path);
        c
    } else {
        std::process::Command::new(path)
    };
    cmd.spawn()
        .map(drop)
        .map_err(|e| format!("Could not restart RapidPost: {e}"))
}

/// Opens `url` in the default browser.
pub fn open_in_browser(url: &str) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        std::process::Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        std::process::Command::new("explorer")
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(url)
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open browser: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_PUB: &str = include_str!("../tests/fixtures/update/test-key.pub.pem");
    const TEST_SUMS: &[u8] = include_bytes!("../tests/fixtures/update/SHA256SUMS.txt");
    const TEST_SIG: &[u8] = include_bytes!("../tests/fixtures/update/SHA256SUMS.txt.sig");

    fn gh(tag: &str, names: &[&str]) -> GhRelease {
        GhRelease {
            tag_name: tag.to_string(),
            html_url: format!("https://github.com/{REPO}/releases/tag/{tag}"),
            draft: false,
            prerelease: false,
            assets: names
                .iter()
                .map(|n| GhAsset {
                    name: n.to_string(),
                    browser_download_url: format!("https://github.com/{REPO}/releases/download/{tag}/{n}"),
                    size: 1000,
                })
                .collect(),
        }
    }

    fn full(tag: &str) -> GhRelease {
        let asset = platform_asset_name(tag).unwrap();
        gh(tag, &[&asset, SUMS_NAME, SIG_NAME])
    }

    #[test]
    fn production_key_parses() {
        parse_public_key_pem(PUBLIC_KEY_PEM).unwrap();
    }

    #[test]
    fn openssl_signature_verifies_and_yields_digest() {
        let key = parse_public_key_pem(TEST_PUB).unwrap();
        let digest =
            verified_digest(TEST_SUMS, TEST_SIG, &key, "RapidPost-v9.9.9-macos-universal.zip").unwrap();
        assert_eq!(hex::encode(digest), "a".repeat(64));
    }

    #[test]
    fn tampered_sums_are_rejected() {
        let key = parse_public_key_pem(TEST_PUB).unwrap();
        let mut sums = TEST_SUMS.to_vec();
        sums[0] = if sums[0] == b'a' { b'b' } else { b'a' };
        let err = verified_digest(&sums, TEST_SIG, &key, "RapidPost-v9.9.9-macos-universal.zip").unwrap_err();
        assert!(err.contains("signature"), "{err}");
    }

    #[test]
    fn production_key_rejects_test_signature() {
        let key = parse_public_key_pem(PUBLIC_KEY_PEM).unwrap();
        assert!(verified_digest(TEST_SUMS, TEST_SIG, &key, "RapidPost-v9.9.9-macos-universal.zip").is_err());
    }

    #[test]
    fn missing_or_duplicate_entries_are_errors() {
        let a = "a".repeat(64);
        assert!(digest_for(&format!("{a}  other.zip\n"), "x.zip").is_err());
        assert!(digest_for(&format!("{a}  x.zip\n{a}  x.zip\n"), "x.zip").is_err());
        assert!(digest_for(&format!("{a} *x.zip\n"), "x.zip").is_ok());
        assert!(digest_for("zz  x.zip\n", "x.zip").is_err());
        // A prefix or suffix of the name must not match.
        assert!(digest_for(&format!("{a}  x.zip.bak\n"), "x.zip").is_err());
    }

    #[test]
    fn digest_check() {
        let expected: [u8; 32] = Sha256::digest(b"hello").into();
        assert!(check_digest(b"hello", &expected).is_ok());
        assert!(check_digest(b"hellO", &expected).is_err());
    }

    #[test]
    fn selects_only_newer_final_signed_releases() {
        let current = Version::new(1, 0, 0);
        let r = select_release(full("v1.1.0"), &current, true).unwrap();
        assert_eq!(r.version, Version::new(1, 1, 0));
        assert!(select_release(full("v1.0.0"), &current, true).is_none());
        assert!(select_release(full("v0.9.0"), &current, true).is_none());
        assert!(select_release(full("v2.0.0-beta.1"), &current, true).is_none());
        assert!(select_release(full("2.0.0"), &current, true).is_none());
        let mut pre = full("v2.0.0");
        pre.prerelease = true;
        assert!(select_release(pre, &current, true).is_none());
        // Unsigned release (no .sig) is not offered.
        let asset = platform_asset_name("v2.0.0").unwrap();
        assert!(select_release(gh("v2.0.0", &[&asset, SUMS_NAME]), &current, true).is_none());
        // Asset for another tag does not count.
        let other = platform_asset_name("v1.9.0").unwrap();
        assert!(select_release(gh("v2.0.0", &[&other, SUMS_NAME, SIG_NAME]), &current, true).is_none());
    }

    #[test]
    fn strict_mode_requires_release_download_urls() {
        let mut release = full("v2.0.0");
        release.assets[0].browser_download_url = "https://example.com/evil.zip".to_string();
        assert!(select_release(release, &Version::new(1, 0, 0), true).is_none());
        let mut release = full("v2.0.0");
        release.assets[0].browser_download_url = "http://127.0.0.1:1/a.zip".to_string();
        assert!(select_release(release, &Version::new(1, 0, 0), false).is_some());
    }

    #[test]
    fn oversized_asset_is_not_offered() {
        let mut release = full("v2.0.0");
        release.assets[0].size = MAX_ASSET_BYTES + 1;
        assert!(select_release(release, &Version::new(1, 0, 0), true).is_none());
    }

    #[test]
    fn bundle_detection() {
        assert_eq!(
            bundle_of(Path::new("/Applications/RapidPost.app/Contents/MacOS/rapidpost")),
            Some(PathBuf::from("/Applications/RapidPost.app"))
        );
        assert_eq!(bundle_of(Path::new("/repo/target/release/rapidpost")), None);
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rapidpost-update-test-{tag}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn swap_replaces_target_and_keeps_old_aside() {
        let dir = temp_dir("swap");
        let target = dir.join("RapidPost.app");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("v"), "old").unwrap();
        let staging = staging_dir(&dir).unwrap();
        let new = staging.join("RapidPost.app");
        std::fs::create_dir(&new).unwrap();
        std::fs::write(new.join("v"), "new").unwrap();
        let aside = aside_path(&staging, &target);
        swap_into_place(&new, &target, &aside).unwrap();
        assert_eq!(std::fs::read_to_string(target.join("v")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(aside.join("v")).unwrap(), "old");
        cleanup_dir(&dir);
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("RapidPost.app")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn failed_swap_restores_target() {
        let dir = temp_dir("rollback");
        let target = dir.join("RapidPost.app");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("v"), "old").unwrap();
        let staging = staging_dir(&dir).unwrap();
        let missing = staging.join("does-not-exist");
        assert!(swap_into_place(&missing, &target, &aside_path(&staging, &target)).is_err());
        assert_eq!(std::fs::read_to_string(target.join("v")).unwrap(), "old");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn cleanup_removes_symlinks_without_following() {
        let dir = temp_dir("cleanup");
        let outside = temp_dir("outside");
        std::fs::write(outside.join("keep"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join(format!("{LEFTOVER_PREFIX}link"))).unwrap();
        std::fs::write(dir.join("unrelated"), "x").unwrap();
        cleanup_dir(&dir);
        assert!(outside.join("keep").exists());
        assert!(dir.join("unrelated").exists());
        assert!(!dir.join(format!("{LEFTOVER_PREFIX}link")).exists());
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&outside).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_parent_fails_without_elevation() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("ro");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let result = staging_dir(&dir);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Root ignores mode bits (e.g. in containers); only assert when the write was refused.
        if let Err(err) = result {
            assert!(err.contains("Cannot write"), "{err}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn extracts_linux_binary_from_tarball() {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(3);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(
                &mut header,
                "rapidpost-v9.9.9-linux-x86_64/rapidpost",
                &b"bin"[..],
            )
            .unwrap();
        let gz = builder.into_inner().unwrap().finish().unwrap();
        assert_eq!(extract_binary(&gz, "v9.9.9").unwrap(), b"bin");
        assert!(extract_binary(&gz, "v9.9.8").is_err());
    }
}
