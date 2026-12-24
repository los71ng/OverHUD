//! ÐŸÐ¾Ñ‚Ð¾Ðº Ð¾Ð²ÐµÑ€Ð»ÐµÑ: Ð¿Ñ€Ð¾Ð·Ñ€Ð°Ñ‡Ð½Ð¾Ðµ click-through Ð¾ÐºÐ½Ð¾ Ð¿Ð¾Ð²ÐµÑ€Ñ… Ð²ÑÐµÑ… Ð¾ÐºÐ¾Ð½,
//! ÐºÐ¾Ñ‚Ð¾Ñ€Ð¾Ðµ Ñ€Ð¸ÑÑƒÐµÑ‚ Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ñ‡ÐµÑ€ÐµÐ· GDI layered window + tiny-skia.
//!
//! # ÐŸÐ¾Ñ‡ÐµÐ¼Ñƒ Ð¾ÐºÐ½Ð¾ Ð¼Ð°Ð»ÐµÐ½ÑŒÐºÐ¾Ðµ, Ð° Ð½Ðµ Ð²Ð¾ Ð²ÐµÑÑŒ ÑÐºÑ€Ð°Ð½
//!
//! ÐžÐ²ÐµÑ€Ð»ÐµÐ¹ ÑÐ¾Ð·Ð´Ð°Ñ‘Ñ‚ ÐºÐ¾Ð¼Ð¿Ð°ÐºÑ‚Ð½Ð¾Ðµ ÐºÐ²Ð°Ð´Ñ€Ð°Ñ‚Ð½Ð¾Ðµ Ð¾ÐºÐ½Ð¾ (ÑÑ‚ÐµÐ¿ÐµÐ½ÑŒ Ð´Ð²Ð¾Ð¹ÐºÐ¸ Ð½Ðµ Ð½ÑƒÐ¶Ð½Ð° â€”
//! Ð¿Ñ€Ð¾ÑÑ‚Ð¾ Ñ‡Ñ‘Ñ‚Ð½Ð°Ñ ÑÑ‚Ð¾Ñ€Ð¾Ð½Ð°), Ñ†ÐµÐ½Ñ‚Ñ€ ÐºÐ¾Ñ‚Ð¾Ñ€Ð¾Ð³Ð¾ ÑÐ¾Ð²Ð¿Ð°Ð´Ð°ÐµÑ‚ Ñ Ñ†ÐµÐ½Ñ‚Ñ€Ð¾Ð¼ Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð³Ð¾
//! Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð°. Ð’Ð½ÑƒÑ‚Ñ€Ð¸ Ð¾ÐºÐ½Ð° Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ñ€Ð¸ÑÑƒÐµÑ‚ÑÑ Ð² Ñ‚Ð¾Ñ‡ÐºÐµ, ÑÐ¾Ð¾Ñ‚Ð²ÐµÑ‚ÑÑ‚Ð²ÑƒÑŽÑ‰ÐµÐ¹ Ñ‚Ð¾Ñ‡Ð½Ð¾Ð¼Ñƒ
//! Ñ†ÐµÐ½Ñ‚Ñ€Ñƒ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° (Ð²ÐºÐ»ÑŽÑ‡Ð°Ñ Ð´Ñ€Ð¾Ð±Ð½Ñ‹Ðµ ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ñ‹ Ð½Ð° Ð½ÐµÑ‡Ñ‘Ñ‚Ð½Ñ‹Ñ… Ñ€Ð°Ð·Ñ€ÐµÑˆÐµÐ½Ð¸ÑÑ…).
//! Ð­Ñ‚Ð¾ Ð´Ð°Ñ‘Ñ‚:
//!
//! * Ñ‚Ð¾Ñ‡Ð½Ð¾Ðµ Ñ†ÐµÐ½Ñ‚Ñ€Ð¸Ñ€Ð¾Ð²Ð°Ð½Ð¸Ðµ Ð½Ð° Ð»ÑŽÐ±Ð¾Ð¼ Ñ€Ð°Ð·Ñ€ÐµÑˆÐµÐ½Ð¸Ð¸ Ð¸ Ð² ÐºÐ°ÑÑ‚Ð¾Ð¼Ð½Ñ‹Ñ… Ñ€ÐµÐ¶Ð¸Ð¼Ð°Ñ…;
//! * Ð¾Ñ‚ÑÑƒÑ‚ÑÑ‚Ð²Ð¸Ðµ Ð·Ð°Ð²Ð¸ÑÐ¸Ð¼Ð¾ÑÑ‚Ð¸ Ð¾Ñ‚ Ñ€Ð°Ð·Ð¼ÐµÑ€Ð° Ñ€Ð°Ð±Ð¾Ñ‡ÐµÐ³Ð¾ ÑÑ‚Ð¾Ð»Ð° Ð¸ DWM-Ð¼Ð°ÑÑˆÑ‚Ð°Ð±Ð¸Ñ€Ð¾Ð²Ð°Ð½Ð¸Ñ;
//! * Ð²Ñ‹ÑÐ¾ÐºÑƒÑŽ ÑÐºÐ¾Ñ€Ð¾ÑÑ‚ÑŒ: Ð½Ð° ÐºÐ°Ð¶Ð´Ð¾Ðµ Ð¸Ð·Ð¼ÐµÐ½ÐµÐ½Ð¸Ðµ Ð¿ÐµÑ€ÐµÑ€Ð¸ÑÐ¾Ð²Ñ‹Ð²Ð°ÐµÑ‚ÑÑ Ð»Ð¸ÑˆÑŒ Ð½ÐµÐ±Ð¾Ð»ÑŒÑˆÐ¾Ð¹
//!   Ð±ÑƒÑ„ÐµÑ€, Ð° Ð½Ðµ Ð²ÐµÑÑŒ ÑÐºÑ€Ð°Ð½ 4K;
//! * Ð¾Ð´Ð¸Ð½Ð°ÐºÐ¾Ð²ÑƒÑŽ Ñ€Ð°Ð±Ð¾Ñ‚Ñƒ Ð½Ð° Ð»ÑŽÐ±Ð¾Ð¹ Ð²Ð¸Ð´ÐµÐ¾ÐºÐ°Ñ€Ñ‚Ðµ â€” Ð²Ñ‹Ð·Ð¾Ð²Ñ‹ Ð¸Ð´ÑƒÑ‚ Ñ‡ÐµÑ€ÐµÐ· GDI (CPU),
//!   Ð±ÐµÐ· OpenGL/Vulkan/DirectX.
//!
//! Ð¡Ñ…ÐµÐ¼Ð° Ñ€Ð°Ð±Ð¾Ñ‚Ñ‹:
//! * Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð¹ Ð¿Ð¾Ñ‚Ð¾Ðº (egui) Ð¼ÐµÐ½ÑÐµÑ‚ `Crosshair` Ð¸ Ð¾Ñ‚Ð¿Ñ€Ð°Ð²Ð»ÑÐµÑ‚ ÐºÐ¾Ð¿Ð¸ÑŽ Ð² ÐºÐ°Ð½Ð°Ð»;
//! * Ð¿Ð¾Ñ‚Ð¾Ðº-Â«Ð½Ð°ÑÐ¾ÑÂ» Ð¿Ñ€Ð¸Ð½Ð¸Ð¼Ð°ÐµÑ‚ Ð·Ð½Ð°Ñ‡ÐµÐ½Ð¸Ñ Ð¸Ð· ÐºÐ°Ð½Ð°Ð»Ð° Ð¸ Ð±ÑƒÐ´Ð¸Ñ‚ Ð¿Ð¾Ñ‚Ð¾Ðº Ð¾Ð²ÐµÑ€Ð»ÐµÑ
//!   ÑÐ¾Ð¾Ð±Ñ‰ÐµÐ½Ð¸ÐµÐ¼ `WM_APP + 1`;
//! * Ð¿Ð¾Ñ‚Ð¾Ðº Ð¾Ð²ÐµÑ€Ð»ÐµÑ Ð¶Ð¸Ð²Ñ‘Ñ‚ Ð² ÑÑ‚Ð°Ð½Ð´Ð°Ñ€Ñ‚Ð½Ð¾Ð¼ WinAPI message loop, Ð¿Ð¾ ÑÐ¸Ð³Ð½Ð°Ð»Ñƒ
//!   Ð¿ÐµÑ€ÐµÑÑ‡Ð¸Ñ‚Ñ‹Ð²Ð°ÐµÑ‚ Ñ€Ð°ÑÐºÐ»Ð°Ð´ÐºÑƒ, Ð¿ÐµÑ€ÐµÑ€Ð¸ÑÐ¾Ð²Ñ‹Ð²Ð°ÐµÑ‚ DIB-ÑÐµÐºÑ†Ð¸ÑŽ Ð¸ Ð²Ñ‹Ð·Ñ‹Ð²Ð°ÐµÑ‚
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
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
    PostThreadMessageW, RegisterClassW, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, UnregisterClassW,
    UpdateLayeredWindow, GWLP_USERDATA, HHOOK, HICON, HWND_TOPMOST, IDC_ARROW, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, ULW_ALPHA, WH_MOUSE_LL, WM_APP,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_LBUTTONDOWN, WM_QUIT,
    WM_RBUTTONDOWN, WM_TIMER, WNDCLASSW, WNDCLASS_STYLES, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const CLASS_NAME: &str = "OverHUDWindowClass";
const WINDOW_TITLE: &str = "OverHUD";
/// Ð¡Ð¸Ð³Ð½Ð°Ð» Â«Ð½Ð°ÑÑ‚Ñ€Ð¾Ð¹ÐºÐ¸ Ð¸Ð·Ð¼ÐµÐ½Ð¸Ð»Ð¸ÑÑŒ, Ð¿ÐµÑ€ÐµÑ€Ð¸ÑÑƒÐ¹ÑÑÂ».
const WM_REFRESH: u32 = WM_APP + 1;
/// Ð¡Ð¸Ð³Ð½Ð°Ð» Ð¾Ñ‚ Ð½Ð¸Ð·ÐºÐ¾ÑƒÑ€Ð¾Ð²Ð½ÐµÐ²Ð¾Ð³Ð¾ Ñ…ÑƒÐºÐ° Ð¼Ñ‹ÑˆÐ¸: Ð±Ñ‹Ð» Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ» (Ð›ÐšÐœ/ÐŸÐšÐœ).
const WM_SHOT: u32 = WM_APP + 2;
/// ÐœÐ¸Ð½Ð¸Ð¼Ð°Ð»ÑŒÐ½Ð°Ñ ÑÑ‚Ð¾Ñ€Ð¾Ð½Ð° Ð¾ÐºÐ½Ð° Ð¾Ð²ÐµÑ€Ð»ÐµÑ (Ñ‡Ñ‘Ñ‚Ð½Ð°Ñ).
const MIN_OVERLAY_SIDE: i32 = 64;

// Ð˜Ð´ÐµÐ½Ñ‚Ð¸Ñ„Ð¸ÐºÐ°Ñ‚Ð¾Ñ€Ñ‹ Ð³Ð»Ð¾Ð±Ð°Ð»ÑŒÐ½Ñ‹Ñ… Ð³Ð¾Ñ€ÑÑ‡Ð¸Ñ… ÐºÐ»Ð°Ð²Ð¸Ñˆ.
const HK_TOGGLE: i32 = 1;
const HK_CYCLE: i32 = 2;
const HK_AIM: i32 = 3;
const HK_NUDGE_LEFT: i32 = 4;
const HK_NUDGE_UP: i32 = 5;
const HK_NUDGE_RIGHT: i32 = 6;
const HK_NUDGE_DOWN: i32 = 7;

