//! Windows bits: clock, sounds, alerts, tray icon.

use crate::engine::{Order, Shared};
use crate::net;
use crate::store::{self, Config, Device, Glass};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::*;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Time::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Lets `--bench` print where it was started.
pub fn use_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: takes no pointers.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Takes the "only one NetScan" mark; when another NetScan already holds it, that one's window
/// is brought forward (it may be hidden in the tray) and this returns true.
pub fn another_is_running(bring_forward: bool) -> bool {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name = w("Local\\NetScan.SingleInstance");
    // SAFETY: the name ends in a zero; the handle is kept open on purpose until the program
    // ends, which is what holds the mark.
    let taken = unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        !handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
    };
    if taken && bring_forward {
        let title = w("NetScan");
        // SAFETY: the title ends in a zero; a window that is gone is refused.
        unsafe {
            let window = FindWindowW(null(), title.as_ptr());
            if !window.is_null() {
                ShowWindow(window, SW_SHOW);
                ShowWindow(window, SW_RESTORE);
                SetForegroundWindow(window);
            }
        }
    }
    taken
}

/// Windows must not look for libraries in the folder the program was started from.
pub fn safe_libraries() {
    use windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW;
    // SAFETY: an empty text that ends in a zero.
    unsafe {
        SetDllDirectoryW(w("").as_ptr());
    }
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0; 32];
    let size = u32::try_from(data.len()).ok()?;
    // SAFETY: both buffers have the lengths given, and the input is only read.
    let rc = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null_mut(),
            0,
            data.as_ptr() as _,
            size,
            out.as_mut_ptr(),
            32,
        )
    };
    (rc >= 0).then_some(out)
}

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Seconds since 1970 as the local calendar time.
fn local(t: u64) -> Option<SYSTEMTIME> {
    if t == 0 || t > 32_000_000_000 {
        return None;
    }
    let ticks = (t + 11_644_473_600) * 10_000_000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: SYSTEMTIME is plain numbers, so all zeros is a valid value.
    let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
    // SAFETY: every pointer is to a local of the right type.
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) != 0
    };
    ok.then_some(local)
}

/// Local date and time written the same way on every computer: 2026-12-08 and 14:02:11.
pub fn stamp(t: u64) -> Option<(String, String)> {
    let l = local(t)?;
    Some((
        format!("{:04}-{:02}-{:02}", l.wYear, l.wMonth, l.wDay),
        format!("{:02}:{:02}:{:02}", l.wHour, l.wMinute, l.wSecond),
    ))
}

/// Date and time the way this computer writes them.
pub fn format_time(t: u64) -> String {
    let Some(local) = local(t) else {
        return String::new();
    };
    // SAFETY: every pointer is to a local of the right type, and buffer lengths are true.
    unsafe {
        let mut d = [0u16; 80];
        let mut h = [0u16; 80];
        let nd = GetDateFormatEx(
            null(),
            DATE_SHORTDATE as _,
            &local,
            null(),
            d.as_mut_ptr(),
            80,
            null(),
        );
        let nh = GetTimeFormatEx(null(), 0 as _, &local, null(), h.as_mut_ptr(), 80);
        let text = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
        format!("{} {}", text(&d, nd), text(&h, nh))
    }
}

pub fn beep(good: bool) {
    // SAFETY: takes no pointers.
    unsafe {
        MessageBeep(if good { 0x40 } else { 0x30 } as _);
    }
}

/// Opens a file or web address with its usual program.
pub fn open(target: &str) {
    // SAFETY: both texts end in a zero and live through the call.
    unsafe {
        ShellExecuteW(
            null_mut(),
            w("open").as_ptr(),
            w(target).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL as _,
        );
    }
}

/// Windows' list of network connections, where an adapter's IP address is set.
fn connections_panel() -> Option<std::path::PathBuf> {
    // A full path, so nothing of that name in the current folder is opened instead.
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?);
    Some(dir.join("System32").join("ncpa.cpl"))
}

