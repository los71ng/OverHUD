// Do not show a console window in release builds — this is a GUI application.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Entry point: settings window (eframe/egui) + a separate overlay thread (WinAPI).
//!
//! * When the settings window closes, `eframe::run_native` returns control,
//!   after which `OverlayHandle` sends WM_QUIT to the overlay thread and waits
//!   for it to finish — the process terminates completely.
//! * The settings window first tries the wgpu renderer (DX12, including software
//!   WARP), and if it is unavailable on this graphics card/system, automatically
//!   restarts itself with OpenGL (glow). The overlay does not use the GPU at all.
//! * The size and position of the settings window are fitted to the work area
//!   of the primary monitor so the window opens centered at any
//!   resolution and does not slide under the taskbar.

mod config;
mod crosshair;
mod i18n;
mod overlay;
mod settings_ui;
mod theme;
mod tray;
mod update;

use anyhow::Context;
use config::RenderBackend;
use std::sync::{Arc, Mutex};

/// How much of the monitor work area the client area may occupy.
/// A small margin leaves breathing room around the window and keeps it off the edges.
const FIT_WIDTH: f32 = 0.94;
const FIT_HEIGHT: f32 = 0.93;
/// Minimum and maximum automatic interface scale.
const MIN_ZOOM: f32 = 0.65;
const MAX_ZOOM: f32 = 1.5;
/// Minimum window size in logical layout points (before scaling).
const MIN_LAYOUT_WIDTH: f32 = 360.0;
const MIN_LAYOUT_HEIGHT: f32 = 480.0;
/// Command-line argument prefix / environment variable for selecting the renderer.
const RENDERER_ARG_PREFIX: &str = "--renderer=";
const RENDERER_GLOW_ARG: &str = "--renderer=glow";
const RENDERER_ENV: &str = "CROSSHAIR_RENDERER";
/// "Show window now" argument (even when a normal launch starts in the tray).
const SHOW_WINDOW_ARG: &str = "--show-window";
/// Process marker for a process restarted because wgpu was unavailable.
const FALLBACK_CHILD_ENV: &str = "OVERHUD_FALLBACK_CHILD";
/// Process marker for a process started by Restart: it waits briefly for the
/// previous instance to exit and release the single-instance mutex.
const RESTART_CHILD_ENV: &str = "OVERHUD_RESTART_CHILD";

fn main() -> anyhow::Result<()> {
    // Important to do this before creating windows so the overlay and egui
    // use the same physical pixels on HiDPI monitors.
    enable_dpi_awareness();

    // Single instance: a second launch (for example, from a desktop shortcut
    // while the window is already hidden in the tray) simply shows the window of the
    // already running OverHUD. The fallback child process does not acquire the mutex:
    // its parent still holds it until the child exits.
    let _single_instance = if is_fallback_child() {
        None
    } else if is_restart_child() {
        // The instance being replaced is still exiting: wait for its mutex.
        match tray::acquire_single_instance_wait(std::time::Duration::from_secs(6)) {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => return Ok(()),
            Err(error) => {
                eprintln!("[tray] single instance check failed: {error:#}");
                None
            }
        }
    } else {
        match tray::acquire_single_instance() {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => return Ok(()),
            Err(error) => {
                eprintln!("[tray] single instance check failed: {error:#}");
                None
            }
        }
    };

    // Load profiles (or create Default on first launch / migration).
    let mut config = match config::load_config() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[config] {error:#} — using the default profile");
            config::AppConfig::default()
        }
    };

    // First launch (including an upgrade from an older version without the flag)
    // shows the regular window; all subsequent launches start directly in the tray.
    let first_run = !config.first_run_complete;
    if first_run {
        config.first_run_complete = true;
        if let Err(error) = config::save_config(&config) {
            eprintln!("[config] could not persist the first-run flag: {error:#}");
        }
    }
    let start_hidden = !(first_run
        || is_fallback_child()
        || std::env::args().any(|arg| arg == SHOW_WINDOW_ARG));

    // Language and theme are applied before creating the UI so the first frame
    // is rendered in the selected appearance immediately.
    i18n::set_language(config.language);
    theme::set_theme(config.theme);

    let presets = settings_ui::load_library_presets();
    let active_preset = config
        .active_preset
        .filter(|index| *index < presets.len());
    let initial = overlay::OverlaySettings {
        crosshair: config.active_crosshair().sanitized(),
        borderless_windowed: config.borderless_windowed,
        hotkeys: config.hotkeys.clone(),
        presets,
        active_preset,
        rev: 0,
        positioning: false,
        position_px: (0.0, 0.0),
        position_pinned: false,
        position_bar: (0, 0, 0, 0),
    };
    let shared = Arc::new(Mutex::new(initial));
    let (tx, rx) = crossbeam_channel::unbounded();

    let overlay_handle = overlay::spawn(shared.clone(), rx).context("starting the overlay")?;

    let backend = requested_backend(config.renderer);
    let renderer = match backend {
        RenderBackend::OpenGl => eframe::Renderer::Glow,
        RenderBackend::Dx12 | RenderBackend::Vulkan => eframe::Renderer::Wgpu,
    };
    let result = run_ui(renderer, backend, &shared, &tx, config.clone(), start_hidden);

    match result {
        Ok(()) => {
            drop(overlay_handle);
            Ok(())
        }
        Err(error) if renderer == eframe::Renderer::Wgpu => {
            // wgpu failed to initialize (old graphics card/driver,
            // restricted session, etc.). Restart the settings window with OpenGL:
            // a new process is needed because winit's event loop cannot be
            // created twice in one process.
            eprintln!("[ui] wgpu renderer unavailable ({error}); restarting with OpenGL (glow)");
            drop(overlay_handle);
            relaunch_with_glow()?;
            Ok(())
        }
        Err(error) => {
            drop(overlay_handle);
            Err(anyhow::anyhow!("eframe error: {error}"))
        }
    }
}