/// Ð¢Ð°Ð¹Ð¼ÐµÑ€ Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸ (â‰ˆ60 ÐºÐ°Ð´Ñ€Ð¾Ð² Ð² ÑÐµÐºÑƒÐ½Ð´Ñƒ, Ð¿Ð¾ÐºÐ° Ð¸Ð´Ñ‘Ñ‚ Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑ Ð¸Ð»Ð¸ ADS).
const TIMER_ANIM: usize = 1;
const TIMER_ANIM_MS: u32 = 16;

/// Ð¡Ð¾ÑÑ‚Ð¾ÑÐ½Ð¸Ðµ, ÐºÐ¾Ñ‚Ð¾Ñ€Ñ‹Ð¼ Ð¾ÐºÐ½Ð¾ Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº Ð´ÐµÐ»Ð¸Ñ‚ÑÑ Ñ Ð¿Ð¾Ñ‚Ð¾ÐºÐ¾Ð¼ Ð¾Ð²ÐµÑ€Ð»ÐµÑ.
#[derive(Clone, Debug, Default)]
pub struct OverlaySettings {
    /// Ð¢ÐµÐºÑƒÑ‰Ð¸Ð¹ Ð¿Ñ€Ð¸Ñ†ÐµÐ» (ÑÐ»Ð¾Ð¸, Ð²Ð¸Ð´Ð¸Ð¼Ð¾ÑÑ‚ÑŒ, ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ Ð¸ Ñ‚. Ð´.).
    pub crosshair: Crosshair,
    /// Ð ÐµÐ¶Ð¸Ð¼ Ð¸Ð³Ñ€Ñ‹ Borderless Windowed. ÐšÐ¾Ð³Ð´Ð° Ð¾Ð½ Ð²ÐºÐ»ÑŽÑ‡Ñ‘Ð½, Ð¾Ð²ÐµÑ€Ð»ÐµÐ¹
    /// Ð°Ð²Ñ‚Ð¾Ð¼Ð°Ñ‚Ð¸Ñ‡ÐµÑÐºÐ¸ Ñ†ÐµÐ½Ñ‚Ñ€Ð¸Ñ€ÑƒÐµÑ‚ÑÑ Ð½Ð° ÑÐºÑ€Ð°Ð½Ðµ, Ð° ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð° Ð¸Ð³Ð½Ð¾Ñ€Ð¸Ñ€ÑƒÐµÑ‚ÑÑ.
    pub borderless_windowed: bool,
    /// Ð ÐµÐ¶Ð¸Ð¼ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð¸Ð²Ð°Ð½Ð¸Ñ (ADS): Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ñ ÑÐ¶Ð°Ñ‚Ð¸Ñ Ð¸, Ð²Ð¾Ð·Ð¼Ð¾Ð¶Ð½Ð¾, Ð´Ñ€ÑƒÐ³Ð¾Ð¹ Ð¿Ñ€ÐµÑÐµÑ‚.
    pub aiming: bool,
    /// Ð“Ð¾Ñ€ÑÑ‡Ð¸Ðµ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸.
    pub hotkeys: HotkeyCfg,
    /// ÐŸÑ€ÐµÑÐµÑ‚Ñ‹ Ð±Ð¸Ð±Ð»Ð¸Ð¾Ñ‚ÐµÐºÐ¸ Ð´Ð»Ñ Ð¿ÐµÑ€ÐµÐºÐ»ÑŽÑ‡ÐµÐ½Ð¸Ñ Ð³Ð¾Ñ€ÑÑ‡ÐµÐ¹ ÐºÐ»Ð°Ð²Ð¸ÑˆÐµÐ¹.
    pub presets: Vec<Crosshair>,
    /// Ð˜Ð½Ð´ÐµÐºÑ Ð°ÐºÑ‚Ð¸Ð²Ð½Ð¾Ð³Ð¾ Ð¿Ñ€ÐµÑÐµÑ‚Ð° (ÐµÑÐ»Ð¸ Ð²Ñ‹Ð±Ñ€Ð°Ð½ Ð¸Ð· Ð±Ð¸Ð±Ð»Ð¸Ð¾Ñ‚ÐµÐºÐ¸).
    pub active_preset: Option<usize>,
    /// ÐŸÑ€Ð¸Ñ†ÐµÐ», ÐºÐ¾Ñ‚Ð¾Ñ€Ñ‹Ð¹ Ð¿Ð¾ÐºÐ°Ð·Ñ‹Ð²Ð°ÐµÑ‚ÑÑ Ð² Ñ€ÐµÐ¶Ð¸Ð¼Ðµ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð¸Ð²Ð°Ð½Ð¸Ñ (ÐµÑÐ»Ð¸ Ð·Ð°Ð´Ð°Ð½).
    pub aim_crosshair: Option<Crosshair>,
    /// ÐÐ¾Ð¼ÐµÑ€ Ñ€ÐµÐ²Ð¸Ð·Ð¸Ð¸: ÑƒÐ²ÐµÐ»Ð¸Ñ‡Ð¸Ð²Ð°ÐµÑ‚ÑÑ Ð¿Ñ€Ð¸ ÐºÐ°Ð¶Ð´Ð¾Ð¼ Ð¸Ð·Ð¼ÐµÐ½ÐµÐ½Ð¸Ð¸, Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð¾ÐºÐ½Ð¾
    /// Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº Ð·Ð°Ð¼ÐµÑ‡Ð°Ð»Ð¾ Ð¿Ñ€Ð°Ð²ÐºÐ¸, ÑÐ´ÐµÐ»Ð°Ð½Ð½Ñ‹Ðµ Ð¾Ð²ÐµÑ€Ð»ÐµÐµÐ¼ (Ñ†Ð¸ÐºÐ» Ð¿Ñ€ÐµÑÐµÑ‚Ð¾Ð², ÑÐ´Ð²Ð¸Ð³).
    pub rev: u64,
}

/// ÐŸÐ¾ÑÐ»ÐµÐ´Ð½ÑÑ Ð¾ÑˆÐ¸Ð±ÐºÐ° Ñ€ÐµÐ³Ð¸ÑÑ‚Ñ€Ð°Ñ†Ð¸Ð¸ Ð³Ð¾Ñ€ÑÑ‡ÐµÐ¹ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸ (Ð¸Ð¼Ñ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸), Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð¾ÐºÐ½Ð¾
/// Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº Ð¼Ð¾Ð³Ð»Ð¾ Ð¿Ð¾ÐºÐ°Ð·Ð°Ñ‚ÑŒ ÑƒÐ²ÐµÐ´Ð¾Ð¼Ð»ÐµÐ½Ð¸Ðµ. `None` â€” Ð²ÑÐµ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸ Ð·Ð°Ð½ÑÑ‚Ñ‹ ÑƒÑÐ¿ÐµÑˆÐ½Ð¾.
static HOTKEY_FAILURE: Mutex<Option<String>> = Mutex::new(None);
static SHOT_HWND: AtomicIsize = AtomicIsize::new(0);

/// Ð’Ð¾Ð·Ð²Ñ€Ð°Ñ‰Ð°ÐµÑ‚ Ð¸Ð¼Ñ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸, ÐºÐ¾Ñ‚Ð¾Ñ€ÑƒÑŽ Ð½Ðµ ÑƒÐ´Ð°Ð»Ð¾ÑÑŒ Ð·Ð°Ñ€ÐµÐ³Ð¸ÑÑ‚Ñ€Ð¸Ñ€Ð¾Ð²Ð°Ñ‚ÑŒ Ð¿Ð¾ÑÐ»ÐµÐ´Ð½ÐµÐ¹.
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

/// ÐšÑ€Ð°Ñ‚ÐºÐ°Ñ Ð¸Ð½Ñ„Ð¾Ñ€Ð¼Ð°Ñ†Ð¸Ñ Ð¾Ð± Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð¼ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ðµ Ð´Ð»Ñ Ð¾ÐºÐ½Ð° Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenInfo {
    pub width: i32,
    pub height: i32,
    /// Ð¡ÐºÐ¾Ð»ÑŒÐºÐ¾ Ñ„Ð¸Ð·Ð¸Ñ‡ÐµÑÐºÐ¸Ñ… Ð¿Ð¸ÐºÑÐµÐ»ÐµÐ¹ Ð¿Ñ€Ð¸Ñ…Ð¾Ð´Ð¸Ñ‚ÑÑ Ð½Ð° Ð¾Ð´Ð½Ñƒ ÑƒÑÐ»Ð¾Ð²Ð½ÑƒÑŽ ÐµÐ´Ð¸Ð½Ð¸Ñ†Ñƒ.
    pub unit_scale: f32,
}

/// Ð’Ð¾Ð·Ð²Ñ€Ð°Ñ‰Ð°ÐµÑ‚ Ñ€Ð°Ð·Ð¼ÐµÑ€ Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð³Ð¾ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° Ð¸ Ð¼Ð°ÑÑˆÑ‚Ð°Ð± ÑƒÑÐ»Ð¾Ð²Ð½Ñ‹Ñ… ÐµÐ´Ð¸Ð½Ð¸Ñ†.
pub fn primary_screen_info() -> Option<ScreenInfo> {
    let screen = primary_or_fallback()?;
    Some(ScreenInfo {
        width: screen.width,
        height: screen.height,
        unit_scale: Crosshair::unit_scale_for_height(screen.height),
    })
}

/// Ð Ð°Ð±Ð¾Ñ‡Ð°Ñ Ð¾Ð±Ð»Ð°ÑÑ‚ÑŒ Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð³Ð¾ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° (Ð±ÐµÐ· Ð¿Ð°Ð½ÐµÐ»Ð¸ Ð·Ð°Ð´Ð°Ñ‡) Ð² Ñ„Ð¸Ð·Ð¸Ñ‡ÐµÑÐºÐ¸Ñ…
/// Ð¿Ð¸ÐºÑÐµÐ»ÑÑ…: `(left, top, width, height)`.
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

/// Ð‘Ð»Ð¾ÐºÐ¸Ñ€Ð¾Ð²ÐºÐ° Ð¾Ð±Ñ‰ÐµÐ³Ð¾ ÑÐ¾ÑÑ‚Ð¾ÑÐ½Ð¸Ñ Ñ Ð²Ð¾ÑÑÑ‚Ð°Ð½Ð¾Ð²Ð»ÐµÐ½Ð¸ÐµÐ¼ Ð¿Ð¾ÑÐ»Ðµ Ð¾Ñ‚Ñ€Ð°Ð²Ð»ÐµÐ½Ð¸Ñ Ð¼ÑŒÑŽÑ‚ÐµÐºÑÐ°.
///
/// ÐŸÐ°Ð½Ð¸ÐºÐ° Ð² Ð¾Ð´Ð½Ð¾Ð¼ Ð¿Ð¾Ñ‚Ð¾ÐºÐµ Ð½Ðµ Ð´Ð¾Ð»Ð¶Ð½Ð° Ñ€Ð¾Ð½ÑÑ‚ÑŒ Ð¾Ð²ÐµÑ€Ð»ÐµÐ¹ Ð¸Ð»Ð¸ Ð¾ÐºÐ½Ð¾ Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº,
/// Ð¿Ð¾ÑÑ‚Ð¾Ð¼Ñƒ Â«Ð¾Ñ‚Ñ€Ð°Ð²Ð»ÐµÐ½Ð½Ð¾ÐµÂ» ÑÐ¾ÑÑ‚Ð¾ÑÐ½Ð¸Ðµ Ð¸ÑÐ¿Ð¾Ð»ÑŒÐ·ÑƒÐµÑ‚ÑÑ Ð´Ð°Ð»ÑŒÑˆÐµ.
pub fn lock(shared: &Mutex<OverlaySettings>) -> MutexGuard<'_, OverlaySettings> {
    match shared.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            eprintln!("[state] mutex was poisoned â€” continuing with the last state");
            poisoned.into_inner()
        }
    }
}