/// Opens Network Connections; Windows asks for any rights a change needs.
pub fn open_connections() {
    if let Some(panel) = connections_panel() {
        open(&panel.to_string_lossy());
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    New,
    /// A watched device is here again.
    Back,
    Gone,
}

/// Is this one of the changes the settings ask for? With neither choice on, all are.
fn wanted(cfg: &Config, d: &Device, change: Change) -> bool {
    if !cfg.watch_only && !cfg.new_only {
        return true;
    }
    (cfg.watch_only && store::watches(&cfg.watch, d)) || (cfg.new_only && change == Change::New)
}

/// Sound, message and command for a device that came or went.
pub fn announce(s: &Shared, d: &Device, change: Change) {
    if !s.live {
        return;
    }
    let cfg = s.config().clone();
    let here = change != Change::Gone;
    let (sound, balloon) = if here {
        (cfg.beep_new, cfg.balloon_new)
    } else {
        (cfg.beep_gone, cfg.balloon_gone)
    };
    let wanted = wanted(&cfg, d, change);
    // Commands keep running for every device; they have their own settings.
    let command = match change {
        Change::New => cfg.command_new,
        Change::Back => String::new(),
        Change::Gone => cfg.command_gone,
    };
    if sound && wanted {
        beep(here);
    }
    if balloon && wanted {
        let who = [d.user.as_str(), d.name.as_str(), net::vendor(&d.mac)]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or("Unknown device")
            .to_owned();
        let title = match change {
            Change::New => "New device on your network",
            Change::Back => "Device is back",
            Change::Gone => "Device disconnected",
        };
        tray_message(
            title,
            &format!("{who}\n{}  {}", net::ip_str(d.ip), net::mac_str(&d.mac)),
        );
    }
    if !command.trim().is_empty() {
        // Only the two addresses are filled in: names come from the network and
        // must never reach a command line.
        let line = command
            .replace("%ip%", &net::ip_str(d.ip))
            .replace("%mac%", &net::mac_str(&d.mac));
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd.exe")
            .raw_arg(format!("/C {line}"))
            .creation_flags(0x0800_0000)
            .spawn();
    }
}

// ---------------------------------------------------------------- icon

/// The app's icon, from its own resources (see build.rs), in the given size.
fn icon_sized(size: i32) -> HICON {
    const FIRST: *const u16 = std::ptr::without_provenance(1);
    // SAFETY: the name is a resource number, which Windows tells apart by its size.
    unsafe {
        LoadImageW(
            GetModuleHandleW(null()) as _,
            FIRST,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) as HICON
    }
}

/// The icon in the size the tray wants.
fn hicon() -> HICON {
    // SAFETY: takes no pointers.
    icon_sized(unsafe { GetSystemMetrics(SM_CXSMICON) })
}

/// Tells Explorer to drop the icons it has kept, so the taskbar, Start and the desktop show
/// the new one after an install or update instead of the picture of an older version.
#[cfg(feature = "installer")]
pub fn refresh_icons() {
    // SAFETY: takes no item lists for this event.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) };
}

/// The icons this program gave its main window, so the old ones can go when the DPI changes.
static WINDOW_ICONS: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];

/// Gives the window the drawn icon sizes for its screen: winit only has the one 64 px
/// picture, which Windows shrinks into a blurry title bar and taskbar icon.
fn sharp_icons(h: HWND) {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    // SAFETY: takes no pointers; a window that is gone is refused.
    let dpi = unsafe { GetDpiForWindow(h) };
    if dpi == 0 {
        return;
    }
    for (k, (kind, metric)) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)]
        .into_iter()
        .enumerate()
    {
        // SAFETY: takes no pointers.
        let icon = icon_sized(unsafe { GetSystemMetricsForDpi(metric, dpi) });
        if icon.is_null() {
            continue;
        }
        // SAFETY: the window copies nothing; the icon stays alive until it is replaced here.
        unsafe { SendMessageW(h, WM_SETICON, kind as WPARAM, icon as LPARAM) };
        let old = WINDOW_ICONS[k].swap(icon as isize, Ordering::Relaxed);
        if old != 0 {
            // SAFETY: an icon this function loaded, which the window no longer uses.
            unsafe { DestroyIcon(old as HICON) };
        }
    }
}