/// Parses a renderer name from the CLI/environment (`dx12`, `vulkan`, `opengl`, `glow`).
fn parse_renderer_name(name: &str) -> Option<RenderBackend> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("dx12") || name.eq_ignore_ascii_case("d3d12") {
        Some(RenderBackend::Dx12)
    } else if name.eq_ignore_ascii_case("vulkan") || name.eq_ignore_ascii_case("vk") {
        Some(RenderBackend::Vulkan)
    } else if name.eq_ignore_ascii_case("opengl")
        || name.eq_ignore_ascii_case("glow")
        || name.eq_ignore_ascii_case("gl")
    {
        Some(RenderBackend::OpenGl)
    } else {
        None
    }
}

/// Which backend was requested for this process: CLI argument first, then the
/// environment variable, then the saved config value.
fn requested_backend(configured: RenderBackend) -> RenderBackend {
    if let Some(arg) = std::env::args()
        .find_map(|arg| arg.strip_prefix(RENDERER_ARG_PREFIX).map(str::to_owned))
    {
        if let Some(backend) = parse_renderer_name(&arg) {
            return backend;
        }
    }
    if let Ok(value) = std::env::var(RENDERER_ENV) {
        if let Some(backend) = parse_renderer_name(&value) {
            return backend;
        }
    }
    configured
}

/// Is this process a restart with OpenGL after wgpu failed?
fn is_fallback_child() -> bool {
    std::env::var(FALLBACK_CHILD_ENV)
        .map(|value| value == "1")
        .unwrap_or(false)
}

/// Is this process the fresh copy started by "Restart"?
fn is_restart_child() -> bool {
    std::env::var(RESTART_CHILD_ENV)
        .map(|value| value == "1")
        .unwrap_or(false)
}

/// Starts a fresh OverHUD process with the saved settings (Restart button in
/// Settings after a renderer change, and the tray "Restart" item). Renderer
/// overrides of the current process are not inherited, and the child opens
/// its settings window. The child waits for this process to exit and release
/// the single-instance mutex, so the caller must close the window right after.
pub fn spawn_restart_process() -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("could not determine the exe path")?;
    std::process::Command::new(exe)
        .arg(SHOW_WINDOW_ARG)
        .env_remove(RENDERER_ENV)
        .env_remove(FALLBACK_CHILD_ENV)
        .env(RESTART_CHILD_ENV, "1")
        .spawn()
        .context("could not start the restarted OverHUD process")?;
    Ok(())
}

/// Restarts the application with the OpenGL renderer (glow).
fn relaunch_with_glow() -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("could not determine the exe path")?;
    let status = std::process::Command::new(exe)
        .arg(RENDERER_GLOW_ARG)
        .arg(SHOW_WINDOW_ARG)
        .env(RENDERER_ENV, "glow")
        .env(FALLBACK_CHILD_ENV, "1")
        .status()
        .context("could not start the OpenGL fallback process")?;
    if !status.success() {
        eprintln!("[ui] fallback process exited with code {:?}", status.code());
    }
    Ok(())
}

