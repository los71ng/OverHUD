//! Overlay thread: a transparent click-through window on top of all windows
//! that draws the crosshair via a GDI layered window + tiny-skia.
//!
//! # Why the window is small rather than fullscreen
//!
//! The overlay creates a compact square window (no power-of-two size needed —
//! just an even side) whose center matches the center of the primary
//! monitor. Inside the window the crosshair is drawn at the point corresponding to the exact
//! monitor center (including fractional coordinates on odd resolutions).
//! This gives:
//!
//! * exact centering at any resolution and in custom modes;
//! * no dependence on desktop size or DWM scaling;
//! * high performance: on each change only a small buffer is
//!   redrawn, not the whole 4K screen;
//! * identical behavior on any graphics card — calls go through GDI (CPU),
//!   without OpenGL/Vulkan/DirectX.
//!
//! How it works:
//! * the main thread (egui) changes `Crosshair` and sends a copy to the channel;
//! * the "pump" thread takes values from the channel and wakes the overlay thread
//!   with the `WM_APP + 1` message;
//! * the overlay thread lives in a standard WinAPI message loop, recalculates
//!   the layout on signal, redraws the DIB section, and calls
//!   `UpdateLayeredWindow`.

use crate::config::{vk_code, HotkeyCfg};
use crate::crosshair::{AnimPose, AnimRuntime, Crosshair, MAX_OVERLAY_SIDE};
use anyhow::{anyhow, bail, Context, Result};
use crossbeam_channel::Receiver;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::Sender as StdSender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Instant;
use tiny_skia::Pixmap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromPoint, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HBRUSH, HDC, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTOPRIMARY, RGBQUAD,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, KillTimer,
    LoadCursorW, LoadImageW, PostMessageW, PostQuitMessage, PostThreadMessageW, RegisterClassExW,
    SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, UnregisterClassW, UpdateLayeredWindow, GWLP_USERDATA, HHOOK, HICON,
    HWND_TOPMOST, IDC_ARROW, IMAGE_ICON, LR_SHARED, MSG, SM_CXICON, SM_CXSCREEN, SM_CXSMICON,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, ULW_ALPHA, WH_MOUSE_LL, WM_APP,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_LBUTTONDOWN, WM_MOUSEWHEEL,
    WM_QUIT, WM_RBUTTONDOWN, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const CLASS_NAME: &str = "OverHUDWindowClass";
const WINDOW_TITLE: &str = "OverHUD";
/// Signal "settings changed, redraw".
const WM_REFRESH: u32 = WM_APP + 1;
/// Signal from the low-level mouse hook: a shot happened (LMB/RMB).
const WM_SHOT: u32 = WM_APP + 2;
/// Minimum overlay window side (even).
const MIN_OVERLAY_SIDE: i32 = 64;

// Global hotkey identifiers.
const HK_TOGGLE: i32 = 1;
const HK_CYCLE: i32 = 2;
const HK_NUDGE_LEFT: i32 = 4;
const HK_NUDGE_UP: i32 = 5;
const HK_NUDGE_RIGHT: i32 = 6;
const HK_NUDGE_DOWN: i32 = 7;

/// Animation timer (≈60 frames per second while the shot pulse is running).
const TIMER_ANIM: usize = 1;
const TIMER_ANIM_MS: u32 = 16;
/// Position-mode timer: keeps the crosshair under the mouse cursor while the
/// user places it (≈66 frames per second).
const TIMER_POSITION: usize = 2;
const TIMER_POSITION_MS: u32 = 15;

/// State shared by the settings window with the overlay thread.
#[derive(Clone, Debug, Default)]
pub struct OverlaySettings {
    /// Current crosshair (layers, visibility, offset, etc.).
    pub crosshair: Crosshair,
    /// Borderless Windowed game mode. When enabled, the overlay
    /// is automatically centered on screen and the crosshair offset is ignored.
    pub borderless_windowed: bool,
    /// Hotkeys.
    pub hotkeys: HotkeyCfg,
    /// Library presets for cycling with a hotkey.
    pub presets: Vec<Crosshair>,
    /// Index of the active preset (if selected from the library).
    pub active_preset: Option<usize>,
    /// Revision number: incremented on every change so the settings
    /// window notices edits made by the overlay (preset cycling, nudging).
    pub rev: u64,
    /// Position mode (Settings → "Crosshair position"): the overlay shows the
    /// crosshair at `position_px` (and follows the mouse unless pinned) while
    /// the user places it. The saved offset is not changed until Save.
    pub positioning: bool,
    /// Position mode: offset of the crosshair from the monitor centre in
    /// physical pixels. The overlay writes the cursor position here and the
    /// position bar writes typed coordinates / Reset here.
    pub position_px: (f32, f32),
    /// Position mode: true while the cursor is over the position bar (or a
    /// coordinate field is being edited), so the overlay holds the crosshair
    /// at `position_px` instead of following the cursor.
    pub position_pinned: bool,
    /// Position mode: screen rectangle of the position bar `(left, top, right,
    /// bottom)` in physical pixels. The overlay also holds the crosshair while
    /// the cursor is inside this rectangle, so moving the mouse onto the bar
    /// to press Save never drags the crosshair along with it.
    pub position_bar: (i32, i32, i32, i32),
}

/// Last hotkey registration error (key name) so the settings
/// window can show a notification. `None` — all keys were registered successfully.
static HOTKEY_FAILURE: Mutex<Option<String>> = Mutex::new(None);
static SHOT_HWND: AtomicIsize = AtomicIsize::new(0);

/// Returns the name of the key that failed to register last.
pub fn last_hotkey_failure() -> Option<String> {
    match HOTKEY_FAILURE.lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

fn set_hotkey_failure(value: Option<String>) {
    match HOTKEY_FAILURE.lock() {
        Ok(mut guard) => *guard = value,
        Err(poisoned) => *poisoned.into_inner() = value,
    }
}

/// Brief primary monitor information for the settings window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenInfo {
    pub width: i32,
    pub height: i32,
    /// How many physical pixels make up one arbitrary unit.
    pub unit_scale: f32,
}

/// Returns the primary monitor size and arbitrary-unit scale.
pub fn primary_screen_info() -> Option<ScreenInfo> {
    let screen = primary_or_fallback()?;
    Some(ScreenInfo {
        width: screen.width,
        height: screen.height,
        unit_scale: Crosshair::unit_scale_for_height(screen.height),
    })
}

