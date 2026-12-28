//! OverHUD system tray: icon, context menu, and quick actions.
//!
//! The icon lives in a dedicated thread with its own hidden window and message loop.
//! The menu shows the active crosshair name and overlay state and allows opening
//! the settings window (straight to hotkeys) or exiting the app. Quick actions
//! change the shared overlay state and send it straight to the overlay thread —
//! even when the settings window is hidden.
//!
//! The first launch shows the settings window; all subsequent launches
//! start directly in the tray (see `AppConfig::first_run_complete`).

use crate::crosshair::Crosshair;
use crate::overlay::{self, OverlaySettings};
use anyhow::{anyhow, bail, Context, Result};
use crossbeam_channel::Sender;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsIconic, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TrackPopupMenu, TranslateMessage, UnregisterClassW,
    GWLP_USERDATA, HICON, IDC_ARROW, LR_DEFAULTCOLOR, MF_CHECKED, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, MSG, SM_CXSMICON, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL, WM_PAINT, WM_QUIT, WM_RBUTTONUP,
    WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

const TRAY_CLASS: &str = "OverHUDTrayWindowClass";
const TRAY_TITLE: &str = "OverHUD Tray";
const TRAY_ICON_ID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 40;
/// Internal tray message: refresh the tooltip.
const WM_TRAY_REFRESH: u32 = WM_APP + 41;
/// Name of the single-instance mutex (within the user session).
const SINGLE_INSTANCE_NAME: &str = "Local\\OverHUD.SingleInstance";
/// Registered message: "show the main window" (for a second launch).
const SHOW_MESSAGE_NAME: &str = "OverHUD.ShowMainWindow";
const TASKBAR_CREATED_NAME: &str = "TaskbarCreated";
const ICON_BYTES: &[u8] = include_bytes!("../assets/logo.ico");

// Menu item identifiers.
const CMD_OPEN: u32 = 1;
const CMD_HOTKEYS: u32 = 2;
const CMD_TOGGLE: u32 = 3;
const CMD_CYCLE: u32 = 4;
const CMD_EXIT: u32 = 5;
const CMD_RESTART: u32 = 6;

const REQ_SHOW: u8 = 1;
const REQ_HOTKEYS: u8 = 2;
const REQ_EXIT: u8 = 4;
const REQ_RESTART: u8 = 8;

/// Request from the tray to the settings window. Multiple requests are OR-ed as bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayRequest {
    pub show_window: bool,
    pub open_hotkeys: bool,
    pub exit: bool,
    pub restart: bool,
}

/// Texts and names for the tray menu. Updated from the UI on every change
/// (language, hotkeys, library), so the tray speaks the app's language.
/// Dynamic states (visibility, active preset) are read by the tray
/// from the shared overlay state right before the menu is shown.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TraySnapshot {
    pub tooltip: String,
    /// Template like `Current crosshair: {}`.
    pub current_prefix: String,
    pub custom_name: String,
    pub default_name: String,
    pub preset_names: Vec<String>,
    pub hide_overlay: String,
    pub show_overlay: String,
    pub next_preset: String,
    pub open_window: String,
    pub open_hotkeys: String,
    pub restart: String,
    pub exit: String,
    pub header: String,
}

#[derive(Default)]
struct TrayInner {
    snapshot: Mutex<TraySnapshot>,
    requests: AtomicU8,
    main_hwnd: AtomicIsize,
    tray_hwnd: AtomicIsize,
    ctx: Mutex<Option<eframe::egui::Context>>,
}

impl TrayInner {
    fn lock_snapshot(&self) -> std::sync::MutexGuard<'_, TraySnapshot> {
        match self.snapshot.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn wake_ui(&self) {
        let ctx = match self.ctx.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
        // A hidden eframe/winit window does not receive `RedrawRequested` from
        // `request_repaint()` (Windows does not send WM_PAINT to invisible windows),
        // so we wake the event loop with an explicit `WM_PAINT`.
        let hwnd = self.main_hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd as *mut _),
                    WM_PAINT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

/// Thread-safe tray controller. Cloned into the settings window.
#[derive(Clone)]
pub struct Tray {
    inner: Arc<TrayInner>,
}

impl Tray {
    /// Controller without a thread — used in unit tests.
    #[cfg(test)]
    pub fn detached() -> Self {
        Self {
            inner: Arc::new(TrayInner::default()),
        }
    }