/// Starts the settings window with the selected renderer.
///
/// `start_hidden` — a later (non-first) launch: the window is created hidden and
/// the app lives in the system tray until the user opens the window.
fn run_ui(
    renderer: eframe::Renderer,
    backend: RenderBackend,
    shared: &Arc<Mutex<overlay::OverlaySettings>>,
    tx: &crossbeam_channel::Sender<overlay::OverlaySettings>,
    config: config::AppConfig,
    start_hidden: bool,
) -> std::result::Result<(), String> {
    let layout = initial_window_layout();
    // The window size is specified in OS logical points (before DPI), and egui gets
    // its own zoom_factor. Together they produce the physical size
    // BASE × zoom × DPI with the layout BASE unchanged in egui points.
    let (width, height) = (layout.width, layout.height);
    let min_width = MIN_LAYOUT_WIDTH * layout.zoom;
    let min_height = MIN_LAYOUT_HEIGHT * layout.zoom;

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    // No preferences: any available graphics card will do (discrete,
    // integrated, or the software WARP adapter).
    wgpu_options.power_preference = eframe::wgpu::PowerPreference::None;
    wgpu_options.supported_backends = match backend {
        RenderBackend::Dx12 => eframe::wgpu::Backends::DX12,
        RenderBackend::Vulkan => eframe::wgpu::Backends::VULKAN,
        RenderBackend::OpenGl => eframe::wgpu::Backends::empty(),
    };

    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([width, height])
            .with_min_inner_size([min_width, min_height])
            // We draw the window title bar ourselves: native Windows "dark" title bars
            // are unavailable on some Win10 builds, while a custom title bar
            // looks equally clean in dark and light themes.
            .with_decorations(false)
            .with_resizable(true)
            .with_title("OverHUD")
            .with_icon(app_icon())
            .with_visible(!start_hidden),
        // eframe centers the window on the primary monitor; on the first frame
        // SettingsApp additionally aligns it to the work area.
        centered: true,
        renderer,
        wgpu_options,
        ..Default::default()
    };

    let shared = shared.clone();
    let tx = tx.clone();
    eframe::run_native(
        "OverHUD",
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(settings_ui::SettingsApp::new(
                cc,
                shared,
                tx,
                config,
                backend,
                start_hidden,
                layout.zoom,
            )))
        }),
    )
    .map_err(|error| format!("{error}"))
}

/// Window and taskbar icon: the OverHUD "OH" mark with a Santa hat.
fn app_icon() -> eframe::egui::IconData {
    const SIZE: u32 = 320;
    const RGBA: &[u8] = include_bytes!("../assets/logo.rgba");
    debug_assert_eq!(RGBA.len(), (SIZE * SIZE * 4) as usize);
    eframe::egui::IconData {
        rgba: RGBA.to_vec(),
        width: SIZE,
        height: SIZE,
    }
}

/// Final scale of the settings window: client area size in OS logical
/// points (which is also the window size) and zoom_factor for egui.
#[derive(Clone, Copy)]
struct WindowLayout {
    width: f32,
    height: f32,
    zoom: f32,
}

/// Chooses the interface scale to fit the primary monitor work area.
///
/// The base 1120×774 layout (including the custom title bar) in egui points
/// remains unchanged, while the window and the whole interface scale together:
/// at 1366×768 it shrinks slightly and fits entirely in height; at
/// 1600×900 and 1920×1080 it grows slightly; at 3440×1440 it hits the
/// reasonable limit of 1.5×, so elements do not become gigantic.
fn initial_window_layout() -> WindowLayout {
    let scale = dpi_scale().max(0.5);
    let (work_w, work_h) = match overlay::primary_work_area() {
        Some((_left, _top, w, h)) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => (1920.0 * scale, 1080.0 * scale),
    };
    window_layout_for(work_w, work_h, scale)
}

/// Chooses zoom for a given work area (in physical pixels) and
/// DPI scale. Kept separate so the layout can be tested.
fn window_layout_for(work_w: f32, work_h: f32, scale: f32) -> WindowLayout {
    const BASE_WIDTH: f32 = settings_ui::BASE_WIDTH;
    const BASE_HEIGHT: f32 = settings_ui::BASE_HEIGHT;

    let scale = scale.max(0.5);
    // Work area in OS logical points — the same units used for the
    // window size. DPI is already accounted for in work_w/work_h, so zoom does not
    // depend on it: at 150 % the window gets the same amount of space as at 100 %.
    let logical_w = work_w / scale;
    let logical_h = work_h / scale;
    let fit = (logical_w * FIT_WIDTH / BASE_WIDTH).min(logical_h * FIT_HEIGHT / BASE_HEIGHT);
    let zoom = fit.clamp(MIN_ZOOM, MAX_ZOOM);
    WindowLayout {
        width: BASE_WIDTH * zoom,
        height: BASE_HEIGHT * zoom,
        zoom,
    }
}

/// Primary monitor scale (96 DPI → 1.0).
fn dpi_scale() -> f32 {
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    unsafe {
        let dpi = GetDpiForSystem();
        if dpi > 0 {
            dpi as f32 / 96.0
        } else {
            1.0
        }
    }
}

