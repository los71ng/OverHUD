//! Поток оверлея: прозрачное click-through окно поверх всех окон,
//! которое рисует прицел через GDI layered window + tiny-skia.
//!
//! # Почему окно маленькое, а не во весь экран
//!
//! Оверлей создаёт компактное квадратное окно (степень двойки не нужна —
//! просто чётная сторона), центр которого совпадает с центром основного
//! монитора. Внутри окна прицел рисуется в точке, соответствующей точному
//! центру монитора (включая дробные координаты на нечётных разрешениях).
//! Это даёт:
//!
//! * точное центрирование на любом разрешении и в кастомных режимах;
//! * отсутствие зависимости от размера рабочего стола и DWM-масштабирования;
//! * высокую скорость: на каждое изменение перерисовывается лишь небольшой
//!   буфер, а не весь экран 4K;
//! * одинаковую работу на любой видеокарте — вызовы идут через GDI (CPU),
//!   без OpenGL/Vulkan/DirectX.
//!
//! Схема работы:
//! * основной поток (egui) меняет `Crosshair` и отправляет копию в канал;
//! * поток-«насос» принимает значения из канала и будит поток оверлея
//!   сообщением `WM_APP + 1`;
//! * поток оверлея живёт в стандартном WinAPI message loop, по сигналу
//!   пересчитывает раскладку, перерисовывает DIB-секцию и вызывает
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
/// Сигнал «настройки изменились, перерисуйся».
const WM_REFRESH: u32 = WM_APP + 1;
/// Сигнал от низкоуровневого хука мыши: был выстрел (ЛКМ/ПКМ).
const WM_SHOT: u32 = WM_APP + 2;
/// Минимальная сторона окна оверлея (чётная).
const MIN_OVERLAY_SIDE: i32 = 64;

// Идентификаторы глобальных горячих клавиш.
const HK_TOGGLE: i32 = 1;
const HK_CYCLE: i32 = 2;
const HK_NUDGE_LEFT: i32 = 4;
const HK_NUDGE_UP: i32 = 5;
const HK_NUDGE_RIGHT: i32 = 6;
const HK_NUDGE_DOWN: i32 = 7;

/// Таймер анимации (≈60 кадров в секунду, пока идёт импульс выстрела).
const TIMER_ANIM: usize = 1;
const TIMER_ANIM_MS: u32 = 16;

/// Состояние, которым окно настроек делится с потоком оверлея.
#[derive(Clone, Debug, Default)]
pub struct OverlaySettings {
    /// Текущий прицел (слои, видимость, смещение и т. д.).
    pub crosshair: Crosshair,
    /// Режим игры Borderless Windowed. Когда он включён, оверлей
    /// автоматически центрируется на экране, а смещение прицела игнорируется.
    pub borderless_windowed: bool,
    /// Горячие клавиши.
    pub hotkeys: HotkeyCfg,
    /// Пресеты библиотеки для переключения горячей клавишей.
    pub presets: Vec<Crosshair>,
    /// Индекс активного пресета (если выбран из библиотеки).
    pub active_preset: Option<usize>,
    /// Номер ревизии: увеличивается при каждом изменении, чтобы окно
    /// настроек замечало правки, сделанные оверлеем (цикл пресетов, сдвиг).
    pub rev: u64,
}

/// Последняя ошибка регистрации горячей клавиши (имя клавиши), чтобы окно
/// настроек могло показать уведомление. `None` — все клавиши заняты успешно.
static HOTKEY_FAILURE: Mutex<Option<String>> = Mutex::new(None);
static SHOT_HWND: AtomicIsize = AtomicIsize::new(0);

/// Возвращает имя клавиши, которую не удалось зарегистрировать последней.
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

/// Краткая информация об основном мониторе для окна настроек.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenInfo {
    pub width: i32,
    pub height: i32,
    /// Сколько физических пикселей приходится на одну условную единицу.
    pub unit_scale: f32,
}

