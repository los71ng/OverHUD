// В релизной сборке не показываем консольное окно — это GUI-приложение.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Точка входа: окно настроек (eframe/egui) + отдельный поток оверлея (WinAPI).
//!
//! * При закрытии окна настроек `eframe::run_native` возвращает управление,
//!   после чего `OverlayHandle` посылает потоку оверлея WM_QUIT и дожидается
//!   его завершения — процесс закрывается целиком.
//! * Окно настроек сначала пробует рендерер wgpu (DX12, включая программный
//!   WARP), а если он недоступен на этой видеокарте/системе — автоматически
//!   перезапускает себя с OpenGL (glow). Оверлей вообще не использует GPU.
//! * Размер и позиция окна настроек подбираются под рабочую область
//!   основного монитора, чтобы окно открывалось по центру на любом
//!   разрешении и не уезжало под панель задач.

mod config;
mod crosshair;
mod i18n;
mod overlay;
mod settings_ui;
mod theme;
mod tray;
mod update;

use anyhow::Context;
use std::sync::{Arc, Mutex};

/// Желательный размер окна настроек в логических точках (96 DPI).
const BASE_WIDTH: f32 = 1120.0;
const BASE_HEIGHT: f32 = 740.0;
/// Аргумент командной строки / переменная окружения для выбора OpenGL.
const RENDERER_ARG: &str = "--renderer=glow";
const RENDERER_ENV: &str = "CROSSHAIR_RENDERER";
/// Аргумент «показать окно сейчас» (даже если обычный запуск стартует в трее).
const SHOW_WINDOW_ARG: &str = "--show-window";
/// Метка процесса, перезапущенного из-за недоступности wgpu.
const FALLBACK_CHILD_ENV: &str = "OVERHUD_FALLBACK_CHILD";

fn main() -> anyhow::Result<()> {
    // Важно сделать это до создания окон, чтобы оверлей и egui
    // использовали одинаковые физические пиксели на HiDPI-мониторах.
    enable_dpi_awareness();

    // Единственный экземпляр: повторный запуск (например, ярлыком с рабочего
    // стола, когда окно уже свёрнуто в трей) просто показывает окно уже
    // работающего OverHUD. Процесс-наследник после отката на OpenGL мьютекс
    // не занимает: его родитель ещё держит его до завершения дочернего.
    let _single_instance = if is_fallback_child() {
        None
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

    // Загружаем профили (или создаём Default при первом запуске / миграции).
    let mut config = match config::load_config() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[config] {error:#} — using the default profile");
            config::AppConfig::default()
        }
    };

    // Первый запуск (включая обновление со старой версии, где флага ещё нет)
    // показывает обычное окно; все последующие запуски стартуют сразу в трее.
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

    // Язык и тема применяются до создания интерфейса, чтобы первый кадр
    // сразу рисовался в выбранном оформлении.
    i18n::set_language(config.language);
    theme::set_theme(config.theme);

    let initial = overlay::OverlaySettings {
        crosshair: config.active_crosshair().sanitized(),
        borderless_windowed: config.borderless_windowed,
        aiming: false,
        hotkeys: config.hotkeys.clone(),
        presets: Vec::new(),
        active_preset: None,
        aim_crosshair: None,
        rev: 0,
    };
    let shared = Arc::new(Mutex::new(initial));
    let (tx, rx) = crossbeam_channel::unbounded();

    let overlay_handle = overlay::spawn(shared.clone(), rx).context("starting the overlay")?;

    let renderer = requested_renderer();
    let result = run_ui(renderer, &shared, &tx, config.clone(), start_hidden);

    match result {
        Ok(()) => {
            drop(overlay_handle);
            Ok(())
        }
        Err(error) if renderer == eframe::Renderer::Wgpu => {
            // wgpu не смог инициализироваться (старая видеокарта/драйвер,
            // урезанная сессия и т. п.). Перезапускаем окно настроек с OpenGL:
            // новый процесс нужен потому, что цикл событий winit нельзя
            // создать дважды в одном процессе.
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

/// Какой рендерер запрошен у этого процесса.
fn requested_renderer() -> eframe::Renderer {
    let by_env = std::env::var(RENDERER_ENV)
        .map(|value| value.eq_ignore_ascii_case("glow"))
        .unwrap_or(false);
    let by_arg = std::env::args().any(|arg| arg == RENDERER_ARG);
    if by_env || by_arg {
        eframe::Renderer::Glow
    } else {
        eframe::Renderer::Wgpu
    }
}

/// Этот процесс — повторный запуск с OpenGL после отказа wgpu?
fn is_fallback_child() -> bool {
    std::env::var(FALLBACK_CHILD_ENV)
        .map(|value| value == "1")
        .unwrap_or(false)
}

/// Перезапускает приложение с OpenGL-рендерером (glow).
fn relaunch_with_glow() -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("could not determine the exe path")?;
    let status = std::process::Command::new(exe)
        .arg(RENDERER_ARG)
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

/// Запускает окно настроек выбранным рендерером.
///
/// `start_hidden` — очередной (не первый) запуск: окно создаётся скрытым и
/// приложение живёт в системном трее, пока пользователь не откроет окно.
fn run_ui(
    renderer: eframe::Renderer,
    shared: &Arc<Mutex<overlay::OverlaySettings>>,
    tx: &crossbeam_channel::Sender<overlay::OverlaySettings>,
    config: config::AppConfig,
    start_hidden: bool,
) -> std::result::Result<(), String> {
    let (width, height) = initial_window_size();
    let min_width = 360.0_f32.min(width);
    let min_height = 480.0_f32.min(height);

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    // Без предпочтений: подойдёт любая доступная видеокарта (дискретная,
    // встроенная или программный адаптер WARP).
    wgpu_options.power_preference = eframe::wgpu::PowerPreference::None;

    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([width, height])
            .with_min_inner_size([min_width, min_height])
            .with_resizable(true)
            .with_title("OverHUD")
            .with_icon(app_icon())
            .with_visible(!start_hidden),
        // eframe центрирует окно на основном мониторе; на первом кадре
        // SettingsApp дополнительно выравнивает его по рабочей области.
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
                start_hidden,
            )))
        }),
    )
    .map_err(|error| format!("{error}"))
}