/// Primary monitor work area (excluding the taskbar) in physical
/// pixels: `(left, top, width, height)`.
pub fn primary_work_area() -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if monitor.is_invalid() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let rect = info.rcWork;
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if width > 0 && height > 0 {
            Some((rect.left, rect.top, width, height))
        } else {
            None
        }
    }
}

/// Locks the shared state, recovering from mutex poisoning.
///
/// A panic in one thread must not crash the overlay or settings window,
/// so a "poisoned" state is used further.
pub fn lock(shared: &Mutex<OverlaySettings>) -> MutexGuard<'_, OverlaySettings> {
    match shared.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            eprintln!("[state] mutex was poisoned — continuing with the last state");
            poisoned.into_inner()
        }
    }
}

/// Crosshair for drawing, taking Borderless Windowed mode into account.
///
/// In this mode the offset is zeroed so the crosshair is always exactly
/// at the screen center; the `offset` setting itself is not lost.
fn effective_crosshair(crosshair: &Crosshair, borderless_windowed: bool) -> Crosshair {
    let mut draw = *crosshair;
    if borderless_windowed {
        draw.offset = (0.0, 0.0);
    }
    draw
}

/// Monitor rectangle in physical pixels (coordinates of the virtual
/// desktop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScreenRect {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

impl ScreenRect {
    /// Current primary monitor rectangle.
    ///
    /// Unlike `GetSystemMetrics(SM_CXSCREEN)`, `GetMonitorInfoW` provides
    /// the real monitor coordinates and size in the virtual desktop,
    /// so the cross stays centered after switching to a custom resolution.
    fn primary() -> Result<Self> {
        unsafe {
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            if monitor.is_invalid() {
                bail!("MonitorFromPoint: {}", std::io::Error::last_os_error());
            }

            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                bail!("GetMonitorInfoW: {}", std::io::Error::last_os_error());
            }

            let rect = info.rcMonitor;
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            if width <= 0 || height <= 0 {
                bail!("invalid monitor size: {width}x{height}");
            }

            Ok(Self {
                left: rect.left,
                top: rect.top,
                width,
                height,
            })
        }
    }

    /// Fallback via `GetSystemMetrics` if the monitor could not be determined.
    fn fallback() -> Option<Self> {
        unsafe {
            let width = GetSystemMetrics(SM_CXSCREEN);
            let height = GetSystemMetrics(SM_CYSCREEN);
            if width > 0 && height > 0 {
                Some(Self {
                    left: 0,
                    top: 0,
                    width,
                    height,
                })
            } else {
                None
            }
        }
    }

    /// Geometric center of the monitor in physical pixels. May be
    /// fractional (for example, 682.5 for width 1365).
    fn center_x(&self) -> f32 {
        self.left as f32 + self.width as f32 / 2.0
    }

    fn center_y(&self) -> f32 {
        self.top as f32 + self.height as f32 / 2.0
    }

    /// Clamps an offset from the screen centre (physical pixels) so the
    /// crosshair centre always stays on the monitor.
    fn clamp_position(&self, px: f32, py: f32) -> (f32, f32) {
        let half_w = (self.width as f32 / 2.0 - 1.0).max(0.0);
        let half_h = (self.height as f32 / 2.0 - 1.0).max(0.0);
        (
            if px.is_finite() { px.clamp(-half_w, half_w) } else { 0.0 },
            if py.is_finite() { py.clamp(-half_h, half_h) } else { 0.0 },
        )
    }
}

/// Primary monitor rectangle: `GetMonitorInfoW`, and on error —
/// fallback via `GetSystemMetrics`.
fn primary_or_fallback() -> Option<ScreenRect> {
    match ScreenRect::primary() {
        Ok(screen) => Some(screen),
        Err(error) => {
            eprintln!("[overlay] {error:#} — falling back to GetSystemMetrics");
            ScreenRect::fallback()
        }
    }
}

/// Overlay window layout: where it sits and where to draw the crosshair center.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OverlayLayout {
    /// Side of the square window (always even).
    side: i32,
    /// Top-left corner of the window in virtual desktop coordinates.
    left: i32,
    top: i32,
    /// Crosshair center inside the window pixmap (may be fractional).
    draw_cx: f32,
    draw_cy: f32,
    /// Pixels per arbitrary unit.
    scale: f32,
}

impl OverlayLayout {
    /// Computes the layout for the current monitor and crosshair.
    ///
    /// The window is always centered on the monitor center; the crosshair offset
    /// (unless disabled by Borderless Windowed mode) is taken into account
    /// in the window size and drawing position.
    fn compute(screen: ScreenRect, crosshair: &Crosshair, borderless_windowed: bool) -> Self {
        let scale = Crosshair::unit_scale_for_height(screen.height);
        let draw = effective_crosshair(crosshair, borderless_windowed);
        let offset_reach = if draw.offset.0.is_finite() {
            draw.offset.0.abs()
        } else {
            0.0
        }
        .max(if draw.offset.1.is_finite() {
            draw.offset.1.abs()
        } else {
            0.0
        });
        // Account for animation (shot pulse) too, so during animation
        // the crosshair is not clipped by the window edge.
        let extent_units = draw.extent_units_with_animation() + offset_reach;

        // +10 px margin for antialiasing and rounding.
        let half_side = (extent_units * scale + 10.0).ceil() as i32;
        let mut side = (half_side * 2).max(MIN_OVERLAY_SIDE);
        if side % 2 != 0 {
            side += 1;
        }
        side = side.min(MAX_OVERLAY_SIDE);

        let left = (screen.center_x() - side as f32 / 2.0).round() as i32;
        let top = (screen.center_y() - side as f32 / 2.0).round() as i32;

        // Exact monitor center in window-local coordinates.
        let draw_cx = screen.center_x() - left as f32;
        let draw_cy = screen.center_y() - top as f32;

        Self {
            side,
            left,
            top,
            draw_cx,
            draw_cy,
            scale,
        }
    }