/// Enables per-monitor DPI awareness v2.
///
/// If the mode is already set (for example, by a manifest), an error is expected —
/// then we additionally try system-DPI awareness so window and
/// overlay coordinates match on scaled monitors.
fn enable_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwareness, SetProcessDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, PROCESS_SYSTEM_DPI_AWARE,
    };

    unsafe {
        if let Err(error) =
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        {
            // If the context is already set by a manifest — error expected. But if
            // per-monitor v2 is unavailable, enable at least system-DPI awareness:
            // otherwise on scaled monitors the window and overlay compute
            // coordinates in different units and the crosshair drifts away from the center.
            eprintln!("[dpi] SetProcessDpiAwarenessContext: {error} — trying system-DPI awareness");
            if let Err(fallback) = SetProcessDpiAwareness(PROCESS_SYSTEM_DPI_AWARE) {
                eprintln!("[dpi] SetProcessDpiAwareness: {fallback}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renderer_names_parse_for_cli_and_env() {
        for (name, expected) in [
            ("dx12", RenderBackend::Dx12),
            ("D3D12", RenderBackend::Dx12),
            (" vulkan ", RenderBackend::Vulkan),
            ("VK", RenderBackend::Vulkan),
            ("opengl", RenderBackend::OpenGl),
            ("glow", RenderBackend::OpenGl),
            ("GL", RenderBackend::OpenGl),
        ] {
            assert_eq!(parse_renderer_name(name), Some(expected), "{name}");
        }
        assert_eq!(parse_renderer_name("metal"), None);
        assert_eq!(parse_renderer_name(""), None);
    }

    #[test]
    fn window_layout_fits_target_resolutions() {
        for (work_w, work_h) in [
            (1365.0_f32, 769.0_f32),
            (1366.0, 768.0),
            (1600.0, 900.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (3840.0, 2160.0),
        ] {
            let layout = window_layout_for(work_w, work_h, 1.0);
            assert!(
                layout.width <= work_w * FIT_WIDTH + 0.05,
                "{work_w}x{work_h}: width {} does not fit",
                layout.width
            );
            assert!(
                layout.height <= work_h * FIT_HEIGHT + 0.05,
                "{work_w}x{work_h}: height {} does not fit",
                layout.height
            );
            assert_eq!(layout.width, settings_ui::BASE_WIDTH * layout.zoom);
            assert_eq!(layout.height, settings_ui::BASE_HEIGHT * layout.zoom);
            assert!((MIN_ZOOM..=MAX_ZOOM).contains(&layout.zoom));
        }

        let small = window_layout_for(1366.0, 768.0, 1.0);
        assert!(small.zoom < 1.0 && small.zoom > MIN_ZOOM);
        let wide = window_layout_for(3440.0, 1440.0, 1.0);
        assert_eq!(wide.zoom, MAX_ZOOM);
    }

    #[test]
    fn window_layout_fits_high_dpi_work_areas() {
        for (work_w, work_h, dpi) in [
            (1920.0_f32, 1080.0_f32, 1.25_f32),
            (1920.0, 1080.0, 1.5),
            (2880.0, 1620.0, 1.5),
            (2560.0, 1440.0, 1.25),
            (3840.0, 2160.0, 2.0),
            (5120.0, 2880.0, 1.5),
        ] {
            let layout = window_layout_for(work_w, work_h, dpi);
            // The window is defined in OS logical points, so the physical size
            // equals width × DPI and must fit into the physical work area.
            let physical_w = layout.width * dpi;
            let physical_h = layout.height * dpi;
            assert!(
                physical_w <= work_w * FIT_WIDTH + 0.5,
                "{work_w}x{work_h}@{dpi}: physical width {physical_w} does not fit"
            );
            assert!(
                physical_h <= work_h * FIT_HEIGHT + 0.5,
                "{work_w}x{work_h}@{dpi}: physical height {physical_h} does not fit"
            );
        }
    }

    #[test]
    fn window_layout_clamps_zoom_for_tiny_and_huge_work_areas() {
        assert_eq!(window_layout_for(640.0, 480.0, 1.0).zoom, MIN_ZOOM);
        assert_eq!(window_layout_for(7680.0, 4320.0, 1.0).zoom, MAX_ZOOM);
        let min_window = window_layout_for(640.0, 480.0, 1.0);
        assert!((min_window.width - settings_ui::BASE_WIDTH * MIN_ZOOM).abs() < 0.01);
        assert!((min_window.height - settings_ui::BASE_HEIGHT * MIN_ZOOM).abs() < 0.01);
    }
}
