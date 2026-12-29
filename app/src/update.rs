//! Looks for a newer release on GitHub once a day. Only when asked to it downloads the
//! installer, checks it, closes the program and runs it.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

/// Where releases come from unless the settings say otherwise. They must be readable without
/// signing in, so it has to be a public repository.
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

/// The earlier releases that can be gone back to. Asked for only when the user wants the list.
#[derive(Clone)]
pub enum Older {
    Unasked,
    Asking,
    Known(Vec<Earlier>),
    Failed(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Earlier {
    pub tag: String,
    pub test: bool,
}

static OLDER: Mutex<Older> = Mutex::new(Older::Unasked);
static STATUS: Mutex<Status> = Mutex::new(Status::Idle);
static BUSY: AtomicBool = AtomicBool::new(false);
/// Counts the changes of where updates come from.
static SOURCE: AtomicU32 = AtomicU32::new(0);
static RELAUNCH: AtomicBool = AtomicBool::new(false);
/// Bytes of the installer that have arrived, and how many there will be.
static ARRIVED: AtomicU64 = AtomicU64::new(0);
static EXPECTED: AtomicU64 = AtomicU64::new(0);

/// How far the download has come, from 0 to 1.
pub fn progress() -> f32 {
    let expected = EXPECTED.load(Ordering::Relaxed);
    if expected == 0 {
        return 0.0;
    }
    (ARRIVED.load(Ordering::Relaxed) as f64 / expected as f64).clamp(0.0, 1.0) as f32
}

/// Which releases count. They always come from `REPO`: an address that could be edited could
/// point the program at someone else's installer.
#[derive(Clone, PartialEq)]
pub struct Source {
    pub test_versions: bool,
}

impl Source {
    pub fn of(cfg: &crate::store::Config) -> Self {
        Source {
            test_versions: cfg.test_versions,
        }
    }
}

/// Can the newer version be downloaded and installed here, rather than only shown?
pub fn can_install() -> bool {
    installed()
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    #[cfg(feature = "self-update")]
    size: u64,
    browser_download_url: String,
}

pub fn status() -> Status {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases")
}

/// Major, minor, patch, then whether it is final and the number of the test version:
/// 1.2.0-beta.1 comes before 1.2.0-beta.2, and both before 1.2.0.
type Version = (u32, u32, u32, bool, u32);

fn version(s: &str) -> Option<Version> {
    let s = s.strip_prefix('v').unwrap_or(s);
    let (core, test) = match s.split_once('-') {
        Some((core, test)) => (core, Some(test)),
        None => (s, None),
    };
    let mut p = core.split('.').map(|x| x.parse().ok());
    let (major, minor, patch) = (p.next()??, p.next()??, p.next()??);
    if p.next().is_some() {
        return None;
    }
    let number = match test {
        None => 0,
        // "beta.2", "rc.1" or just "beta"
        Some(t) => match t.rsplit_once('.') {
            Some((name, n)) if !name.is_empty() => n.parse().ok()?,
            _ if !t.is_empty() && t.chars().all(|c| c.is_ascii_alphabetic()) => 0,
            _ => return None,
        },
    };
    Some((major, minor, patch, test.is_none(), number))
}

fn newer(tag: &str) -> bool {
    version(tag)
        .zip(version(env!("CARGO_PKG_VERSION")))
        .is_some_and(|(a, b)| a > b)
}

/// Put here by the installer, so a newer one can replace it.
pub fn installed() -> bool {
    #[cfg(feature = "installer")]
    return crate::install::is_installed_copy();
    #[cfg(not(feature = "installer"))]
    false
}

/// The settings name another source: what was found at the old one no longer counts.
pub fn forget() {
    let mut status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
    SOURCE.fetch_add(1, Ordering::AcqRel);
    *status = Status::Idle;
}

/// Checks whenever `due` names a source.
pub fn start(ctx: eframe::egui::Context, due: impl Fn() -> Option<Source> + Send + 'static) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        loop {
            if cfg!(feature = "self-update")
                && let Some(source) = due()
            {
                check(&ctx, &source);
            }
            std::thread::sleep(LOOK);
        }
    });
}

pub fn check_now(ctx: eframe::egui::Context, source: Source) {
    std::thread::spawn(move || check(&ctx, &source));
}