    /// Layout for position mode: a compact window of the crosshair's own size
    /// is placed around the requested point (`px`, `py` — offset from the
    /// monitor centre in physical pixels). The crosshair is drawn at the
    /// window centre with its stored offset ignored, so it can be placed
    /// anywhere on the screen without growing a huge layered window.
    fn position(screen: ScreenRect, crosshair: &Crosshair, px: f32, py: f32) -> Self {
        let scale = Crosshair::unit_scale_for_height(screen.height);
        let (px, py) = screen.clamp_position(px, py);
        let extent_units = crosshair.extent_units_with_animation();
        // +10 px margin for antialiasing and rounding.
        let half_side = (extent_units * scale + 10.0).ceil() as i32;
        let mut side = (half_side * 2).max(MIN_OVERLAY_SIDE);
        if side % 2 != 0 {
            side += 1;
        }
        side = side.min(MAX_OVERLAY_SIDE);
        let cx = screen.center_x() + px;
        let cy = screen.center_y() + py;
        let left = (cx - side as f32 / 2.0).round() as i32;
        let top = (cy - side as f32 / 2.0).round() as i32;
        Self {
            side,
            left,
            top,
            draw_cx: cx - left as f32,
            draw_cy: cy - top as f32,
            scale,
        }
    }
}

/// RAII wrapper around an HWND: on drop clears userdata and closes the window.
struct WindowHandle(HWND);

impl WindowHandle {
    fn create(
        instance: HINSTANCE,
        class_name: &[u16],
        title: &[u16],
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<Self> {
        // Create an invisible window; show it only after the first draw
        // so there is no flicker of an empty rectangle.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                x,
                y,
                width,
                height,
                None,
                None,
                instance,
                None,
            )
        }
        .context("CreateWindowExW")?;

        Ok(Self(hwnd))
    }
}

impl Drop for WindowHandle {
    fn drop(&mut self) {
        unsafe {
            // Clear userdata first so WM_DESTROY does not access
            // already-freed state.
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            if let Err(error) = DestroyWindow(self.0) {
                eprintln!("[overlay] DestroyWindow: {error}");
            }
        }
    }
}

/// RAII wrapper for window class registration.
struct ClassRegistration {
    name: Vec<u16>,
    instance: HINSTANCE,
}

impl ClassRegistration {
    fn register(instance: HINSTANCE, class_name: &str) -> Result<Self> {
        let name = wide(class_name);
        // Icon from the executable's embedded RT_GROUP_ICON (resource id 1),
        // so the overlay window also reports the OverHUD logo to Windows.
        let load_icon = |cx: i32| -> HICON {
            unsafe {
                LoadImageW(
                    instance,
                    PCWSTR(1 as *const u16),
                    IMAGE_ICON,
                    cx,
                    cx,
                    LR_SHARED,
                )
            }
            .map(|handle| HICON(handle.0))
            .unwrap_or_default()
        };
        let big_icon = load_icon(unsafe { GetSystemMetrics(SM_CXICON) }.max(32));
        let small_icon = load_icon(unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16));
        let window_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: Default::default(),
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: big_icon,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(name.as_ptr()),
            hIconSm: small_icon,
        };

        let atom = unsafe { RegisterClassExW(&window_class) };
        if atom == 0 {
            bail!("RegisterClassExW: {}", std::io::Error::last_os_error());
        }

        Ok(Self { name, instance })
    }
}

impl Drop for ClassRegistration {
    fn drop(&mut self) {
        unsafe {
            if let Err(error) = UnregisterClassW(PCWSTR(self.name.as_ptr()), self.instance) {
                eprintln!("[overlay] UnregisterClassW: {error}");
            }
        }
    }
}

/// Set of global overlay hotkeys.
///
/// Keys are registered without modifiers (like plain F8/F9
/// and arrow keys). If a key is already taken by another program, it is skipped,
/// and the taken key name is remembered for a notification in the settings window.
struct HotkeyGuard {
    registered: Vec<i32>,
}

/// Tries to register a single key by name.
fn register_hotkey(id: i32, key: &str) -> bool {
    let Some(vk) = vk_code(key) else {
        return false;
    };
    unsafe { RegisterHotKey(None, id, HOT_KEY_MODIFIERS(0), vk) }.is_ok()
}

impl HotkeyGuard {
    fn register_all(cfg: &HotkeyCfg) -> Self {
        let mut guard = Self {
            registered: Vec::new(),
        };
        guard.apply(cfg);
        guard
    }

    /// Re-registers all keys for a new configuration.
    fn apply(&mut self, cfg: &HotkeyCfg) {
        self.unregister_all();
        let mut failure: Option<String> = None;

        let primary = [
            (HK_TOGGLE, cfg.toggle_visible.as_str()),
            (HK_CYCLE, cfg.cycle_preset.as_str()),
        ];
        for (id, key) in primary {
            if register_hotkey(id, key) {
                self.registered.push(id);
            } else if failure.is_none() {
                failure = Some(key.to_owned());
            }
        }

        // Arrow keys are needed for nudging the crosshair; if one is taken,
        // skip it without a notification.
        for (id, key) in [
            (HK_NUDGE_LEFT, "Left"),
            (HK_NUDGE_UP, "Up"),
            (HK_NUDGE_RIGHT, "Right"),
            (HK_NUDGE_DOWN, "Down"),
        ] {
            if register_hotkey(id, key) {
                self.registered.push(id);
            }
        }

        set_hotkey_failure(failure);
    }

    fn unregister_all(&mut self) {
        for id in self.registered.drain(..) {
            unsafe {
                if let Err(error) = UnregisterHotKey(None, id) {
                    eprintln!("[overlay] UnregisterHotKey({id}): {error}");
                }
            }
        }
    }
}