/// ÐŸÑ€Ð¸Ñ†ÐµÐ» Ð´Ð»Ñ Ð¾Ñ‚Ñ€Ð¸ÑÐ¾Ð²ÐºÐ¸ Ñ ÑƒÑ‡Ñ‘Ñ‚Ð¾Ð¼ Ñ€ÐµÐ¶Ð¸Ð¼Ð° Borderless Windowed.
///
/// Ð’ ÑÑ‚Ð¾Ð¼ Ñ€ÐµÐ¶Ð¸Ð¼Ðµ ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ Ð¾Ð±Ð½ÑƒÐ»ÑÐµÑ‚ÑÑ, Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ð²ÑÐµÐ³Ð´Ð° Ð½Ð°Ñ…Ð¾Ð´Ð¸Ð»ÑÑ Ñ€Ð¾Ð²Ð½Ð¾
/// Ð² Ñ†ÐµÐ½Ñ‚Ñ€Ðµ ÑÐºÑ€Ð°Ð½Ð°; ÑÐ°Ð¼Ð° Ð½Ð°ÑÑ‚Ñ€Ð¾Ð¹ÐºÐ° `offset` Ð¿Ñ€Ð¸ ÑÑ‚Ð¾Ð¼ Ð½Ðµ Ñ‚ÐµÑ€ÑÐµÑ‚ÑÑ.
fn effective_crosshair(crosshair: &Crosshair, borderless_windowed: bool) -> Crosshair {
    let mut draw = *crosshair;
    if borderless_windowed {
        draw.offset = (0.0, 0.0);
    }
    draw
}

/// ÐŸÑ€ÑÐ¼Ð¾ÑƒÐ³Ð¾Ð»ÑŒÐ½Ð¸Ðº Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° Ð² Ñ„Ð¸Ð·Ð¸Ñ‡ÐµÑÐºÐ¸Ñ… Ð¿Ð¸ÐºÑÐµÐ»ÑÑ… (ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ñ‹ Ð²Ð¸Ñ€Ñ‚ÑƒÐ°Ð»ÑŒÐ½Ð¾Ð³Ð¾
/// Ñ€Ð°Ð±Ð¾Ñ‡ÐµÐ³Ð¾ ÑÑ‚Ð¾Ð»Ð°).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScreenRect {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

impl ScreenRect {
    /// ÐÐºÑ‚ÑƒÐ°Ð»ÑŒÐ½Ñ‹Ð¹ Ð¿Ñ€ÑÐ¼Ð¾ÑƒÐ³Ð¾Ð»ÑŒÐ½Ð¸Ðº Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð³Ð¾ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð°.
    ///
    /// `GetMonitorInfoW` Ð² Ð¾Ñ‚Ð»Ð¸Ñ‡Ð¸Ðµ Ð¾Ñ‚ `GetSystemMetrics(SM_CXSCREEN)` Ð¾Ñ‚Ð´Ð°Ñ‘Ñ‚
    /// Ñ€ÐµÐ°Ð»ÑŒÐ½Ñ‹Ðµ ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ñ‹ Ð¸ Ñ€Ð°Ð·Ð¼ÐµÑ€ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° Ð² Ð²Ð¸Ñ€Ñ‚ÑƒÐ°Ð»ÑŒÐ½Ð¾Ð¼ Ñ€Ð°Ð±Ð¾Ñ‡ÐµÐ¼ ÑÑ‚Ð¾Ð»Ðµ,
    /// Ð¿Ð¾ÑÑ‚Ð¾Ð¼Ñƒ ÐºÑ€ÐµÑÑ‚ Ð¾ÑÑ‚Ð°Ñ‘Ñ‚ÑÑ Ð² Ñ†ÐµÐ½Ñ‚Ñ€Ðµ Ð¸ Ð¿Ð¾ÑÐ»Ðµ ÑÐ¼ÐµÐ½Ñ‹ Ñ€Ð°Ð·Ñ€ÐµÑˆÐµÐ½Ð¸Ñ Ð½Ð° ÐºÐ°ÑÑ‚Ð¾Ð¼Ð½Ð¾Ðµ.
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

    /// Ð—Ð°Ð¿Ð°ÑÐ½Ð¾Ð¹ Ð¿ÑƒÑ‚ÑŒ Ñ‡ÐµÑ€ÐµÐ· `GetSystemMetrics`, ÐµÑÐ»Ð¸ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€ Ð½Ðµ Ð¾Ð¿Ñ€ÐµÐ´ÐµÐ»Ð¸Ð»ÑÑ.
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

    /// Ð“ÐµÐ¾Ð¼ÐµÑ‚Ñ€Ð¸Ñ‡ÐµÑÐºÐ¸Ð¹ Ñ†ÐµÐ½Ñ‚Ñ€ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° Ð² Ñ„Ð¸Ð·Ð¸Ñ‡ÐµÑÐºÐ¸Ñ… Ð¿Ð¸ÐºÑÐµÐ»ÑÑ…. ÐœÐ¾Ð¶ÐµÑ‚ Ð±Ñ‹Ñ‚ÑŒ
    /// Ð´Ñ€Ð¾Ð±Ð½Ñ‹Ð¼ (Ð½Ð°Ð¿Ñ€Ð¸Ð¼ÐµÑ€, 682.5 Ð´Ð»Ñ ÑˆÐ¸Ñ€Ð¸Ð½Ñ‹ 1365).
    fn center_x(&self) -> f32 {
        self.left as f32 + self.width as f32 / 2.0
    }

    fn center_y(&self) -> f32 {
        self.top as f32 + self.height as f32 / 2.0
    }
}

/// ÐŸÑ€ÑÐ¼Ð¾ÑƒÐ³Ð¾Ð»ÑŒÐ½Ð¸Ðº Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð³Ð¾ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð°: `GetMonitorInfoW`, Ð° Ð¿Ñ€Ð¸ Ð¾ÑˆÐ¸Ð±ÐºÐµ â€”
/// Ð·Ð°Ð¿Ð°ÑÐ½Ð¾Ð¹ Ð¿ÑƒÑ‚ÑŒ Ñ‡ÐµÑ€ÐµÐ· `GetSystemMetrics`.
fn primary_or_fallback() -> Option<ScreenRect> {
    match ScreenRect::primary() {
        Ok(screen) => Some(screen),
        Err(error) => {
            eprintln!("[overlay] {error:#} â€” falling back to GetSystemMetrics");
            ScreenRect::fallback()
        }
    }
}

/// Ð Ð°ÑÐºÐ»Ð°Ð´ÐºÐ° Ð¾ÐºÐ½Ð° Ð¾Ð²ÐµÑ€Ð»ÐµÑ: Ð³Ð´Ðµ Ð¾Ð½Ð¾ ÑÑ‚Ð¾Ð¸Ñ‚ Ð¸ ÐºÑƒÐ´Ð° Ñ€Ð¸ÑÐ¾Ð²Ð°Ñ‚ÑŒ Ñ†ÐµÐ½Ñ‚Ñ€ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð°.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OverlayLayout {
    /// Ð¡Ñ‚Ð¾Ñ€Ð¾Ð½Ð° ÐºÐ²Ð°Ð´Ñ€Ð°Ñ‚Ð½Ð¾Ð³Ð¾ Ð¾ÐºÐ½Ð° (Ð²ÑÐµÐ³Ð´Ð° Ñ‡Ñ‘Ñ‚Ð½Ð°Ñ).
    side: i32,
    /// Ð›ÐµÐ²Ñ‹Ð¹ Ð²ÐµÑ€Ñ…Ð½Ð¸Ð¹ ÑƒÐ³Ð¾Ð» Ð¾ÐºÐ½Ð° Ð² ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ð°Ñ… Ð²Ð¸Ñ€Ñ‚ÑƒÐ°Ð»ÑŒÐ½Ð¾Ð³Ð¾ Ñ€Ð°Ð±Ð¾Ñ‡ÐµÐ³Ð¾ ÑÑ‚Ð¾Ð»Ð°.
    left: i32,
    top: i32,
    /// Ð¦ÐµÐ½Ñ‚Ñ€ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð° Ð²Ð½ÑƒÑ‚Ñ€Ð¸ pixmap Ð¾ÐºÐ½Ð° (Ð¼Ð¾Ð¶ÐµÑ‚ Ð±Ñ‹Ñ‚ÑŒ Ð´Ñ€Ð¾Ð±Ð½Ñ‹Ð¼).
    draw_cx: f32,
    draw_cy: f32,
    /// ÐŸÐ¸ÐºÑÐµÐ»ÐµÐ¹ Ð½Ð° ÑƒÑÐ»Ð¾Ð²Ð½ÑƒÑŽ ÐµÐ´Ð¸Ð½Ð¸Ñ†Ñƒ.
    scale: f32,
}

impl OverlayLayout {
    /// Ð¡Ñ‡Ð¸Ñ‚Ð°ÐµÑ‚ Ñ€Ð°ÑÐºÐ»Ð°Ð´ÐºÑƒ Ð¿Ð¾Ð´ Ñ‚ÐµÐºÑƒÑ‰Ð¸Ð¹ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€ Ð¸ Ð¿Ñ€Ð¸Ñ†ÐµÐ».
    ///
    /// ÐžÐºÐ½Ð¾ Ð²ÑÐµÐ³Ð´Ð° Ñ†ÐµÐ½Ñ‚Ñ€Ð¸Ñ€ÑƒÐµÑ‚ÑÑ Ð¿Ð¾ Ñ†ÐµÐ½Ñ‚Ñ€Ñƒ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð°; ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð°
    /// (ÐµÑÐ»Ð¸ Ð¾Ð½Ð¾ Ð½Ðµ Ð¾Ñ‚ÐºÐ»ÑŽÑ‡ÐµÐ½Ð¾ Ñ€ÐµÐ¶Ð¸Ð¼Ð¾Ð¼ Borderless Windowed) ÑƒÑ‡Ð¸Ñ‚Ñ‹Ð²Ð°ÐµÑ‚ÑÑ
    /// Ð² Ñ€Ð°Ð·Ð¼ÐµÑ€Ðµ Ð¾ÐºÐ½Ð° Ð¸ Ð² Ð¿Ð¾Ð·Ð¸Ñ†Ð¸Ð¸ Ð¾Ñ‚Ñ€Ð¸ÑÐ¾Ð²ÐºÐ¸.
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
        // Ð£Ñ‡Ð¸Ñ‚Ñ‹Ð²Ð°ÐµÐ¼ Ð¸ Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸ÑŽ (Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑ Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ»Ð° / ÑÐ¶Ð°Ñ‚Ð¸Ðµ ADS), Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð¿Ñ€Ð¸
        // Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸ Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ð½Ðµ Ð¾Ð±Ñ€ÐµÐ·Ð°Ð»ÑÑ ÐºÑ€Ð°ÐµÐ¼ Ð¾ÐºÐ½Ð°.
        let extent_units = draw.extent_units_with_animation() + offset_reach;