/// Возвращает размер основного монитора и масштаб условных единиц.
pub fn primary_screen_info() -> Option<ScreenInfo> {
    let screen = primary_or_fallback()?;
    Some(ScreenInfo {
        width: screen.width,
        height: screen.height,
        unit_scale: Crosshair::unit_scale_for_height(screen.height),
    })
}

/// Рабочая область основного монитора (без панели задач) в физических
/// пикселях: `(left, top, width, height)`.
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

/// Блокировка общего состояния с восстановлением после отравления мьютекса.
///
/// Паника в одном потоке не должна ронять оверлей или окно настроек,
/// поэтому «отравленное» состояние используется дальше.
pub fn lock(shared: &Mutex<OverlaySettings>) -> MutexGuard<'_, OverlaySettings> {
    match shared.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            eprintln!("[state] mutex was poisoned — continuing with the last state");
            poisoned.into_inner()
        }
    }
}

/// Прицел для отрисовки с учётом режима Borderless Windowed.
///
/// В этом режиме смещение обнуляется, чтобы прицел всегда находился ровно
/// в центре экрана; сама настройка `offset` при этом не теряется.
fn effective_crosshair(crosshair: &Crosshair, borderless_windowed: bool) -> Crosshair {
    let mut draw = *crosshair;
    if borderless_windowed {
        draw.offset = (0.0, 0.0);
    }
    draw
}

/// Прямоугольник монитора в физических пикселях (координаты виртуального
/// рабочего стола).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScreenRect {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

impl ScreenRect {
    /// Актуальный прямоугольник основного монитора.
    ///
    /// `GetMonitorInfoW` в отличие от `GetSystemMetrics(SM_CXSCREEN)` отдаёт
    /// реальные координаты и размер монитора в виртуальном рабочем столе,
    /// поэтому крест остаётся в центре и после смены разрешения на кастомное.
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

    /// Запасной путь через `GetSystemMetrics`, если монитор не определился.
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

    /// Геометрический центр монитора в физических пикселях. Может быть
    /// дробным (например, 682.5 для ширины 1365).
    fn center_x(&self) -> f32 {
        self.left as f32 + self.width as f32 / 2.0
    }

    fn center_y(&self) -> f32 {
        self.top as f32 + self.height as f32 / 2.0
    }
}

/// Прямоугольник основного монитора: `GetMonitorInfoW`, а при ошибке —
/// запасной путь через `GetSystemMetrics`.
fn primary_or_fallback() -> Option<ScreenRect> {
    match ScreenRect::primary() {
        Ok(screen) => Some(screen),
        Err(error) => {
            eprintln!("[overlay] {error:#} — falling back to GetSystemMetrics");
            ScreenRect::fallback()
        }
    }
}

/// Раскладка окна оверлея: где оно стоит и куда рисовать центр прицела.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OverlayLayout {
    /// Сторона квадратного окна (всегда чётная).
    side: i32,
    /// Левый верхний угол окна в координатах виртуального рабочего стола.
    left: i32,
    top: i32,
    /// Центр прицела внутри pixmap окна (может быть дробным).
    draw_cx: f32,
    draw_cy: f32,
    /// Пикселей на условную единицу.
    scale: f32,
}

impl OverlayLayout {
    /// Считает раскладку под текущий монитор и прицел.
    ///
    /// Окно всегда центрируется по центру монитора; смещение прицела
    /// (если оно не отключено режимом Borderless Windowed) учитывается
    /// в размере окна и в позиции отрисовки.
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
        // Учитываем и анимацию (импульс выстрела), чтобы при анимации
        // прицел не обрезался краем окна.
        let extent_units = draw.extent_units_with_animation() + offset_reach;

        // +10 px запаса на сглаживание и округление.
        let half_side = (extent_units * scale + 10.0).ceil() as i32;
        let mut side = (half_side * 2).max(MIN_OVERLAY_SIDE);
        if side % 2 != 0 {
            side += 1;
        }
        side = side.min(MAX_OVERLAY_SIDE);

        let left = (screen.center_x() - side as f32 / 2.0).round() as i32;
        let top = (screen.center_y() - side as f32 / 2.0).round() as i32;