impl Drop for HotkeyGuard {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

/// Low-level mouse hook: detects LMB/RMB presses in any game and sends
/// the overlay window a `WM_SHOT` message to start the shot pulse.
unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let message = wparam.0 as u32;
        if message == WM_LBUTTONDOWN || message == WM_RBUTTONDOWN {
            let hwnd = SHOT_HWND.load(Ordering::Relaxed);
            if hwnd != 0 {
                let _ = PostMessageW(HWND(hwnd as *mut c_void), WM_SHOT, WPARAM(0), LPARAM(0));
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Overlay GDI resources: screen DC, compatible DC, DIB section, and its buffer.
struct GdiResources {
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
}

impl GdiResources {
    /// Creates a DIB section of the given size.
    fn new(width: i32, height: i32) -> Result<Self> {
        unsafe {
            // The screen DC is needed as a base for the compatible DC.
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                bail!("GetDC(None): {}", std::io::Error::last_os_error());
            }

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(None, screen_dc);
                bail!("CreateCompatibleDC: {}", std::io::Error::last_os_error());
            }

            // 32-bit top-down DIB section: a negative height means
            // the first row of the buffer corresponds to the top row of the screen.
            let bitmap_info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [RGBQUAD::default()],
            };

            let mut bits: *mut c_void = null_mut();
            let bitmap =
                match CreateDIBSection(mem_dc, &bitmap_info, DIB_RGB_COLORS, &mut bits, None, 0) {
                    Ok(bitmap) => bitmap,
                    Err(error) => {
                        let _ = DeleteDC(mem_dc);
                        let _ = ReleaseDC(None, screen_dc);
                        return Err(error).context("CreateDIBSection");
                    }
                };

            if bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                bail!("CreateDIBSection returned a null pixel pointer");
            }

            let old_bitmap = SelectObject(mem_dc, HGDIOBJ(bitmap.0));

            Ok(Self {
                screen_dc,
                mem_dc,
                bitmap,
                old_bitmap,
                bits: bits as *mut u8,
            })
        }
    }
}

impl Drop for GdiResources {
    fn drop(&mut self) {
        unsafe {
            // Restore the old object into the DC before deleting the bitmap.
            if !self.old_bitmap.is_invalid() {
                SelectObject(self.mem_dc, self.old_bitmap);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
            }
            if !self.screen_dc.is_invalid() {
                let _ = ReleaseDC(None, self.screen_dc);
            }
        }
    }
}

/// State accessible from the window procedure via GWLP_USERDATA.
struct OverlayState {
    hwnd: HWND,
    gdi: GdiResources,
    shared: Arc<Mutex<OverlaySettings>>,
    /// Base crosshair from the settings window.
    base: Crosshair,
    /// Crosshair being displayed.
    current: Crosshair,
    /// Whether Borderless Windowed mode is enabled (affects offset).
    borderless_windowed: bool,
    /// Library presets for cycling with a hotkey.
    presets: Vec<Crosshair>,
    /// Index of the active preset from the library.
    active_preset: Option<usize>,
    /// Current hotkeys.
    hotkeys: HotkeyCfg,
    /// Registered hotkeys.
    guard: HotkeyGuard,
    /// Low-level mouse hook for the shot pulse.
    hook: HHOOK,
    /// Animation: shot pulse.
    anim: AnimRuntime,
    /// Whether the animation timer is running.
    timer_on: bool,
    /// Time of the previous animation tick.
    last_tick: Option<Instant>,
    /// Reusable pixmap the size of the overlay window.
    pixmap: Pixmap,
    /// Monitor rectangle in virtual desktop coordinates.
    screen: ScreenRect,
    /// Current window layout and crosshair center.
    layout: OverlayLayout,
    /// Whether the window is currently shown.
    shown: bool,
    /// Position mode: the crosshair follows the cursor / sits at `position_px`.
    positioning: bool,
    position_px: (f32, f32),
    /// Whether the position-mode timer is running.
    position_timer_on: bool,
}