/// Gets the newer version that was found.
pub fn download_now(ctx: eframe::egui::Context, source: Source) {
    std::thread::spawn(move || {
        work(&ctx, |tell| {
            match newest(releases(source.test_versions)?, &source) {
                Some(rel) => fetch(&rel, tell),
                None => Ok(Status::UpToDate),
            }
        });
    });
}

fn check(ctx: &eframe::egui::Context, source: &Source) {
    work(ctx, |_| {
        Ok(newest(releases(source.test_versions)?, source)
            .map_or(Status::UpToDate, |rel| Status::Available(rel.tag_name)))
    });
}

pub fn older() -> Older {
    OLDER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_older(older: Older) {
    *OLDER.lock().unwrap_or_else(|e| e.into_inner()) = older;
}

pub fn list_older(ctx: eframe::egui::Context) {
    set_older(Older::Asking);
    std::thread::spawn(move || {
        set_older(match releases(true) {
            Ok(list) => Older::Known(earlier(list)),
            Err(e) => Older::Failed(e),
        });
        ctx.request_repaint();
    });
}

/// The releases before this program that have an installer to check and run, newest first.
fn earlier(list: Vec<Release>) -> Vec<Earlier> {
    let here = version(env!("CARGO_PKG_VERSION"));
    let mut found: Vec<_> = list
        .into_iter()
        .filter(|r| !r.draft && version(&r.tag_name).is_some_and(|v| Some(v) < here))
        .filter(|r| {
            [setup_name(&r.tag_name).as_str(), SUMS]
                .iter()
                .all(|name| r.assets.iter().any(|a| a.name == *name))
        })
        .map(|r| Earlier {
            tag: r.tag_name,
            test: r.prerelease,
        })
        .collect();
    found.sort_by_key(|r| std::cmp::Reverse(version(&r.tag)));
    found
}

/// Gets the release the user picked, to be installed like an update.
pub fn download_version(ctx: eframe::egui::Context, tag: String) {
    std::thread::spawn(move || {
        work(&ctx, |tell| {
            let rel = releases(true)?
                .into_iter()
                .find(|r| !r.draft && r.tag_name == tag)
                .ok_or(format!("{tag} is no longer published"))?;
            fetch(&rel, tell)
        });
    });
}

pub fn version_page(tag: &str) -> String {
    format!("{}/tag/{tag}", releases_page())
}

fn setup_name(tag: &str) -> String {
    format!("NetScan-Setup-{}.exe", tag.trim_start_matches('v'))
}

/// The newest release that counts, if it is newer than this program.
fn newest(list: Vec<Release>, source: &Source) -> Option<Release> {
    list.into_iter()
        .filter(|r| !r.draft && (source.test_versions || !r.prerelease) && newer(&r.tag_name))
        .max_by_key(|r| version(&r.tag_name))
}

/// One thing at a time, and nothing more once an update is ready.
fn work(ctx: &eframe::egui::Context, job: impl Fn(&dyn Fn(Status)) -> Result<Status, String>) {
    if matches!(status(), Status::Ready(..)) || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let source = SOURCE.load(Ordering::Acquire);
    let tell = |s| {
        let mut status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
        // Not when the source was changed in the meantime.
        if SOURCE.load(Ordering::Acquire) == source {
            *status = s;
        }
        drop(status);
        ctx.request_repaint();
    };
    tell(Status::Checking);
    tell(job(&tell).unwrap_or_else(Status::Failed));
    BUSY.store(false, Ordering::Release);
}

fn fetch(rel: &Release, tell: &dyn Fn(Status)) -> Result<Status, String> {
    let want = setup_name(&rel.tag_name);
    let asset = |name: &str| {
        rel.assets
            .iter()
            .find(|a| a.name == name)
            .ok_or(format!("the release has no {name}"))
    };
    let (setup, sums) = (asset(&want)?, asset(SUMS)?);
    if !(from_there(setup) && from_there(sums)) {
        return Err("the release points somewhere else".into());
    }
    tell(Status::Downloading(rel.tag_name.clone()));
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("no LOCALAPPDATA")?)
        .join("NetScan")
        .join("updates");
    // Installers of earlier updates are no longer needed.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (file, list) = (dir.join(&want), dir.join(SUMS));
    download(sums, &list)?;
    let expected = std::fs::read_to_string(&list)
        .ok()
        .and_then(|t| sum_for(&t, &want))
        .ok_or("the release has no checksum")?;
    download(setup, &file)?;
    if checksum(&file).as_deref() != Some(expected.as_str()) {
        let _ = std::fs::remove_file(&file);
        return Err("the download does not match its checksum".into());
    }
    Ok(Status::Ready(rel.tag_name.clone(), file))
}