        // +10 px Ð·Ð°Ð¿Ð°ÑÐ° Ð½Ð° ÑÐ³Ð»Ð°Ð¶Ð¸Ð²Ð°Ð½Ð¸Ðµ Ð¸ Ð¾ÐºÑ€ÑƒÐ³Ð»ÐµÐ½Ð¸Ðµ.
        let half_side = (extent_units * scale + 10.0).ceil() as i32;
        let mut side = (half_side * 2).max(MIN_OVERLAY_SIDE);
        if side % 2 != 0 {
            side += 1;
        }
        side = side.min(MAX_OVERLAY_SIDE);

        let left = (screen.center_x() - side as f32 / 2.0).round() as i32;
        let top = (screen.center_y() - side as f32 / 2.0).round() as i32;

        // Ð¢Ð¾Ñ‡Ð½Ñ‹Ð¹ Ñ†ÐµÐ½Ñ‚Ñ€ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° Ð² Ð»Ð¾ÐºÐ°Ð»ÑŒÐ½Ñ‹Ñ… ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ð°Ñ… Ð¾ÐºÐ½Ð°.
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
}

/// RAII-Ð¾Ð±Ñ‘Ñ€Ñ‚ÐºÐ° Ð½Ð°Ð´ HWND: Ð¿Ñ€Ð¸ ÑƒÐ½Ð¸Ñ‡Ñ‚Ð¾Ð¶ÐµÐ½Ð¸Ð¸ ÑÐ½Ð¸Ð¼Ð°ÐµÑ‚ userdata Ð¸ Ð·Ð°ÐºÑ€Ñ‹Ð²Ð°ÐµÑ‚ Ð¾ÐºÐ½Ð¾.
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
        // Ð¡Ð¾Ð·Ð´Ð°Ñ‘Ð¼ Ð½ÐµÐ²Ð¸Ð´Ð¸Ð¼Ð¾Ðµ Ð¾ÐºÐ½Ð¾; Ð¿Ð¾ÐºÐ°Ð·Ñ‹Ð²Ð°ÐµÐ¼ ÐµÐ³Ð¾ Ñ‚Ð¾Ð»ÑŒÐºÐ¾ Ð¿Ð¾ÑÐ»Ðµ Ð¿ÐµÑ€Ð²Ð¾Ð¹ Ð¾Ñ‚Ñ€Ð¸ÑÐ¾Ð²ÐºÐ¸,
        // Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð½Ðµ Ð¼Ð¸Ð³Ð½ÑƒÑ‚ÑŒ Ð¿Ñ€ÑÐ¼Ð¾ÑƒÐ³Ð¾Ð»ÑŒÐ½Ð¸ÐºÐ¾Ð¼.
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
            // Ð¡Ð½Ð°Ñ‡Ð°Ð»Ð° Ð¾Ð±Ð½ÑƒÐ»ÑÐµÐ¼ userdata, Ñ‡Ñ‚Ð¾Ð±Ñ‹ WM_DESTROY Ð½Ðµ Ð¾Ð±Ñ€Ð°Ñ‚Ð¸Ð»ÑÑ
            // Ðº ÑƒÐ¶Ðµ Ð¾ÑÐ²Ð¾Ð±Ð¾Ð¶Ð´Ñ‘Ð½Ð½Ð¾Ð¼Ñƒ ÑÐ¾ÑÑ‚Ð¾ÑÐ½Ð¸ÑŽ.
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            if let Err(error) = DestroyWindow(self.0) {
                eprintln!("[overlay] DestroyWindow: {error}");
            }
        }
    }
}

/// RAII-Ð¾Ð±Ñ‘Ñ€Ñ‚ÐºÐ° Ñ€ÐµÐ³Ð¸ÑÑ‚Ñ€Ð°Ñ†Ð¸Ð¸ ÐºÐ»Ð°ÑÑÐ° Ð¾ÐºÐ½Ð°.
struct ClassRegistration {
    name: Vec<u16>,
    instance: HINSTANCE,
}