impl OverlayState {
    fn new(
        hwnd: HWND,
        shared: Arc<Mutex<OverlaySettings>>,
        screen: ScreenRect,
        instance: HINSTANCE,
    ) -> Result<Self> {
        let settings = lock(&shared).clone();
        let anim = AnimRuntime::new();
        let mut state = Self {
            hwnd,
            gdi: GdiResources::new(MIN_OVERLAY_SIDE, MIN_OVERLAY_SIDE)?,
            shared,
            base: settings.crosshair,
            current: settings.crosshair,
            borderless_windowed: settings.borderless_windowed,
            presets: settings.presets.clone(),
            active_preset: settings.active_preset,
            hotkeys: settings.hotkeys.clone(),
            guard: HotkeyGuard {
                registered: Vec::new(),
            },
            hook: HHOOK::default(),
            anim,
            timer_on: false,
            last_tick: None,
            pixmap: new_pixmap(MIN_OVERLAY_SIDE, MIN_OVERLAY_SIDE)?,
            screen,
            layout: if settings.positioning {
                OverlayLayout::position(screen, &settings.crosshair, settings.position_px.0, settings.position_px.1)
            } else {
                OverlayLayout::compute(screen, &settings.crosshair, settings.borderless_windowed)
            },
            shown: false,
            positioning: settings.positioning,
            position_px: settings.position_px,
            position_timer_on: false,
        };
        state.current = state.displayed_crosshair();
        state.guard = HotkeyGuard::register_all(&state.hotkeys);

        // The mouse hook is only needed for the shot pulse; if installing it
        // fails, the overlay keeps working without the shot animation.
        SHOT_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), instance, 0) } {
            Ok(hook) => state.hook = hook,
            Err(error) => eprintln!("[overlay] SetWindowsHookExW(WH_MOUSE_LL): {error}"),
        }
        Ok(state)
    }

    /// The crosshair to show right now.
    fn displayed_crosshair(&self) -> Crosshair {
        self.base
    }

    /// Fetches the current settings from shared state.
    fn sync_from_shared(&mut self) {
        let settings = lock(&self.shared).clone();
        let hotkeys_changed = settings.hotkeys != self.hotkeys;
        self.base = settings.crosshair;
        self.borderless_windowed = settings.borderless_windowed;
        self.presets = settings.presets;
        self.active_preset = settings.active_preset;
        self.hotkeys = settings.hotkeys;
        self.positioning = settings.positioning;
        self.position_px = settings.position_px;
        if hotkeys_changed {
            self.guard.apply(&self.hotkeys);
        }
        self.current = self.displayed_crosshair();
    }

    /// Sync + apply visibility, redraw, and animation timer.
    fn refresh(&mut self) -> Result<()> {
        self.sync_from_shared();
        let result = self.apply_visibility();
        self.sync_timer();
        result
    }

    /// Shows/hides the window and redraws the content if needed.
    fn apply_visibility(&mut self) -> Result<()> {
        // In position mode the crosshair is always shown, even if the overlay
        // itself is hidden: the user is placing it right now.
        if !self.positioning && !self.current.visible {
            if self.shown {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.shown = false;
            }
            return Ok(());
        }

        // Resolution or orientation may have changed (including to
        // custom ones): re-identify the monitor and recreate the buffer.
        match primary_or_fallback() {
            Some(screen) => self.screen = screen,
            None => eprintln!("[overlay] could not determine the monitor size — keeping the previous one"),
        }

        let layout = if self.positioning {
            OverlayLayout::position(
                self.screen,
                &self.current,
                self.position_px.0,
                self.position_px.1,
            )
        } else {
            OverlayLayout::compute(self.screen, &self.current, self.borderless_windowed)
        };
        if layout.side != self.layout.side {
            // Create new resources first: on error the old ones remain usable.
            let gdi = GdiResources::new(layout.side, layout.side)?;
            let pixmap = new_pixmap(layout.side, layout.side)?;
            self.gdi = gdi;
            self.pixmap = pixmap;
        }
        self.layout = layout;

        // Update the content first, then show — no flicker.
        self.redraw()?;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        self.shown = true;

        // Bring the window back on top and place it exactly at the monitor center.
        unsafe {
            if let Err(error) = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.layout.left,
                self.layout.top,
                self.layout.side,
                self.layout.side,
                SWP_NOACTIVATE | SWP_NOZORDER,
            ) {
                eprintln!("[overlay] SetWindowPos: {error}");
            }
        }
        Ok(())
    }

    /// Enables or disables the animation timer and the position-mode timer.
    fn sync_timer(&mut self) {
        let need = self.current.visible
            && self.current.supports_animation()
            && self.anim.is_animating(&self.current.animation);
        unsafe {
            if need && !self.timer_on {
                let id = SetTimer(self.hwnd, TIMER_ANIM, TIMER_ANIM_MS, None);
                if id != 0 {
                    self.timer_on = true;
                    self.last_tick = Some(Instant::now());
                }
            } else if !need && self.timer_on {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
                self.timer_on = false;
                self.last_tick = None;
            }

            if self.positioning && !self.position_timer_on {
                if SetTimer(self.hwnd, TIMER_POSITION, TIMER_POSITION_MS, None) != 0 {
                    self.position_timer_on = true;
                }
            } else if !self.positioning && self.position_timer_on {
                let _ = KillTimer(self.hwnd, TIMER_POSITION);
                self.position_timer_on = false;
            }
        }
    }

    /// One position-mode frame: the crosshair follows the mouse cursor, or
    /// stays at the pinned position while the cursor is over the position bar.
    /// The current cursor position (offset from the monitor centre in pixels)
    /// is written back to the shared state so the coordinate fields in the
    /// position bar follow it live.
    fn position_tick(&mut self) {
        if !self.positioning {
            return;
        }
        let (pinned, current, bar) = {
            let shared = lock(&self.shared);
            (
                shared.position_pinned,
                shared.position_px,
                shared.position_bar,
            )
        };
        let mut px = current.0;
        let mut py = current.1;
        let cursor = {
            let mut point = POINT::default();
            if unsafe { GetCursorPos(&mut point) }.is_ok() {
                Some(point)
            } else {
                None
            }
        };
        // The bar rectangle is known to the overlay immediately, so the
        // crosshair never jumps onto the bar while the mouse travels to the
        // Save / Reset / Cancel buttons.
        let over_bar = match cursor {
            Some(point) if bar.2 > bar.0 && bar.3 > bar.1 => {
                point.x >= bar.0 && point.x < bar.2 && point.y >= bar.1 && point.y < bar.3
            }
            _ => false,
        };
        if !pinned && !over_bar {
            if let Some(point) = cursor {
                px = point.x as f32 - self.screen.center_x();
                py = point.y as f32 - self.screen.center_y();
            }
        }
        let (px, py) = self.screen.clamp_position(px, py);
        {
            let mut shared = lock(&self.shared);
            if (shared.position_px.0 - px).abs() > 0.01 || (shared.position_px.1 - py).abs() > 0.01 {
                shared.position_px = (px, py);
            }
        }
        self.position_px = (px, py);
        let layout = OverlayLayout::position(self.screen, &self.current, px, py);
        if layout.side != self.layout.side {
            match (
                GdiResources::new(layout.side, layout.side),
                new_pixmap(layout.side, layout.side),
            ) {
                (Ok(gdi), Ok(pixmap)) => {
                    self.gdi = gdi;
                    self.pixmap = pixmap;
                    self.layout = layout;
                }
                _ => return,
            }
        } else {
            self.layout = layout;
        }
        if let Err(error) = self.redraw() {
            eprintln!("[overlay] position frame: {error:#}");
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        self.shown = true;
    }

    /// One animation frame: advances time, redraws the crosshair, and
    /// stops the timer when the animation has finished.
    fn tick(&mut self) {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|previous| now.duration_since(previous).as_secs_f32() * 1000.0)
            .unwrap_or(0.0);
        self.last_tick = Some(now);

        self.anim.advance(dt, &self.current.animation);
        if self.current.visible {
            if let Err(error) = self.redraw() {
                eprintln!("[overlay] animation frame: {error:#}");
            }
        }
        self.sync_timer();
    }

    /// Starts the shot pulse.
    fn trigger_shot(&mut self) {
        if !self.current.visible || self.positioning {
            return;
        }
        self.anim.trigger_shot();
        self.sync_timer();
    }

    /// Handles a global hotkey by its identifier.
    fn handle_hotkey(&mut self, id: i32) {
        match id {
            HK_TOGGLE => self.toggle_visibility(),
            HK_CYCLE => self.cycle_preset(),
            HK_NUDGE_LEFT => self.nudge(-1.0, 0.0),
            HK_NUDGE_RIGHT => self.nudge(1.0, 0.0),
            HK_NUDGE_UP => self.nudge(0.0, -1.0),
            HK_NUDGE_DOWN => self.nudge(0.0, 1.0),
            _ => {}
        }
    }

    /// Toggles visibility via hotkey and stores the flag in shared
    /// state so the toggle in the settings window stays in sync.
    fn toggle_visibility(&mut self) {
        let visible = {
            let mut shared = lock(&self.shared);
            shared.crosshair.visible = !shared.crosshair.visible;
            shared.rev = shared.rev.wrapping_add(1);
            shared.crosshair.visible
        };
        self.base.visible = visible;
        self.current = self.displayed_crosshair();
        if let Err(error) = self.apply_visibility() {
            eprintln!("[overlay] visibility toggle: {error:#}");
        }
        self.sync_timer();
    }

    /// Switches the active preset to the next one from the library.
    fn cycle_preset(&mut self) {
        let next = {
            let mut shared = lock(&self.shared);
            if shared.presets.is_empty() {
                return;
            }
            let next = match shared.active_preset {
                Some(index) => (index + 1) % shared.presets.len(),
                None => 0,
            };
            let mut crosshair = shared.presets[next];
            crosshair.visible = shared.crosshair.visible;
            shared.active_preset = Some(next);
            shared.crosshair = crosshair;
            shared.rev = shared.rev.wrapping_add(1);
            (next, crosshair)
        };
        self.active_preset = Some(next.0);
        self.base = next.1;
        self.current = self.displayed_crosshair();
        if let Err(error) = self.apply_visibility() {
            eprintln!("[overlay] preset switch: {error:#}");
        }
        self.sync_timer();
    }

    /// Nudges the crosshair with the arrow keys. In Borderless Windowed mode
    /// nudging is not applied: the crosshair always stays at the screen center.
    fn nudge(&mut self, dir_x: f32, dir_y: f32) {
        if self.borderless_windowed {
            return;
        }
        let step = if self.hotkeys.nudge_step.is_finite() {
            self.hotkeys.nudge_step.clamp(0.1, 100.0)
        } else {
            1.0
        };
        let updated = {
            let mut shared = lock(&self.shared);
            shared.crosshair.offset.0 += dir_x * step;
            shared.crosshair.offset.1 += dir_y * step;
            shared.active_preset = None;
            shared.rev = shared.rev.wrapping_add(1);
            shared.crosshair
        };
        self.base = updated;
        self.active_preset = None;
        self.current = self.displayed_crosshair();
        if let Err(error) = self.apply_visibility() {
            eprintln!("[overlay] crosshair nudge: {error:#}");
        }
    }

    /// Draws the crosshair into the pixmap and copies pixels into the DIB buffer (RGBA -> BGRA).
    fn redraw(&mut self) -> Result<()> {
        self.pixmap.data_mut().fill(0);
        let mut crosshair = effective_crosshair(&self.current, self.borderless_windowed);
        if self.positioning {
            // Position mode: the window itself sits around the placement point,
            // so the stored offset is not applied inside it.
            crosshair.offset = (0.0, 0.0);
        }
        let pose = if !self.positioning && crosshair.supports_animation() {
            self.anim.pose(&crosshair.animation)
        } else {
            AnimPose::REST
        };
        crosshair.posed(pose).draw_at(
            &mut self.pixmap,
            self.layout.draw_cx,
            self.layout.draw_cy,
            self.layout.scale,
        );

        let source = self.pixmap.data();
        // SAFETY: the DIB buffer is exactly side * side * 4 bytes and stays alive
        // as long as GdiResources does; the pixmap has the same size.
        let destination = unsafe { std::slice::from_raw_parts_mut(self.gdi.bits, source.len()) };

        // tiny-skia outputs premultiplied RGBA, while a layered window expects
        // premultiplied BGRA — swap the red and blue channels.
        for (dst, src) in destination.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }

        self.update_layered()
    }

    /// Sends the DIB section to the window manager with per-pixel alpha.
    fn update_layered(&self) -> Result<()> {
        unsafe {
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                bail!("GetDC(None): {}", std::io::Error::last_os_error());
            }

            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let side = self.layout.side;
            let size = SIZE { cx: side, cy: side };
            let source_point = POINT { x: 0, y: 0 };
            // The window sits exactly at the monitor center (or at its coordinates).
            let destination_point = POINT {
                x: self.layout.left,
                y: self.layout.top,
            };

            let result = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                Some(&destination_point),
                Some(&size),
                self.gdi.mem_dc,
                Some(&source_point),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );

            let _ = ReleaseDC(None, screen_dc);
            result.map_err(|error| anyhow!("UpdateLayeredWindow: {error}"))
        }
    }
}