        // Точный центр монитора в локальных координатах окна.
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

/// RAII-обёртка над HWND: при уничтожении снимает userdata и закрывает окно.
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
        // Создаём невидимое окно; показываем его только после первой отрисовки,
        // чтобы не мигнуть прямоугольником.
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
            // Сначала обнуляем userdata, чтобы WM_DESTROY не обратился
            // к уже освобождённому состоянию.
            SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            if let Err(error) = DestroyWindow(self.0) {
                eprintln!("[overlay] DestroyWindow: {error}");
            }
        }
    }
}

/// RAII-обёртка регистрации класса окна.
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

/// Набор глобальных горячих клавиш оверлея.
///
/// Клавиши регистрируются без модификаторов (как обычные клавиши F8/F9
/// и стрелки). Если клавиша уже занята другой программой, она пропускается,
/// а имя занятой клавиши запоминается для уведомления в окне настроек.
struct HotkeyGuard {
    registered: Vec<i32>,
}

/// Пытается зарегистрировать одну клавишу по её имени.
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

    /// Перерегистрирует все клавиши под новую конфигурацию.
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

        // Стрелки нужны для сдвига прицела; если какая-то занята, просто
        // пропускаем её без уведомления.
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

/// Низкоуровневый хук мыши: замечает нажатия ЛКМ/ПКМ в любой игре и посылает
/// окну оверлея сообщение `WM_SHOT`, чтобы запустить импульс выстрела.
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

/// GDI-ресурсы оверлея: экранный DC, совместимый DC, DIB-секция и её буфер.
struct GdiResources {
    screen_dc: HDC,
    mem_dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
}