impl ClassRegistration {
    fn register(instance: HINSTANCE, class_name: &str) -> Result<Self> {
        let name = wide(class_name);
        let window_class = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: HICON::default(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(name.as_ptr()),
        };

        let atom = unsafe { RegisterClassW(&window_class) };
        if atom == 0 {
            bail!("RegisterClassW: {}", std::io::Error::last_os_error());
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

/// ÐÐ°Ð±Ð¾Ñ€ Ð³Ð»Ð¾Ð±Ð°Ð»ÑŒÐ½Ñ‹Ñ… Ð³Ð¾Ñ€ÑÑ‡Ð¸Ñ… ÐºÐ»Ð°Ð²Ð¸Ñˆ Ð¾Ð²ÐµÑ€Ð»ÐµÑ.
///
/// ÐšÐ»Ð°Ð²Ð¸ÑˆÐ¸ Ñ€ÐµÐ³Ð¸ÑÑ‚Ñ€Ð¸Ñ€ÑƒÑŽÑ‚ÑÑ Ð±ÐµÐ· Ð¼Ð¾Ð´Ð¸Ñ„Ð¸ÐºÐ°Ñ‚Ð¾Ñ€Ð¾Ð² (ÐºÐ°Ðº Ð¾Ð±Ñ‹Ñ‡Ð½Ñ‹Ðµ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸ F8/F9/F10
/// Ð¸ ÑÑ‚Ñ€ÐµÐ»ÐºÐ¸). Ð•ÑÐ»Ð¸ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ° ÑƒÐ¶Ðµ Ð·Ð°Ð½ÑÑ‚Ð° Ð´Ñ€ÑƒÐ³Ð¾Ð¹ Ð¿Ñ€Ð¾Ð³Ñ€Ð°Ð¼Ð¼Ð¾Ð¹, Ð¾Ð½Ð° Ð¿Ñ€Ð¾Ð¿ÑƒÑÐºÐ°ÐµÑ‚ÑÑ,
/// Ð° Ð¸Ð¼Ñ Ð·Ð°Ð½ÑÑ‚Ð¾Ð¹ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸ Ð·Ð°Ð¿Ð¾Ð¼Ð¸Ð½Ð°ÐµÑ‚ÑÑ Ð´Ð»Ñ ÑƒÐ²ÐµÐ´Ð¾Ð¼Ð»ÐµÐ½Ð¸Ñ Ð² Ð¾ÐºÐ½Ðµ Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº.
struct HotkeyGuard {
    registered: Vec<i32>,
}

/// ÐŸÑ‹Ñ‚Ð°ÐµÑ‚ÑÑ Ð·Ð°Ñ€ÐµÐ³Ð¸ÑÑ‚Ñ€Ð¸Ñ€Ð¾Ð²Ð°Ñ‚ÑŒ Ð¾Ð´Ð½Ñƒ ÐºÐ»Ð°Ð²Ð¸ÑˆÑƒ Ð¿Ð¾ ÐµÑ‘ Ð¸Ð¼ÐµÐ½Ð¸.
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

    /// ÐŸÐµÑ€ÐµÑ€ÐµÐ³Ð¸ÑÑ‚Ñ€Ð¸Ñ€ÑƒÐµÑ‚ Ð²ÑÐµ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸ Ð¿Ð¾Ð´ Ð½Ð¾Ð²ÑƒÑŽ ÐºÐ¾Ð½Ñ„Ð¸Ð³ÑƒÑ€Ð°Ñ†Ð¸ÑŽ.
    fn apply(&mut self, cfg: &HotkeyCfg) {
        self.unregister_all();
        let mut failure: Option<String> = None;

        let primary = [
            (HK_TOGGLE, cfg.toggle_visible.as_str()),
            (HK_CYCLE, cfg.cycle_preset.as_str()),
            (HK_AIM, cfg.aim.as_str()),
        ];
        for (id, key) in primary {
            if register_hotkey(id, key) {
                self.registered.push(id);
            } else if failure.is_none() {
                failure = Some(key.to_owned());
            }
        }

        // Ð¡Ñ‚Ñ€ÐµÐ»ÐºÐ¸ Ð½ÑƒÐ¶Ð½Ñ‹ Ð´Ð»Ñ ÑÐ´Ð²Ð¸Ð³Ð° Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð°; ÐµÑÐ»Ð¸ ÐºÐ°ÐºÐ°Ñ-Ñ‚Ð¾ Ð·Ð°Ð½ÑÑ‚Ð°, Ð¿Ñ€Ð¾ÑÑ‚Ð¾
        // Ð¿Ñ€Ð¾Ð¿ÑƒÑÐºÐ°ÐµÐ¼ ÐµÑ‘ Ð±ÐµÐ· ÑƒÐ²ÐµÐ´Ð¾Ð¼Ð»ÐµÐ½Ð¸Ñ.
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

/// ÐÐ¸Ð·ÐºÐ¾ÑƒÑ€Ð¾Ð²Ð½ÐµÐ²Ñ‹Ð¹ Ñ…ÑƒÐº Ð¼Ñ‹ÑˆÐ¸: Ð·Ð°Ð¼ÐµÑ‡Ð°ÐµÑ‚ Ð½Ð°Ð¶Ð°Ñ‚Ð¸Ñ Ð›ÐšÐœ/ÐŸÐšÐœ Ð² Ð»ÑŽÐ±Ð¾Ð¹ Ð¸Ð³Ñ€Ðµ Ð¸ Ð¿Ð¾ÑÑ‹Ð»Ð°ÐµÑ‚
/// Ð¾ÐºÐ½Ñƒ Ð¾Ð²ÐµÑ€Ð»ÐµÑ ÑÐ¾Ð¾Ð±Ñ‰ÐµÐ½Ð¸Ðµ `WM_SHOT`, Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð·Ð°Ð¿ÑƒÑÑ‚Ð¸Ñ‚ÑŒ Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑ Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ»Ð°.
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

/// GDI-Ñ€ÐµÑÑƒÑ€ÑÑ‹ Ð¾Ð²ÐµÑ€Ð»ÐµÑ: ÑÐºÑ€Ð°Ð½Ð½Ñ‹Ð¹ DC, ÑÐ¾Ð²Ð¼ÐµÑÑ‚Ð¸Ð¼Ñ‹Ð¹ DC, DIB-ÑÐµÐºÑ†Ð¸Ñ Ð¸ ÐµÑ‘ Ð±ÑƒÑ„ÐµÑ€.
struct GdiResources {
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
}

impl GdiResources {
    /// Ð¡Ð¾Ð·Ð´Ð°Ñ‘Ñ‚ DIB-ÑÐµÐºÑ†Ð¸ÑŽ Ð·Ð°Ð´Ð°Ð½Ð½Ð¾Ð³Ð¾ Ñ€Ð°Ð·Ð¼ÐµÑ€Ð°.
    fn new(width: i32, height: i32) -> Result<Self> {
        unsafe {
            // Ð­ÐºÑ€Ð°Ð½Ð½Ñ‹Ð¹ DC Ð½ÑƒÐ¶ÐµÐ½ ÐºÐ°Ðº Ð±Ð°Ð·Ð° Ð´Ð»Ñ ÑÐ¾Ð²Ð¼ÐµÑÑ‚Ð¸Ð¼Ð¾Ð³Ð¾ DC.
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                bail!("GetDC(None): {}", std::io::Error::last_os_error());
            }

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(None, screen_dc);
                bail!("CreateCompatibleDC: {}", std::io::Error::last_os_error());
            }

            // 32-Ð±Ð¸Ñ‚Ð½Ð°Ñ top-down DIB-ÑÐµÐºÑ†Ð¸Ñ: Ð¾Ñ‚Ñ€Ð¸Ñ†Ð°Ñ‚ÐµÐ»ÑŒÐ½Ð°Ñ Ð²Ñ‹ÑÐ¾Ñ‚Ð° Ð¾Ð·Ð½Ð°Ñ‡Ð°ÐµÑ‚,
            // Ñ‡Ñ‚Ð¾ Ð¿ÐµÑ€Ð²Ð°Ñ ÑÑ‚Ñ€Ð¾ÐºÐ° Ð±ÑƒÑ„ÐµÑ€Ð° ÑÐ¾Ð¾Ñ‚Ð²ÐµÑ‚ÑÑ‚Ð²ÑƒÐµÑ‚ Ð²ÐµÑ€Ñ…Ð½ÐµÐ¹ ÑÑ‚Ñ€Ð¾ÐºÐµ ÑÐºÑ€Ð°Ð½Ð°.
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
            // Ð’ÐµÑ€Ð½ÑƒÑ‚ÑŒ ÑÑ‚Ð°Ñ€Ñ‹Ð¹ Ð¾Ð±ÑŠÐµÐºÑ‚ Ð² DC Ð¿ÐµÑ€ÐµÐ´ ÑƒÐ´Ð°Ð»ÐµÐ½Ð¸ÐµÐ¼ bitmap.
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

/// Ð¡Ð¾ÑÑ‚Ð¾ÑÐ½Ð¸Ðµ, Ð´Ð¾ÑÑ‚ÑƒÐ¿Ð½Ð¾Ðµ Ð¸Ð· Ð¾ÐºÐ¾Ð½Ð½Ð¾Ð¹ Ð¿Ñ€Ð¾Ñ†ÐµÐ´ÑƒÑ€Ñ‹ Ñ‡ÐµÑ€ÐµÐ· GWLP_USERDATA.
struct OverlayState {
    hwnd: HWND,
    gdi: GdiResources,
    shared: Arc<Mutex<OverlaySettings>>,
    /// Ð‘Ð°Ð·Ð¾Ð²Ñ‹Ð¹ Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ð¸Ð· Ð¾ÐºÐ½Ð° Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº.
    base: Crosshair,
    /// ÐžÑ‚Ð¾Ð±Ñ€Ð°Ð¶Ð°ÐµÐ¼Ñ‹Ð¹ Ð¿Ñ€Ð¸Ñ†ÐµÐ»: Ð±Ð°Ð·Ð¾Ð²Ñ‹Ð¹ Ð¸Ð»Ð¸ Ð¿Ñ€ÐµÑÐµÑ‚ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð¸Ð²Ð°Ð½Ð¸Ñ.
    current: Crosshair,
    /// Ð’ÐºÐ»ÑŽÑ‡Ñ‘Ð½ Ð»Ð¸ Ñ€ÐµÐ¶Ð¸Ð¼ Borderless Windowed (Ð²Ð»Ð¸ÑÐµÑ‚ Ð½Ð° ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ).
    borderless_windowed: bool,
    /// Ð ÐµÐ¶Ð¸Ð¼ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð¸Ð²Ð°Ð½Ð¸Ñ (ADS).
    aiming: bool,
    /// ÐŸÑ€ÐµÑÐµÑ‚, Ð¿Ð¾ÐºÐ°Ð·Ñ‹Ð²Ð°ÐµÐ¼Ñ‹Ð¹ Ð¿Ñ€Ð¸ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð¸Ð²Ð°Ð½Ð¸Ð¸.
    aim_crosshair: Option<Crosshair>,
    /// ÐŸÑ€ÐµÑÐµÑ‚Ñ‹ Ð±Ð¸Ð±Ð»Ð¸Ð¾Ñ‚ÐµÐºÐ¸ Ð´Ð»Ñ Ð¿ÐµÑ€ÐµÐºÐ»ÑŽÑ‡ÐµÐ½Ð¸Ñ Ð³Ð¾Ñ€ÑÑ‡ÐµÐ¹ ÐºÐ»Ð°Ð²Ð¸ÑˆÐµÐ¹.
    presets: Vec<Crosshair>,
    /// Ð˜Ð½Ð´ÐµÐºÑ Ð°ÐºÑ‚Ð¸Ð²Ð½Ð¾Ð³Ð¾ Ð¿Ñ€ÐµÑÐµÑ‚Ð° Ð¸Ð· Ð±Ð¸Ð±Ð»Ð¸Ð¾Ñ‚ÐµÐºÐ¸.
    active_preset: Option<usize>,
    /// Ð¢ÐµÐºÑƒÑ‰Ð¸Ðµ Ð³Ð¾Ñ€ÑÑ‡Ð¸Ðµ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸.
    hotkeys: HotkeyCfg,
    /// Ð—Ð°Ñ€ÐµÐ³Ð¸ÑÑ‚Ñ€Ð¸Ñ€Ð¾Ð²Ð°Ð½Ð½Ñ‹Ðµ Ð³Ð¾Ñ€ÑÑ‡Ð¸Ðµ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸.
    guard: HotkeyGuard,
    /// ÐÐ¸Ð·ÐºÐ¾ÑƒÑ€Ð¾Ð²Ð½ÐµÐ²Ñ‹Ð¹ Ñ…ÑƒÐº Ð¼Ñ‹ÑˆÐ¸ Ð´Ð»Ñ Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑÐ° Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ»Ð°.
    hook: HHOOK,
    /// ÐÐ½Ð¸Ð¼Ð°Ñ†Ð¸Ñ: Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑ Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ»Ð° Ð¸ ÑÐ¶Ð°Ñ‚Ð¸Ðµ ADS.
    anim: AnimRuntime,
    /// Ð’ÐºÐ»ÑŽÑ‡Ñ‘Ð½ Ð»Ð¸ Ñ‚Ð°Ð¹Ð¼ÐµÑ€ Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸.
    timer_on: bool,
    /// ÐœÐ¾Ð¼ÐµÐ½Ñ‚ Ð¿Ñ€ÐµÐ´Ñ‹Ð´ÑƒÑ‰ÐµÐ³Ð¾ Ñ‚Ð¸ÐºÐ° Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸.
    last_tick: Option<Instant>,
    /// ÐŸÐµÑ€ÐµÐ¸ÑÐ¿Ð¾Ð»ÑŒÐ·ÑƒÐµÐ¼Ñ‹Ð¹ pixmap Ñ€Ð°Ð·Ð¼ÐµÑ€Ð¾Ð¼ Ñ Ð¾ÐºÐ½Ð¾ Ð¾Ð²ÐµÑ€Ð»ÐµÑ.
    pixmap: Pixmap,
    /// ÐŸÑ€ÑÐ¼Ð¾ÑƒÐ³Ð¾Ð»ÑŒÐ½Ð¸Ðº Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° Ð² ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ð°Ñ… Ð²Ð¸Ñ€Ñ‚ÑƒÐ°Ð»ÑŒÐ½Ð¾Ð³Ð¾ Ñ€Ð°Ð±Ð¾Ñ‡ÐµÐ³Ð¾ ÑÑ‚Ð¾Ð»Ð°.
    screen: ScreenRect,
    /// Ð¢ÐµÐºÑƒÑ‰Ð°Ñ Ñ€Ð°ÑÐºÐ»Ð°Ð´ÐºÐ° Ð¾ÐºÐ½Ð° Ð¸ Ñ†ÐµÐ½Ñ‚Ñ€Ð° Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð°.
    layout: OverlayLayout,
    /// ÐŸÐ¾ÐºÐ°Ð·Ð°Ð½Ð¾ Ð»Ð¸ Ð¾ÐºÐ½Ð¾ ÑÐµÐ¹Ñ‡Ð°Ñ.
    shown: bool,
}

impl OverlayState {
    fn new(
        hwnd: HWND,
        shared: Arc<Mutex<OverlaySettings>>,
        screen: ScreenRect,
        instance: HINSTANCE,
    ) -> Result<Self> {
        let settings = lock(&shared).clone();
        let mut anim = AnimRuntime::new();
        anim.set_aiming(settings.aiming);
        let mut state = Self {
            hwnd,
            gdi: GdiResources::new(MIN_OVERLAY_SIDE, MIN_OVERLAY_SIDE)?,
            shared,
            base: settings.crosshair,
            current: settings.crosshair,
            borderless_windowed: settings.borderless_windowed,
            aiming: settings.aiming,
            aim_crosshair: settings.aim_crosshair,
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
            layout: OverlayLayout::compute(screen, &settings.crosshair, settings.borderless_windowed),
            shown: false,
        };
        state.current = state.displayed_crosshair();
        state.guard = HotkeyGuard::register_all(&state.hotkeys);

        // Ð¥ÑƒÐº Ð¼Ñ‹ÑˆÐ¸ Ð½ÑƒÐ¶ÐµÐ½ Ñ‚Ð¾Ð»ÑŒÐºÐ¾ Ð´Ð»Ñ Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑÐ° Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ»Ð°; ÐµÑÐ»Ð¸ ÑƒÑÑ‚Ð°Ð½Ð¾Ð²Ð¸Ñ‚ÑŒ ÐµÐ³Ð¾
        // Ð½Ðµ ÑƒÐ´Ð°Ð»Ð¾ÑÑŒ, Ð¾Ð²ÐµÑ€Ð»ÐµÐ¹ Ð¿Ñ€Ð¾Ð´Ð¾Ð»Ð¶Ð°ÐµÑ‚ Ñ€Ð°Ð±Ð¾Ñ‚Ð°Ñ‚ÑŒ Ð±ÐµÐ· Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸ Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ»Ð°.
        SHOT_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), instance, 0) } {
            Ok(hook) => state.hook = hook,
            Err(error) => eprintln!("[overlay] SetWindowsHookExW(WH_MOUSE_LL): {error}"),
        }
        Ok(state)
    }

    /// ÐŸÑ€Ð¸Ñ†ÐµÐ», ÐºÐ¾Ñ‚Ð¾Ñ€Ñ‹Ð¹ Ð½ÑƒÐ¶Ð½Ð¾ Ð¿Ð¾ÐºÐ°Ð·Ñ‹Ð²Ð°Ñ‚ÑŒ ÑÐµÐ¹Ñ‡Ð°Ñ (Ñ ÑƒÑ‡Ñ‘Ñ‚Ð¾Ð¼ Ñ€ÐµÐ¶Ð¸Ð¼Ð° Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð¸Ð²Ð°Ð½Ð¸Ñ).
    fn displayed_crosshair(&self) -> Crosshair {
        let visible = self.base.visible;
        let mut shown = if self.aiming {
            self.aim_crosshair.unwrap_or(self.base)
        } else {
            self.base
        };
        shown.visible = visible;
        shown
    }

    /// Ð—Ð°Ð±Ð¸Ñ€Ð°ÐµÑ‚ Ð°ÐºÑ‚ÑƒÐ°Ð»ÑŒÐ½Ñ‹Ðµ Ð½Ð°ÑÑ‚Ñ€Ð¾Ð¹ÐºÐ¸ Ð¸Ð· Ð¾Ð±Ñ‰ÐµÐ³Ð¾ ÑÐ¾ÑÑ‚Ð¾ÑÐ½Ð¸Ñ.
    fn sync_from_shared(&mut self) {
        let settings = lock(&self.shared).clone();
        let hotkeys_changed = settings.hotkeys != self.hotkeys;
        self.base = settings.crosshair;
        self.borderless_windowed = settings.borderless_windowed;
        self.aiming = settings.aiming;
        self.aim_crosshair = settings.aim_crosshair;
        self.presets = settings.presets;
        self.active_preset = settings.active_preset;
        self.hotkeys = settings.hotkeys;
        if hotkeys_changed {
            self.guard.apply(&self.hotkeys);
        }
        if self.aiming != self.anim.is_aiming() {
            self.anim.set_aiming(self.aiming);
        }
        self.current = self.displayed_crosshair();
    }

    /// Ð¡Ð¸Ð½Ñ…Ñ€Ð¾Ð½Ð¸Ð·Ð°Ñ†Ð¸Ñ + Ð¿Ñ€Ð¸Ð¼ÐµÐ½ÐµÐ½Ð¸Ðµ Ð²Ð¸Ð´Ð¸Ð¼Ð¾ÑÑ‚Ð¸, Ð¿ÐµÑ€ÐµÑ€Ð¸ÑÐ¾Ð²ÐºÐ° Ð¸ Ñ‚Ð°Ð¹Ð¼ÐµÑ€ Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸.
    fn refresh(&mut self) -> Result<()> {
        self.sync_from_shared();
        let result = self.apply_visibility();
        self.sync_timer();
        result
    }

    /// ÐŸÐ¾ÐºÐ°Ð·Ñ‹Ð²Ð°ÐµÑ‚/ÑÐºÑ€Ñ‹Ð²Ð°ÐµÑ‚ Ð¾ÐºÐ½Ð¾ Ð¸ Ð¿Ñ€Ð¸ Ð½ÐµÐ¾Ð±Ñ…Ð¾Ð´Ð¸Ð¼Ð¾ÑÑ‚Ð¸ Ð¿ÐµÑ€ÐµÑ€Ð¸ÑÐ¾Ð²Ñ‹Ð²Ð°ÐµÑ‚ ÑÐ¾Ð´ÐµÑ€Ð¶Ð¸Ð¼Ð¾Ðµ.
    fn apply_visibility(&mut self) -> Result<()> {
        if !self.current.visible {
            if self.shown {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.shown = false;
            }
            return Ok(());
        }

        // Ð Ð°Ð·Ñ€ÐµÑˆÐµÐ½Ð¸Ðµ Ð¸Ð»Ð¸ Ð¾Ñ€Ð¸ÐµÐ½Ñ‚Ð°Ñ†Ð¸Ñ Ð¼Ð¾Ð³Ð»Ð¸ Ð¸Ð·Ð¼ÐµÐ½Ð¸Ñ‚ÑŒÑÑ (Ð² Ñ‚Ð¾Ð¼ Ñ‡Ð¸ÑÐ»Ðµ Ð½Ð°
        // ÐºÐ°ÑÑ‚Ð¾Ð¼Ð½Ñ‹Ðµ): Ð·Ð°Ð½Ð¾Ð²Ð¾ Ð¾Ð¿Ñ€ÐµÐ´ÐµÐ»ÑÐµÐ¼ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€ Ð¸ Ð¿ÐµÑ€ÐµÑÐ¾Ð·Ð´Ð°Ñ‘Ð¼ Ð±ÑƒÑ„ÐµÑ€.
        match primary_or_fallback() {
            Some(screen) => self.screen = screen,
            None => eprintln!("[overlay] could not determine the monitor size â€” keeping the previous one"),
        }

        let layout =
            OverlayLayout::compute(self.screen, &self.current, self.borderless_windowed);
        if layout.side != self.layout.side {
            // Ð¡Ð½Ð°Ñ‡Ð°Ð»Ð° ÑÐ¾Ð·Ð´Ð°Ñ‘Ð¼ Ð½Ð¾Ð²Ñ‹Ðµ Ñ€ÐµÑÑƒÑ€ÑÑ‹: Ð¿Ñ€Ð¸ Ð¾ÑˆÐ¸Ð±ÐºÐµ ÑÑ‚Ð°Ñ€Ñ‹Ðµ Ð¾ÑÑ‚Ð°ÑŽÑ‚ÑÑ Ñ€Ð°Ð±Ð¾Ñ‡Ð¸Ð¼Ð¸.
            let gdi = GdiResources::new(layout.side, layout.side)?;
            let pixmap = new_pixmap(layout.side, layout.side)?;
            self.gdi = gdi;
            self.pixmap = pixmap;
        }
        self.layout = layout;

        // Ð¡Ð½Ð°Ñ‡Ð°Ð»Ð° Ð¾Ð±Ð½Ð¾Ð²Ð»ÑÐµÐ¼ ÑÐ¾Ð´ÐµÑ€Ð¶Ð¸Ð¼Ð¾Ðµ, Ð¿Ð¾Ñ‚Ð¾Ð¼ Ð¿Ð¾ÐºÐ°Ð·Ñ‹Ð²Ð°ÐµÐ¼ â€” Ð±ÐµÐ· Ð¼Ð¸Ð³Ð°Ð½Ð¸Ñ.
        self.redraw()?;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        self.shown = true;

        // Ð’Ð¾Ð·Ð²Ñ€Ð°Ñ‰Ð°ÐµÐ¼ Ð¾ÐºÐ½Ð¾ Ð¿Ð¾Ð²ÐµÑ€Ñ… Ð²ÑÐµÑ… Ð¸ ÑÑ‚Ð°Ð²Ð¸Ð¼ Ñ‚Ð¾Ñ‡Ð½Ð¾ Ð¿Ð¾ Ñ†ÐµÐ½Ñ‚Ñ€Ñƒ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð°.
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

    /// Ð’ÐºÐ»ÑŽÑ‡Ð°ÐµÑ‚ Ð¸Ð»Ð¸ Ð²Ñ‹ÐºÐ»ÑŽÑ‡Ð°ÐµÑ‚ Ñ‚Ð°Ð¹Ð¼ÐµÑ€ Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸ Ð² Ð·Ð°Ð²Ð¸ÑÐ¸Ð¼Ð¾ÑÑ‚Ð¸ Ð¾Ñ‚ Ñ‚Ð¾Ð³Ð¾,
    /// Ð¸Ð´Ñ‘Ñ‚ Ð»Ð¸ ÑÐµÐ¹Ñ‡Ð°Ñ Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑ Ð¸Ð»Ð¸ Ð¿ÐµÑ€ÐµÑ…Ð¾Ð´ ADS.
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
        }
    }

    /// ÐžÐ´Ð¸Ð½ ÐºÐ°Ð´Ñ€ Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸: Ð¿Ñ€Ð¾Ð´Ð²Ð¸Ð³Ð°ÐµÑ‚ Ð²Ñ€ÐµÐ¼Ñ, Ð¿ÐµÑ€ÐµÑ€Ð¸ÑÐ¾Ð²Ñ‹Ð²Ð°ÐµÑ‚ Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ð¸
    /// Ð¾ÑÑ‚Ð°Ð½Ð°Ð²Ð»Ð¸Ð²Ð°ÐµÑ‚ Ñ‚Ð°Ð¹Ð¼ÐµÑ€, ÐºÐ¾Ð³Ð´Ð° Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ñ Ð·Ð°Ð²ÐµÑ€ÑˆÐ¸Ð»Ð°ÑÑŒ.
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

    /// Ð—Ð°Ð¿ÑƒÑÐºÐ°ÐµÑ‚ Ð¸Ð¼Ð¿ÑƒÐ»ÑŒÑ Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ»Ð°.
    fn trigger_shot(&mut self) {
        if !self.current.visible {
            return;
        }
        self.anim.trigger_shot();
        self.sync_timer();
    }

    /// ÐžÐ±Ñ€Ð°Ð±Ð°Ñ‚Ñ‹Ð²Ð°ÐµÑ‚ Ð³Ð»Ð¾Ð±Ð°Ð»ÑŒÐ½ÑƒÑŽ Ð³Ð¾Ñ€ÑÑ‡ÑƒÑŽ ÐºÐ»Ð°Ð²Ð¸ÑˆÑƒ Ð¿Ð¾ ÐµÑ‘ Ð¸Ð´ÐµÐ½Ñ‚Ð¸Ñ„Ð¸ÐºÐ°Ñ‚Ð¾Ñ€Ñƒ.
    fn handle_hotkey(&mut self, id: i32) {
        match id {
            HK_TOGGLE => self.toggle_visibility(),
            HK_CYCLE => self.cycle_preset(),
            HK_AIM => self.toggle_aim(),
            HK_NUDGE_LEFT => self.nudge(-1.0, 0.0),
            HK_NUDGE_RIGHT => self.nudge(1.0, 0.0),
            HK_NUDGE_UP => self.nudge(0.0, -1.0),
            HK_NUDGE_DOWN => self.nudge(0.0, 1.0),
            _ => {}
        }
    }

    /// ÐŸÐµÑ€ÐµÐºÐ»ÑŽÑ‡Ð°ÐµÑ‚ Ð²Ð¸Ð´Ð¸Ð¼Ð¾ÑÑ‚ÑŒ Ð¿Ð¾ Ð³Ð¾Ñ€ÑÑ‡ÐµÐ¹ ÐºÐ»Ð°Ð²Ð¸ÑˆÐµ Ð¸ ÑÐ¾Ñ…Ñ€Ð°Ð½ÑÐµÑ‚ Ñ„Ð»Ð°Ð³ Ð² Ð¾Ð±Ñ‰ÐµÐµ
    /// ÑÐ¾ÑÑ‚Ð¾ÑÐ½Ð¸Ðµ, Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð¿ÐµÑ€ÐµÐºÐ»ÑŽÑ‡Ð°Ñ‚ÐµÐ»ÑŒ Ð² Ð¾ÐºÐ½Ðµ Ð½Ð°ÑÑ‚Ñ€Ð¾ÐµÐº Ð¾ÑÑ‚Ð°Ð²Ð°Ð»ÑÑ Ð°ÐºÑ‚ÑƒÐ°Ð»ÑŒÐ½Ñ‹Ð¼.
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

    /// Ð’ÐºÐ»ÑŽÑ‡Ð°ÐµÑ‚/Ð²Ñ‹ÐºÐ»ÑŽÑ‡Ð°ÐµÑ‚ Ñ€ÐµÐ¶Ð¸Ð¼ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð¸Ð²Ð°Ð½Ð¸Ñ (ADS).
    fn toggle_aim(&mut self) {
        let aiming = {
            let mut shared = lock(&self.shared);
            shared.aiming = !shared.aiming;
            shared.rev = shared.rev.wrapping_add(1);
            shared.aiming
        };
        self.aiming = aiming;
        self.anim.set_aiming(aiming);
        self.current = self.displayed_crosshair();
        if let Err(error) = self.apply_visibility() {
            eprintln!("[overlay] aim mode: {error:#}");
        }
        self.sync_timer();
    }

    /// ÐŸÐµÑ€ÐµÐºÐ»ÑŽÑ‡Ð°ÐµÑ‚ Ð°ÐºÑ‚Ð¸Ð²Ð½Ñ‹Ð¹ Ð¿Ñ€ÐµÑÐµÑ‚ Ð½Ð° ÑÐ»ÐµÐ´ÑƒÑŽÑ‰Ð¸Ð¹ Ð¸Ð· Ð±Ð¸Ð±Ð»Ð¸Ð¾Ñ‚ÐµÐºÐ¸.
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

    /// Ð¡Ð´Ð²Ð¸Ð³Ð°ÐµÑ‚ Ð¿Ñ€Ð¸Ñ†ÐµÐ» ÑÑ‚Ñ€ÐµÐ»ÐºÐ°Ð¼Ð¸. Ð’ Ñ€ÐµÐ¶Ð¸Ð¼Ðµ Borderless Windowed ÑÐ´Ð²Ð¸Ð³
    /// Ð½Ðµ Ð¿Ñ€Ð¸Ð¼ÐµÐ½ÑÐµÑ‚ÑÑ: Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ð²ÑÐµÐ³Ð´Ð° Ð¾ÑÑ‚Ð°Ñ‘Ñ‚ÑÑ Ð² Ñ†ÐµÐ½Ñ‚Ñ€Ðµ ÑÐºÑ€Ð°Ð½Ð°.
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

    /// Ð Ð¸ÑÑƒÐµÑ‚ Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ð² pixmap Ð¸ Ð¿ÐµÑ€ÐµÐ½Ð¾ÑÐ¸Ñ‚ Ð¿Ð¸ÐºÑÐµÐ»Ð¸ Ð² DIB-Ð±ÑƒÑ„ÐµÑ€ (RGBA -> BGRA).
    fn redraw(&mut self) -> Result<()> {
        self.pixmap.data_mut().fill(0);
        let crosshair = effective_crosshair(&self.current, self.borderless_windowed);
        let pose = if crosshair.supports_animation() {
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
        // SAFETY: Ð±ÑƒÑ„ÐµÑ€ DIB Ð¸Ð¼ÐµÐµÑ‚ Ñ€Ð¾Ð²Ð½Ð¾ side * side * 4 Ð±Ð°Ð¹Ñ‚ Ð¸ Ð¶Ð¸Ð²,
        // Ð¿Ð¾ÐºÐ° Ð¶Ð¸Ð²Ð° GdiResources; pixmap Ð¸Ð¼ÐµÐµÑ‚ Ñ‚Ð¾Ñ‚ Ð¶Ðµ Ñ€Ð°Ð·Ð¼ÐµÑ€.
        let destination = unsafe { std::slice::from_raw_parts_mut(self.gdi.bits, source.len()) };

        // tiny-skia Ð¾Ñ‚Ð´Ð°Ñ‘Ñ‚ Ð¿Ñ€ÐµÐ´ÑƒÐ¼Ð½Ð¾Ð¶ÐµÐ½Ð½Ñ‹Ðµ RGBA, Ð° layered window Ð¶Ð´Ñ‘Ñ‚
        // Ð¿Ñ€ÐµÐ´ÑƒÐ¼Ð½Ð¾Ð¶ÐµÐ½Ð½Ñ‹Ðµ BGRA â€” Ð¼ÐµÐ½ÑÐµÐ¼ Ð¼ÐµÑÑ‚Ð°Ð¼Ð¸ ÐºÑ€Ð°ÑÐ½Ñ‹Ð¹ Ð¸ ÑÐ¸Ð½Ð¸Ð¹ ÐºÐ°Ð½Ð°Ð»Ñ‹.
        for (dst, src) in destination.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }

        self.update_layered()
    }

    /// ÐžÑ‚Ð¿Ñ€Ð°Ð²Ð»ÑÐµÑ‚ DIB-ÑÐµÐºÑ†Ð¸ÑŽ Ð² Ð¾ÐºÐ¾Ð½Ð½Ñ‹Ð¹ Ð¼ÐµÐ½ÐµÐ´Ð¶ÐµÑ€ Ñ Ð¿Ð¾Ð¿Ð¸ÐºÑÐµÐ»ÑŒÐ½Ð¾Ð¹ Ð°Ð»ÑŒÑ„Ð¾Ð¹.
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
            // ÐžÐºÐ½Ð¾ ÑÑ‚Ð¾Ð¸Ñ‚ Ñ€Ð¾Ð²Ð½Ð¾ Ð¿Ð¾ Ñ†ÐµÐ½Ñ‚Ñ€Ñƒ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð° (Ð¸Ð»Ð¸ Ð² ÐµÐ³Ð¾ ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ð°Ñ…).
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
            if !self.hook.is_invalid() {
                if let Err(error) = UnhookWindowsHookEx(self.hook) {
                    eprintln!("[overlay] UnhookWindowsHookEx: {error}");
                }
            }
        }
        SHOT_HWND.store(0, Ordering::Relaxed);
    }
}