impl Drop for OverlayState {
    fn drop(&mut self) {
        unsafe {
            if self.timer_on {
                let _ = KillTimer(self.hwnd, TIMER_ANIM);
            }
            if self.position_timer_on {
                let _ = KillTimer(self.hwnd, TIMER_POSITION);
            }
            if !self.hook.is_invalid() {
                if let Err(error) = UnhookWindowsHookEx(self.hook) {
                    eprintln!("[overlay] UnhookWindowsHookEx: {error}");
                }
            }
        }
        SHOT_HWND.store(0, Ordering::Relaxed);
    }
}

/// Window procedure: handles hotkeys, shots, animation frames,
/// refresh signal, resolution changes, and shutdown.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state.is_null() {
                (*state).handle_hotkey(wparam.0 as i32);
            }
            LRESULT(0)
        }
        msg if msg == WM_SHOT => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state.is_null() {
                (*state).trigger_shot();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state.is_null() {
                (*state).tick();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_POSITION => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state.is_null() {
                (*state).position_tick();
            }
            LRESULT(0)
        }
        msg if msg == WM_REFRESH => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state.is_null() {
                if let Err(error) = (*state).refresh() {
                    eprintln!("[overlay] update: {error:#}");
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // The click-through overlay can cover the settings window (large
            // crosshair or bloom). Windows delivers wheel input to the window
            // under the cursor, so forward it to the OverHUD settings window;
            // scrolling in Designer keeps working everywhere on the window.
            let class = wide("Window Class");
            let title = wide("OverHUD");
            if let Ok(main) = FindWindowW(PCWSTR(class.as_ptr()), PCWSTR(title.as_ptr())) {
                if !main.0.is_null() {
                    let _ = PostMessageW(main, WM_MOUSEWHEEL, wparam, lparam);
                }
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            // The game or user changed the screen resolution (including to
            // a custom one), or the monitor changed scale. Recalculate the layout
            // so the crosshair is exactly centered again.
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state.is_null() {
                if let Err(error) = (*state).refresh() {
                    eprintln!("[overlay] display change: {error:#}");
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Everything that must live while the message loop runs.
struct OverlaySetup {
    // Field order = destruction order: the window closes before
    // GDI resources, and userdata is cleared in WindowHandle's Drop.
    _window: WindowHandle,
    _class: ClassRegistration,
    state: Box<OverlayState>,
}

/// Public overlay thread handle. On drop sends WM_QUIT
/// and waits for the thread to finish.
pub struct OverlayHandle {
    thread: Option<JoinHandle<()>>,
    thread_id: u32,
}

impl Drop for OverlayHandle {
    fn drop(&mut self) {
        unsafe {
            if let Err(error) = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) {
                eprintln!("[overlay] PostThreadMessageW(WM_QUIT): {error}");
            }
        }

        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                eprintln!("[overlay] thread panicked");
            }
        }
    }
}

/// Starts the overlay thread and waits until it initializes.
pub fn spawn(
    shared: Arc<Mutex<OverlaySettings>>,
    receiver: Receiver<OverlaySettings>,
) -> Result<OverlayHandle> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<std::result::Result<u32, String>>();

    let thread = std::thread::Builder::new()
        .name("crosshair-overlay".into())
        .spawn(move || {
            if let Err(error) = run_overlay(shared, receiver, &ready_tx) {
                eprintln!("[overlay] thread exited with an error: {error:#}");
            }
        })
        .context("could not spawn the overlay thread")?;

    let thread_id = match ready_rx.recv() {
        Ok(Ok(thread_id)) => thread_id,
        Ok(Err(message)) => {
            let _ = thread.join();
            bail!("{message}");
        }
        Err(_) => {
            let _ = thread.join();
            bail!("the overlay thread exited before initialization");
        }
    };

    Ok(OverlayHandle {
        thread: Some(thread),
        thread_id,
    })
}

/// Overlay thread body.
fn run_overlay(
    shared: Arc<Mutex<OverlaySettings>>,
    receiver: Receiver<OverlaySettings>,
    ready: &StdSender<std::result::Result<u32, String>>,
) -> Result<()> {
    let mut setup = match setup_overlay(shared, receiver, ready) {
        Ok(setup) => setup,
        Err(error) => {
            let _ = ready.send(Err(format!("{error:#}")));
            return Err(error);
        }
    };

    // Standard thread message loop.
    let mut message = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
        match result.0 {
            0 => break, // WM_QUIT
            -1 => {
                eprintln!("[overlay] GetMessageW: {}", std::io::Error::last_os_error());
                break;
            }
            _ => {
                // Messages posted via PostThreadMessageW (hotkeys
                // and refresh signal) have hwnd = NULL and do not
                // reach window_proc — handle them right here.
                if message.message == WM_HOTKEY {
                    setup.state.handle_hotkey(message.wParam.0 as i32);
                } else if message.message == WM_REFRESH {
                    if let Err(error) = setup.state.refresh() {
                        eprintln!("[overlay] update: {error:#}");
                    }
                } else {
                    unsafe {
                        let _ = TranslateMessage(&message);
                        let _ = DispatchMessageW(&message);
                    }
                }
            }
        }
    }

    Ok(())
}

/// Creates the window, GDI resources, hotkey, and channel pump thread.
fn setup_overlay(
    shared: Arc<Mutex<OverlaySettings>>,
    receiver: Receiver<OverlaySettings>,
    ready: &StdSender<std::result::Result<u32, String>>,
) -> Result<OverlaySetup> {
    unsafe {
        let module = GetModuleHandleW(None).context("GetModuleHandleW")?;
        let instance = HINSTANCE(module.0);

        let class_name = wide(CLASS_NAME);
        let title = wide(WINDOW_TITLE);

        let class = ClassRegistration::register(instance, CLASS_NAME)?;

        // Size and position of the primary monitor. If WinAPI did not return data,
        // fall back to the old method via GetSystemMetrics.
        let screen = primary_or_fallback()
            .ok_or_else(|| anyhow!("could not determine the screen size"))?;

        let settings = lock(&shared).clone();
        let layout = OverlayLayout::compute(screen, &settings.crosshair, settings.borderless_windowed);

        let window = WindowHandle::create(
            instance,
            &class_name,
            &title,
            layout.left,
            layout.top,
            layout.side,
            layout.side,
        )?;

        let mut state = Box::new(OverlayState::new(window.0, shared.clone(), screen, instance)?);

        // Store a pointer to the state in the window userdata — window_proc reads it.
        SetWindowLongPtrW(
            window.0,
            GWLP_USERDATA,
            (&mut *state) as *mut OverlayState as isize,
        );

        // Initial draw before the message loop starts.
        state.refresh()?;

        let thread_id = GetCurrentThreadId();
        spawn_pump(shared, receiver, thread_id)?;

        // Notify the main thread that the overlay is ready.
        let _ = ready.send(Ok(thread_id));

        Ok(OverlaySetup {
            _window: window,
            _class: class,
            state,
        })
    }
}

/// Thread that moves settings from the channel into shared state
/// and wakes the message loop with WM_REFRESH.
fn spawn_pump(
    shared: Arc<Mutex<OverlaySettings>>,
    receiver: Receiver<OverlaySettings>,
    overlay_thread_id: u32,
) -> Result<()> {
    std::thread::Builder::new()
        .name("crosshair-pump".into())
        .spawn(move || {
            while let Ok(next) = receiver.recv() {
                *lock(&shared) = next;
                let posted = unsafe {
                    PostThreadMessageW(overlay_thread_id, WM_REFRESH, WPARAM(0), LPARAM(0))
                };
                if let Err(error) = posted {
                    eprintln!("[overlay] PostThreadMessageW(WM_REFRESH): {error}");
                    break;
                }
            }
        })
        .context("could not spawn the channel pump thread")?;
    Ok(())
}

/// Creates a pixmap of the given size.
fn new_pixmap(width: i32, height: i32) -> Result<Pixmap> {
    Pixmap::new(width.max(1) as u32, height.max(1) as u32)
        .ok_or_else(|| anyhow!("Pixmap::new({width}x{height}) returned None"))
}

/// Converts a Rust string into a null-terminated UTF-16 string.
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::{effective_crosshair, OverlayLayout, ScreenRect, MIN_OVERLAY_SIDE};
    use crate::crosshair::Crosshair;

    fn screen(width: i32, height: i32) -> ScreenRect {
        ScreenRect {
            left: 0,
            top: 0,
            width,
            height,
        }
    }

    #[test]
    fn position_mode_layout_follows_the_point_and_stays_on_screen() {
        let screen = screen(1600, 900);
        let crosshair = Crosshair::default();
        let center = OverlayLayout::position(screen, &crosshair, 0.0, 0.0);
        let extent = crosshair.extent_units_with_animation() * center.scale + 10.0;
        assert!(center.side >= (extent.ceil() as i32) * 2);
        assert_eq!(center.side % 2, 0);
        assert!((center.draw_cx - center.side as f32 / 2.0).abs() <= 1.0);
        assert!((center.draw_cy - center.side as f32 / 2.0).abs() <= 1.0);

        // Far from the centre the window moves with the point instead of growing.
        let corner = OverlayLayout::position(screen, &crosshair, 700.0, -400.0);
        assert_eq!(corner.side, center.side);
        let cx = corner.left as f32 + corner.draw_cx;
        let cy = corner.top as f32 + corner.draw_cy;
        assert!((cx - 1500.0).abs() <= 1.0, "cx {cx}");
        assert!((cy - 50.0).abs() <= 1.0, "cy {cy}");

        // Requests outside the monitor are clamped to the screen bounds.
        let clamped = OverlayLayout::position(screen, &crosshair, 5000.0, -5000.0);
        let cx = clamped.left as f32 + clamped.draw_cx;
        let cy = clamped.top as f32 + clamped.draw_cy;
        // Half extent minus a one-pixel margin: 800 + 799 and 450 - 449.
        assert!((1598.0..=1599.5).contains(&cx), "cx {cx}");
        assert!((0.5..=1.5).contains(&cy), "cy {cy}");
        assert_eq!(screen.clamp_position(f32::NAN, f32::INFINITY), (0.0, 0.0));
    }

    #[test]
    fn borderless_mode_centers_crosshair() {
        let shifted = Crosshair {
            offset: (12.0, -8.0),
            ..Crosshair::default()
        };

        // In normal mode the offset is preserved.
        let normal = effective_crosshair(&shifted, false);
        assert_eq!(normal.offset, (12.0, -8.0));

        // In Borderless Windowed the crosshair is forced to the screen center.
        let centered = effective_crosshair(&shifted, true);
        assert_eq!(centered.offset, (0.0, 0.0));
        // Other settings are unchanged; the original offset is not lost.
        assert_eq!(centered.rotation, shifted.rotation);
        assert_eq!(shifted.offset, (12.0, -8.0));
    }

    #[test]
    fn layout_center_matches_monitor_center_on_any_resolution() {
        let crosshair = Crosshair::default();
        let resolutions = [
            (1920, 1080),
            (1366, 768),
            (1280, 720),
            (2560, 1440),
            (3840, 2160),
            (1365, 769),
            (1600, 900),
            (3440, 1440),
            (1024, 768),
            (800, 600),
            (5120, 2880),
        ];
        for (w, h) in resolutions {
            let s = screen(w, h);
            let layout = OverlayLayout::compute(s, &crosshair, true);
            assert!(layout.side >= MIN_OVERLAY_SIDE);
            assert_eq!(layout.side % 2, 0, "{w}x{h}: side must be even");
            // Global coordinate of the crosshair center = monitor center.
            let global_cx = layout.left as f32 + layout.draw_cx;
            let global_cy = layout.top as f32 + layout.draw_cy;
            assert!(
                (global_cx - w as f32 / 2.0).abs() < 1e-3,
                "{w}x{h}: center X = {global_cx}"
            );
            assert!(
                (global_cy - h as f32 / 2.0).abs() < 1e-3,
                "{w}x{h}: center Y = {global_cy}"
            );
            // Crosshair center lies inside the window.
            assert!(layout.draw_cx >= 0.0 && layout.draw_cx <= layout.side as f32);
            assert!(layout.draw_cy >= 0.0 && layout.draw_cy <= layout.side as f32);
        }
    }

    #[test]
    fn layout_handles_non_zero_monitor_origin_and_offsets() {
        let s = ScreenRect {
            left: -2560,
            top: 120,
            width: 2560,
            height: 1440,
        };
        let mut crosshair = Crosshair::default();
        crosshair.offset = (40.0, -25.0);
        let layout = OverlayLayout::compute(s, &crosshair, false);
        let global_cx = layout.left as f32 + layout.draw_cx;
        let global_cy = layout.top as f32 + layout.draw_cy;
        assert!((global_cx - (s.left as f32 + 1280.0)).abs() < 1e-3);
        assert!((global_cy - (s.top as f32 + 720.0)).abs() < 1e-3);

        // In borderless mode the offset must not affect window size or position.
        let bordered = OverlayLayout::compute(s, &crosshair, true);
        let centered = OverlayLayout::compute(s, &Crosshair::default(), true);
        assert_eq!(bordered, centered);
    }

    #[test]
    fn layout_scales_with_resolution() {
        let crosshair = Crosshair::default();
        let hd = OverlayLayout::compute(screen(1920, 1080), &crosshair, true);
        let qhd = OverlayLayout::compute(screen(2560, 1440), &crosshair, true);
        let uhd = OverlayLayout::compute(screen(3840, 2160), &crosshair, true);
        assert!((hd.scale - 1.0).abs() < 1e-6);
        assert!((qhd.scale - 1440.0 / 1080.0).abs() < 1e-6);
        assert!((uhd.scale - 2.0).abs() < 1e-6);
        // The window adapts to the crosshair size in pixels; the minimum
        // side is 64 px, so at 1080p and 1440p it may be the same,
        // while at 4K it becomes larger.
        assert!(qhd.side >= hd.side);
        assert!(uhd.side > hd.side);
    }

    #[test]
    fn layout_side_is_capped() {
        let mut crosshair = Crosshair::default();
        crosshair.offset = (1000.0, 1000.0);
        let layout = OverlayLayout::compute(screen(1920, 1080), &crosshair, false);
        assert!(layout.side <= crate::crosshair::MAX_OVERLAY_SIDE);
    }
}