impl GdiResources {
    /// Создаёт DIB-секцию заданного размера.
    fn new(width: i32, height: i32) -> Result<Self> {
        unsafe {
            // Экранный DC нужен как база для совместимого DC.
            let screen_dc = GetDC(None);
            if screen_dc.is_invalid() {
                bail!("GetDC(None): {}", std::io::Error::last_os_error());
            }

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_invalid() {
                let _ = ReleaseDC(None, screen_dc);
                bail!("CreateCompatibleDC: {}", std::io::Error::last_os_error());
            }

            // 32-битная top-down DIB-секция: отрицательная высота означает,
            // что первая строка буфера соответствует верхней строке экрана.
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
            // Вернуть старый объект в DC перед удалением bitmap.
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

/// Состояние, доступное из оконной процедуры через GWLP_USERDATA.
struct OverlayState {
    hwnd: HWND,
    gdi: GdiResources,
    shared: Arc<Mutex<OverlaySettings>>,
    /// Базовый прицел из окна настроек.
    base: Crosshair,
    /// Отображаемый прицел.
    current: Crosshair,
    /// Включён ли режим Borderless Windowed (влияет на смещение).
    borderless_windowed: bool,
    /// Пресеты библиотеки для переключения горячей клавишей.
    presets: Vec<Crosshair>,
    /// Индекс активного пресета из библиотеки.
    active_preset: Option<usize>,
    /// Текущие горячие клавиши.
    hotkeys: HotkeyCfg,
    /// Зарегистрированные горячие клавиши.
    guard: HotkeyGuard,
    /// Низкоуровневый хук мыши для импульса выстрела.
    hook: HHOOK,
    /// Анимация: импульс выстрела.
    anim: AnimRuntime,
    /// Включён ли таймер анимации.
    timer_on: bool,
    /// Момент предыдущего тика анимации.
    last_tick: Option<Instant>,
    /// Переиспользуемый pixmap размером с окно оверлея.
    pixmap: Pixmap,
    /// Прямоугольник монитора в координатах виртуального рабочего стола.
    screen: ScreenRect,
    /// Текущая раскладка окна и центра прицела.
    layout: OverlayLayout,
    /// Показано ли окно сейчас.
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
            layout: OverlayLayout::compute(screen, &settings.crosshair, settings.borderless_windowed),
            shown: false,
        };
        state.current = state.displayed_crosshair();
        state.guard = HotkeyGuard::register_all(&state.hotkeys);

        // Хук мыши нужен только для импульса выстрела; если установить его
        // не удалось, оверлей продолжает работать без анимации выстрела.
        SHOT_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), instance, 0) } {
            Ok(hook) => state.hook = hook,
            Err(error) => eprintln!("[overlay] SetWindowsHookExW(WH_MOUSE_LL): {error}"),
        }
        Ok(state)
    }

    /// Прицел, который нужно показывать сейчас.
    fn displayed_crosshair(&self) -> Crosshair {
        self.base
    }

    /// Забирает актуальные настройки из общего состояния.
    fn sync_from_shared(&mut self) {
        let settings = lock(&self.shared).clone();
        let hotkeys_changed = settings.hotkeys != self.hotkeys;
        self.base = settings.crosshair;
        self.borderless_windowed = settings.borderless_windowed;
        self.presets = settings.presets;
        self.active_preset = settings.active_preset;
        self.hotkeys = settings.hotkeys;
        if hotkeys_changed {
            self.guard.apply(&self.hotkeys);
        }
        self.current = self.displayed_crosshair();
    }

    /// Синхронизация + применение видимости, перерисовка и таймер анимации.
    fn refresh(&mut self) -> Result<()> {
        self.sync_from_shared();
        let result = self.apply_visibility();
        self.sync_timer();
        result
    }

    /// Показывает/скрывает окно и при необходимости перерисовывает содержимое.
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

        // Разрешение или ориентация могли измениться (в том числе на
        // кастомные): заново определяем монитор и пересоздаём буфер.
        match primary_or_fallback() {
            Some(screen) => self.screen = screen,
            None => eprintln!("[overlay] could not determine the monitor size — keeping the previous one"),
        }

        let layout =
            OverlayLayout::compute(self.screen, &self.current, self.borderless_windowed);
        if layout.side != self.layout.side {
            // Сначала создаём новые ресурсы: при ошибке старые остаются рабочими.
            let gdi = GdiResources::new(layout.side, layout.side)?;
            let pixmap = new_pixmap(layout.side, layout.side)?;
            self.gdi = gdi;
            self.pixmap = pixmap;
        }
        self.layout = layout;

        // Сначала обновляем содержимое, потом показываем — без мигания.
        self.redraw()?;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        self.shown = true;

        // Возвращаем окно поверх всех и ставим точно по центру монитора.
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

    /// Включает или выключает таймер анимации в зависимости от того,
    /// идёт ли сейчас импульс выстрела.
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

    /// Один кадр анимации: продвигает время, перерисовывает прицел и
    /// останавливает таймер, когда анимация завершилась.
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

    /// Запускает импульс выстрела.
    fn trigger_shot(&mut self) {
        if !self.current.visible {
            return;
        }
        self.anim.trigger_shot();
        self.sync_timer();
    }

    /// Обрабатывает глобальную горячую клавишу по её идентификатору.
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

    /// Переключает видимость по горячей клавише и сохраняет флаг в общее
    /// состояние, чтобы переключатель в окне настроек оставался актуальным.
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

    /// Переключает активный пресет на следующий из библиотеки.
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

    /// Сдвигает прицел стрелками. В режиме Borderless Windowed сдвиг
    /// не применяется: прицел всегда остаётся в центре экрана.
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

    /// Рисует прицел в pixmap и переносит пиксели в DIB-буфер (RGBA -> BGRA).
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
        // SAFETY: буфер DIB имеет ровно side * side * 4 байт и жив,
        // пока жива GdiResources; pixmap имеет тот же размер.
        let destination = unsafe { std::slice::from_raw_parts_mut(self.gdi.bits, source.len()) };

        // tiny-skia отдаёт предумноженные RGBA, а layered window ждёт
        // предумноженные BGRA — меняем местами красный и синий каналы.
        for (dst, src) in destination.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }

        self.update_layered()
    }

    /// Отправляет DIB-секцию в оконный менеджер с попиксельной альфой.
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
            // Окно стоит ровно по центру монитора (или в его координатах).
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