/// ÐžÐºÐ¾Ð½Ð½Ð°Ñ Ð¿Ñ€Ð¾Ñ†ÐµÐ´ÑƒÑ€Ð°: Ð¾Ð±Ñ€Ð°Ð±Ð°Ñ‚Ñ‹Ð²Ð°ÐµÑ‚ Ð³Ð¾Ñ€ÑÑ‡Ð¸Ðµ ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸, Ð²Ñ‹ÑÑ‚Ñ€ÐµÐ», ÐºÐ°Ð´Ñ€Ñ‹
/// Ð°Ð½Ð¸Ð¼Ð°Ñ†Ð¸Ð¸, ÑÐ¸Ð³Ð½Ð°Ð» Ð¾Ð±Ð½Ð¾Ð²Ð»ÐµÐ½Ð¸Ñ, ÑÐ¼ÐµÐ½Ñƒ Ñ€Ð°Ð·Ñ€ÐµÑˆÐµÐ½Ð¸Ñ Ð¸ Ð·Ð°Ð²ÐµÑ€ÑˆÐµÐ½Ð¸Ðµ.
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
        msg if msg == WM_REFRESH => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state.is_null() {
                if let Err(error) = (*state).refresh() {
                    eprintln!("[overlay] update: {error:#}");
                }
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            // Ð˜Ð³Ñ€Ð° Ð¸Ð»Ð¸ Ð¿Ð¾Ð»ÑŒÐ·Ð¾Ð²Ð°Ñ‚ÐµÐ»ÑŒ ÑÐ¼ÐµÐ½Ð¸Ð»Ð¸ Ñ€Ð°Ð·Ñ€ÐµÑˆÐµÐ½Ð¸Ðµ ÑÐºÑ€Ð°Ð½Ð° (Ð² Ñ‚Ð¾Ð¼ Ñ‡Ð¸ÑÐ»Ðµ Ð½Ð°
            // ÐºÐ°ÑÑ‚Ð¾Ð¼Ð½Ð¾Ðµ) Ð»Ð¸Ð±Ð¾ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€ ÑÐ¼ÐµÐ½Ð¸Ð» Ð¼Ð°ÑÑˆÑ‚Ð°Ð±. ÐŸÐµÑ€ÐµÑÑ‡Ð¸Ñ‚Ñ‹Ð²Ð°ÐµÐ¼ Ñ€Ð°ÑÐºÐ»Ð°Ð´ÐºÑƒ,
            // Ñ‡Ñ‚Ð¾Ð±Ñ‹ Ð¿Ñ€Ð¸Ñ†ÐµÐ» ÑÐ½Ð¾Ð²Ð° Ð±Ñ‹Ð» Ñ‚Ð¾Ñ‡Ð½Ð¾ Ð² Ñ†ÐµÐ½Ñ‚Ñ€Ðµ.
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

/// Ð’ÑÑ‘, Ñ‡Ñ‚Ð¾ Ð´Ð¾Ð»Ð¶Ð½Ð¾ Ð¶Ð¸Ñ‚ÑŒ, Ð¿Ð¾ÐºÐ° ÐºÑ€ÑƒÑ‚Ð¸Ñ‚ÑÑ message loop.
struct OverlaySetup {
    // ÐŸÐ¾Ñ€ÑÐ´Ð¾Ðº Ð¿Ð¾Ð»ÐµÐ¹ = Ð¿Ð¾Ñ€ÑÐ´Ð¾Ðº ÑƒÐ½Ð¸Ñ‡Ñ‚Ð¾Ð¶ÐµÐ½Ð¸Ñ: Ð¾ÐºÐ½Ð¾ Ð·Ð°ÐºÑ€Ñ‹Ð²Ð°ÐµÑ‚ÑÑ Ñ€Ð°Ð½ÑŒÑˆÐµ
    // GDI-Ñ€ÐµÑÑƒÑ€ÑÐ¾Ð², Ð° userdata Ð¾Ð±Ð½ÑƒÐ»ÑÐµÑ‚ÑÑ Ð² Drop Ñƒ WindowHandle.
    _window: WindowHandle,
    _class: ClassRegistration,
    state: Box<OverlayState>,
}

/// ÐŸÑƒÐ±Ð»Ð¸Ñ‡Ð½Ñ‹Ð¹ Ð´ÐµÑÐºÑ€Ð¸Ð¿Ñ‚Ð¾Ñ€ Ð¿Ð¾Ñ‚Ð¾ÐºÐ° Ð¾Ð²ÐµÑ€Ð»ÐµÑ. ÐŸÑ€Ð¸ ÑƒÐ½Ð¸Ñ‡Ñ‚Ð¾Ð¶ÐµÐ½Ð¸Ð¸ Ð¿Ð¾ÑÑ‹Ð»Ð°ÐµÑ‚ WM_QUIT
/// Ð¸ Ð´Ð¾Ð¶Ð¸Ð´Ð°ÐµÑ‚ÑÑ Ð·Ð°Ð²ÐµÑ€ÑˆÐµÐ½Ð¸Ñ Ð¿Ð¾Ñ‚Ð¾ÐºÐ°.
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

/// Ð—Ð°Ð¿ÑƒÑÐºÐ°ÐµÑ‚ Ð¿Ð¾Ñ‚Ð¾Ðº Ð¾Ð²ÐµÑ€Ð»ÐµÑ Ð¸ Ð¶Ð´Ñ‘Ñ‚, Ð¿Ð¾ÐºÐ° Ð¾Ð½ Ð¸Ð½Ð¸Ñ†Ð¸Ð°Ð»Ð¸Ð·Ð¸Ñ€ÑƒÐµÑ‚ÑÑ.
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

/// Ð¢ÐµÐ»Ð¾ Ð¿Ð¾Ñ‚Ð¾ÐºÐ° Ð¾Ð²ÐµÑ€Ð»ÐµÑ.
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

    // Ð¡Ñ‚Ð°Ð½Ð´Ð°Ñ€Ñ‚Ð½Ñ‹Ð¹ Ñ†Ð¸ÐºÐ» ÑÐ¾Ð¾Ð±Ñ‰ÐµÐ½Ð¸Ð¹ Ð¿Ð¾Ñ‚Ð¾ÐºÐ°.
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
                // Ð¡Ð¾Ð¾Ð±Ñ‰ÐµÐ½Ð¸Ñ, Ð¾Ñ‚Ð¿Ñ€Ð°Ð²Ð»ÐµÐ½Ð½Ñ‹Ðµ Ñ‡ÐµÑ€ÐµÐ· PostThreadMessageW (Ð³Ð¾Ñ€ÑÑ‡Ð¸Ðµ
                // ÐºÐ»Ð°Ð²Ð¸ÑˆÐ¸ Ð¸ ÑÐ¸Ð³Ð½Ð°Ð» Ð¾Ð±Ð½Ð¾Ð²Ð»ÐµÐ½Ð¸Ñ), Ð¸Ð¼ÐµÑŽÑ‚ hwnd = NULL Ð¸ Ð½Ðµ
                // Ð¿Ð¾Ð¿Ð°Ð´Ð°ÑŽÑ‚ Ð² window_proc â€” Ð¾Ð±Ñ€Ð°Ð±Ð°Ñ‚Ñ‹Ð²Ð°ÐµÐ¼ Ð¸Ñ… Ð¿Ñ€ÑÐ¼Ð¾ Ð·Ð´ÐµÑÑŒ.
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

/// Ð¡Ð¾Ð·Ð´Ð°Ñ‘Ñ‚ Ð¾ÐºÐ½Ð¾, GDI-Ñ€ÐµÑÑƒÑ€ÑÑ‹, Ð³Ð¾Ñ€ÑÑ‡ÑƒÑŽ ÐºÐ»Ð°Ð²Ð¸ÑˆÑƒ Ð¸ Ð¿Ð¾Ñ‚Ð¾Ðº-Ð½Ð°ÑÐ¾Ñ ÐºÐ°Ð½Ð°Ð»Ð°.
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

        // Ð Ð°Ð·Ð¼ÐµÑ€ Ð¸ Ð¿Ð¾Ð»Ð¾Ð¶ÐµÐ½Ð¸Ðµ Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð³Ð¾ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð°. Ð•ÑÐ»Ð¸ WinAPI Ð½Ðµ Ð¾Ñ‚Ð´Ð°Ð» Ð´Ð°Ð½Ð½Ñ‹Ðµ,
        // Ð¾Ñ‚ÐºÐ°Ñ‚Ñ‹Ð²Ð°ÐµÐ¼ÑÑ Ð½Ð° ÑÑ‚Ð°Ñ€Ñ‹Ð¹ ÑÐ¿Ð¾ÑÐ¾Ð± Ñ‡ÐµÑ€ÐµÐ· GetSystemMetrics.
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

        // ÐšÐ»Ð°Ð´Ñ‘Ð¼ ÑƒÐºÐ°Ð·Ð°Ñ‚ÐµÐ»ÑŒ Ð½Ð° ÑÐ¾ÑÑ‚Ð¾ÑÐ½Ð¸Ðµ Ð² userdata Ð¾ÐºÐ½Ð° â€” ÐµÐ³Ð¾ Ñ‡Ð¸Ñ‚Ð°ÐµÑ‚ window_proc.
        SetWindowLongPtrW(
            window.0,
            GWLP_USERDATA,
            (&mut *state) as *mut OverlayState as isize,
        );

        // ÐŸÐµÑ€Ð²Ð¸Ñ‡Ð½Ð°Ñ Ð¾Ñ‚Ñ€Ð¸ÑÐ¾Ð²ÐºÐ° Ð´Ð¾ ÑÑ‚Ð°Ñ€Ñ‚Ð° message loop.
        state.refresh()?;

        let thread_id = GetCurrentThreadId();
        spawn_pump(shared, receiver, thread_id)?;

        // Ð¡Ð¾Ð¾Ð±Ñ‰Ð°ÐµÐ¼ Ð¾ÑÐ½Ð¾Ð²Ð½Ð¾Ð¼Ñƒ Ð¿Ð¾Ñ‚Ð¾ÐºÑƒ, Ñ‡Ñ‚Ð¾ Ð¾Ð²ÐµÑ€Ð»ÐµÐ¹ Ð³Ð¾Ñ‚Ð¾Ð².
        let _ = ready.send(Ok(thread_id));

        Ok(OverlaySetup {
            _window: window,
            _class: class,
            state,
        })
    }
}

