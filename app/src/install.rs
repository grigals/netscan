//! Installing and removing NetScan. The program is its own setup: no administrator is needed,
//! everything goes into the person's own folders.

use crate::win;
use std::path::{Path, PathBuf};
use std::time::Duration;

const EXE: &str = "NetScan.exe";
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\";
/// Up to 0.4.0 the installer was made with Inno Setup; its entry and files are taken over.
const OLD_ENTRY: &str = "{6F1B7A52-3C0E-4E0B-9D55-7A2C41E8B390}_is1";
/// Up to 0.6.0 the third-party licences were called notices.
const OLD_FILES: [&str; 3] = ["unins000.exe", "unins000.dat", "THIRD-PARTY-NOTICES.txt"];
/// Installed beside the program.
const LICENCES: [(&str, &str); 2] = [
    ("LICENSE.txt", include_str!("../../LICENSE")),
    (
        "THIRD-PARTY-LICENSES.txt",
        include_str!("../../THIRD-PARTY-LICENSES.txt"),
    ),
];

#[derive(Clone, Copy)]
pub struct Options {
    pub desktop: bool,
    pub launch: bool,
}

/// Where everything goes.
#[derive(Clone)]
pub struct Places {
    pub program: PathBuf,
    start_link: PathBuf,
    desktop_link: PathBuf,
    /// Settings and known devices.
    data: Option<PathBuf>,
    updates: PathBuf,
    /// Windows' list of installed programs.
    list: String,
}

impl Places {
    pub fn usual() -> Option<Self> {
        let folder = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let (local, roaming) = (folder("LOCALAPPDATA")?, folder("APPDATA")?);
        // The desktop may have been moved (OneDrive), so Windows is asked.
        let desktop = win::read_string(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders",
            "Desktop",
        )
        .map(PathBuf::from)
        .or_else(|| Some(folder("USERPROFILE")?.join("Desktop")))?;
        Some(Places {
            program: local.join("Programs").join("NetScan"),
            start_link: roaming.join("Microsoft\\Windows\\Start Menu\\Programs\\NetScan.lnk"),
            desktop_link: desktop.join("NetScan.lnk"),
            data: crate::store::dir(),
            updates: local.join("NetScan").join("updates"),
            list: UNINSTALL.to_owned(),
        })
    }

    pub fn installed(&self) -> bool {
        self.program.join(EXE).exists()
    }

    /// What an update keeps: the choices made the first time.
    pub fn kept_options(&self) -> Options {
        Options {
            desktop: self.desktop_link.exists(),
            launch: true,
        }
    }

    fn entry(&self) -> String {
        format!("{}NetScan", self.list)
    }
}

/// Is the running program the one that was installed?
pub fn is_installed_copy() -> bool {
    let (Ok(me), Some(places)) = (std::env::current_exe(), Places::usual()) else {
        return false;
    };
    same_file(&me, &places.program.join(EXE))
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Copies the program. A running old copy can be renamed but not overwritten, so it steps aside.
fn copy_program(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("The folder could not be made: {e}"))?;
    let to = dir.join(EXE);
    if same_file(from, &to) {
        return Ok(to);
    }
    let (old, new) = (dir.join("NetScan.old.exe"), dir.join("NetScan.new.exe"));
    std::fs::copy(from, &new).map_err(|e| format!("The program could not be copied: {e}"))?;
    let _ = std::fs::remove_file(&old);
    if to.exists() {
        std::fs::rename(&to, &old)
            .map_err(|e| format!("The old version could not be replaced: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&new, &to) {
        // The old version again rather than nothing.
        let _ = std::fs::rename(&old, &to);
        return Err(format!("The new version could not be put in place: {e}"));
    }
    let _ = std::fs::remove_file(&old);
    Ok(to)
}

fn shortcut(link: &Path, target: &Path) -> Result<(), String> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    if let Some(dir) = link.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // SAFETY: COM is started on this thread first, and the objects are released before it ends.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let make = || -> windows::core::Result<()> {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&HSTRING::from(target.as_os_str()))?;
            if let Some(dir) = target.parent() {
                l.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            l.SetDescription(&HSTRING::from("Shows every device on your network"))?;
            let file: IPersistFile = l.cast()?;
            file.Save(&HSTRING::from(link.as_os_str()), true)
        };
        make().map_err(|e| format!("A shortcut could not be made: {}", e.message()))
    }
}

