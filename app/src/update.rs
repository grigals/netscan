//! Looks for a newer release on GitHub once a day. Only when asked to it downloads the
//! installer, checks it, and runs it when the program closes.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Releases must be readable without signing in, so this has to be a public repository.
pub const REPO: &str = "grigals/netscan";
/// How often to see whether the daily check is due.
const LOOK: Duration = Duration::from_secs(600);
const SUMS: &str = "SHA256SUMS.txt";
#[cfg(feature = "self-update")]
const MAX_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Clone)]
#[cfg_attr(not(feature = "self-update"), allow(dead_code))] // never reached there
pub enum Status {
    Idle,
    Checking,
    Downloading(String),
    Ready(String, PathBuf),
    UpToDate,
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
    #[cfg(feature = "self-update")]
    size: u64,
    #[cfg(feature = "self-update")]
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

/// Put here by the installer, so a newer one can replace it.
pub fn installed() -> bool {
    std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").exists())
}

/// Checks whenever `due` says so.
pub fn start(ctx: eframe::egui::Context, due: impl Fn() -> bool + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        loop {
            if cfg!(feature = "self-update") && due() {
                check(&ctx);
            }
            std::thread::sleep(LOOK);
        }
    });
}

pub fn check_now(ctx: eframe::egui::Context) {
    std::thread::spawn(move || check(&ctx));
}

/// Gets the newer version that was found.
pub fn download_now(ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        work(&ctx, |ctx| {
            let rel = latest(REPO)?;
            if newer(&rel.tag_name) { fetch(&rel, ctx) } else { Ok(Status::UpToDate) }
        });
    });
}

fn check(ctx: &eframe::egui::Context) {
    work(ctx, |_| {
        let rel = latest(REPO)?;
        Ok(if newer(&rel.tag_name) { Status::Available(rel.tag_name) } else { Status::UpToDate })
    });
}

/// One thing at a time, and nothing more once an update is ready.
fn work(ctx: &eframe::egui::Context, job: impl Fn(&eframe::egui::Context) -> Result<Status, String>) {
    if matches!(status(), Status::Ready(..)) || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    set(Status::Checking, ctx);
    let end = job(ctx).unwrap_or_else(Status::Failed);
    set(end, ctx);
    BUSY.store(false, Ordering::Release);
}

fn fetch(rel: &Release, ctx: &eframe::egui::Context) -> Result<Status, String> {
    let want = format!("NetScan-Setup-{}.exe", rel.tag_name.trim_start_matches('v'));
    let asset = |name: &str| rel.assets.iter().find(|a| a.name == name).ok_or(format!("the release has no {name}"));
    let (setup, sums) = (asset(&want)?, asset(SUMS)?);
    set(Status::Downloading(rel.tag_name.clone()), ctx);
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("no LOCALAPPDATA")?).join("NetScan").join("updates");
    // Installers of earlier updates are no longer needed.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (file, list) = (dir.join(&want), dir.join(SUMS));
    download(sums, &list)?;
    let expected = std::fs::read_to_string(&list).ok().and_then(|t| sum_for(&t, &want)).ok_or("the release has no checksum")?;
    download(setup, &file)?;
    if checksum(&file).as_deref() != Some(expected.as_str()) {
        let _ = std::fs::remove_file(&file);
        return Err("the download does not match its checksum".into());
    }
    Ok(Status::Ready(rel.tag_name.clone(), file))
}

/// The checksum a list ("<hex>  <file>" in each line) has for a file.
fn sum_for(list: &str, name: &str) -> Option<String> {
    let line = list.lines().map(str::split_whitespace).find(|l| l.clone().nth(1) == Some(name))?;
    let sum = line.clone().next()?.to_lowercase();
    (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then_some(sum)
}

fn checksum(file: &Path) -> Option<String> {
    let sum = crate::win::sha256(&std::fs::read(file).ok()?)?;
    Some(sum.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(not(feature = "self-update"))]
fn latest(_repo: &str) -> Result<Release, String> {
    Err("this build does not update itself".into())
}

#[cfg(not(feature = "self-update"))]
fn download(_asset: &Asset, _file: &Path) -> Result<(), String> {
    Err("this build does not update itself".into())
}

#[cfg(feature = "self-update")]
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

#[cfg(feature = "self-update")]
fn latest(repo: &str) -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let text = match agent().get(&url).call() {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::StatusCode(404)) => return Err("no public release found".into()),
        Err(e) => return Err(e.to_string()),
    };
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

#[cfg(feature = "self-update")]
fn download(asset: &Asset, file: &Path) -> Result<(), String> {
    if asset.size > MAX_BYTES {
        return Err("the download is too large".into());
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

    #[test]
    fn checksums_are_found_by_file_name() {
        let sum = "c2342e4f958ba6be98b278ed85f6d107cdda6f30de695ee0059276942d7704d4";
        let list = format!("{}  other.exe\r\n{}  Setup.exe\r\n", "0".repeat(64), sum.to_uppercase());
        assert_eq!(sum_for(&list, "Setup.exe").as_deref(), Some(sum));
        assert_eq!(sum_for(&list, "missing.exe"), None);
        assert_eq!(sum_for("12ab  Setup.exe", "Setup.exe"), None);
    }

    #[test]
    fn a_changed_file_has_another_checksum() {
        let hex = |data: &[u8]| crate::win::sha256(data).unwrap().iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_ne!(hex(b"abd"), hex(b"abc"));
    }

    /// Needs the internet: cargo test -- --ignored
    #[test]
    #[ignore = "needs the internet"]
    #[cfg(feature = "self-update")]
    fn github_answers() {
        let r = latest("cli/cli").unwrap();
        let a = r.assets.iter().find(|a| a.name.ends_with("checksums.txt")).unwrap();
        let f = std::env::temp_dir().join("netscan-update-test.txt");
        download(a, &f).unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().len(), a.size);
        let _ = std::fs::remove_file(f);
    }
}