    /// Stores the main window HWND and wakes a pending exit request.
    pub fn set_main_window(&self, hwnd: isize) {
        self.inner.main_hwnd.store(hwnd, Ordering::Release);
        if hwnd != 0 && self.inner.requests.load(Ordering::Acquire) & REQ_EXIT != 0 {
            self.close_main_window();
        }
    }

    /// Gives the tray the egui context so it can wake the hidden settings window.
    pub fn set_context(&self, ctx: eframe::egui::Context) {
        match self.inner.ctx.lock() {
            Ok(mut guard) => *guard = Some(ctx),
            Err(poisoned) => *poisoned.into_inner() = Some(ctx),
        }
    }

    /// Publishes fresh menu labels (if they changed) and updates
    /// the icon tooltip.
    pub fn set_snapshot(&self, snapshot: TraySnapshot) {
        let mut guard = self.inner.lock_snapshot();
        if *guard != snapshot {
            *guard = snapshot;
            drop(guard);
            self.refresh_tooltip();
        }
    }

    /// Asks the tray thread to re-read the active crosshair and update the tooltip.
    pub fn refresh_tooltip(&self) {
        let hwnd = self.inner.tray_hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd as *mut _),
                    WM_TRAY_REFRESH,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    /// Takes the accumulated requests for the settings window.
    pub fn take_request(&self) -> Option<TrayRequest> {
        let bits = self.inner.requests.swap(0, Ordering::AcqRel);
        if bits == 0 {
            return None;
        }
        Some(TrayRequest {
            show_window: bits & (REQ_SHOW | REQ_HOTKEYS) != 0,
            open_hotkeys: bits & REQ_HOTKEYS != 0,
            exit: bits & REQ_EXIT != 0,
            restart: bits & REQ_RESTART != 0,
        })
    }

