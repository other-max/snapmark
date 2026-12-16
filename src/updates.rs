//! Update checks on Linux and Windows. (macOS uses Sparkle instead: see
//! platform/macos/updater.rs.)
//!
//! `snapmark --check-updates` asks GitHub for the latest release. If it is newer than this
//! build, a notification offers to install it. For the .deb that means downloading the
//! new package and installing it with `pkexec apt-get install`, which asks for the
//! password in the desktop's own dialog. The download must match the SHA-256 that GitHub
//! recorded when the release was published. Other installs (built from source) get a button
//! to the release page instead. On Windows the release page opens: the .exe is replaced
//! by hand.
//!
//! The same check runs on its own at most once a day, in the background after a capture
//! (and when the Windows tray app starts), unless `check_for_updates = false` is set in
//! config.toml. Only that check is quiet:
//! "up to date" and errors are shown only when someone asked. The check sends GitHub
//! nothing but the request itself (its user agent names this version).

#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime};

use crate::config::Config;
use crate::platform;

const REPO: &str = "other-max/snapmark";
/// The .deb's name on every release (see .github/workflows/linux.yml).
#[cfg(target_os = "linux")]
const DEB_ASSET: &str = "snapmark-linux-amd64.deb";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The parts of a GitHub release that matter here.
#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[cfg(target_os = "linux")]
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(serde::Deserialize)]
#[cfg(target_os = "linux")]
struct Asset {
    name: String,
    browser_download_url: String,
    /// "sha256:<hex>", which GitHub records when the file is uploaded.
    digest: Option<String>,
}

/// "v1.2.3" or "1.2.3" → (1, 2, 3). Anything after the patch number (e.g. "-beta") is
/// ignored; GitHub's "latest" release is never a pre-release anyway.
fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches('v');
    let mut parts = s.splitn(3, '.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?;
    let patch = patch[..patch.find(|c: char| !c.is_ascii_digit()).unwrap_or(patch.len())].parse().ok()?;
    Some((major, minor, patch))
}