/// The app's icon for the taskbar and Alt+Tab; empty if it can't be read.
pub fn icon_data() -> eframe::egui::IconData {
    rgba_png(include_bytes!("../assets/icon/colour/png/icon-64.png")).unwrap_or_default()
}

/// The pixels of an RGBA picture in PNG form; None for any other kind.
pub fn rgba_png(png: &[u8]) -> Option<eframe::egui::IconData> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    (info.color_type == png::ColorType::Rgba).then_some(eframe::egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    })
}

// ---------------------------------------------------------------- start with Windows

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "NetScan";
/// Tells NetScan that Windows started it, not the user.
pub const STARTUP_FLAG: &str = "--startup";

fn startup_command(exe: &str) -> String {
    format!("\"{exe}\" {STARTUP_FLAG}")
}

/// The program a start command runs, with or without quotes and arguments.
#[cfg(any(feature = "installer", test))]
fn program_in(command: &str) -> &str {
    let command = command.trim();
    match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => command,
    }
}

/// Versions before `STARTUP_FLAG` registered the bare program; this adds the flag for them.
pub fn update_startup_command() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let bare = format!("\"{}\"", exe.display());
    if read_string(RUN, RUN_NAME).is_some_and(|c| c.eq_ignore_ascii_case(&bare)) {
        start_with_windows(true);
    }
}

/// A text of the current user's part of the registry.
pub fn read_string(key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let mut text = [0u16; 1024];
    let mut bytes = std::mem::size_of_val(&text) as u32;
    // SAFETY: the buffer has the length given, and the names end in a zero.
    let rc = unsafe {
        let to = text.as_mut_ptr().cast();
        RegGetValueW(
            HKEY_CURRENT_USER,
            w(key).as_ptr(),
            w(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            to,
            &mut bytes,
        )
    };
    let end = text.iter().position(|c| *c == 0)?;
    (rc == 0 && end > 0).then(|| String::from_utf16_lossy(&text[..end]))
}

/// Does Windows start NetScan when the user signs in?
pub fn starts_with_windows() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    // SAFETY: the names end in a zero; no data is asked for, so no buffer is needed.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w(RUN).as_ptr(),
            w(RUN_NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    rc == 0
}

/// Starts this copy of NetScan with Windows, or no copy at all. Says whether that worked.
pub fn start_with_windows(on: bool) -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
    };
    let rc = if on {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let text = w(&startup_command(&exe.display().to_string()));
        let bytes = std::mem::size_of_val(&text[..]) as u32;
        // SAFETY: the texts end in a zero, and the length is that of the value in bytes.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w(RUN).as_ptr(),
                w(RUN_NAME).as_ptr(),
                REG_SZ,
                text.as_ptr().cast(),
                bytes,
            )
        }
    } else {
        // SAFETY: the texts end in a zero.
        let rc =
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, w(RUN).as_ptr(), w(RUN_NAME).as_ptr()) };
        if rc == ERROR_FILE_NOT_FOUND { 0 } else { rc }
    };
    rc == 0
}

/// The program Windows starts as NetScan, if any.
#[cfg(feature = "installer")]
pub fn started_with_windows() -> Option<std::path::PathBuf> {
    read_string(RUN, RUN_NAME).map(|v| program_in(&v).into())
}

// ---------------------------------------------------------------- setup