    /// Sends `WM_CLOSE` to the main window (regular eframe close with saving).
    pub fn close_main_window(&self) {
        let hwnd = self.inner.main_hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        self.inner.wake_ui();
    }
}

/// Tray thread handle: removes the icon and terminates the thread on drop.
pub struct TrayHandle {
    tray: Tray,
    thread: Option<JoinHandle<()>>,
    thread_id: u32,
}

impl TrayHandle {
    pub fn tray(&self) -> Tray {
        self.tray.clone()
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        unsafe {
            // Wake the thread if it is waiting in GetMessage, and terminate its loop.
            let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                self.thread_id,
                WM_QUIT,
                WPARAM(0),
                LPARAM(0),
            );
            let hwnd = self.tray.inner.tray_hwnd.load(Ordering::Acquire);
            if hwnd != 0 {
                let _ = PostMessageW(HWND(hwnd as *mut _), WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                eprintln!("[tray] thread panicked");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Single instance of the application
// ---------------------------------------------------------------------------

/// Owner of the named mutex; released when the app exits.
pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Starts the single instance of OverHUD.
///
/// * `Ok(Some(guard))` — this process is the first one and may run;
/// * `Ok(None)` — the app is already running: its window (including a hidden
///   one in the tray) has been woken, and the new process should exit immediately;
/// * `Err(_)` — the mutex is unavailable (extremely rare); run without
///   second-instance protection.
pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>> {
    let name = wide(SINGLE_INSTANCE_NAME);
    let mutex = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
        .context("CreateMutexW(OverHUD.SingleInstance)")?;
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if !already_exists {
        return Ok(Some(SingleInstanceGuard(mutex)));
    }
    unsafe {
        let _ = CloseHandle(mutex);
    }

    // Ask the already running instance to show its window. It waits for this message
    // on the hidden tray window; give it a little time to start if the second
    // instance was launched almost simultaneously with the first.
    let message = unsafe { RegisterWindowMessageW(PCWSTR(wide(SHOW_MESSAGE_NAME).as_ptr())) };
    let class = wide(TRAY_CLASS);
    let mut target = None;
    for attempt in 0..20 {
        match unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) } {
            Ok(hwnd) if !hwnd.0.is_null() => {
                target = Some(hwnd);
                break;
            }
            _ if attempt < 19 => std::thread::sleep(std::time::Duration::from_millis(100)),
            _ => break,
        }
    }
    if let Some(hwnd) = target {
        unsafe {
            let _ = PostMessageW(hwnd, message, WPARAM(0), LPARAM(0));
        }
    } else if message != 0 {
        // Fallback: a broadcast registered message.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                windows::Win32::UI::WindowsAndMessaging::HWND_BROADCAST,
                message,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    Ok(None)
}

/// Like [`acquire_single_instance`], but waits up to `timeout` for the
/// previous instance to exit and release the mutex. Used by a restart child
/// process, which must not send "show window" to the instance it replaces.
pub fn acquire_single_instance_wait(timeout: Duration) -> Result<Option<SingleInstanceGuard>> {
    let deadline = Instant::now() + timeout;
    loop {
        let name = wide(SINGLE_INSTANCE_NAME);
        let mutex = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
            .context("CreateMutexW(OverHUD.SingleInstance)")?;
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if !already_exists {
            return Ok(Some(SingleInstanceGuard(mutex)));
        }
        unsafe {
            let _ = CloseHandle(mutex);
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---------------------------------------------------------------------------
// Pure logic (covered by tests)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuickAction {
    ToggleVisible,
    CyclePreset,
}

/// Active crosshair name for the tray menu.
fn active_crosshair_name(settings: &OverlaySettings, snapshot: &TraySnapshot) -> String {
    if let Some(index) = settings.active_preset {
        if let Some(name) = snapshot.preset_names.get(index) {
            if !name.is_empty() {
                return name.clone();
            }
        }
    }
    let mut crosshair = settings.crosshair;
    crosshair.visible = true;
    if crosshair == Crosshair::default() {
        snapshot.default_name.clone()
    } else {
        snapshot.custom_name.clone()
    }
}

/// The "Current crosshair: …" string for the menu header.
fn current_label(settings: &OverlaySettings, snapshot: &TraySnapshot) -> String {
    let name = active_crosshair_name(settings, snapshot);
    if snapshot.current_prefix.contains("{}") {
        snapshot.current_prefix.replacen("{}", &name, 1)
    } else if snapshot.current_prefix.is_empty() {
        name
    } else {
        format!("{}: {name}", snapshot.current_prefix)
    }
}

/// Applies a tray quick action to the shared state and sends it
/// to the overlay thread. Returns `true` if the state changed.
fn apply_quick_action(
    shared: &Arc<Mutex<OverlaySettings>>,
    tx: &Sender<OverlaySettings>,
    action: QuickAction,
) -> bool {
    let next = {
        let mut settings = overlay::lock(shared);
        match action {
            QuickAction::ToggleVisible => {
                settings.crosshair.visible = !settings.crosshair.visible;
            }
            QuickAction::CyclePreset => {
                if settings.presets.is_empty() {
                    return false;
                }
                let index = match settings.active_preset {
                    Some(index) => (index + 1) % settings.presets.len(),
                    None => 0,
                };
                let mut crosshair = settings.presets[index];
                crosshair.visible = settings.crosshair.visible;
                settings.active_preset = Some(index);
                settings.crosshair = crosshair;
            }
        }
        settings.rev = settings.rev.wrapping_add(1);
        settings.clone()
    };
    if let Err(error) = tx.send(next) {
        eprintln!("[tray] could not send settings to the overlay: {error}");
        return false;
    }
    true
}

// ---------------------------------------------------------------------------
// Icon from the ICO file
// ---------------------------------------------------------------------------

struct IcoEntry {
    width: u32,
    height: u32,
    bytes: usize,
    offset: usize,
}

/// Parses the ICO header and returns entries with valid bounds.
fn parse_ico(bytes: &[u8]) -> Result<Vec<IcoEntry>> {
    if bytes.len() < 6 {
        bail!("ICO too short");
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let kind = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if reserved != 0 || kind != 1 {
        bail!("not an ICO file (reserved={reserved}, type={kind})");
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let at = 6 + i * 16;
        if at + 16 > bytes.len() {
            bail!("truncated ICO directory");
        }
        let width = if bytes[at] == 0 { 256 } else { bytes[at] as u32 };
        let height = if bytes[at + 1] == 0 {
            256
        } else {
            bytes[at + 1] as u32
        };
        let size = u32::from_le_bytes([bytes[at + 8], bytes[at + 9], bytes[at + 10], bytes[at + 11]])
            as usize;
        let offset = u32::from_le_bytes([
            bytes[at + 12],
            bytes[at + 13],
            bytes[at + 14],
            bytes[at + 15],
        ]) as usize;
        if size == 0 || offset.checked_add(size).map_or(true, |end| end > bytes.len()) {
            continue;
        }
        // Tray icons can be PNG (Windows Vista+); DIB is also supported by
        // CreateIconFromResourceEx, so just take the entry.
        entries.push(IcoEntry {
            width,
            height,
            bytes: size,
            offset,
        });
    }
    if entries.is_empty() {
        bail!("ICO has no usable images");
    }
    Ok(entries)
}

/// Creates an HICON from the embedded `assets/logo.ico`, picking the size closest
/// to the system tray icon (16 px at 100 % scale, 24/32 at HiDPI).
fn icon_from_ico(bytes: &[u8], preferred: i32) -> Result<HICON> {
    let entries = parse_ico(bytes)?;
    let target = preferred.max(16) as i64;
    let mut order: Vec<&IcoEntry> = entries.iter().collect();
    order.sort_by_key(|entry| {
        let width = entry.width as i64;
        ((width - target).abs(), std::cmp::Reverse(width))
    });
    let mut last_error = None;
    for entry in order {
        let data = &bytes[entry.offset..entry.offset + entry.bytes];
        let result = unsafe {
            CreateIconFromResourceEx(
                data,
                true,
                0x0003_0000,
                entry.width as i32,
                entry.height as i32,
                LR_DEFAULTCOLOR,
            )
        };
        match result {
            Ok(icon) => return Ok(icon),
            Err(error) => last_error = Some(error),
        }
    }
    Err(anyhow!(
        "CreateIconFromResourceEx failed: {}",
        last_error
            .map(|error| error.to_string())
            .unwrap_or_else(|| "no entries".to_owned())
    ))
}

// ---------------------------------------------------------------------------
// Tray thread
// ---------------------------------------------------------------------------

struct TrayThread {
    hwnd: HWND,
    icon: HICON,
    outer: Arc<TrayInner>,
    shared: Arc<Mutex<OverlaySettings>>,
    tx: Sender<OverlaySettings>,
    taskbar_created: u32,
    show_message: u32,
    icon_added: AtomicBool,
}

impl TrayThread {
    fn notify_data(&self, tip: &str) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        let units: Vec<u16> = tip.encode_utf16().take(data.szTip.len() - 1).collect();
        data.szTip[..units.len()].copy_from_slice(&units);
        data
    }

    fn snapshot(&self) -> TraySnapshot {
        self.outer.lock_snapshot().clone()
    }

    fn add_icon(&self) {
        let snapshot = self.snapshot();
        let settings = overlay::lock(&self.shared).clone();
        let mut tip = snapshot.tooltip.clone();
        if tip.is_empty() {
            tip = "OverHUD".to_owned();
        }
        let name = active_crosshair_name(&settings, &snapshot);
        if !name.is_empty() && !tip.contains(&name) {
            tip = format!("{tip} — {name}");
        }
        let data = self.notify_data(&tip);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() };
        if ok {
            self.icon_added.store(true, Ordering::Release);
        } else {
            eprintln!("[tray] Shell_NotifyIconW(NIM_ADD) failed: {}", std::io::Error::last_os_error());
        }
    }

    fn update_tooltip(&self) {
        if !self.icon_added.load(Ordering::Acquire) {
            return;
        }
        let snapshot = self.snapshot();
        let settings = overlay::lock(&self.shared).clone();
        let mut tip = snapshot.tooltip.clone();
        if tip.is_empty() {
            tip = "OverHUD".to_owned();
        }
        let name = active_crosshair_name(&settings, &snapshot);
        if !name.is_empty() && !tip.contains(&name) {
            tip = format!("{tip} — {name}");
        }
        let data = self.notify_data(&tip);
        let _ = unsafe {
            Shell_NotifyIconW(
                NIM_MODIFY,
                &NOTIFYICONDATAW {
                    uFlags: NIF_TIP,
                    ..data
                },
            )
        };
    }

    /// Shows the main window and sets a request so the UI applies the viewport
    /// commands (Visible/Focus) and opens the needed tab if required.
    fn request_show(&self, open_hotkeys: bool) {
        let flag = if open_hotkeys { REQ_HOTKEYS } else { REQ_SHOW };
        self.outer.requests.fetch_or(flag, Ordering::AcqRel);
        let hwnd = self.outer.main_hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            let window = HWND(hwnd as *mut _);
            unsafe {
                if IsIconic(window).as_bool() {
                    let _ = ShowWindow(window, windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
                } else {
                    let _ = ShowWindow(window, windows::Win32::UI::WindowsAndMessaging::SW_SHOW);
                }
                let _ = SetForegroundWindow(window);
            }
        }
        self.outer.wake_ui();
    }

    fn request_restart(&self) {
        self.outer.requests.fetch_or(REQ_RESTART, Ordering::AcqRel);
        self.outer.wake_ui();
    }

    fn request_exit(&self) {
        self.outer.requests.fetch_or(REQ_EXIT, Ordering::AcqRel);
        let hwnd = self.outer.main_hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(HWND(hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        self.outer.wake_ui();
    }

    fn show_menu(&self) {
        let snapshot = self.snapshot();
        let settings = overlay::lock(&self.shared).clone();
        let menu = match unsafe { CreatePopupMenu() } {
            Ok(menu) => menu,
            Err(error) => {
                eprintln!("[tray] CreatePopupMenu: {error}");
                return;
            }
        };

        let append = |flags: windows::Win32::UI::WindowsAndMessaging::MENU_ITEM_FLAGS,
                      id: u32,
                      text: &str| {
            if text.is_empty() {
                return;
            }
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe {
                if let Err(error) = AppendMenuW(menu, flags, id as usize, PCWSTR(wide.as_ptr())) {
                    eprintln!("[tray] AppendMenuW: {error}");
                }
            }
        };

        let header = if snapshot.header.is_empty() {
            "OverHUD"
        } else {
            snapshot.header.as_str()
        };
        append(MF_STRING | MF_GRAYED, 0, header);
        append(MF_STRING | MF_GRAYED, 0, &current_label(&settings, &snapshot));
        append(MF_SEPARATOR, 0, "");

        let visible = settings.crosshair.visible;
        let toggle_label = if visible {
            snapshot.hide_overlay.as_str()
        } else {
            snapshot.show_overlay.as_str()
        };
        append(
            MF_STRING | if visible { MF_CHECKED } else { MF_STRING },
            CMD_TOGGLE,
            toggle_label,
        );
        append(
            MF_STRING | if settings.presets.is_empty() { MF_GRAYED } else { MF_STRING },
            CMD_CYCLE,
            &snapshot.next_preset,
        );
        append(MF_SEPARATOR, 0, "");
        append(MF_STRING, CMD_OPEN, &snapshot.open_window);
        append(MF_STRING, CMD_HOTKEYS, &snapshot.open_hotkeys);
        append(MF_STRING, CMD_RESTART, &snapshot.restart);
        append(MF_SEPARATOR, 0, "");
        append(MF_STRING, CMD_EXIT, &snapshot.exit);

        let mut point = POINT::default();
        let _ = unsafe { GetCursorPos(&mut point) };
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
        let command = unsafe {
            TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                self.hwnd,
                None,
            )
        };
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }

        // MENU_ITEM_FLAGS and id in AppendMenuW are unsigned; BOOL.0 holds
        // the selected identifier (0 — cancel).
        let chosen = command.0 as u32;
        match chosen {
            CMD_OPEN => self.request_show(false),
            CMD_HOTKEYS => self.request_show(true),
            CMD_TOGGLE => {
                apply_quick_action(&self.shared, &self.tx, QuickAction::ToggleVisible);
                self.update_tooltip();
            }
            CMD_CYCLE => {
                apply_quick_action(&self.shared, &self.tx, QuickAction::CyclePreset);
                self.update_tooltip();
            }
            CMD_RESTART => self.request_restart(),
            CMD_EXIT => self.request_exit(),
            _ => {}
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn tray_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayThread;
    if !ptr.is_null() {
        let thread = &*ptr;
        if msg == thread.show_message {
            thread.request_show(false);
            return LRESULT(0);
        }
        if msg == thread.taskbar_created {
            thread.add_icon();
            return LRESULT(0);
        }
        if msg == WM_TRAY_REFRESH {
            thread.update_tooltip();
            return LRESULT(0);
        }
        match msg {
            WM_TRAY => {
                // Classic mode (without NIM_SETVERSION): lParam is the mouse message.
                match lparam.0 as u32 {
                    WM_RBUTTONUP | WM_CONTEXTMENU => thread.show_menu(),
                    WM_LBUTTONDBLCLK => thread.request_show(false),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        let _ = wparam;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn run_tray(
    outer: Arc<TrayInner>,
    shared: Arc<Mutex<OverlaySettings>>,
    tx: Sender<OverlaySettings>,
    ready: &std::sync::mpsc::Sender<std::result::Result<u32, String>>,
) -> Result<()> {
    unsafe {
        let module = GetModuleHandleW(None).context("GetModuleHandleW")?;
        let instance = HINSTANCE(module.0);
        let class_name = wide(TRAY_CLASS);
        let title = wide(TRAY_TITLE);

        // The tray window and its class carry the app icon too, so every
        // HWND owned by OverHUD resolves to the logo rather than a default icon.
        let preferred = GetSystemMetrics(SM_CXSMICON);
        let icon = icon_from_ico(ICON_BYTES, preferred.max(16)).context("tray icon")?;
        let window_class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_window_proc),
            hInstance: instance,
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&window_class) == 0 {
            let _ = DestroyIcon(icon);
            bail!(
                "RegisterClassExW(tray): {}",
                std::io::Error::last_os_error()
            );
        }

        let hwnd = match CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            instance,
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(error) => {
                let _ = UnregisterClassW(PCWSTR(class_name.as_ptr()), instance);
                let _ = DestroyIcon(icon);
                return Err(error).context("CreateWindowExW(tray)");
            }
        };
        outer.tray_hwnd.store(hwnd.0 as isize, Ordering::Release);

        let taskbar_created = RegisterWindowMessageW(PCWSTR(wide(TASKBAR_CREATED_NAME).as_ptr()));
        let show_message = RegisterWindowMessageW(PCWSTR(wide(SHOW_MESSAGE_NAME).as_ptr()));

        let thread = Box::new(TrayThread {
            hwnd,
            icon,
            outer,
            shared,
            tx,
            taskbar_created,
            show_message,
            icon_added: AtomicBool::new(false),
        });
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&*thread) as *const TrayThread as isize,
        );
        thread.add_icon();

        let thread_id = GetCurrentThreadId();
        let _ = ready.send(Ok(thread_id));

        let mut message = MSG::default();
        loop {
            let result = GetMessageW(&mut message, None, 0, 0);
            match result.0 {
                0 => break,
                -1 => {
                    eprintln!("[tray] GetMessageW: {}", std::io::Error::last_os_error());
                    break;
                }
                _ => {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }

        // Remove the icon and resources before the thread exits.
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if thread.icon_added.load(Ordering::Acquire) {
            let data = thread.notify_data("");
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
        let _ = DestroyWindow(hwnd);
        let _ = DestroyIcon(icon);
        thread.outer.tray_hwnd.store(0, Ordering::Release);
        let _ = UnregisterClassW(PCWSTR(class_name.as_ptr()), instance);
        drop(thread);
    }
    Ok(())
}

/// Starts the tray thread and waits until the hidden window is ready.
pub fn spawn(
    shared: Arc<Mutex<OverlaySettings>>,
    tx: Sender<OverlaySettings>,
) -> Result<TrayHandle> {
    let inner = Arc::new(TrayInner::default());
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<std::result::Result<u32, String>>();
    let thread_inner = inner.clone();
    let thread = std::thread::Builder::new()
        .name("overhud-tray".into())
        .spawn(move || {
            if let Err(error) = run_tray(thread_inner, shared, tx, &ready_tx) {
                eprintln!("[tray] thread exited with an error: {error:#}");
            }
        })
        .context("could not spawn the tray thread")?;

    let thread_id = match ready_rx.recv() {
        Ok(Ok(thread_id)) => thread_id,
        Ok(Err(message)) => {
            let _ = thread.join();
            bail!("{message}");
        }
        Err(_) => {
            let _ = thread.join();
            bail!("the tray thread exited before initialization");
        }
    };

    Ok(TrayHandle {
        tray: Tray { inner },
        thread: Some(thread),
        thread_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_with_presets() -> OverlaySettings {
        let mut settings = OverlaySettings::default();
        let mut first = Crosshair::default();
        first.cross.as_mut().unwrap().len_top = 10.0;
        let mut second = Crosshair::default();
        second.cross.as_mut().unwrap().len_top = 20.0;
        settings.crosshair = first;
        settings.presets = vec![first, second];
        settings.active_preset = None;
        settings
    }

    #[test]
    fn tray_request_carries_restart() {
        let tray = Tray::detached();
        tray.inner.requests.fetch_or(REQ_RESTART, Ordering::AcqRel);
        let request = tray.take_request().expect("request");
        assert!(request.restart);
        assert!(!request.exit);
        assert!(!request.show_window);
        assert!(!request.open_hotkeys);
        assert!(tray.take_request().is_none());
    }

    #[test]
    fn quick_actions_toggle_visibility_and_cycle_presets() {
        let shared = Arc::new(Mutex::new(settings_with_presets()));
        let (tx, rx) = crossbeam_channel::unbounded();

        assert!(apply_quick_action(&shared, &tx, QuickAction::ToggleVisible));
        let sent = rx.try_recv().expect("settings sent");
        assert!(!sent.crosshair.visible);
        assert_eq!(sent.rev, 1);
        assert!(!overlay::lock(&shared).crosshair.visible);

        assert!(apply_quick_action(&shared, &tx, QuickAction::CyclePreset));
        let sent = rx.try_recv().expect("settings sent");
        assert_eq!(sent.active_preset, Some(0));
        assert_eq!(sent.crosshair.cross, sent.presets[0].cross);
        assert!(!sent.crosshair.visible, "visibility is preserved on cycle");

        assert!(apply_quick_action(&shared, &tx, QuickAction::CyclePreset));
        let sent = rx.try_recv().expect("settings sent");
        assert_eq!(sent.active_preset, Some(1));
        assert_eq!(sent.crosshair.cross.unwrap().len_top, 20.0);

        assert!(apply_quick_action(&shared, &tx, QuickAction::CyclePreset));
        let sent = rx.try_recv().expect("settings sent");
        assert_eq!(sent.active_preset, Some(0), "cycle wraps around");
        assert_eq!(sent.rev, 4);
    }

    #[test]
    fn cycle_with_empty_library_is_a_no_op() {
        let shared = Arc::new(Mutex::new(OverlaySettings::default()));
        let (tx, rx) = crossbeam_channel::unbounded();
        assert!(!apply_quick_action(&shared, &tx, QuickAction::CyclePreset));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn active_name_uses_preset_then_default_or_custom() {
        let mut snapshot = TraySnapshot {
            current_prefix: "Current crosshair: {}".to_owned(),
            default_name: "Default crosshair".to_owned(),
            custom_name: "Custom crosshair".to_owned(),
            preset_names: vec!["Alpha".to_owned(), "Beta".to_owned()],
            ..Default::default()
        };
        let mut settings = settings_with_presets();
        settings.crosshair = Crosshair::default();

        assert_eq!(active_crosshair_name(&settings, &snapshot), "Default crosshair");
        assert_eq!(
            current_label(&settings, &snapshot),
            "Current crosshair: Default crosshair"
        );

        settings.crosshair.cross.as_mut().unwrap().len_top = 33.0;
        assert_eq!(active_crosshair_name(&settings, &snapshot), "Custom crosshair");

        settings.active_preset = Some(1);
        assert_eq!(active_crosshair_name(&settings, &snapshot), "Beta");
        assert_eq!(current_label(&settings, &snapshot), "Current crosshair: Beta");

        snapshot.current_prefix.clear();
        assert_eq!(current_label(&settings, &snapshot), "Beta");
    }

    #[test]
    fn requests_accumulate_and_are_taken_once() {
        let tray = Tray::detached();
        assert_eq!(tray.take_request(), None);
        tray.inner.requests.fetch_or(REQ_HOTKEYS, Ordering::AcqRel);
        let request = tray.take_request().expect("request");
        assert!(request.show_window && request.open_hotkeys && !request.exit);
        assert_eq!(tray.take_request(), None);

        tray.inner.requests.fetch_or(REQ_EXIT, Ordering::AcqRel);
        let request = tray.take_request().expect("exit request");
        assert!(request.exit && !request.show_window && !request.open_hotkeys);
    }

    #[test]
    fn embedded_ico_parses_and_provides_icon_handle() {
        let entries = parse_ico(ICON_BYTES).expect("valid ICO");
        assert!(entries.len() >= 5, "expected multi-size ICO");
        assert!(entries.iter().any(|entry| entry.width == 16));
        let icon = icon_from_ico(ICON_BYTES, 16).expect("HICON from embedded ICO");
        assert!(!icon.0.is_null());
        unsafe {
            let _ = DestroyIcon(icon);
        }
    }
}
