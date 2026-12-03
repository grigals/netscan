//! Looks for a newer release on GitHub, downloads its installer in the background,
//! and runs it when the program closes.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Releases must be readable without signing in, so this has to be a public repository.
pub const REPO: &str = "grigals/netscan";
const EVERY: Duration = Duration::from_secs(6 * 3600);
const MAX_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Clone)]
pub enum Status {
    Idle,
    Checking,
    Downloading(String),
    Ready(String, PathBuf),
    UpToDate,
    /// Newer, but this copy was not put here by the installer.
    Available(String),
    Failed(String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Idle);
static BUSY: AtomicBool = AtomicBool::new(false);
static RELAUNCH: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

pub fn status() -> Status {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set(s: Status, ctx: &eframe::egui::Context) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = s;
    ctx.request_repaint();
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

fn version(s: &str) -> Option<(u32, u32, u32)> {
    let mut p = s.strip_prefix('v').unwrap_or(s).split('.').map(|x| x.parse().ok());
    let v = (p.next()??, p.next()??, p.next()??);
    p.next().is_none().then_some(v)
}

fn newer(tag: &str) -> bool {
    version(tag).zip(version(env!("CARGO_PKG_VERSION"))).is_some_and(|(a, b)| a > b)
}

fn installed() -> bool {
    std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").exists())
}

/// Checks now and then, as long as `enabled` says so.
pub fn start(ctx: eframe::egui::Context, enabled: impl Fn() -> bool + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        loop {
            if enabled() {
                check(&ctx);
            }
            std::thread::sleep(EVERY);
        }
    });
}

pub fn check_now(ctx: eframe::egui::Context) {
    std::thread::spawn(move || check(&ctx));
}

fn check(ctx: &eframe::egui::Context) {
    if matches!(status(), Status::Ready(..)) || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    set(Status::Checking, ctx);
    let end = fetch(ctx).unwrap_or_else(Status::Failed);
    set(end, ctx);
    BUSY.store(false, Ordering::Release);
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .user_agent("NetScan-updater")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into()
}

fn latest(repo: &str) -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let text = match agent().get(&url).call() {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::StatusCode(404)) => return Err("no public release found".into()),
        Err(e) => return Err(e.to_string()),
    };
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn fetch(ctx: &eframe::egui::Context) -> Result<Status, String> {
    let rel = latest(REPO)?;
    if !newer(&rel.tag_name) {
        return Ok(Status::UpToDate);
    }
    if !installed() {
        return Ok(Status::Available(rel.tag_name));
    }
    let want = format!("NetScan-Setup-{}.exe", rel.tag_name.trim_start_matches('v'));
    let asset = rel.assets.iter().find(|a| a.name == want).ok_or("the release has no installer")?;
    set(Status::Downloading(rel.tag_name.clone()), ctx);
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("no LOCALAPPDATA")?).join("NetScan").join("updates");
    // Installers of earlier updates are no longer needed.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(&want);
    download(asset, &file)?;
    Ok(Status::Ready(rel.tag_name, file))
}

fn download(asset: &Asset, file: &Path) -> Result<(), String> {
    if asset.size > MAX_BYTES {
        return Err("the installer is too large".into());
    }
    let mut r = agent().get(&asset.browser_download_url).call().map_err(|e| e.to_string())?;
    let mut body = r.body_mut().with_config().limit(MAX_BYTES).reader();
    let part = file.with_extension("part");
    let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let n = std::io::copy(&mut body, &mut out).map_err(|e| e.to_string())?;
    drop(out);
    if n != asset.size {
        return Err("the download was incomplete".into());
    }
    std::fs::rename(part, file).map_err(|e| e.to_string())
}

/// Ask for the program to start again after the update.
pub fn relaunch() {
    RELAUNCH.store(true, Ordering::Relaxed);
}

/// Called as the program closes: hands over to a downloaded installer.
pub fn apply_on_exit() {
    if let Status::Ready(_, file) = status() {
        let again = if RELAUNCH.load(Ordering::Relaxed) { "/relaunch=1" } else { "/relaunch=0" };
        let _ = Command::new(file).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", again]).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(version("v0.10.0") > version("0.9.9"));
        assert_eq!(version("v1.2"), None);
        assert_eq!(version("v1.2.3-beta"), None);
        assert!(!newer(concat!("v", env!("CARGO_PKG_VERSION"))));
        assert!(newer("v999.0.0"));
        assert!(!newer("nonsense"));
    }

    /// Needs the internet: cargo test -- --ignored
    #[test]
    #[ignore]
    fn github_answers() {
        let r = latest("cli/cli").unwrap();
        let a = r.assets.iter().find(|a| a.name.ends_with("checksums.txt")).unwrap();
        let f = std::env::temp_dir().join("netscan-update-test.txt");
        download(a, &f).unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().len(), a.size);
        let _ = std::fs::remove_file(f);
    }
}