#[cfg(feature = "installer")]
mod setup {
    use super::w;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteKeyW, RegSetKeyValueW,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        QueryFullProcessImageNameW, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    };

    pub fn write_string(key: &str, name: &str, value: &str) {
        let text = w(value);
        let bytes = std::mem::size_of_val(&text[..]) as u32;
        // SAFETY: the texts end in a zero, and the length is that of the value in bytes.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w(key).as_ptr(),
                w(name).as_ptr(),
                REG_SZ,
                text.as_ptr().cast(),
                bytes,
            )
        };
    }

    pub fn write_number(key: &str, name: &str, value: u32) {
        // SAFETY: the texts end in a zero, and the value has four bytes.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w(key).as_ptr(),
                w(name).as_ptr(),
                REG_DWORD,
                (&raw const value).cast(),
                4,
            )
        };
    }

    /// Only a key without keys below it.
    pub fn delete_key(key: &str) {
        // SAFETY: the text ends in a zero.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, w(key).as_ptr()) };
    }

    /// The file a process runs.
    fn program_of(process: HANDLE) -> Option<std::path::PathBuf> {
        let mut text = [0u16; 1024];
        let mut length = text.len() as u32;
        // SAFETY: the buffer has the length given, and the process is open.
        let ok = unsafe { QueryFullProcessImageNameW(process, 0, text.as_mut_ptr(), &mut length) };
        (ok != 0).then(|| String::from_utf16_lossy(&text[..length as usize]).into())
    }

    /// Asks every window of this program to close; true when they are all gone in time.
    pub fn close_program(exe: &Path, patience: Duration) -> bool {
        let Ok(exe) = exe.canonicalize() else {
            return true;
        };
        let until = Instant::now() + patience;
        let title = w("NetScan");
        let mut all_gone = true;
        let mut window = null_mut();
        // SAFETY: the title outlives the calls, `id` is a local, and each process is closed once.
        unsafe {
            loop {
                window = FindWindowExW(null_mut(), window, null(), title.as_ptr());
                if window.is_null() {
                    return all_gone;
                }
                let mut id = 0;
                GetWindowThreadProcessId(window, &mut id);
                let process = OpenProcess(
                    PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    id,
                );
                if process.is_null() {
                    continue;
                }
                if id != std::process::id()
                    && program_of(process)
                        .and_then(|p| p.canonicalize().ok())
                        .as_ref()
                        == Some(&exe)
                {
                    // Closing alone may only hide it in the tray.
                    PostMessageW(window, super::quit_message(), 0, 0);
                    PostMessageW(window, WM_CLOSE, 0, 0);
                    let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
                    all_gone &= WaitForSingleObject(process, left) == WAIT_OBJECT_0;
                    window = null_mut(); // the list has changed
                    if !all_gone {
                        CloseHandle(process);
                        return false;
                    }
                }
                CloseHandle(process);
            }
        }
    }
}
#[cfg(feature = "installer")]
pub use setup::*;

// ---------------------------------------------------------------- tray

const MSG_TRAY: u32 = WM_APP + 1;
const MSG_UPDATE: u32 = WM_APP + 2;

static TRAY: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);
static DARK: AtomicBool = AtomicBool::new(false);
static MINI_WISH: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
/// Set when the program is to end, so closing the window must not just hide it.
static QUITTING: AtomicBool = AtomicBool::new(false);
static MESSAGES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

/// One setting of how Windows draws the frame of the main window; false where it is not known.
fn frame_attribute(what: u32, v: u32) -> bool {
    let hwnd = MAIN.load(Ordering::Relaxed) as HWND;
    // SAFETY: Windows only reads the four bytes of `v`, and refuses a window that is not there.
    unsafe { DwmSetWindowAttribute(hwnd, what as _, (&raw const v).cast(), 4) >= 0 }
}

fn match_frame() {
    frame_attribute(
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        DARK.load(Ordering::Relaxed) as u32,
    );
}

/// With every change of a Windows setting winit paints the frame like Windows, not like
/// this program; this puts it right again.
///
/// # Safety
/// Only for Windows to call, as installed by `set_main_window`.
unsafe extern "system" fn keep_frame(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: passes on exactly what Windows handed in.
    let result = unsafe { DefSubclassProc(h, msg, w, l) };
    if msg == WM_SETTINGCHANGE {
        match_frame();
    }
    if msg == quit_message() {
        quit();
    }
    if msg == WM_DPICHANGED {
        sharp_icons(h);
    }
    result
}

/// The message with which another NetScan, such as the installer, says "really close".
fn quit_message() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW;
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: the name ends in a zero.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w("NetScan.Quit").as_ptr()) })
}

/// The next close of the main window ends the program.
pub fn quit() {
    QUITTING.store(true, Ordering::Relaxed);
}

pub fn quitting() -> bool {
    QUITTING.load(Ordering::Relaxed)
}