/// Иконка окна и панели задач: знак OverHUD «OH» с Санта-шляпой.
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

/// Начальный размер окна настроек в логических точках: 1120×740, но не
/// больше рабочей области монитора (с запасом на рамку и отступы).
fn initial_window_size() -> (f32, f32) {
    let scale = dpi_scale();
    match overlay::primary_work_area() {
        Some((_left, _top, work_w, work_h)) => {
            let max_width = ((work_w as f32 - 32.0) / scale).max(320.0);
            let max_height = ((work_h as f32 - 32.0) / scale).max(420.0);
            (BASE_WIDTH.min(max_width), BASE_HEIGHT.min(max_height))
        }
        None => (BASE_WIDTH, BASE_HEIGHT),
    }
}

/// Масштаб основного монитора (96 DPI → 1.0).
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

/// Включает per-monitor DPI awareness v2.
///
/// Если режим уже задан (например, манифестом), ошибка ожидаема — тогда
/// дополнительно пробуем system-DPI awareness, чтобы координаты окна
/// и оверлея совпадали на мониторах с масштабированием.
fn enable_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwareness, SetProcessDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, PROCESS_SYSTEM_DPI_AWARE,
    };

    unsafe {
        if let Err(error) =
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        {
            // Если контекст уже задан манифестом — ошибка ожидаема. Но если
            // per-monitor v2 недоступен, включаем хотя бы system-DPI awareness:
            // иначе на мониторах с масштабированием окно и оверлей считают
            // координаты в разных единицах и прицел уезжает от центра.
            eprintln!("[dpi] SetProcessDpiAwarenessContext: {error} — trying system-DPI awareness");
            if let Err(fallback) = SetProcessDpiAwareness(PROCESS_SYSTEM_DPI_AWARE) {
                eprintln!("[dpi] SetProcessDpiAwareness: {fallback}");
            }
        }
    }
}