/// Puts NetScan into Windows' list of installed programs.
fn register(places: &Places, exe: &Path) {
    let entry = places.entry();
    let path = exe.display().to_string();
    for (name, value) in [
        ("DisplayName", "NetScan".to_owned()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_owned()),
        ("DisplayIcon", path.clone()),
        ("Publisher", "grigals".to_owned()),
        ("InstallLocation", places.program.display().to_string()),
        ("UninstallString", format!("\"{path}\" --uninstall")),
        (
            "QuietUninstallString",
            format!("\"{path}\" --uninstall --silent"),
        ),
    ] {
        win::write_string(&entry, name, &value);
    }
    let kilobytes = std::fs::metadata(exe).map_or(0, |m| (m.len() / 1024) as u32);
    for (name, value) in [
        ("NoModify", 1),
        ("NoRepair", 1),
        ("EstimatedSize", kilobytes),
    ] {
        win::write_number(&entry, name, value);
    }
}

pub fn install(from: &Path, places: &Places, o: Options) -> Result<PathBuf, String> {
    close_running(places)?;
    let exe = copy_program(from, &places.program)?;
    for (name, text) in LICENCES {
        std::fs::write(places.program.join(name), text)
            .map_err(|e| format!("The licences could not be copied: {e}"))?;
    }
    shortcut(&places.start_link, &exe)?;
    if o.desktop {
        shortcut(&places.desktop_link, &exe)?;
    }
    register(places, &exe);
    win::delete_key(&format!("{}{OLD_ENTRY}", places.list));
    for name in OLD_FILES {
        let _ = std::fs::remove_file(places.program.join(name));
    }
    win::refresh_icons();
    Ok(exe)
}

fn close_running(places: &Places) -> Result<(), String> {
    const PATIENCE: Duration = Duration::from_secs(10);
    if win::close_program(&places.program.join(EXE), PATIENCE) {
        Ok(())
    } else {
        Err("NetScan is still running. Close it and try again.".to_owned())
    }
}

pub fn uninstall(places: &Places, with_data: bool) -> Result<(), String> {
    close_running(places)?;
    for link in [&places.start_link, &places.desktop_link] {
        let _ = std::fs::remove_file(link);
    }
    win::delete_key(&places.entry());
    win::delete_key(&format!("{}{OLD_ENTRY}", places.list));
    // Only when it starts this copy: tests and portable copies leave it alone.
    if win::started_with_windows().is_some_and(|exe| same_file(&exe, &places.program.join(EXE))) {
        win::start_with_windows(false);
    }
    if let (true, Some(data)) = (with_data, &places.data) {
        remove_data(data);
    }
    remove_updates(&places.updates);
    Ok(())
}

/// Deletes only what NetScan itself made; a folder goes only when that leaves it empty.
fn remove_data(dir: &Path) {
    for name in [
        "settings.json",
        "settings.damaged.json",
        "devices.json",
        "last-update-check",
    ] {
        let _ = std::fs::remove_file(dir.join(name));
        let _ = std::fs::remove_file(dir.join(format!("{name}.new")));
    }
    let crashes = dir.join("crashes");
    for (_, file) in crate::crash::reports(&crashes) {
        let _ = std::fs::remove_file(file);
    }
    let _ = std::fs::remove_dir(crashes);
    remove_maps(&dir.join("maps"));
    let _ = std::fs::remove_dir(dir);
}