/// What shows through the main window; false where Windows cannot (before 11 22H2).
pub fn glass(kind: Glass, dark: bool) -> bool {
    use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
    use windows_sys::Win32::UI::Controls::MARGINS;
    DARK.store(dark, Ordering::Relaxed);
    match_frame();
    tidy_frame();
    frame_attribute(DWMWA_WINDOW_CORNER_PREFERENCE as u32, DWMWCP_ROUND as u32);
    let what = match kind {
        Glass::Off => 1,
        Glass::Mica => 2,
        Glass::Acrylic => 3,
        Glass::Deep => 4,
    };
    if !frame_attribute(DWMWA_SYSTEMBACKDROP_TYPE as u32, what) {
        return false;
    }
    let hwnd = MAIN.load(Ordering::Relaxed) as HWND;
    let all = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: Windows only reads `all`, and refuses a window that is not there.
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &all) };
    kind != Glass::Off
}

/// Windows would draw its own title buttons into the glass unless the system menu is off.
pub fn tidy_frame() {
    let h = MAIN.load(Ordering::Relaxed) as HWND;
    // SAFETY: takes no pointers; a window that is gone is refused.
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        if style & WS_SYSMENU as isize != 0 {
            SetWindowLongPtrW(h, GWL_STYLE, style & !(WS_SYSMENU as isize));
            let only_frame =
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            SetWindowPos(h, null_mut(), 0, 0, 0, 0, only_frame);
        }
    }
}

pub fn set_main_window(hwnd: isize) {
    MAIN.store(hwnd, Ordering::Relaxed);
    // SAFETY: called on the window's own thread; `keep_frame` lives as long as the program.
    unsafe { SetWindowSubclass(hwnd as HWND, Some(keep_frame), 1, 0) };
    sharp_icons(hwnd as HWND);
}

/// Starts the tray's own small message loop.
pub fn start_tray(s: &Arc<Shared>) {
    let _ = SHARED.set(s.clone());
    std::thread::spawn(tray_loop);
}

fn tray_loop() {
    // SAFETY: the class name outlives the window; the window belongs to this thread, which
    // handles its messages until the program ends.
    unsafe {
        let class = w("NetScanTray");
        let inst = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(tray_proc);
        wc.hInstance = inst as _;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            0 as _,
            class.as_ptr(),
            class.as_ptr(),
            0 as _,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            inst as _,
            null(),
        );
        if h.is_null() {
            return;
        }
        TRAY.store(h as isize, Ordering::Relaxed);
        update(h);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) as i32 > 0 {
            DispatchMessageW(&m);
        }
    }
}

/// Shows or hides the tray icon.
pub fn tray_show(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
    poke();
}

pub fn tray_message(title: &str, text: &str) {
    MESSAGES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((title.into(), text.into()));
    poke();
}

fn poke() {
    let h = TRAY.load(Ordering::Relaxed);
    if h != 0 {
        // SAFETY: takes no pointers; a window that is gone is refused.
        unsafe {
            PostMessageW(h as _, MSG_UPDATE as _, 0 as _, 0 as _);
        }
    }
}

/// Removes the icon when the program ends.
pub fn tray_remove() {
    let h = TRAY.load(Ordering::Relaxed);
    if h != 0 {
        // SAFETY: the structure is complete and only read.
        unsafe {
            let d = data(h as _);
            Shell_NotifyIconW(NIM_DELETE as _, &d);
        }
    }
}

fn data(h: HWND) -> NOTIFYICONDATAW {
    // SAFETY: plain data; all zeroes is a valid value.
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = h;
    d.uID = 1;
    d
}

fn put(to: &mut [u16], s: &str) {
    let limit = to.len() - 1;
    for (i, c) in s.encode_utf16().take(limit).enumerate() {
        to[i] = c;
    }
}