/// ÐŸÐ¾Ñ‚Ð¾Ðº, ÐºÐ¾Ñ‚Ð¾Ñ€Ñ‹Ð¹ Ð¿ÐµÑ€ÐµÐºÐ»Ð°Ð´Ñ‹Ð²Ð°ÐµÑ‚ Ð½Ð°ÑÑ‚Ñ€Ð¾Ð¹ÐºÐ¸ Ð¸Ð· ÐºÐ°Ð½Ð°Ð»Ð° Ð² Ð¾Ð±Ñ‰ÐµÐµ ÑÐ¾ÑÑ‚Ð¾ÑÐ½Ð¸Ðµ
/// Ð¸ Ð±ÑƒÐ´Ð¸Ñ‚ message loop ÑÐ¾Ð¾Ð±Ñ‰ÐµÐ½Ð¸ÐµÐ¼ WM_REFRESH.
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

/// Ð¡Ð¾Ð·Ð´Ð°Ñ‘Ñ‚ pixmap Ð·Ð°Ð´Ð°Ð½Ð½Ð¾Ð³Ð¾ Ñ€Ð°Ð·Ð¼ÐµÑ€Ð°.
fn new_pixmap(width: i32, height: i32) -> Result<Pixmap> {
    Pixmap::new(width.max(1) as u32, height.max(1) as u32)
        .ok_or_else(|| anyhow!("Pixmap::new({width}x{height}) Ð²ÐµÑ€Ð½ÑƒÐ» None"))
}