/// Оконная процедура: обрабатывает горячие клавиши, выстрел, кадры
/// анимации, сигнал обновления, смену разрешения и завершение.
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
            // Игра или пользователь сменили разрешение экрана (в том числе на
            // кастомное) либо монитор сменил масштаб. Пересчитываем раскладку,
            // чтобы прицел снова был точно в центре.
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

/// Всё, что должно жить, пока крутится message loop.
struct OverlaySetup {
    // Порядок полей = порядок уничтожения: окно закрывается раньше
    // GDI-ресурсов, а userdata обнуляется в Drop у WindowHandle.
    _window: WindowHandle,
    _class: ClassRegistration,
    state: Box<OverlayState>,
}

/// Публичный дескриптор потока оверлея. При уничтожении посылает WM_QUIT
/// и дожидается завершения потока.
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

/// Запускает поток оверлея и ждёт, пока он инициализируется.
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

/// Тело потока оверлея.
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

    // Стандартный цикл сообщений потока.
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
                // Сообщения, отправленные через PostThreadMessageW (горячие
                // клавиши и сигнал обновления), имеют hwnd = NULL и не
                // попадают в window_proc — обрабатываем их прямо здесь.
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

/// Создаёт окно, GDI-ресурсы, горячую клавишу и поток-насос канала.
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

        // Размер и положение основного монитора. Если WinAPI не отдал данные,
        // откатываемся на старый способ через GetSystemMetrics.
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

        // Кладём указатель на состояние в userdata окна — его читает window_proc.
        SetWindowLongPtrW(
            window.0,
            GWLP_USERDATA,
            (&mut *state) as *mut OverlayState as isize,
        );

        // Первичная отрисовка до старта message loop.
        state.refresh()?;

        let thread_id = GetCurrentThreadId();
        spawn_pump(shared, receiver, thread_id)?;

        // Сообщаем основному потоку, что оверлей готов.
        let _ = ready.send(Ok(thread_id));

        Ok(OverlaySetup {
            _window: window,
            _class: class,
            state,
        })
    }
}

/// Поток, который перекладывает настройки из канала в общее состояние
/// и будит message loop сообщением WM_REFRESH.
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

/// Создаёт pixmap заданного размера.
fn new_pixmap(width: i32, height: i32) -> Result<Pixmap> {
    Pixmap::new(width.max(1) as u32, height.max(1) as u32)
        .ok_or_else(|| anyhow!("Pixmap::new({width}x{height}) вернул None"))
}

/// Преобразует Rust-строку в нуль-терминированную UTF-16.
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

        // В обычном режиме смещение сохраняется.
        let normal = effective_crosshair(&shifted, false);
        assert_eq!(normal.offset, (12.0, -8.0));

        // В Borderless Windowed прицел принудительно по центру экрана.
        let centered = effective_crosshair(&shifted, true);
        assert_eq!(centered.offset, (0.0, 0.0));
        // Остальные настройки не меняются, исходное смещение не теряется.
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
            assert_eq!(layout.side % 2, 0, "{w}x{h}: сторона должна быть чётной");
            // Глобальная координата центра прицела = центр монитора.
            let global_cx = layout.left as f32 + layout.draw_cx;
            let global_cy = layout.top as f32 + layout.draw_cy;
            assert!(
                (global_cx - w as f32 / 2.0).abs() < 1e-3,
                "{w}x{h}: центр X = {global_cx}"
            );
            assert!(
                (global_cy - h as f32 / 2.0).abs() < 1e-3,
                "{w}x{h}: центр Y = {global_cy}"
            );
            // Центр прицела лежит внутри окна.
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

        // В borderless смещение не должно влиять на размер окна и позицию.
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
        // Окно подстраивается под размер прицела в пикселях; минимальная
        // сторона — 64 px, поэтому на 1080p и 1440p она может совпадать,
        // а на 4K становится больше.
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