fn update(h: HWND) {
    static ICON: OnceLock<usize> = OnceLock::new();
    let messages = std::mem::take(&mut *MESSAGES.lock().unwrap_or_else(|e| e.into_inner()));
    // SAFETY: the structure is complete and only read.
    unsafe {
        let mut d = data(h);
        // Alerts need the icon too, even when it's otherwise switched off.
        if !WANTED.load(Ordering::Relaxed) && messages.is_empty() {
            Shell_NotifyIconW(NIM_DELETE as _, &d);
            return;
        }
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = MSG_TRAY;
        d.hIcon = *ICON.get_or_init(|| hicon() as usize) as _;
        put(&mut d.szTip, "NetScan");
        if Shell_NotifyIconW(NIM_ADD as _, &d) == 0 {
            Shell_NotifyIconW(NIM_MODIFY as _, &d);
        }
        // A crowd of arrivals is one message.
        if let Some((title, text)) = messages.first() {
            d.uFlags |= NIF_INFO;
            put(&mut d.szInfoTitle, title);
            let more = if messages.len() > 1 {
                format!("{text}\nand {} more", messages.len() - 1)
            } else {
                text.clone()
            };
            put(&mut d.szInfo, &more);
            d.dwInfoFlags = NIIF_INFO as _;
            Shell_NotifyIconW(NIM_MODIFY as _, &d);
        }
    }
}

pub fn hide_main() {
    let h = MAIN.load(Ordering::Relaxed);
    if h != 0 {
        // SAFETY: takes no pointers; a window that is gone is refused.
        unsafe {
            // Minimized first, so that nothing is painted while it is away.
            ShowWindow(h as _, SW_MINIMIZE as _);
            ShowWindow(h as _, SW_HIDE as _);
        }
    }
}

/// Was the mini monitor asked for in the tray menu since the last call?
pub fn mini_wish() -> bool {
    MINI_WISH.swap(false, Ordering::Relaxed)
}

/// Is there a screen at this place (in pixels)?
pub fn on_screen(x: f32, y: f32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
    // SAFETY: takes no pointers.
    unsafe {
        !MonitorFromPoint(
            POINT {
                x: x as i32,
                y: y as i32,
            },
            MONITOR_DEFAULTTONULL,
        )
        .is_null()
    }
}

pub fn show_main() {
    let h = MAIN.load(Ordering::Relaxed);
    if h != 0 {
        // SAFETY: takes no pointers; a window that is gone is refused.
        unsafe {
            ShowWindow(h as _, SW_SHOW as _);
            ShowWindow(h as _, SW_RESTORE as _);
            SetForegroundWindow(h as _);
        }
    }
    if let Some(s) = SHARED.get() {
        s.changed();
    }
}