/// ÐŸÑ€ÐµÐ¾Ð±Ñ€Ð°Ð·ÑƒÐµÑ‚ Rust-ÑÑ‚Ñ€Ð¾ÐºÑƒ Ð² Ð½ÑƒÐ»ÑŒ-Ñ‚ÐµÑ€Ð¼Ð¸Ð½Ð¸Ñ€Ð¾Ð²Ð°Ð½Ð½ÑƒÑŽ UTF-16.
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
    fn borderless_mode_centers_crosshair() {
        let shifted = Crosshair {
            offset: (12.0, -8.0),
            ..Crosshair::default()
        };

        // Ð’ Ð¾Ð±Ñ‹Ñ‡Ð½Ð¾Ð¼ Ñ€ÐµÐ¶Ð¸Ð¼Ðµ ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ ÑÐ¾Ñ…Ñ€Ð°Ð½ÑÐµÑ‚ÑÑ.
        let normal = effective_crosshair(&shifted, false);
        assert_eq!(normal.offset, (12.0, -8.0));

        // Ð’ Borderless Windowed Ð¿Ñ€Ð¸Ñ†ÐµÐ» Ð¿Ñ€Ð¸Ð½ÑƒÐ´Ð¸Ñ‚ÐµÐ»ÑŒÐ½Ð¾ Ð¿Ð¾ Ñ†ÐµÐ½Ñ‚Ñ€Ñƒ ÑÐºÑ€Ð°Ð½Ð°.
        let centered = effective_crosshair(&shifted, true);
        assert_eq!(centered.offset, (0.0, 0.0));
        // ÐžÑÑ‚Ð°Ð»ÑŒÐ½Ñ‹Ðµ Ð½Ð°ÑÑ‚Ñ€Ð¾Ð¹ÐºÐ¸ Ð½Ðµ Ð¼ÐµÐ½ÑÑŽÑ‚ÑÑ, Ð¸ÑÑ…Ð¾Ð´Ð½Ð¾Ðµ ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ Ð½Ðµ Ñ‚ÐµÑ€ÑÐµÑ‚ÑÑ.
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
            assert_eq!(layout.side % 2, 0, "{w}x{h}: ÑÑ‚Ð¾Ñ€Ð¾Ð½Ð° Ð´Ð¾Ð»Ð¶Ð½Ð° Ð±Ñ‹Ñ‚ÑŒ Ñ‡Ñ‘Ñ‚Ð½Ð¾Ð¹");
            // Ð“Ð»Ð¾Ð±Ð°Ð»ÑŒÐ½Ð°Ñ ÐºÐ¾Ð¾Ñ€Ð´Ð¸Ð½Ð°Ñ‚Ð° Ñ†ÐµÐ½Ñ‚Ñ€Ð° Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð° = Ñ†ÐµÐ½Ñ‚Ñ€ Ð¼Ð¾Ð½Ð¸Ñ‚Ð¾Ñ€Ð°.
            let global_cx = layout.left as f32 + layout.draw_cx;
            let global_cy = layout.top as f32 + layout.draw_cy;
            assert!(
                (global_cx - w as f32 / 2.0).abs() < 1e-3,
                "{w}x{h}: Ñ†ÐµÐ½Ñ‚Ñ€ X = {global_cx}"
            );
            assert!(
                (global_cy - h as f32 / 2.0).abs() < 1e-3,
                "{w}x{h}: Ñ†ÐµÐ½Ñ‚Ñ€ Y = {global_cy}"
            );
            // Ð¦ÐµÐ½Ñ‚Ñ€ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð° Ð»ÐµÐ¶Ð¸Ñ‚ Ð²Ð½ÑƒÑ‚Ñ€Ð¸ Ð¾ÐºÐ½Ð°.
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

        // Ð’ borderless ÑÐ¼ÐµÑ‰ÐµÐ½Ð¸Ðµ Ð½Ðµ Ð´Ð¾Ð»Ð¶Ð½Ð¾ Ð²Ð»Ð¸ÑÑ‚ÑŒ Ð½Ð° Ñ€Ð°Ð·Ð¼ÐµÑ€ Ð¾ÐºÐ½Ð° Ð¸ Ð¿Ð¾Ð·Ð¸Ñ†Ð¸ÑŽ.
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
        // ÐžÐºÐ½Ð¾ Ð¿Ð¾Ð´ÑÑ‚Ñ€Ð°Ð¸Ð²Ð°ÐµÑ‚ÑÑ Ð¿Ð¾Ð´ Ñ€Ð°Ð·Ð¼ÐµÑ€ Ð¿Ñ€Ð¸Ñ†ÐµÐ»Ð° Ð² Ð¿Ð¸ÐºÑÐµÐ»ÑÑ…; Ð¼Ð¸Ð½Ð¸Ð¼Ð°Ð»ÑŒÐ½Ð°Ñ
        // ÑÑ‚Ð¾Ñ€Ð¾Ð½Ð° â€” 64 px, Ð¿Ð¾ÑÑ‚Ð¾Ð¼Ñƒ Ð½Ð° 1080p Ð¸ 1440p Ð¾Ð½Ð° Ð¼Ð¾Ð¶ÐµÑ‚ ÑÐ¾Ð²Ð¿Ð°Ð´Ð°Ñ‚ÑŒ,
        // Ð° Ð½Ð° 4K ÑÑ‚Ð°Ð½Ð¾Ð²Ð¸Ñ‚ÑÑ Ð±Ð¾Ð»ÑŒÑˆÐµ.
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