/// Is the file kept where the release is?
fn from_there(asset: &Asset) -> bool {
    let home = format!("https://github.com/{REPO}/releases/download/");
    asset
        .browser_download_url
        .get(..home.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(&home))
}

/// The checksum a list ("<hex>  <file>" in each line) has for a file.
fn sum_for(list: &str, name: &str) -> Option<String> {
    let line = list
        .lines()
        .map(str::split_whitespace)
        .find(|l| l.clone().nth(1) == Some(name))?;
    let sum = line.clone().next()?.to_lowercase();
    (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then_some(sum)
}

fn checksum(file: &Path) -> Option<String> {
    let sum = crate::win::sha256(&std::fs::read(file).ok()?)?;
    Some(sum.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(not(feature = "self-update"))]
fn releases(_all: bool) -> Result<Vec<Release>, String> {
    Err("this build does not update itself".into())
}

#[cfg(not(feature = "self-update"))]
fn download(_asset: &Asset, _file: &Path) -> Result<(), String> {
    Err("this build does not update itself".into())
}

#[cfg(feature = "self-update")]
fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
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
fn releases(all: bool) -> Result<Vec<Release>, String> {
    // The list has the test versions and the earlier releases too.
    let what = if all { "?per_page=50" } else { "/latest" };
    let url = format!("https://api.github.com/repos/{REPO}/releases{what}");
    let text = match agent().get(&url).call() {
        Ok(mut r) => r.body_mut().read_to_string().map_err(|e| e.to_string())?,
        Err(ureq::Error::StatusCode(404)) => {
            return Err("no releases were found on GitHub".into());
        }
        Err(e) => return Err(e.to_string()),
    };
    parse(&text)
}

#[cfg(feature = "self-update")]
fn download(asset: &Asset, file: &Path) -> Result<(), String> {
    use std::io::{Read, Write};
    if asset.size > MAX_BYTES {
        return Err("the download is too large".into());
    }
    let mut r = agent()
        .get(&asset.browser_download_url)
        .call()
        .map_err(|e| e.to_string())?;
    let mut body = r.body_mut().with_config().limit(MAX_BYTES).reader();
    let part = file.with_extension("part");
    let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    EXPECTED.store(asset.size, Ordering::Relaxed);
    ARRIVED.store(0, Ordering::Relaxed);
    let mut n = 0;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let got = body.read(&mut chunk).map_err(|e| e.to_string())?;
        if got == 0 {
            break;
        }
        out.write_all(&chunk[..got]).map_err(|e| e.to_string())?;
        n += got as u64;
        ARRIVED.store(n, Ordering::Relaxed);
    }
    drop(out);
    if n != asset.size {
        return Err("the download was incomplete".into());
    }
    std::fs::rename(part, file).map_err(|e| e.to_string())
}

/// GitHub sends one release or a list of them.
#[cfg_attr(not(feature = "self-update"), allow(dead_code))]
fn parse(text: &str) -> Result<Vec<Release>, String> {
    let odd = |_| "GitHub sent something unexpected".to_owned();
    if text.trim_start().starts_with('[') {
        serde_json::from_str(text).map_err(odd)
    } else {
        serde_json::from_str(text).map(|r| vec![r]).map_err(odd)
    }
}

/// Ask for the program to start again after the update.
pub fn relaunch() {
    RELAUNCH.store(true, Ordering::Relaxed);
}

/// Called as the program closes: hands over to a downloaded installer.
pub fn apply_on_exit() {
    if let Status::Ready(_, file) = status() {
        let again = if RELAUNCH.load(Ordering::Relaxed) {
            "/relaunch=1"
        } else {
            "/relaunch=0"
        };
        let _ = Command::new(file)
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", again])
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(version("v0.10.0") > version("0.9.9"));
        assert_eq!(version("v1.2"), None);
        assert!(version("v1.2.3-beta.1") < version("v1.2.3-beta.2"));
        assert!(version("v1.2.3-beta.2") < version("v1.2.3"));
        assert!(version("v1.2.3") < version("v1.3.0-beta.1"));
        assert!(version("v1.2.3-beta").is_some());
        assert_eq!(version("v1.2.3-"), None);
        assert_eq!(version("v1.2.3-beta.x"), None);
        assert!(!newer(concat!("v", env!("CARGO_PKG_VERSION"))));
        assert!(newer("v999.0.0"));
        assert!(!newer("nonsense"));
    }

    #[test]
    fn test_versions_count_only_when_asked_for() {
        let text = r#"[{"tag_name":"v999.2.0","draft":true,"assets":[]},{"tag_name":"v999.1.0","prerelease":true,"assets":[]},
            {"tag_name":"v999.0.0","assets":[]},{"tag_name":"v0.0.1","assets":[]}]"#;
        let pick = |test_versions| {
            newest(parse(text).unwrap(), &Source { test_versions }).map(|r| r.tag_name)
        };
        assert_eq!(
            (pick(false).as_deref(), pick(true).as_deref()),
            (Some("v999.0.0"), Some("v999.1.0"))
        );
        assert_eq!(
            parse(r#"{"tag_name":"v1.0.0","assets":[]}"#).unwrap().len(),
            1
        );
        assert!(parse("<html>").is_err());
    }

    #[test]
    fn files_from_elsewhere_are_refused() {
        let text = |url: &str| {
            format!(
                r#"{{"tag_name":"v1.0.0","assets":[{{"name":"a","size":1,"browser_download_url":"{url}"}}]}}"#
            )
        };
        let ok = |url: &str| from_there(&parse(&text(url)).unwrap()[0].assets[0]);
        assert!(ok(
            "https://github.com/Grigals/NetScan/releases/download/v1.0.0/a"
        ));
        assert!(!ok(
            "https://github.com/other/netscan/releases/download/v1.0.0/a"
        ));
        assert!(!ok(
            "https://github.com.example.com/grigals/netscan/releases/download/a"
        ));
        assert!(!ok("short"));
    }

    #[test]
    fn only_earlier_releases_with_an_installer_can_be_gone_back_to() {
        let release = |tag: &str, draft: bool, files: &[&str]| {
            let assets = files
                .iter()
                .map(|f| format!(r#"{{"name":"{f}","size":1,"browser_download_url":""}}"#))
                .collect::<Vec<_>>()
                .join(",");
            format!(r#"{{"tag_name":"{tag}","draft":{draft},"assets":[{assets}]}}"#)
        };
        let full = |tag: &str, draft| release(tag, draft, &[&setup_name(tag), SUMS]);
        let text = format!(
            "[{}]",
            [
                full("v0.0.1", false),
                full("v0.0.2", false),
                full("v0.0.3", true),
                release("v0.0.4", false, &[SUMS]),
                full("v999.0.0", false),
                full(concat!("v", env!("CARGO_PKG_VERSION")), false),
            ]
            .join(",")
        );
        let tags: Vec<_> = earlier(parse(&text).unwrap())
            .into_iter()
            .map(|r| r.tag)
            .collect();
        assert_eq!(tags, ["v0.0.2", "v0.0.1"]);
    }

    #[test]
    fn checksums_are_found_by_file_name() {
        let sum = "c2342e4f958ba6be98b278ed85f6d107cdda6f30de695ee0059276942d7704d4";
        let list = format!(
            "{}  other.exe\r\n{}  Setup.exe\r\n",
            "0".repeat(64),
            sum.to_uppercase()
        );
        assert_eq!(sum_for(&list, "Setup.exe").as_deref(), Some(sum));
        assert_eq!(sum_for(&list, "missing.exe"), None);
        assert_eq!(sum_for("12ab  Setup.exe", "Setup.exe"), None);
    }

    #[test]
    fn a_changed_file_has_another_checksum() {
        let hex = |data: &[u8]| {
            crate::win::sha256(data)
                .unwrap()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_ne!(hex(b"abd"), hex(b"abc"));
    }

    /// Needs the internet: cargo test -- --ignored
    #[test]
    #[ignore = "needs the internet"]
    #[cfg(feature = "self-update")]
    fn github_answers() {
        let r = releases(false).unwrap().remove(0);
        let a = r.assets.iter().find(|a| a.name == SUMS).unwrap();
        assert!(from_there(a));
        let f = std::env::temp_dir().join("netscan-update-test.txt");
        download(a, &f).unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().len(), a.size);
        let _ = std::fs::remove_file(f);
    }
}