/// # Safety
/// Only for Windows to call, as the procedure of the tray window.
unsafe extern "system" fn tray_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: passes on exactly what Windows handed in.
    unsafe {
        match msg {
            MSG_UPDATE => {
                update(h);
                0 as _
            }
            MSG_TRAY => {
                match lp as u32 & 0xffff {
                    x if x == WM_LBUTTONUP || x == WM_LBUTTONDBLCLK => show_main(),
                    x if x == WM_RBUTTONUP => menu(h),
                    _ => {}
                }
                0 as _
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

fn menu(h: HWND) {
    // SAFETY: the texts live through each call, and the menu is destroyed once.
    unsafe {
        let m = CreatePopupMenu();
        for (id, text) in [
            (1usize, "Open"),
            (2, "Scan now"),
            (4, "Mini monitor"),
            (3, "Exit"),
        ] {
            AppendMenuW(m, MF_STRING as _, id, w(text).as_ptr());
        }
        let mut p: POINT = std::mem::zeroed();
        GetCursorPos(&mut p);
        SetForegroundWindow(h);
        let picked = TrackPopupMenu(
            m,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON) as _,
            p.x,
            p.y,
            0,
            h,
            null(),
        ) as i32;
        DestroyMenu(m);
        match picked {
            1 => show_main(),
            2 => {
                if let Some(s) = SHARED.get() {
                    s.order(Order::Scan);
                }
            }
            4 => {
                MINI_WISH.store(true, Ordering::Relaxed);
                if let Some(s) = SHARED.get() {
                    s.changed();
                }
            }
            3 => {
                show_main();
                quit();
                PostMessageW(
                    MAIN.load(Ordering::Relaxed) as _,
                    WM_CLOSE as _,
                    0 as _,
                    0 as _,
                );
            }
            _ => {}
        }
    }
}

/// Whether Windows says the internet connection is one that costs by use.
#[cfg(feature = "speed-test")]
pub fn metered() -> bool {
    use windows::Win32::Networking::NetworkListManager::{
        INetworkCostManager, NLM_CONNECTION_COST_APPROACHINGDATALIMIT, NLM_CONNECTION_COST_FIXED,
        NLM_CONNECTION_COST_OVERDATALIMIT, NLM_CONNECTION_COST_ROAMING,
        NLM_CONNECTION_COST_VARIABLE, NetworkListManager,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    let costly = [
        NLM_CONNECTION_COST_FIXED,
        NLM_CONNECTION_COST_VARIABLE,
        NLM_CONNECTION_COST_ROAMING,
        NLM_CONNECTION_COST_OVERDATALIMIT,
        NLM_CONNECTION_COST_APPROACHINGDATALIMIT,
    ]
    .iter()
    .fold(0, |all, c| all | c.0 as u32);
    let mut cost = 0u32;
    // SAFETY: COM is set up for this thread before the object is made; a second call on the
    // same thread only adds a reference. `cost` outlives the call that writes it, and a null
    // address asks about the machine's internet connection as a whole.
    let asked = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)
            .and_then(|m: INetworkCostManager| m.GetCost(&mut cost, std::ptr::null()))
    };
    // When Windows can't say, testing is the better guess: the setting was turned on.
    asked.is_ok() && cost & costly != 0
}

#[cfg(not(feature = "speed-test"))]
pub fn metered() -> bool {
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_network_connections_panel_is_where_windows_keeps_it() {
        assert!(super::connections_panel().is_some_and(|p| p.is_absolute() && p.is_file()));
    }

    #[test]
    fn times_are_written_like_this_computer_does() {
        assert_eq!(super::format_time(0), "");
        assert!(
            super::format_time(1_700_000_000).contains("2023")
                || super::format_time(1_700_000_000).contains("23")
        );
    }

    #[test]
    fn alerts_can_be_limited_to_new_and_watched_devices() {
        use super::{Change::*, wanted};
        let s = crate::engine::start_demo();
        let devices = s.state().devices.clone();
        let mut cfg = s.config().clone();
        let is_watched = |d: &&crate::store::Device| crate::store::watches(&cfg.watch, d);
        let (mine, other) = (
            devices.iter().find(is_watched).unwrap().clone(),
            devices.iter().find(|d| !is_watched(d)).unwrap().clone(),
        );
        assert!(wanted(&cfg, &other, Gone) && wanted(&cfg, &other, New));
        cfg.new_only = true;
        assert!(wanted(&cfg, &other, New));
        assert!(
            !wanted(&cfg, &other, Gone) && !wanted(&cfg, &mine, Back) && !wanted(&cfg, &mine, Gone)
        );
        cfg.watch_only = true;
        assert!(
            wanted(&cfg, &other, New) && wanted(&cfg, &mine, Back) && wanted(&cfg, &mine, Gone)
        );
        assert!(!wanted(&cfg, &other, Gone));
        cfg.new_only = false;
        assert!(!wanted(&cfg, &other, New) && wanted(&cfg, &mine, Gone));
    }

    #[test]
    fn the_icon_can_be_read() {
        let icon = super::icon_data();
        assert_eq!(
            (icon.width, icon.height, icon.rgba.len()),
            (64, 64, 64 * 64 * 4)
        );
        assert_eq!(icon.rgba[(32 * 64 + 8) * 4 + 3], 253);
    }

    #[test]
    fn the_in_app_logo_is_the_colour_icon_picture() {
        let png = include_bytes!("../assets/icon/colour/png/icon-256.png");
        let icon = super::rgba_png(png).expect("an RGBA picture");
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn the_start_command_names_the_program_and_says_windows_started_it() {
        let exe = r"C:\Program Files\NetScan\NetScan.exe";
        let command = startup_command(exe);
        assert!(command.ends_with(STARTUP_FLAG));
        assert_eq!(program_in(&command), exe);
        assert_eq!(program_in(&format!("\"{exe}\"")), exe);
        assert_eq!(program_in(exe), exe);
    }
}