/// The maps of Map Builder and the copies kept beside them; anything else in the folder stays.
fn remove_maps(dir: &Path) {
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if [".json", ".json.new", ".bak"]
            .iter()
            .any(|end| name.ends_with(end))
        {
            let _ = std::fs::remove_file(file.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

fn remove_updates(dir: &Path) {
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.starts_with("NetScan-Setup-") || name == "SHA256SUMS.txt" {
            let _ = std::fs::remove_file(file.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

/// A running program can't be deleted, but it can be moved: it ends up with the temporary files.
pub fn remove_program(places: &Places, temp: &Path) {
    for name in LICENCES
        .map(|l| l.0)
        .into_iter()
        .chain(OLD_FILES)
        .chain(["NetScan.old.exe", "NetScan.new.exe"])
    {
        let _ = std::fs::remove_file(places.program.join(name));
    }
    let exe = places.program.join(EXE);
    if std::fs::remove_file(&exe).is_err() {
        let _ = std::fs::rename(
            &exe,
            temp.join(format!("NetScan-removed-{}.exe", std::process::id())),
        );
    }
    let _ = std::fs::remove_dir(&places.program);
}

pub fn launch(exe: &Path) {
    let _ = std::process::Command::new(exe).spawn();
}

/// What the command line asks for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish {
    Install,
    Uninstall,
    /// Without a window; true starts NetScan afterwards.
    QuietInstall(bool),
    QuietUninstall,
}

/// The program under a name with "setup" in it is the installer.
pub fn wish(name: &str, args: &[String]) -> Option<Wish> {
    let has = |flag: &str| args.iter().any(|a| a.eq_ignore_ascii_case(flag));
    // Versions up to 0.4.0 start an update with /VERYSILENT.
    let quiet = has("--silent") || has("/VERYSILENT") || has("/SILENT");
    if has("--uninstall") {
        return Some(if quiet {
            Wish::QuietUninstall
        } else {
            Wish::Uninstall
        });
    }
    let setup = name.to_lowercase().contains("setup");
    setup.then(|| {
        if quiet {
            Wish::QuietInstall(has("/relaunch=1"))
        } else {
            Wish::Install
        }
    })
}

/// Without a window; true when it worked.
pub fn quietly(wish: Wish) -> bool {
    let (Ok(me), Some(places)) = (std::env::current_exe(), Places::usual()) else {
        return false;
    };
    if let Wish::QuietInstall(then_start) = wish {
        let Ok(exe) = install(&me, &places, places.kept_options()) else {
            return false;
        };
        if then_start {
            launch(&exe);
        }
    } else {
        if uninstall(&places, false).is_err() {
            return false;
        }
        remove_program(&places, &std::env::temp_dir());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its own folders and its own part of the registry.
    fn somewhere(name: &str) -> (PathBuf, Places) {
        let t = std::env::temp_dir().join(format!("netscan-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        let places = Places {
            program: t.join("Programs").join("NetScan"),
            start_link: t.join("Start").join("NetScan.lnk"),
            desktop_link: t.join("Desktop").join("NetScan.lnk"),
            data: Some(t.join("data")),
            updates: t.join("local").join("updates"),
            list: format!("Software\\NetScan-test-{name}-{}\\", std::process::id()),
        };
        (t, places)
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn installing_updating_and_removing_leave_nothing_behind() {
        let (t, p) = somewhere("whole");
        let setup = t.join("NetScan-Setup-1.0.0.exe");
        std::fs::write(&setup, b"one").unwrap();
        // As the old installer left it.
        std::fs::create_dir_all(&p.program).unwrap();
        for name in [
            EXE,
            "unins000.exe",
            "unins000.dat",
            "THIRD-PARTY-NOTICES.txt",
        ] {
            std::fs::write(p.program.join(name), b"old").unwrap();
        }
        win::write_string(&format!("{}{OLD_ENTRY}", p.list), "DisplayName", "NetScan");
        let exe = install(
            &setup,
            &p,
            Options {
                desktop: true,
                launch: false,
            },
        )
        .unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"one");
        assert_eq!(
            files(&p.program),
            ["LICENSE.txt", EXE, "THIRD-PARTY-LICENSES.txt"]
        );
        assert!(p.start_link.exists() && p.desktop_link.exists());
        assert_eq!(
            win::read_string(&p.entry(), "DisplayVersion").as_deref(),
            Some(env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(
            win::read_string(&format!("{}{OLD_ENTRY}", p.list), "DisplayName"),
            None
        );
        assert!(p.installed() && p.kept_options().desktop);

        std::fs::write(&setup, b"two").unwrap();
        install(&setup, &p, p.kept_options()).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"two");

        uninstall(&p, false).unwrap();
        remove_program(&p, &t);
        assert!(!p.program.exists() && !p.start_link.exists() && !p.desktop_link.exists());
        assert_eq!(win::read_string(&p.entry(), "DisplayName"), None);
        win::delete_key(p.list.trim_end_matches('\\'));
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn removing_the_settings_spares_files_of_others() {
        let (t, p) = somewhere("data");
        let data = p.data.clone().unwrap();
        std::fs::create_dir_all(data.join("crashes")).unwrap();
        std::fs::create_dir_all(data.join("maps")).unwrap();
        std::fs::create_dir_all(&p.updates).unwrap();
        for name in [
            "settings.json",
            "devices.json",
            "mine.txt",
            "crashes/crash-1.txt",
            "maps/home.json",
            "maps/home.v1.bak",
            "maps/home.reset.bak",
            "maps/home.damaged.json",
        ] {
            std::fs::write(data.join(name), b"x").unwrap();
        }
        std::fs::write(p.updates.join("NetScan-Setup-1.0.0.exe"), b"x").unwrap();
        uninstall(&p, true).unwrap();
        assert_eq!(files(&data), ["mine.txt"]);
        assert!(!p.updates.exists());
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn removing_the_maps_spares_files_of_others() {
        let (t, p) = somewhere("maps");
        let maps = p.data.clone().unwrap().join("maps");
        std::fs::create_dir_all(&maps).unwrap();
        for name in ["home.json", "home.v1.bak", "notes.txt"] {
            std::fs::write(maps.join(name), b"x").unwrap();
        }
        uninstall(&p, true).unwrap();
        assert_eq!(files(&maps), ["notes.txt"]);
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn a_running_program_can_be_replaced_and_removed() {
        let (t, p) = somewhere("running");
        let setup = t.join("setup.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &setup).unwrap();
        let exe = copy_program(&setup, &p.program).unwrap();
        let mut child = std::process::Command::new(&exe)
            .args(["--ignored", "waits_a_while"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(&setup, b"new").unwrap();
        copy_program(&setup, &p.program).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let _ = child.kill();
        let _ = child.wait();
        remove_program(&p, &t);
        assert!(!p.program.exists());
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    #[ignore = "only run by a_running_program_can_be_replaced_and_removed"]
    fn waits_a_while() {
        std::thread::sleep(Duration::from_secs(10));
    }

    #[test]
    fn updates_from_older_versions_install_quietly() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let old = args(&[
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/relaunch=1",
        ]);
        assert_eq!(
            wish("NetScan-Setup-0.5.0", &old),
            Some(Wish::QuietInstall(true))
        );
        assert_eq!(
            wish(
                "NetScan-Setup-0.5.0",
                &args(&["/VERYSILENT", "/relaunch=0"])
            ),
            Some(Wish::QuietInstall(false))
        );
        assert_eq!(wish("NetScan-Setup-0.5.0", &[]), Some(Wish::Install));
        assert_eq!(
            wish("NetScan", &args(&["--uninstall"])),
            Some(Wish::Uninstall)
        );
        assert_eq!(
            wish("NetScan", &args(&["--uninstall", "--silent"])),
            Some(Wish::QuietUninstall)
        );
        assert_eq!(wish("NetScan", &[]), None);
    }
}