fn is_newer(tag: &str, current: &str) -> bool {
    matches!((parse_version(tag), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// `timeout` covers the whole request, body included.
fn agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let provider = if cfg!(windows) { TlsProvider::NativeTls } else { TlsProvider::Rustls };
    ureq::Agent::config_builder()
        // The system's certificates, so a network that inspects TLS with its own
        // certificate authority (common at work) doesn't break the check.
        .tls_config(TlsConfig::builder().provider(provider).root_certs(RootCerts::PlatformVerifier).build())
        .timeout_global(Some(timeout))
        .user_agent(concat!("snapmark/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn latest_release() -> Result<Release, ureq::Error> {
    agent(Duration::from_secs(30))
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .read_json()
}

/// `snapmark --check-updates`; `quiet` is the daily background check.
pub fn check(quiet: bool) {
    let current = env!("CARGO_PKG_VERSION");
    let release = match latest_release() {
        Ok(r) => r,
        Err(e) => {
            if quiet {
                log::warn!("update check failed: {e}");
            } else {
                platform::report_error("Couldn't check for updates", &e);
            }
            return;
        }
    };
    if !is_newer(&release.tag_name, current) {
        if !quiet {
            platform::notify("Snapmark is up to date", &format!("You have the latest version, {current}."), None);
        }
        return;
    }
    let version = release.tag_name.trim_start_matches('v');
    #[cfg(windows)]
    {
        if quiet {
            platform::notify(
                "Snapmark update available",
                &format!(
                    "Version {version} is available (you have {current}). To get it, right-click the \
                     Snapmark tray icon and choose Check for updates."
                ),
                None,
            );
        } else {
            platform::notify(
                "Snapmark update available",
                &format!("Version {version} is available (you have {current}). Opening its download page."),
                None,
            );
            open_url(&release.html_url);
        }
    }
    #[cfg(target_os = "linux")]
    offer_linux(&release, version, current, quiet);
}

/// Installs the .deb when Snapmark came from it, else offers the release page.
#[cfg(target_os = "linux")]
fn offer_linux(release: &Release, version: &str, current: &str, quiet: bool) {
    let deb = release.assets.iter().find(|a| a.name == DEB_ASSET);
    // Each platform's build adds its file to the release on its own, so a release can be
    // "latest" for a few minutes before its .deb is there. The daily check waits for it.
    if quiet && deb.is_none() && installed_from_deb() {
        return;
    }
    let body = format!("Version {version} is available (you have {current}).");
    match (deb, pkexec()) {
        (Some(deb), Some(pkexec)) if installed_from_deb() => {
            if ask(&body, "Install update", quiet) {
                install(deb, version, pkexec);
            }
        }
        _ => {
            if ask(&body, "Open download page", quiet) {
                open_url(&release.html_url);
            }
        }
    }
}

/// Offers the update in a notification with one button and waits for a click. Without
/// buttons (not every desktop shows them), a check someone asked for goes ahead, and the
/// daily one says where to ask.
#[cfg(target_os = "linux")]
fn ask(body: &str, button: &str, quiet: bool) -> bool {
    const TITLE: &str = "Snapmark update available";
    let has_buttons = notify_rust::get_capabilities().is_ok_and(|caps| caps.iter().any(|c| c == "actions"));
    if !has_buttons {
        if quiet {
            platform::notify(
                TITLE,
                &format!("{body} To install it, right-click Snapmark in the app menu and choose Check for Updates."),
                Some("snapmark"),
            );
        }
        return !quiet;
    }
    let shown = notify_rust::Notification::new()
        .appname("Snapmark")
        .summary(TITLE)
        .body(body)
        .icon("snapmark")
        .action("go", button)
        // Stay in the notification list until dealt with: the process waits for it.
        .timeout(notify_rust::Timeout::Never)
        .show();
    let Ok(handle) = shown else { return false };
    let mut go = false;
    handle.wait_for_action(|action| go = action == "go");
    go
}

/// Installed by the .deb (rather than built from source): apt can replace it. The .deb
/// is built for amd64 only.
#[cfg(target_os = "linux")]
fn installed_from_deb() -> bool {
    if !cfg!(target_arch = "x86_64") {
        return false;
    }
    let exe = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    exe.as_deref() == Some(Path::new("/usr/bin/snapmark")) && Path::new("/var/lib/dpkg/info/snapmark.list").exists()
}

#[cfg(target_os = "linux")]
fn pkexec() -> Option<&'static Path> {
    ["/usr/bin/pkexec", "/bin/pkexec"].into_iter().map(Path::new).find(|p| p.exists())
}

/// Downloads the .deb, checks it against the SHA-256 GitHub recorded for it, and
/// installs it through pkexec (the desktop asks for the password).
#[cfg(target_os = "linux")]
fn install(asset: &Asset, version: &str, pkexec: &Path) {
    let dir = match tempfile::Builder::new().prefix("snapmark-update-").tempdir() {
        Ok(d) => d,
        Err(e) => return platform::report_error("Couldn't download the update", &e),
    };
    let deb = dir.path().join(DEB_ASSET);
    let result = download(&asset.browser_download_url, &deb).and_then(|sha256| {
        match asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
            Some(want) if want.eq_ignore_ascii_case(&sha256) => {}
            Some(_) => return Err(std::io::Error::other("the download doesn't match the release (checksum differs)")),
            None => return Err(std::io::Error::other("the release has no checksum for the package")),
        }
        // apt reads the file as its own sandbox user, so it must be world-readable.
        set_mode(dir.path(), 0o755)?;
        set_mode(&deb, 0o644)?;
        let status = Command::new(pkexec)
            .args(["apt-get", "install", "-y", "-o", "DPkg::Lock::Timeout=120"])
            .arg(&deb)
            .status()?;
        match status.code() {
            Some(0) => Ok(()),
            // pkexec: 126 = the password dialog was dismissed, 127 = not authorized.
            Some(126 | 127) => Err(std::io::Error::other("the update needs an administrator password")),
            _ => Err(std::io::Error::other(format!("apt-get failed ({status})"))),
        }
    });
    drop(dir);
    match result {
        Ok(()) => platform::notify(
            "Snapmark updated",
            &format!("Version {version} is installed. Your next screenshot uses it."),
            Some("snapmark"),
        ),
        Err(e) => platform::report_error("Snapmark wasn't updated", &e),
    }
}

/// Saves `url` to `to` and returns its SHA-256 in hex.
#[cfg(target_os = "linux")]
fn download(url: &str, to: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    let mut response = agent(Duration::from_secs(10 * 60)).get(url).call().map_err(std::io::Error::other)?;
    let mut file = std::fs::File::create(to)?;
    // The .deb is a few MB; the default 10 MB body limit would be too close for comfort.
    let mut body = response.body_mut().with_config().limit(200 * 1024 * 1024).reader();
    let mut hash = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    file.sync_all()?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(target_os = "linux")]
fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

fn open_url(url: &str) {
    // Explorer opens a URL in the default browser.
    let opener = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    if let Err(e) = Command::new(opener).arg(url).spawn() {
        platform::report_error("Couldn't open the download page", &e);
    }
}

fn stamp_path() -> PathBuf {
    crate::config::state_path().with_file_name("last-update-check")
}

/// After a capture: starts the daily check in a process of its own, so a slow network
/// never holds up the screenshot and the notification can wait for a click.
pub fn check_in_background_if_due(config: &Config) {
    if !config.check_for_updates {
        return;
    }
    let stamp = stamp_path();
    let due = std::fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_none_or(|age| age >= DAY);
    if !due {
        return;
    }
    // Stamp first: a check that fails waits a day like one that succeeds.
    if let Some(dir) = stamp.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&stamp, "").is_err() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = Command::new(exe);
    cmd.args(["--check-updates", "--quiet"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Own session, like the clipboard server: it must outlive this capture.
    // SAFETY: setsid is async-signal-safe and touches nothing in the parent.
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(std::io::Error::from));
    }
    if let Err(e) = cmd.spawn() {
        log::warn!("could not start the update check: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.2.1"), Some((0, 2, 1)));
        assert_eq!(parse_version("1.10.0-beta.2"), Some((1, 10, 0)));
        assert_eq!(parse_version("nightly"), None);
        assert!(is_newer("v0.3.0", "0.2.1"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("v0.2.1", "0.2.1"));
        assert!(!is_newer("v0.2.0", "0.2.1"));
        assert!(!is_newer("garbage", "0.2.1"));
    }

    #[test]
    fn release_json() {
        let r: Release = serde_json::from_str(
            r#"{"tag_name":"v0.3.0","html_url":"https://example.com/r","assets":[
                {"name":"snapmark-linux-amd64.deb","browser_download_url":"https://example.com/d","size":1,
                 "digest":"sha256:ab"}]}"#,
        )
        .unwrap();
        assert_eq!(r.tag_name, "v0.3.0");
        #[cfg(target_os = "linux")]
        {
            assert_eq!(r.assets[0].name, DEB_ASSET);
            assert_eq!(r.assets[0].digest.as_deref(), Some("sha256:ab"));
        }
    }
}
