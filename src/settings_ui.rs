//! Дашборд OverHUD на eframe/egui.
//!
//! Вкладки:
//! * **My Library** — сохранённые прицелы (превью, Use / Edit / Export / Delete);
//! * **Designer** — живой редактор: все изменения сразу применяются к оверлею.
//!   Есть простой режим (форма + основные размеры) и расширенный (слои:
//!   векторные крест/Т-крест, точка, кольцо + растровый пиксель-арт 32×32,
//!   лучи, смещение, поворот и анимация выстрела);
//! * **Settings** — режим Borderless Windowed, масштабирование, горячие
//!   клавиши, оформление (светлая/тёмная тема, язык), обновления и сброс.
//!
//! Превью в Designer и в карточках библиотеки рисуется тем же движком
//! tiny-skia и тем же кодом ([`Crosshair::draw_at`]), что и оверлей, поэтому
//! цвет, яркость, прозрачность, зазор, лучи и анимация в редакторе совпадают
//! с тем, что видно на экране.
//!
//! Все размеры — в условных единицах (у.е.), а не в пикселях: 1 у.е. равна
//! 1 px на экране высотой 1080 px и пропорционально масштабируется на других
//! разрешениях.

use crate::config::{self, AppConfig};
use crate::crosshair::{
    AnimPose, AnimRuntime, CrossCfg, CrossShape, Crosshair, DotCfg, PixelArt, RingCfg, ART_SIZE,
    BRIGHTNESS_MAX, BRIGHTNESS_MIN, DEFAULT_BRIGHTNESS,
};
use crate::i18n::{self, t, tf, Language};
use crate::overlay::{self, OverlaySettings};
use crate::theme::{self, pal, Theme};
use crate::update;
use anyhow::Context;
use crossbeam_channel::Sender;
use eframe::egui;
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::mpsc::Receiver as StdReceiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetLocalTime;

// ---------------------------------------------------------------------------
// Размеры панелей и константы
// ---------------------------------------------------------------------------

/// Базовый размер окна настроек в точках egui (до автомасштаба).
/// Высота включает собственную полосу заголовка [`TITLE_BAR_HEIGHT`].
pub(crate) const BASE_WIDTH: f32 = 1120.0;
pub(crate) const BASE_HEIGHT: f32 = 774.0;
/// Высота собственной полосы заголовка (перетаскивание + кнопки окна).
const TITLE_BAR_HEIGHT: f32 = 34.0;

const RAIL_WIDE: f32 = 116.0;
const RAIL_NARROW: f32 = 78.0;
const TOP_HEIGHT: f32 = 60.0;
/// Минимальная ширина карточки библиотеки (аналог `minmax(280px, 1fr)`).
const CARD_MIN_WIDTH: f32 = 280.0;
/// Предпочтительный масштаб превью Designer: 3 пикселя на единицу.
const PREVIEW_MAX_ZOOM: f32 = 3.0;
/// Предпочтительный масштаб превью в карточках библиотеки.
const CARD_PREVIEW_MAX_ZOOM: f32 = 2.2;
/// Версия формата копируемых параметров прицела.
const COPY_FORMAT: &str = "crosshair-overlay";
const COPY_VERSION: u32 = 1;

/// Ограничивает значение диапазоном (аналог CSS `clamp()`).
fn clamp_value(value: f32, min: f32, max: f32) -> f32 {
    value.max(min).min(max)
}

/// Ширина левого рельса: уже на узких окнах.
fn rail_width(ctx: &egui::Context) -> f32 {
    if ctx.screen_rect().width() < 680.0 {
        RAIL_NARROW
    } else {
        RAIL_WIDE
    }
}

/// Горизонтальные отступы центральной области: 12 px на узких окнах, 22 px на широких.
fn content_padding(ctx: &egui::Context) -> f32 {
    clamp_value(ctx.screen_rect().width() * 0.02, 12.0, 22.0)
}

/// Узкая раскладка: шапка ужимается в одну строку с компактными кнопками.
fn narrow_layout(ctx: &egui::Context) -> bool {
    ctx.screen_rect().width() < 720.0
}

// ---------------------------------------------------------------------------
// Палитра в духе Discord/Steam
// ---------------------------------------------------------------------------

fn color_palette() -> [egui::Color32; 8] {
    [
        egui::Color32::from_rgb(0, 255, 127),
        egui::Color32::from_rgb(255, 255, 255),
        egui::Color32::from_rgb(255, 72, 72),
        egui::Color32::from_rgb(80, 220, 255),
        egui::Color32::from_rgb(255, 210, 80),
        egui::Color32::from_rgb(255, 120, 220),
        egui::Color32::from_rgb(255, 150, 60),
        egui::Color32::from_rgb(20, 20, 20),
    ]
}

// ---------------------------------------------------------------------------
// Старый формат Share/библиотеки (kind/thickness/gap/length/...) — только
// для чтения старых crosshairs.json и старых ссылок.
// ---------------------------------------------------------------------------

/// Тип старого простого прицела.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PresetKind {
    Cross,
    Dot,
    Ring,
}

/// Код типа (`cross` / `dot` / `ring`) → `PresetKind`.
fn preset_kind_from_code(code: &str) -> anyhow::Result<PresetKind> {
    match code {
        "cross" => Ok(PresetKind::Cross),
        "dot" => Ok(PresetKind::Dot),
        "ring" => Ok(PresetKind::Ring),
        other => anyhow::bail!(tf("unknown type «{}»", &[&other])),
    }
}

fn default_thickness() -> f32 {
    2.0
}

fn default_gap() -> f32 {
    3.0
}

fn default_length() -> f32 {
    5.0
}

fn default_color() -> Vec<u8> {
    vec![0, 255, 127, 255]
}

fn default_opacity() -> u8 {
    255
}

fn legacy_default_brightness() -> f32 {
    100.0
}

fn default_outline_enabled() -> bool {
    true
}

fn default_outline_color() -> Vec<u8> {
    vec![0, 0, 0, 255]
}

fn default_outline_thickness() -> f32 {
    0.5
}

fn default_dot_size() -> f32 {
    2.0
}

/// Старые поля ссылки Share и `crosshairs.json`.
#[derive(serde::Serialize, serde::Deserialize)]
struct SharePayload {
    #[serde(default)]
    name: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    kind: String,
    #[serde(default = "default_thickness")]
    thickness: f32,
    #[serde(default = "default_gap")]
    gap: f32,
    #[serde(default = "default_length")]
    length: f32,
    #[serde(default = "default_color")]
    color: Vec<u8>,
    #[serde(default = "default_opacity")]
    opacity: u8,
    #[serde(default = "legacy_default_brightness")]
    brightness: f32,
    #[serde(default = "default_outline_enabled")]
    outline: bool,
    #[serde(default = "default_outline_color")]
    outline_color: Vec<u8>,
    #[serde(default = "default_outline_thickness")]
    outline_thickness: f32,
    #[serde(default)]
    dot: bool,
    #[serde(default = "default_dot_size")]
    dot_size: f32,
}

/// Превращает старый простой пресет в полноценный [`Crosshair`].
fn crosshair_from_legacy_payload(payload: &SharePayload) -> anyhow::Result<Crosshair> {
    let kind = preset_kind_from_code(&payload.kind)?;

    if payload.color.len() != 4 {
        anyhow::bail!(t("color must have four RGBA channels"));
    }
    let red = payload.color[0];
    let green = payload.color[1];
    let blue = payload.color[2];
    let color = [red, green, blue, 255];

    // Старые записи могли содержать нули, отрицательные или нечисловые
    // размеры — подставляем безопасные значения, чтобы прицел не исчезал.
    let thickness = if payload.thickness.is_finite() && payload.thickness > 0.0 {
        payload.thickness
    } else {
        default_thickness()
    };
    let gap = if payload.gap.is_finite() && payload.gap >= 0.0 {
        payload.gap
    } else {
        default_gap()
    };
    let length = if !payload.length.is_finite() || payload.length < 0.0 {
        default_length()
    } else if kind == PresetKind::Cross && payload.length == 0.0 {
        default_length()
    } else {
        payload.length
    };

    let outline_color = if payload.outline_color.len() >= 3 {
        [
            payload.outline_color[0],
            payload.outline_color[1],
            payload.outline_color[2],
            255,
        ]
    } else {
        [0, 0, 0, 255]
    };
    let brightness = if payload.brightness.is_finite() {
        payload.brightness.clamp(BRIGHTNESS_MIN, BRIGHTNESS_MAX)
    } else {
        DEFAULT_BRIGHTNESS
    };
    let outline_thickness = if payload.outline_thickness.is_finite() {
        payload.outline_thickness.clamp(0.0, 10.0)
    } else {
        default_outline_thickness()
    };
    let dot_size = if payload.dot_size.is_finite() {
        payload.dot_size.clamp(0.5, 10.0)
    } else {
        default_dot_size()
    };

    let mut crosshair = Crosshair::default();
    crosshair.visible = true;
    crosshair.opacity = payload.opacity;
    crosshair.brightness = brightness;
    crosshair.outline = payload.outline;
    crosshair.outline_color = outline_color;
    crosshair.outline_thickness = outline_thickness;
    crosshair.cross = None;
    crosshair.dot = None;
    crosshair.ring = None;
    crosshair.art = None;

    // Отдельная точка в центре — независимый слой с собственным размером.
    let center_dot = payload.dot.then(|| DotCfg {
        radius: (dot_size / 2.0).max(0.25),
        color,
    });

    match kind {
        PresetKind::Cross => {
            crosshair.cross = Some(CrossCfg {
                shape: CrossShape::Cross,
                thickness,
                gap,
                top: true,
                bottom: true,
                left: true,
                right: true,
                len_top: length,
                len_bottom: length,
                len_left: length,
                len_right: length,
                color,
                round_caps: false,
            });
            crosshair.dot = center_dot;
        }
        PresetKind::Dot => {
            crosshair.dot = Some(DotCfg {
                radius: (thickness * 1.5).max(1.0),
                color,
            });
        }
        PresetKind::Ring => {
            crosshair.ring = Some(RingCfg {
                radius: length.max(1.0),
                thickness,
                color,
            });
            crosshair.dot = center_dot;
        }
    }

    Ok(crosshair.sanitized())
}

// ---------------------------------------------------------------------------
// Библиотека: новый формат хранит полный Crosshair
// ---------------------------------------------------------------------------

/// Один сохранённый пресет.
#[derive(Debug, Clone)]
struct SavedCrosshair {
    name: String,
    created: String,
    crosshair: Crosshair,
}

impl SavedCrosshair {
    /// JSON-представление: `{ "name", "created", "crosshair": { ... } }`.
    fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "created": self.created,
            "crosshair": self.crosshair,
        })
    }

    /// Читает как новый формат (`crosshair`), так и старый плоский пресет.
    fn from_json_value(value: serde_json::Value) -> anyhow::Result<Self> {
        if let Some(inner) = value.get("crosshair") {
            let name = value
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let created = value
                .get("created")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let crosshair: Crosshair =
                serde_json::from_value(inner.clone()).context(t("could not parse the crosshair"))?;
            return Ok(Self {
                name: if name.is_empty() {
                    t("Untitled").to_owned()
                } else {
                    name.to_owned()
                },
                created,
                crosshair: crosshair.sanitized(),
            });
        }

        // Старый плоский формат (kind/thickness/gap/...).
        let payload: SharePayload =
            serde_json::from_value(value).context(t("could not parse the old preset"))?;
        let crosshair = crosshair_from_legacy_payload(&payload)?;
        let name = payload.name.trim();
        Ok(Self {
            name: if name.is_empty() {
                t("Untitled").to_owned()
            } else {
                name.to_owned()
            },
            created: payload.created,
            crosshair,
        })
    }
}

/// Глобальный стейт библиотеки.
#[derive(Debug, Default)]
struct LibraryState {
    saved_crosshairs: Vec<SavedCrosshair>,
}


impl LibraryState {
    /// Библиотека при первом запуске пустая: никаких стартовых примеров.
    fn seeded() -> Self {
        Self {
            saved_crosshairs: Vec::new(),
        }
    }

    fn add(&mut self, preset: SavedCrosshair) {
        self.saved_crosshairs.push(preset);
    }

    fn remove(&mut self, index: usize) {
        if index < self.saved_crosshairs.len() {
            self.saved_crosshairs.remove(index);
        }
    }

    /// Путь к файлу библиотеки: `%APPDATA%\crosshair-overlay\crosshairs.json`.
    fn path() -> anyhow::Result<PathBuf> {
        let appdata = std::env::var("APPDATA")
            .context(t("the APPDATA environment variable is not set (Windows expected)"))?;
        Ok(PathBuf::from(appdata)
            .join("crosshair-overlay")
            .join("crosshairs.json"))
    }

    /// Читает библиотеку с диска; если файла ещё нет — создаёт стартовый набор.
    fn load() -> anyhow::Result<Self> {
        let path = Self::path()?;
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let library = Self::seeded();
                library
                    .save()
                    .context(t("could not write the starting library"))?;
                return Ok(library);
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| tf("could not read {}", &[&path.display().to_string()]));
            }
        };

        let mut library =
            Self::from_json(&text).with_context(|| tf("invalid file {}", &[&path.display().to_string()]))?;
        library.migrate_legacy_seed();
        Ok(library)
    }

    /// Убирает стартовые примеры, которые ставились в первых версиях.
    /// Пользовательские пресеты с другими именами не затрагиваются.
    fn migrate_legacy_seed(&mut self) {
        const EXAMPLES: [&str; 5] = [
            "Neon Cross",
            "Neon Fang",
            "Tiny Dot",
            "Frost Ring",
            "Tactical T",
        ];
        let before = self.saved_crosshairs.len();
        self.saved_crosshairs
            .retain(|item| !EXAMPLES.contains(&item.name.as_str()));
        if self.saved_crosshairs.len() != before {
            if let Err(error) = self.save() {
                eprintln!("[library] {error:#}");
            }
        }
    }

    /// Записывает библиотеку на диск через временный файл.
    fn save(&self) -> anyhow::Result<()> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .with_context(|| tf("could not create the directory {}", &[&dir.display().to_string()]))?;
        }

        let text = self.to_json()?;
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, text)
            .with_context(|| tf("could not write {}", &[&temp.display().to_string()]))?;
        fs::rename(&temp, &path)
            .with_context(|| tf("could not replace {}", &[&path.display().to_string()]))?;
        Ok(())
    }

    /// Разбирает JSON-массив прицелов (новый или старый формат каждого элемента).
    fn from_json(text: &str) -> anyhow::Result<Self> {
        let values: Vec<serde_json::Value> =
            serde_json::from_str(text).context(t("a JSON array of crosshairs was expected"))?;

        let mut saved_crosshairs = Vec::with_capacity(values.len());
        for (index, value) in values.into_iter().enumerate() {
            let preset = SavedCrosshair::from_json_value(value)
                .with_context(|| tf("crosshair #{}", &[&(index + 1).to_string()]))?;
            saved_crosshairs.push(preset);
        }
        Ok(Self { saved_crosshairs })
    }

    /// Сериализует библиотеку в читаемый JSON.
    fn to_json(&self) -> anyhow::Result<String> {
        let values: Vec<serde_json::Value> = self
            .saved_crosshairs
            .iter()
            .map(SavedCrosshair::to_json_value)
            .collect();
        serde_json::to_string_pretty(&values).context(t("could not serialize the library"))
    }
}

// ---------------------------------------------------------------------------
// Состояние вкладок и режимов редактора
// ---------------------------------------------------------------------------

/// Какая вкладка открыта в CentralPanel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewState {
    Library,
    Designer,
    Settings,
}

impl ViewState {
    fn label(self) -> &'static str {
        match self {
            Self::Library => t("My Library"),
            Self::Designer => t("Designer"),
            Self::Settings => t("Settings"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Library => Icon::Library,
            Self::Designer => Icon::Designer,
            Self::Settings => Icon::Settings,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    Library,
    Designer,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TitleButton {
    Minimize,
    Maximize,
    Close,
}

/// Состояние ручного перетаскивания окна за собственную полосу заголовка.
#[derive(Clone, Copy)]
struct WindowDragState {
    pointer: (i32, i32),
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

/// Направление изменения размера окна за край или угол.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ResizeEdge {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

/// Состояние ручного изменения размера окна за прозрачную рамку.
#[derive(Clone, Copy)]
struct WindowResizeState {
    edge: ResizeEdge,
    pointer: (i32, i32),
    rect: (i32, i32, i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DesignerMode {
    Simple,
    Advanced,
}

/// Точность ползунков Designer: в простом режиме крупный шаг, в расширенном —
/// очень мелкий, чтобы можно было точно подогнать каждый параметр.
#[derive(Clone, Copy)]
struct SliderPrecision {
    step: f64,
    decimals: usize,
}

impl DesignerMode {
    fn precision(self) -> SliderPrecision {
        match self {
            DesignerMode::Simple => SliderPrecision {
                step: 0.5,
                decimals: 1,
            },
            DesignerMode::Advanced => SliderPrecision {
                step: 0.0001,
                decimals: 4,
            },
        }
    }
}

/// Основная форма прицела в простом режиме.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SimpleKind {
    Cross,
    TCross,
    Dot,
    Ring,
    Art,
}

impl SimpleKind {
    const ALL: [SimpleKind; 5] = [
        SimpleKind::Cross,
        SimpleKind::TCross,
        SimpleKind::Dot,
        SimpleKind::Ring,
        SimpleKind::Art,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Cross => t("Cross"),
            Self::TCross => t("T-Cross"),
            Self::Dot => t("Dot"),
            Self::Ring => t("Ring"),
            Self::Art => t("Art"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArtTool {
    Brush,
    Eraser,
}

/// Определяет основную форму по включённым слоям.
fn simple_kind_of(crosshair: &Crosshair) -> SimpleKind {
    if let Some(cross) = &crosshair.cross {
        if cross.shape == CrossShape::T {
            SimpleKind::TCross
        } else {
            SimpleKind::Cross
        }
    } else if crosshair.ring.is_some() {
        SimpleKind::Ring
    } else if crosshair.art.is_some() {
        SimpleKind::Art
    } else if crosshair.dot.is_some() {
        SimpleKind::Dot
    } else {
        SimpleKind::Cross
    }
}

/// Переключает основную форму простого режима, не теряя рисунок (`art_backup`)
/// и цвет. Возвращает прицел с ровно одним основным векторным слоем.
fn apply_simple_kind_to(
    crosshair: &mut Crosshair,
    kind: SimpleKind,
    art_backup: &mut Option<PixelArt>,
) {
    let previous_kind = simple_kind_of(crosshair);
    let color = primary_rgba(crosshair);
    let center_dot = if previous_kind != SimpleKind::Dot {
        crosshair.dot
    } else {
        None
    };
    if let Some(art) = crosshair.art {
        *art_backup = Some(art);
    }

    let old_cross = crosshair.cross;
    let old_ring = crosshair.ring;
    let old_dot = crosshair.dot;

    crosshair.cross = None;
    crosshair.dot = None;
    crosshair.ring = None;
    crosshair.art = None;

    match kind {
        SimpleKind::Cross | SimpleKind::TCross => {
            let mut cfg = old_cross.unwrap_or_default();
            cfg.color = color;
            if kind == SimpleKind::TCross {
                cfg.shape = CrossShape::T;
                // У «Т» перекладина всегда сплошная (оба луча включены), а
                // ножка идёт вниз и заметно длиннее — иначе прицел выглядит
                // точкой или перевёрнутой буквой.
                cfg.top = false;
                cfg.bottom = true;
                cfg.left = true;
                cfg.right = true;
                cfg.len_bottom = cfg.len_bottom.max(12.0);
                cfg.len_left = cfg.len_left.max(16.0);
                cfg.len_right = cfg.len_right.max(16.0);
            } else {
                cfg.shape = CrossShape::Cross;
                if old_cross.map(|c| c.shape) == Some(CrossShape::T) {
                    // Возврат от «Т» к обычному кресту: «Т» хранила верхний
                    // луч выключенным, а нижний — удлинённым. Без сброса всех
                    // четырёх лучей крест оставался Т-образным (без верхнего
                    // луча) и выглядел «застрявшим» в режиме Т-креста.
                    let len = ((cfg.len_top + cfg.len_bottom + cfg.len_left + cfg.len_right) / 4.0)
                        .max(8.0);
                    cfg.top = true;
                    cfg.bottom = true;
                    cfg.left = true;
                    cfg.right = true;
                    cfg.len_top = len;
                    cfg.len_bottom = len;
                    cfg.len_left = len;
                    cfg.len_right = len;
                }
            }
            crosshair.cross = Some(cfg);
            crosshair.dot = center_dot;
        }
        SimpleKind::Ring => {
            let mut cfg = old_ring.unwrap_or_default();
            cfg.color = color;
            crosshair.ring = Some(cfg);
            crosshair.dot = center_dot;
        }
        SimpleKind::Dot => {
            let radius = old_dot
                .or(center_dot)
                .map(|dot| dot.radius)
                .unwrap_or(2.5);
            crosshair.dot = Some(DotCfg { radius, color });
        }
        SimpleKind::Art => {
            let mut art = art_backup.unwrap_or_default();
            if art.is_empty() {
                art.color = color;
            }
            crosshair.art = Some(art);
            crosshair.dot = center_dot;
        }
    }
}

// ---------------------------------------------------------------------------
// Кэш превью (одинаковый рендер для Designer и карточек)
// ---------------------------------------------------------------------------

struct PreviewSlot {
    sig: u64,
    tex: egui::TextureHandle,
}

/// Хэш состояния прицела и параметров рендера для кэша текстур.
fn preview_signature(crosshair: &Crosshair, tag: &str, width: u32, height: u32, scale: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{crosshair:?}").hash(&mut hasher);
    tag.hash(&mut hasher);
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    scale.to_bits().hash(&mut hasher);
    hasher.finish()
}

/// Рисует прицел на прозрачном фоне тем же кодом, что и оверлей.
fn render_preview_image(
    crosshair: &Crosshair,
    width: u32,
    height: u32,
    px_per_unit: f32,
) -> Option<egui::ColorImage> {
    let width = width.clamp(16, 2048);
    let height = height.clamp(16, 2048);
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    crosshair.draw_at(
        &mut pixmap,
        width as f32 / 2.0,
        height as f32 / 2.0,
        px_per_unit,
    );
    Some(egui::ColorImage::from_rgba_premultiplied(
        [width as usize, height as usize],
        pixmap.data(),
    ))
}

/// Прицел в том виде, в котором его реально рисует оверлей.
///
/// В Borderless Windowed смещение не применяется, поэтому превью тоже не
/// должно сдвигать прицел — иначе карточки и Designer показывают его не там,
/// где он окажется на экране.
fn preview_variant(crosshair: &Crosshair, borderless: bool) -> Crosshair {
    let mut preview = *crosshair;
    if borderless {
        preview.offset = (0.0, 0.0);
    }
    preview
}

/// Подбирает масштаб превью (пикселей на единицу), чтобы прицел целиком
/// помещался в область, но не был больше `max_zoom` (иначе мелкий крест
/// 2×10 единиц выглядел бы точкой).
fn preview_zoom(crosshair: &Crosshair, width: f32, height: f32, max_zoom: f32) -> f32 {
    let offset = if crosshair.offset.0.is_finite() {
        crosshair.offset.0.abs()
    } else {
        0.0
    }
    .max(if crosshair.offset.1.is_finite() {
        crosshair.offset.1.abs()
    } else {
        0.0
    });
    let extent = (crosshair.extent_units_with_animation() + offset).max(0.5);
    let fit = (width.min(height) * 0.43) / extent;
    fit.clamp(0.02, max_zoom)
}

// ---------------------------------------------------------------------------
// Цвета слоёв
// ---------------------------------------------------------------------------

/// Тот же цвет с заданной прозрачностью (0..=255).
fn with_alpha(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn rgb_of(color: [u8; 4]) -> egui::Color32 {
    egui::Color32::from_rgb(color[0], color[1], color[2])
}

fn rgba_of(color: egui::Color32) -> [u8; 4] {
    color.to_array()
}

/// Смешивает два цвета: `t = 0` — `a`, `t = 1` — `b`.
fn mix_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Цвет мягкой тени: чёрный в тёмной теме, прохладный сине-серый в светлой.
fn shadow_soft(alpha: u8) -> egui::Color32 {
    if theme::theme().is_dark() {
        egui::Color32::from_rgba_unmultiplied(0, 0, 0, alpha)
    } else {
        egui::Color32::from_rgba_unmultiplied(26, 52, 92, ((alpha as f32) * 0.85) as u8)
    }
}

/// Мягкое радиальное свечение: треугольный веер с цветом от `peak_alpha`
/// в центре до полной прозрачности на окружности радиуса `radius`.
/// В отличие от вложенных кругов градиент гладкий, без ступенек и колец.
fn paint_glow(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    color: egui::Color32,
    peak_alpha: u8,
) {
    if peak_alpha == 0 || radius <= 0.0 {
        return;
    }
    const SEGMENTS: usize = 48;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, with_alpha(color, peak_alpha));
    for index in 0..SEGMENTS {
        let angle = std::f32::consts::TAU * index as f32 / SEGMENTS as f32;
        let point = center + egui::vec2(angle.cos(), angle.sin()) * radius;
        // with_alpha(..., 0) даёт полностью прозрачный premultiplied-цвет,
        // поэтому к краю свечение плавно сходит на нет.
        mesh.colored_vertex(point, with_alpha(color, 0));
    }
    for index in 0..SEGMENTS {
        let next = (index + 1) % SEGMENTS;
        mesh.add_triangle(0, 1 + index as u32, 1 + next as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Мягкая тень под карточкой, нарисованной вручную (без egui::Frame).
fn paint_elevation(painter: &egui::Painter, rect: egui::Rect, rounding: f32) {
    for (spread, offset_y, alpha) in [(8.0_f32, 9.0_f32, 10_u8), (5.0, 6.0, 14), (2.0, 3.0, 22)] {
        let shadow_rect = rect.translate(egui::vec2(0.0, offset_y)).expand(spread);
        painter.rect_filled(
            shadow_rect,
            egui::Rounding::same(rounding + spread),
            shadow_soft(alpha),
        );
    }
}

fn card_shadow() -> egui::epaint::Shadow {
    let dark = theme::theme().is_dark();
    egui::epaint::Shadow {
        offset: egui::vec2(0.0, if dark { 10.0 } else { 8.0 }),
        blur: if dark { 28.0 } else { 24.0 },
        spread: 0.0,
        color: shadow_soft(if dark { 96 } else { 40 }),
    }
}

/// Единая «стеклянная» карточка приложения: скругление 16, тонкая рамка,
/// мягкая тень и внутренние отступы.
fn styled_card(inner_margin: egui::Margin) -> egui::Frame {
    egui::Frame::none()
        .fill(pal().card_bg)
        .rounding(egui::Rounding::same(16.0))
        .stroke(egui::Stroke::new(1.0_f32, pal().border))
        .shadow(card_shadow())
        .inner_margin(inner_margin)
}

/// Тонкий блик по верхней кромке карточки (заметен в тёмной теме).
fn paint_card_highlight(painter: &egui::Painter, rect: egui::Rect, rounding: f32) {
    if !theme::theme().is_dark() {
        return;
    }
    let y = rect.top() + 1.5;
    let inset = rounding + 2.0;
    painter.line_segment(
        [
            egui::pos2(rect.left() + inset, y),
            egui::pos2(rect.right() - inset, y),
        ],
        egui::Stroke::new(1.0_f32, pal().card_top),
    );
}

/// Заголовок карточки с акцентной полоской слева.
fn card_title(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (bar, _) = ui.allocate_exact_size(egui::vec2(4.0, 16.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(bar, egui::Rounding::same(2.0), pal().accent);
        ui.label(
            egui::RichText::new(title)
                .strong()
                .size(16.0)
                .color(pal().text),
        );
    });
}

/// Основной цвет прицела — цвет первого включённого слоя.
fn primary_color(crosshair: &Crosshair) -> egui::Color32 {
    if let Some(cross) = &crosshair.cross {
        rgb_of(cross.color)
    } else if let Some(dot) = &crosshair.dot {
        rgb_of(dot.color)
    } else if let Some(ring) = &crosshair.ring {
        rgb_of(ring.color)
    } else if let Some(art) = &crosshair.art {
        rgb_of(art.color)
    } else {
        pal().accent
    }
}

fn primary_rgba(crosshair: &Crosshair) -> [u8; 4] {
    rgba_of(primary_color(crosshair))
}

/// Красит все включённые слои в один цвет (общий пикер в редакторе).
fn set_all_colors(crosshair: &mut Crosshair, color: egui::Color32) {
    let rgba = rgba_of(color);
    if let Some(cross) = &mut crosshair.cross {
        cross.color = rgba;
    }
    if let Some(dot) = &mut crosshair.dot {
        dot.color = rgba;
    }
    if let Some(ring) = &mut crosshair.ring {
        ring.color = rgba;
    }
    if let Some(art) = &mut crosshair.art {
        art.color = rgba;
    }
}

/// Совпадают ли прицелы визуально (без учёта видимости).
fn same_visual(a: &Crosshair, b: &Crosshair) -> bool {
    let mut left = *a;
    let mut right = *b;
    left.visible = true;
    right.visible = true;
    left == right
}

// ---------------------------------------------------------------------------
// Импорт/экспорт параметров прицела (только параметры, без ссылок и дат)
// ---------------------------------------------------------------------------

/// Собирает JSON с параметрами прицела для копирования в буфер обмена.
fn encode_crosshair_payload(crosshair: &Crosshair) -> anyhow::Result<String> {
    let mut clean = crosshair.sanitized();
    clean.visible = true;
    let value = serde_json::json!({
        "format": COPY_FORMAT,
        "version": COPY_VERSION,
        "crosshair": clean,
    });
    serde_json::to_string(&value).context(t("could not serialize the crosshair parameters"))
}

/// Разбирает вставленный текст: JSON с параметрами, «голый» Crosshair,
/// старый пресет (kind/...) или старую ссылку/код Share (`?d=base64`).
/// Возвращает имя (для уведомления) и прицел.
fn parse_import_text(input: &str) -> anyhow::Result<(String, Crosshair)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        anyhow::bail!(t("Insert crosshair parameters"));
    }

    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return crosshair_from_value(value);
    }

    // Старый формат Share: ссылка с ?d=... или сам base64-код.
    if let Some(code) = extract_share_code(trimmed) {
        if let Ok(payload) = decode_share_payload(&code) {
            let crosshair = crosshair_from_legacy_payload(&payload)?;
            let name = if payload.name.trim().is_empty() {
                t("Imported crosshair").to_owned()
            } else {
                payload.name.trim().to_owned()
            };
            return Ok((name, crosshair));
        }
    }

    anyhow::bail!(t("Could not recognize crosshair parameters"))
}

/// Разбирает JSON-значение в [`Crosshair`]: обёртка `crosshair`, «голый»
/// прицел или старый плоский пресет.
fn crosshair_from_value(value: serde_json::Value) -> anyhow::Result<(String, Crosshair)> {
    if let Some(inner) = value.get("crosshair") {
        let crosshair: Crosshair = serde_json::from_value(inner.clone())
            .context(t("could not parse the crosshair parameters"))?;
        let name = value
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        return Ok((
            if name.is_empty() {
                t("Imported crosshair").to_owned()
            } else {
                name.to_owned()
            },
            crosshair.sanitized(),
        ));
    }

    let looks_like_crosshair = ["cross", "dot", "ring", "corners", "art", "opacity", "brightness"]
        .iter()
        .any(|key| value.get(*key).is_some());
    if looks_like_crosshair {
        let crosshair: Crosshair =
            serde_json::from_value(value).context(t("could not parse the crosshair parameters"))?;
        return Ok((t("Imported crosshair").to_owned(), crosshair.sanitized()));
    }

    // Старый плоский пресет (kind/thickness/gap/...).
    let payload: SharePayload =
        serde_json::from_value(value).context(t("JSON does not look like crosshair parameters"))?;
    let crosshair = crosshair_from_legacy_payload(&payload)?;
    let name = payload.name.trim();
    Ok((
        if name.is_empty() {
            t("Imported crosshair").to_owned()
        } else {
            name.to_owned()
        },
        crosshair,
    ))
}

// ---------------------------------------------------------------------------
// Разное
// ---------------------------------------------------------------------------

/// Переводит непрозрачность в процентах (100 — полностью видимый)
/// в альфу `Crosshair::opacity` (0..=255).
fn opacity_from_percent(percent: f32) -> u8 {
    let percent = percent.clamp(0.0, 100.0);
    (255.0 * percent / 100.0).round() as u8
}

/// Обратное преобразование: альфа 255 → 100 %, альфа 0 → 0 %.
fn opacity_percent(opacity: u8) -> f32 {
    (100.0 * opacity as f32 / 255.0).clamp(0.0, 100.0)
}

/// Текущая локальная дата в формате `ДД.ММ.ГГГГ`.
fn today_label() -> String {
    // SAFETY: GetLocalTime не принимает указателей и не может завершиться ошибкой.
    let time = unsafe { GetLocalTime() };
    format!("{:02}.{:02}.{}", time.wDay, time.wMonth, time.wYear)
}

/// URL-safe base64 без padding — тот же формат, что в старом `share.ts`.
/// Используется только тестами (в самом приложении параметры копируются
/// как обычный JSON).
#[cfg(test)]
fn base64_url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;

        out.push(ALPHABET[(first >> 2) as usize] as char);
        out.push(ALPHABET[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(third & 0b111111) as usize] as char);
        }
    }
    out
}

/// URL-safe base64 → байты (принимает также обычный base64 с `+`, `/`, `=`).
fn base64_url_decode(code: &str) -> anyhow::Result<Vec<u8>> {
    fn value_of(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'-' | b'+' => Some(62),
            b'_' | b'/' => Some(63),
            _ => None,
        }
    }

    let mut symbols = Vec::with_capacity(code.len());
    for byte in code.bytes() {
        if byte.is_ascii_whitespace() || byte == b'=' {
            continue;
        }
        let value = value_of(byte)
            .with_context(|| tf("invalid base64 character «{}»", &[&(byte as char).to_string()]))?;
        symbols.push(value);
    }

    anyhow::ensure!(symbols.len() % 4 != 1, t("base64 code length is invalid"));

    let mut out = Vec::with_capacity(symbols.len() / 4 * 3 + 2);
    for chunk in symbols.chunks(4) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;
        let fourth = chunk.get(3).copied().unwrap_or(0) as u32;

        out.push(((first << 2) | (second >> 4)) as u8);
        if chunk.len() > 2 {
            out.push((((second & 0b1111) << 4) | (third >> 2)) as u8);
        }
        if chunk.len() > 3 {
            out.push((((third & 0b11) << 6) | fourth) as u8);
        }
    }
    Ok(out)
}

/// Достаёт код `d` из ссылки или принимает его как есть.
fn extract_share_code(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    let marker = ["?d=", "&d="]
        .iter()
        .filter_map(|pattern| input.find(pattern).map(|index| (index, pattern.len())))
        .min_by_key(|(index, _)| *index);

    let code = match marker {
        Some((index, offset)) => input.get(index + offset..)?,
        None => input,
    };

    let code = code.split(['&', '#']).next().unwrap_or_default().trim();
    if code.is_empty() {
        None
    } else {
        Some(code.to_owned())
    }
}

/// Разбирает старый код Share: base64 → JSON → `SharePayload`.
fn decode_share_payload(code: &str) -> anyhow::Result<SharePayload> {
    if code.trim_start().starts_with('{') {
        let value: serde_json::Value =
            serde_json::from_str(code).context(t("JSON does not look like the old crosshair parameters"))?;
        return serde_json::from_value(value).context(t("JSON does not look like the old crosshair parameters"));
    }
    let bytes = base64_url_decode(code)?;
    let json = String::from_utf8(bytes).context(t("the code is damaged: the content is not JSON text"))?;
    if json.trim().is_empty() {
        anyhow::bail!(t("the code is empty"));
    }
    let payload: SharePayload =
        serde_json::from_str(&json).context(t("JSON does not look like the old crosshair parameters"))?;
    Ok(payload)
}

/// Копирует текст в системный буфер обмена.
fn copy_to_clipboard(text: &str) -> anyhow::Result<()> {
    let mut clipboard = arboard::Clipboard::new().context(t("could not open the clipboard"))?;
    clipboard
        .set_text(text.to_owned())
        .context(t("could not write to the clipboard"))?;
    Ok(())
}

/// Читает текст из системного буфера обмена.
fn read_clipboard() -> anyhow::Result<String> {
    let mut clipboard = arboard::Clipboard::new().context(t("could not open the clipboard"))?;
    clipboard
        .get_text()
        .context(t("there is no text in the clipboard"))
}

// ---------------------------------------------------------------------------
// Приложение
// ---------------------------------------------------------------------------

pub struct SettingsApp {
    view: ViewState,
    /// Текущий прицел — единственный источник правды для Designer и оверлея.
    crosshair: Crosshair,
    shared: Arc<Mutex<OverlaySettings>>,
    tx: Sender<OverlaySettings>,
    config: AppConfig,
    overlay_on: bool,
    note: String,
    note_hint: Option<String>,
    note_until: f64,
    dark_titlebar_done: bool,
    /// Тема, для которой уже применён заголовок окна (меняется вместе с темой).
    titlebar_theme: Option<Theme>,
    /// Глобальное состояние библиотеки (сохранённые прицелы).
    library: LibraryState,
    /// Индекс пресета, который сейчас применён к оверлею.
    active_preset: Option<usize>,
    save_dialog_open: bool,
    save_name: String,
    save_focus_done: bool,
    /// Текст параметров, который не удалось скопировать автоматически.
    copy_fallback: Option<String>,
    import_dialog_open: bool,
    import_text: String,
    import_error: Option<String>,
    import_focus_done: bool,
    designer_mode: DesignerMode,
    /// Инструмент рисования: кисть или ластик (ПКМ инвертирует).
    art_tool: ArtTool,
    /// Симметрия при рисовании (зеркало по обеим осям).
    art_symmetry: bool,
    /// Последняя клетка штриха для интерполяции линии мышью.
    art_last_cell: Option<(usize, usize)>,
    /// Последний непустой рисунок: не теряется при переключении формы.
    art_backup: Option<PixelArt>,
    /// Кэш большого превью Designer.
    preview_slot: Option<PreviewSlot>,
    /// Кэш превью карточек библиотеки по индексу.
    card_previews: HashMap<usize, PreviewSlot>,
    /// Канал фоновой проверки обновлений.
    update_rx: Option<StdReceiver<anyhow::Result<Option<update::UpdateInfo>>>>,
    /// Состояние проверки обновлений для вкладки Settings.
    update_state: UpdateState,
    /// Запущена ли текущая проверка вручную (тогда показываем уведомление).
    update_manual: bool,
    /// Поле горячей клавиши, ожидающее нажатия новой клавиши.
    hotkey_capture: Option<HotkeyField>,
    /// Ревизия общего состояния, уже учтённая в интерфейсе.
    overlay_rev: u64,
    /// Анимация живого превью в редакторе.
    anim: AnimRuntime,
    /// Момент предыдущего кадра анимации превью (секунды egui).
    anim_last_time: Option<f64>,
    /// Последняя показанная ошибка регистрации горячей клавиши.
    hotkey_failure_seen: Option<String>,
    /// Логотип OverHUD (растровый знак с Санта-шляпой) для шапки и рельса.
    logo_tex: Option<egui::TextureHandle>,
    /// Процедурный фон рабочей области (мрамор в светлой теме, дым в тёмной).
    ///
    /// Обе темы загружаются один раз при старте и живут до закрытия окна:
    /// пересоздавать текстуру при переключении темы нельзя — старая текстура
    /// освобождалась бы посреди кадра, и wgpu падал с ошибкой
    /// «Texture ... has been destroyed» на следующем submit.
    bg_tex: [Option<egui::TextureHandle>; 2],
    /// Контроллер системного трея (иконка, меню, быстрые действия).
    tray: Option<crate::tray::Tray>,
    /// Держит поток трея живым, пока открыто окно настроек.
    _tray_handle: Option<crate::tray::TrayHandle>,
    /// Это очередной запуск: окно должно остаться скрытым в трее.
    start_hidden: bool,
    /// Выход запрошен из меню трея: не отменяем закрытие окна.
    exiting: bool,
    /// Прокрутить вкладку Settings к карточке горячих клавиш.
    scroll_to_hotkeys: bool,
    /// Дескриптор главного окна для собственной рамки перетаскивания/ресайза.
    main_hwnd: Option<isize>,
    /// Активное перетаскивание окна за заголовок.
    window_drag: Option<WindowDragState>,
    /// Активное изменение размера окна за край/угол.
    window_resize: Option<WindowResizeState>,
}

/// Поле горячей клавиши, для которого сейчас идёт захват нажатия.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HotkeyField {
    Toggle,
    Cycle,
}

/// Состояние проверки обновлений.
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(update::UpdateInfo),
    Failed(String),
}

/// Размер и пиксели логотипа OverHUD (RGBA, без PNG-декодера в зависимостях).
const LOGO_SIZE: [usize; 2] = [320, 320];
const LOGO_RGBA: &[u8] = include_bytes!("../assets/logo.rgba");

/// Загружает логотип как текстуру egui. Если ассет повреждён, интерфейс
/// откатывается к векторному значку.
fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let expected = LOGO_SIZE[0] * LOGO_SIZE[1] * 4;
    if LOGO_RGBA.len() != expected {
        eprintln!(
            "[logo] assets/logo.rgba has {} bytes, expected {expected} — using vector fallback",
            LOGO_RGBA.len()
        );
        return None;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied(LOGO_SIZE, LOGO_RGBA);
    Some(ctx.load_texture(
        "overhud_logo",
        image,
        egui::TextureOptions::LINEAR,
    ))
}

/// Детерминированный шум для процедурного фона.
fn hash_noise(x: i32, y: i32) -> f32 {
    let mut h = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65_535.0
}

fn value_noise(x: f32, y: f32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let a = hash_noise(xi, yi);
    let b = hash_noise(xi + 1, yi);
    let c = hash_noise(xi, yi + 1);
    let d = hash_noise(xi + 1, yi + 1);
    let ab = a + (b - a) * u;
    let cd = c + (d - c) * u;
    ab + (cd - ab) * v
}

fn fbm(mut x: f32, mut y: f32) -> f32 {
    let mut value = 0.0;
    let mut amplitude = 0.5;
    for _ in 0..5 {
        value += amplitude * value_noise(x, y);
        x = x * 2.03 + 11.7;
        y = y * 2.01 + 7.3;
        amplitude *= 0.5;
    }
    value
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Генерирует мягкий мраморный/дымчатый фон рабочей области.
fn background_image(theme: Theme) -> egui::ColorImage {
    const W: usize = 320;
    const H: usize = 320;
    let (base, cloud, deep, glow) = match theme {
        Theme::Light => (
            [244.0, 247.0, 250.0],
            [224.0, 232.0, 241.0],
            [207.0, 219.0, 232.0],
            [236.0, 242.0, 248.0],
        ),
        Theme::Dark => (
            [5.0, 11.0, 20.0],
            [11.0, 25.0, 41.0],
            [17.0, 37.0, 58.0],
            [9.0, 22.0, 37.0],
        ),
    };
    let mut pixels = Vec::with_capacity(W * H);
    for y in 0..H {
        let v = y as f32 / (H - 1) as f32;
        for x in 0..W {
            let u = x as f32 / (W - 1) as f32;
            let n1 = fbm(u * 2.1 + 0.7, v * 2.1 + 1.9);
            let n2 = fbm(u * 4.3 + 4.1, v * 4.3 + 2.4);
            let n3 = fbm(u * 7.9 + 1.3, v * 7.9 + 6.2);
            let clouds = smoothstep(0.34, 0.82, n1 * 0.62 + n2 * 0.28 + n3 * 0.10);
            // Мягкое свечение в центре-слева, как облако на референсе.
            let dx = u - 0.56;
            let dy = v - 0.42;
            let halo = (1.0 - (dx * dx + dy * dy).sqrt() / 0.55).clamp(0.0, 1.0);
            let halo = halo * halo * 0.55;
            let mut color = mix(base, cloud, clouds * 0.72);
            color = mix(color, deep, smoothstep(0.62, 0.92, n2) * 0.30);
            color = mix(color, glow, halo);
            // Лёгкая мраморная прожилка.
            let vein = smoothstep(0.70, 0.92, n3) * 0.12;
            color = mix(color, deep, vein);
            pixels.push(egui::Color32::from_rgb(
                color[0].clamp(0.0, 255.0) as u8,
                color[1].clamp(0.0, 255.0) as u8,
                color[2].clamp(0.0, 255.0) as u8,
            ));
        }
    }
    egui::ColorImage {
        size: [W, H],
        pixels,
    }
}

fn load_background_texture(ctx: &egui::Context, theme: Theme) -> Option<egui::TextureHandle> {
    Some(ctx.load_texture(
        "overhud_background",
        background_image(theme),
        egui::TextureOptions::LINEAR,
    ))
}

/// Запускает проверку обновлений в фоновом потоке и возвращает канал с ответом.
fn spawn_update_check() -> StdReceiver<anyhow::Result<Option<update::UpdateInfo>>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(update::check_for_update());
    });
    rx
}

/// Имя клавиши egui в формате `config::vk_code` (`F8`, `A`, `Space`, …).
fn egui_key_name(key: egui::Key) -> Option<&'static str> {
    use egui::Key;
    Some(match key {
        Key::ArrowLeft => "Left",
        Key::ArrowUp => "Up",
        Key::ArrowRight => "Right",
        Key::ArrowDown => "Down",
        Key::Space => "Space",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::Insert => "Insert",
        Key::Delete => "Delete",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::F13 => "F13",
        Key::F14 => "F14",
        Key::F15 => "F15",
        Key::F16 => "F16",
        Key::F17 => "F17",
        Key::F18 => "F18",
        Key::F19 => "F19",
        Key::F20 => "F20",
        Key::F21 => "F21",
        Key::F22 => "F22",
        Key::F23 => "F23",
        Key::F24 => "F24",
        _ => return None,
    })
}

/// Текущие локальные дата и время для отметки последней проверки обновлений.
fn now_label() -> String {
    let time = unsafe { GetLocalTime() };
    format!(
        "{:02}.{:02}.{} {:02}:{:02}",
        time.wDay, time.wMonth, time.wYear, time.wHour, time.wMinute
    )
}

impl SettingsApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared: Arc<Mutex<OverlaySettings>>,
        tx: Sender<OverlaySettings>,
        config: AppConfig,
        start_hidden: bool,
        zoom: f32,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        // Масштаб задаётся до первой отрисовки: окно уже создано нужного
        // размера, а egui пересчитывает точки макета через zoom_factor.
        ctx.set_zoom_factor(zoom.clamp(0.5, 2.0));
        configure_style(ctx);

        let initial = overlay::lock(&shared).clone();
        let crosshair = initial.crosshair.sanitized();
        let overlay_on = crosshair.visible;
        let overlay_rev = initial.rev;
        let hotkey_failure_seen = overlay::last_hotkey_failure();

        // Библиотека с диска; при ошибке не падаем — стартуем со стартового
        // набора, а причину пишем в stderr.
        let library = match LibraryState::load() {
            Ok(library) => library,
            Err(error) => {
                eprintln!("[library] {error:#} — {}", tf("using the {} set", &[t("starting set")]));
                LibraryState::seeded()
            }
        };

        // Автоматическая проверка обновлений при запуске (если включена).
        let (update_rx, update_state) = if config.auto_update_check {
            (Some(spawn_update_check()), UpdateState::Checking)
        } else {
            (None, UpdateState::Idle)
        };

        let logo_tex = load_logo_texture(&cc.egui_ctx);
        let bg_tex = [
            load_background_texture(&cc.egui_ctx, Theme::Light),
            load_background_texture(&cc.egui_ctx, Theme::Dark),
        ];

        // Иконка в системном трее и её меню. Если трей не поднялся,
        // приложение продолжает работать как обычное окно.
        let (tray, tray_handle) = match crate::tray::spawn(shared.clone(), tx.clone()) {
            Ok(handle) => {
                let tray = handle.tray();
                (Some(tray), Some(handle))
            }
            Err(error) => {
                eprintln!("[tray] could not start the tray icon: {error:#}");
                (None, None)
            }
        };

        Self {
            view: ViewState::Library,
            art_backup: crosshair.art,
            crosshair,
            shared,
            tx,
            config,
            overlay_on,
            note: String::new(),
            note_hint: None,
            note_until: 0.0,
            dark_titlebar_done: false,
            titlebar_theme: None,
            library,
            active_preset: None,
            save_dialog_open: false,
            save_name: String::new(),
            save_focus_done: false,
            copy_fallback: None,
            import_dialog_open: false,
            import_text: String::new(),
            import_error: None,
            import_focus_done: false,
            designer_mode: DesignerMode::Simple,
            art_tool: ArtTool::Brush,
            art_symmetry: false,
            art_last_cell: None,
            preview_slot: None,
            card_previews: HashMap::new(),
            update_rx,
            update_state,
            update_manual: false,
            hotkey_capture: None,
            overlay_rev,
            anim: AnimRuntime::new(),
            anim_last_time: None,
            hotkey_failure_seen,
            logo_tex,
            bg_tex,
            tray,
            _tray_handle: tray_handle,
            start_hidden,
            exiting: false,
            scroll_to_hotkeys: false,
            main_hwnd: None,
            window_drag: None,
            window_resize: None,
        }
    }

    /// Свежие подписи меню трея на текущем языке и с актуальной библиотекой.
    fn tray_snapshot(&self) -> crate::tray::TraySnapshot {
        crate::tray::TraySnapshot {
            tooltip: "OverHUD".to_owned(),
            current_prefix: t("Current crosshair: {}").to_owned(),
            custom_name: t("Custom crosshair").to_owned(),
            default_name: t("Default crosshair").to_owned(),
            preset_names: self
                .library
                .saved_crosshairs
                .iter()
                .map(|saved| saved.name.clone())
                .collect(),
            hide_overlay: t("Hide overlay").to_owned(),
            show_overlay: t("Show overlay").to_owned(),
            next_preset: t("Next preset").to_owned(),
            open_window: t("Open OverHUD").to_owned(),
            open_hotkeys: t("Open hotkey settings").to_owned(),
            exit: t("Exit").to_owned(),
            header: "OverHUD".to_owned(),
        }
    }

    /// Публикует подписи меню в поток трея (если трей запущен).
    fn publish_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.set_snapshot(self.tray_snapshot());
        }
    }

    /// Сохраняет config.json, показывая уведомление при ошибке.
    fn persist_config_notify(&mut self, ctx: &egui::Context) -> bool {
        match self.persist_config() {
            Ok(()) => true,
            Err(error) => {
                eprintln!("[ui] {}", tf("could not save config.json: {}", &[&format!("{error:#}")]));
                self.notify_card(ctx, t("Could not save settings"), format!("{error}"));
                false
            }
        }
    }

    /// Запускает ручную проверку обновлений (если ещё не идёт).
    fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.update_rx.is_some() {
            return;
        }
        self.update_rx = Some(spawn_update_check());
        self.update_state = UpdateState::Checking;
        self.update_manual = true;
        ctx.request_repaint();
    }

    /// Забирает результат фоновой проверки обновлений, если он уже готов.
    fn poll_update(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.update_rx = None;
                let manual = self.update_manual;
                self.update_manual = false;
                match result {
                    Ok(Some(info)) => {
                        self.notify_card(
                            ctx,
                            tf("Update available: v{}", &[&info.version]),
                            tf("open the release page: {}", &[&info.url]),
                        );
                        self.update_state = UpdateState::Available(info);
                    }
                    Ok(None) => {
                        self.update_state = UpdateState::UpToDate;
                        if manual {
                            self.notify(ctx, t("You are up to date"));
                        }
                    }
                    Err(error) => {
                        let message = format!("{error:#}");
                        if manual {
                            self.notify(ctx, tf("Update check failed: {}", &[&message]));
                        }
                        self.update_state = UpdateState::Failed(message);
                    }
                }
                self.config.last_update_check = Some(now_label());
                // Ошибку сохранения здесь не показываем уведомлением, чтобы
                // не перекрыть сообщение о результате проверки.
                if let Err(error) = self.persist_config() {
                    eprintln!("[ui] config: {error:#}");
                }
                ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.update_rx = None;
                self.update_state = UpdateState::Failed(t("the update thread stopped").to_owned());
            }
        }
    }

    /// Переключает язык интерфейса и сохраняет выбор.
    fn apply_language(&mut self, ctx: &egui::Context, language: Language) {
        if self.config.language == language {
            return;
        }
        self.config.language = language;
        i18n::set_language(language);
        self.persist_config_notify(ctx);
        self.notify(ctx, t("Language changed"));
    }

    /// Переключает тему оформления, перекрашивает окно и сохраняет выбор.
    fn apply_theme(&mut self, ctx: &egui::Context, theme: Theme) {
        if self.config.theme == theme {
            return;
        }
        self.config.theme = theme;
        theme::set_theme(theme);
        configure_style(ctx);
        self.persist_config_notify(ctx);
    }

    /// Обрабатывает нажатие клавиши при захвате горячей клавиши.
    fn handle_hotkey_capture(&mut self, ctx: &egui::Context) {
        let Some(field) = self.hotkey_capture else {
            return;
        };
        let mut chosen: Option<Option<&'static str>> = None;
        ctx.input(|input| {
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    ..
                } = event
                {
                    if *key == egui::Key::Escape {
                        chosen = Some(None);
                        break;
                    }
                    if let Some(name) = egui_key_name(*key) {
                        chosen = Some(Some(name));
                        break;
                    }
                }
            }
        });
        let Some(result) = chosen else {
            ctx.request_repaint();
            return;
        };
        self.hotkey_capture = None;
        let Some(name) = result else {
            return;
        };
        let name = name.to_owned();
        match field {
            HotkeyField::Toggle => self.config.hotkeys.toggle_visible = name.clone(),
            HotkeyField::Cycle => self.config.hotkeys.cycle_preset = name.clone(),
        }
        self.config.hotkeys.normalize();
        self.persist_config_notify(ctx);
        self.push_overlay_settings();
        self.notify(ctx, tf("Hotkey «{}» registered", &[&name]));
    }

    /// Замечает изменения, сделанные оверлеем по горячим клавишам
    /// (цикл пресетов, сдвиг стрелками).
    fn poll_overlay_changes(&mut self, ctx: &egui::Context) {
        let (crosshair, active_preset, rev, changed) = {
            let shared = overlay::lock(&self.shared);
            let changed = shared.rev != self.overlay_rev;
            (
                shared.crosshair,
                shared.active_preset,
                shared.rev,
                changed,
            )
        };
        if changed {
            self.overlay_rev = rev;
            if crosshair != self.crosshair {
                self.crosshair = crosshair;
                self.art_backup = crosshair.art;
                self.art_last_cell = None;
            }
            self.active_preset = active_preset;
            self.overlay_on = crosshair.visible;
            if let Some(index) = active_preset {
                if let Some(item) = self.library.saved_crosshairs.get(index) {
                    self.notify(ctx, tf("Preset «{}» selected by hotkey", &[&item.name]));
                }
            }
            if let Some(tray) = &self.tray {
                tray.refresh_tooltip();
            }
        }
        // Уведомление о занятой горячей клавише (после регистрации в оверлее).
        let failure = overlay::last_hotkey_failure();
        if failure != self.hotkey_failure_seen {
            self.hotkey_failure_seen = failure.clone();
            if let Some(key) = failure {
                self.notify(
                    ctx,
                    tf(
                        "Hotkey «{}» is busy or invalid — another key is used or the key is skipped",
                        &[&key],
                    ),
                );
            }
        }
    }

    /// Показывает всплывающее уведомление на несколько секунд.
    fn notify(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.note = text.into();
        self.note_hint = None;
        self.note_until = ctx.input(|input| input.time) + 3.0;
        ctx.request_repaint();
    }

    /// Уведомление-карточка: жирный заголовок + серое мелкое пояснение.
    fn notify_card(
        &mut self,
        ctx: &egui::Context,
        title: impl Into<String>,
        hint: impl Into<String>,
    ) {
        self.note = title.into();
        self.note_hint = Some(hint.into());
        self.note_until = ctx.input(|input| input.time) + 3.0;
        ctx.request_repaint();
    }

    /// Текущее состояние для оверлея: прицел и режим Borderless Windowed.
    fn overlay_settings(&self) -> OverlaySettings {
        let presets: Vec<Crosshair> = self
            .library
            .saved_crosshairs
            .iter()
            .map(|saved| saved.crosshair.sanitized())
            .collect();
        let rev = overlay::lock(&self.shared).rev;
        OverlaySettings {
            crosshair: self.crosshair,
            borderless_windowed: self.config.borderless_windowed,
            hotkeys: self.config.hotkeys.clone(),
            presets,
            active_preset: self.active_preset,
            rev,
        }
    }

    /// Отправляет актуальные настройки в общее состояние и поток оверлея.
    fn push_overlay_settings(&mut self) {
        self.crosshair.visible = self.overlay_on;
        let settings = self.overlay_settings();
        self.overlay_rev = settings.rev;
        *overlay::lock(&self.shared) = settings.clone();
        if let Err(error) = self.tx.send(settings) {
            eprintln!("[ui] {}", tf("could not send settings to the overlay: {}", &[&error.to_string()]));
        }
        if let Some(tray) = &self.tray {
            tray.refresh_tooltip();
        }
    }

    /// Живое переключение видимости оверлея (не сохранение).
    fn set_overlay_visible(&mut self, visible: bool) {
        self.overlay_on = visible;
        self.crosshair.visible = visible;
        self.push_overlay_settings();
    }

    /// Сохраняет текущий прицел в активный профиль `config.json`.
    fn persist_config(&mut self) -> anyhow::Result<()> {
        if self.config.active_profile.is_empty()
            || !self.config.profiles.contains_key(&self.config.active_profile)
        {
            self.config.active_profile = self
                .config
                .profiles
                .keys()
                .min()
                .cloned()
                .unwrap_or_else(|| config::DEFAULT_PROFILE.to_owned());
        }
        let mut stored = self.crosshair.sanitized();
        stored.visible = self.overlay_on;
        self.config
            .profiles
            .insert(self.config.active_profile.clone(), stored);
        config::save_config(&self.config)
    }

    /// Включает/выключает режим Borderless Windowed, сохраняет флаг
    /// в `config.json` и сразу применяет центрирование в оверлее.
    fn set_borderless_windowed(&mut self, ctx: &egui::Context, enabled: bool) {
        let previous = self.config.borderless_windowed;
        if previous == enabled {
            return;
        }

        self.config.borderless_windowed = enabled;
        match self.persist_config() {
            Ok(()) => {
                self.push_overlay_settings();
                self.preview_slot = None;
                self.notify(
                    ctx,
                    if enabled {
                        t("Borderless Windowed mode enabled")
                    } else {
                        t("Borderless Windowed mode disabled")
                    },
                );
            }
            Err(error) => {
                // Если записать не удалось, возвращаем переключатель обратно,
                // чтобы интерфейс не расходился с файлом настроек.
                self.config.borderless_windowed = previous;
                eprintln!("[ui] {}", tf("could not save config.json: {}", &[&format!("{error:#}")]));
                self.notify_card(ctx, t("Could not save settings"), format!("{error}"));
            }
        }
    }

    /// Сбрасывает прицел и параметры оверлея к значениям по умолчанию.
    fn reset_all(&mut self, ctx: &egui::Context) {
        let visible = self.overlay_on;
        self.crosshair = Crosshair::default();
        self.crosshair.visible = visible;
        self.art_backup = None;
        self.art_last_cell = None;
        self.active_preset = None;
        self.config.borderless_windowed = true;
        match self.persist_config() {
            Ok(()) => self.notify_card(
                ctx,
                t("Settings reset"),
                t("crosshair and overlay options are back to defaults"),
            ),
            Err(error) => {
                eprintln!("[ui] could not save config.json: {error:#}");
                self.notify_card(ctx, t("Could not save settings"), format!("{error}"));
            }
        }
        self.push_overlay_settings();
    }

    /// Resets only the Designer crosshair (top-bar Reset button).
    fn reset_crosshair(&mut self, ctx: &egui::Context) {
        let before = self.crosshair;
        let visible = self.overlay_on;
        self.crosshair = Crosshair::default();
        self.crosshair.visible = visible;
        self.art_backup = None;
        self.art_last_cell = None;
        self.after_crosshair_change(before);
        self.notify(ctx, t("Crosshair reset to defaults"));
    }

    /// Реакция на любое изменение прицела в Designer: мгновенно обновляет
    /// оверлей и снимает отметку активного пресета, если прицел изменён.
    fn after_crosshair_change(&mut self, before: Crosshair) {
        // Запоминаем рисунок в любом виде, включая очищенный: иначе после
        // «Очистить» → переключить форму → вернуться возвращался старый рисунок.
        if let Some(art) = self.crosshair.art {
            self.art_backup = Some(art);
        }
        if self.crosshair != before {
            if let Some(index) = self.active_preset {
                let still_same = self
                    .library
                    .saved_crosshairs
                    .get(index)
                    .map(|item| same_visual(&item.crosshair, &self.crosshair))
                    .unwrap_or(false);
                if !still_same {
                    self.active_preset = None;
                }
            }
            self.push_overlay_settings();
        }
    }

    /// Переключает основную форму в простом режиме, сохраняя цвет и
    /// нарисованный рисунок (он лежит в `art_backup`).
    fn apply_simple_kind(&mut self, kind: SimpleKind) {
        apply_simple_kind_to(&mut self.crosshair, kind, &mut self.art_backup);
        self.art_last_cell = None;
    }

    // -----------------------------------------------------------------------
    // Библиотека
    // -----------------------------------------------------------------------

    /// Записывает библиотеку на диск. При ошибке показывает Toast.
    fn persist_library(&mut self, ctx: &egui::Context) -> bool {
        match self.library.save() {
            Ok(()) => true,
            Err(error) => {
                eprintln!("[library] {error:#}");
                self.notify(ctx, tf("Could not save the library: {}", &[&error.to_string()]));
                false
            }
        }
    }

    /// Загружает сохранённый пресет в Designer и сразу применяет к оверлею.
    fn edit_saved(&mut self, ctx: &egui::Context, index: usize) {
        let Some(item) = self.library.saved_crosshairs.get(index).cloned() else {
            return;
        };
        let mut next = item.crosshair.sanitized();
        next.visible = self.overlay_on;
        self.crosshair = next;
        self.art_backup = self.crosshair.art;
        self.art_last_cell = None;
        self.active_preset = Some(index);
        self.push_overlay_settings();
        self.view = ViewState::Designer;
        self.notify_card(
            ctx,
            tf("Edit «{}»", &[&item.name]),
            t("preset loaded into Designer and applied to the overlay"),
        );
    }

    /// Применяет сохранённый пресет к оверлею.
    fn use_saved(&mut self, ctx: &egui::Context, index: usize) {
        let Some(item) = self.library.saved_crosshairs.get(index).cloned() else {
            return;
        };
        let mut next = item.crosshair.sanitized();
        next.visible = true;
        self.crosshair = next;
        self.art_backup = self.crosshair.art;
        self.art_last_cell = None;
        self.overlay_on = true;
        self.active_preset = Some(index);
        self.push_overlay_settings();
        self.notify_card(
            ctx,
            tf("Using «{}»", &[&item.name]),
            t("crosshair applied to the overlay"),
        );
    }

    /// Экспортирует параметры сохранённого пресета в буфер обмена (JSON).
    fn export_saved(&mut self, ctx: &egui::Context, index: usize) {
        let Some(item) = self.library.saved_crosshairs.get(index).cloned() else {
            return;
        };
        match encode_crosshair_payload(&item.crosshair) {
            Ok(text) => match copy_to_clipboard(&text) {
                Ok(()) => self.notify_card(
                    ctx,
                    tf("Export «{}»", &[&item.name]),
                    t("crosshair parameters copied to clipboard as JSON"),
                ),
                Err(error) => {
                    eprintln!("[ui] clipboard: {error:#}");
                    self.copy_fallback = Some(text);
                }
            },
            Err(error) => self.notify(ctx, tf("Could not copy: {}", &[&error.to_string()])),
        }
    }

    /// Удаляет пресет из библиотеки.
    fn delete_saved(&mut self, ctx: &egui::Context, index: usize) {
        let Some(item) = self.library.saved_crosshairs.get(index) else {
            return;
        };
        let name = item.name.clone();
        self.library.remove(index);
        self.active_preset = match self.active_preset {
            Some(active) if active == index => None,
            Some(active) if active > index => Some(active - 1),
            other => other,
        };
        if self.persist_library(ctx) {
            self.push_overlay_settings();
            self.notify(ctx, tf("{} deleted from My Library", &[&name]));
        }
    }

    /// Сохраняет текущий прицел Designer в библиотеку.
    fn save_current_to_library(&mut self, ctx: &egui::Context) {
        let name = self.save_name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let mut crosshair = self.crosshair.sanitized();
        crosshair.visible = true;
        self.library.add(SavedCrosshair {
            name: name.clone(),
            created: today_label(),
            crosshair,
        });
        let new_index = self.library.saved_crosshairs.len() - 1;
        self.active_preset = Some(new_index);
        self.close_save_dialog();
        self.view = ViewState::Library;
        if self.persist_library(ctx) {
            self.push_overlay_settings();
            self.notify_card(
                ctx,
                tf("Saved «{}»", &[&name]),
                t("preset added to My Library"),
            );
        }
    }

    fn open_save_dialog(&mut self) {
        self.save_dialog_open = true;
        self.save_name.clear();
        self.save_focus_done = false;
    }

    fn close_save_dialog(&mut self) {
        self.save_dialog_open = false;
        self.save_name.clear();
        self.save_focus_done = false;
    }

    // -----------------------------------------------------------------------
    // Копирование и вставка параметров прицела
    // -----------------------------------------------------------------------

    /// Копирует в буфер только параметры прицела (JSON), без ссылок,
    /// названий и прочих лишних данных.
    fn copy_current(&mut self, ctx: &egui::Context) {
        match encode_crosshair_payload(&self.crosshair) {
            Ok(text) => match copy_to_clipboard(&text) {
                Ok(()) => self.notify_card(
                    ctx,
                    t("Crosshair parameters copied"),
                    t("only the crosshair settings are in the clipboard — paste them into Import"),
                ),
                Err(error) => {
                    eprintln!("[ui] clipboard unavailable: {error:#}");
                    self.copy_fallback = Some(text);
                }
            },
            Err(error) => self.notify(ctx, tf("Could not copy: {}", &[&error.to_string()])),
        }
    }

    fn open_import_dialog(&mut self) {
        self.import_dialog_open = true;
        self.import_text.clear();
        self.import_error = None;
        self.import_focus_done = false;
    }

    fn close_import_dialog(&mut self) {
        self.import_dialog_open = false;
        self.import_text.clear();
        self.import_error = None;
        self.import_focus_done = false;
    }

    /// Разбирает вставленный текст и применяет настройки к прицелу и оверлею.
    fn import_from_text(&mut self, ctx: &egui::Context) {
        let input = self.import_text.trim().to_owned();
        if input.is_empty() {
            self.import_error = Some(t("Insert crosshair parameters").to_owned());
            return;
        }

        match parse_import_text(&input) {
            Ok((name, mut crosshair)) => {
                crosshair.visible = self.overlay_on;
                self.crosshair = crosshair;
                self.art_backup = self.crosshair.art;
                self.art_last_cell = None;
                self.active_preset = None;
                self.push_overlay_settings();
                self.close_import_dialog();
                self.view = ViewState::Designer;
                self.notify_card(
                    ctx,
                    tf("Imported «{}»", &[&name]),
                    t("parameters applied and shown on the overlay"),
                );
            }
            Err(error) => {
                self.import_error = Some(format!("{error:#}"));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Панели
// ---------------------------------------------------------------------------

impl SettingsApp {
    #[cfg(windows)]
    fn window_hwnd(&self) -> Option<windows::Win32::Foundation::HWND> {
        self.main_hwnd
            .map(|raw| windows::Win32::Foundation::HWND(raw as *mut core::ffi::c_void))
    }

    /// Начинает перетаскивание окна за заголовок. Родной `StartDrag` у
    /// окна без системной рамки на Windows не двигает окно, поэтому
    /// перемещаем его сами через `SetWindowPos` по курсору мыши.
    #[cfg(windows)]
    fn begin_window_drag(&mut self, ctx: &egui::Context) {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_RESTORE};

        let Some(hwnd) = self.window_hwnd() else {
            return;
        };
        let Some(cursor) = win32_cursor_pos() else {
            return;
        };
        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        if maximized {
            // Потянули за заголовок развёрнутого окна — восстанавливаем его
            // и продолжаем движение так, чтобы курсор остался на заголовке.
            let Some(max_rect) = win32_window_rect(hwnd) else {
                return;
            };
            let max_width = (max_rect.2 - max_rect.0).max(1) as f32;
            let fraction_x = ((cursor.0 - max_rect.0) as f32 / max_width).clamp(0.08, 0.92);
            unsafe {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            if let Some(restored) = win32_window_rect(hwnd) {
                let width = (restored.2 - restored.0).max(1);
                let height = (restored.3 - restored.1).max(1);
                let ppp = ctx.pixels_per_point().max(0.5);
                let left = cursor.0 - (width as f32 * fraction_x).round() as i32;
                let top = cursor.1 - (TITLE_BAR_HEIGHT * 0.5 * ppp).round() as i32;
                win32_set_window_rect(hwnd, (left, top, left + width, top + height));
                self.window_drag = Some(WindowDragState {
                    pointer: cursor,
                    left,
                    top,
                    width,
                    height,
                });
            }
            return;
        }
        if let Some(rect) = win32_window_rect(hwnd) {
            self.window_drag = Some(WindowDragState {
                pointer: cursor,
                left: rect.0,
                top: rect.1,
                width: (rect.2 - rect.0).max(1),
                height: (rect.3 - rect.1).max(1),
            });
        }
    }

    #[cfg(windows)]
    fn update_window_drag(&mut self) {
        let (Some(state), Some(hwnd), Some(cursor)) =
            (self.window_drag, self.window_hwnd(), win32_cursor_pos())
        else {
            return;
        };
        let dx = cursor.0 - state.pointer.0;
        let dy = cursor.1 - state.pointer.1;
        if dx != 0 || dy != 0 {
            let left = state.left + dx;
            let top = state.top + dy;
            win32_set_window_rect(hwnd, (left, top, left + state.width, top + state.height));
        }
    }

    #[cfg(not(windows))]
    fn begin_window_drag(&mut self, _ctx: &egui::Context) {}

    #[cfg(not(windows))]
    fn update_window_drag(&mut self) {}

    /// Невидимые зоны захвата по краям и углам окна без системной рамки:
    /// меняют курсор и вручную изменяют размер окна через `SetWindowPos`.
    #[cfg(windows)]
    fn window_resize_handles(&mut self, ctx: &egui::Context) {
        if self.save_dialog_open || self.copy_fallback.is_some() || self.import_dialog_open {
            return;
        }
        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        if maximized {
            self.window_resize = None;
            return;
        }
        let Some(hwnd) = self.window_hwnd() else {
            return;
        };
        let screen = ctx.screen_rect();
        if screen.width() < 200.0 || screen.height() < 200.0 {
            return;
        }
        let edge = 6.0_f32;
        let corner = 11.0_f32;
        let (l, t, r, b) = (screen.left(), screen.top(), screen.right(), screen.bottom());
        use egui::CursorIcon;
        use ResizeEdge as E;
        let zones = [
            (
                E::NorthWest,
                egui::Rect::from_min_max(egui::pos2(l, t), egui::pos2(l + corner, t + corner)),
                CursorIcon::ResizeNwSe,
            ),
            (
                E::NorthEast,
                egui::Rect::from_min_max(egui::pos2(r - corner, t), egui::pos2(r, t + corner)),
                CursorIcon::ResizeNeSw,
            ),
            (
                E::SouthWest,
                egui::Rect::from_min_max(egui::pos2(l, b - corner), egui::pos2(l + corner, b)),
                CursorIcon::ResizeNeSw,
            ),
            (
                E::SouthEast,
                egui::Rect::from_min_max(egui::pos2(r - corner, b - corner), egui::pos2(r, b)),
                CursorIcon::ResizeNwSe,
            ),
            (
                E::North,
                egui::Rect::from_min_max(egui::pos2(l + corner, t), egui::pos2(r - corner, t + edge)),
                CursorIcon::ResizeVertical,
            ),
            (
                E::South,
                egui::Rect::from_min_max(egui::pos2(l + corner, b - edge), egui::pos2(r - corner, b)),
                CursorIcon::ResizeVertical,
            ),
            (
                E::West,
                egui::Rect::from_min_max(egui::pos2(l, t + corner), egui::pos2(l + edge, b - corner)),
                CursorIcon::ResizeHorizontal,
            ),
            (
                E::East,
                egui::Rect::from_min_max(egui::pos2(r - edge, t + corner), egui::pos2(r, b - corner)),
                CursorIcon::ResizeHorizontal,
            ),
        ];
        egui::Area::new(egui::Id::new("window_resize_handles"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                for (edge, rect, cursor) in zones {
                    let response = ui.interact(
                        rect,
                        ui.id().with(("window_resize_edge", edge as u8)),
                        egui::Sense::drag(),
                    );
                    if response.hovered() || response.dragged() {
                        ctx.set_cursor_icon(cursor);
                    }
                    if response.drag_started() {
                        if let (Some(pointer), Some(window_rect)) =
                            (win32_cursor_pos(), win32_window_rect(hwnd))
                        {
                            self.window_resize = Some(WindowResizeState {
                                edge,
                                pointer,
                                rect: window_rect,
                            });
                        }
                    }
                    if response.dragged() {
                        self.update_window_resize(ctx);
                    }
                    if response.drag_stopped() {
                        self.window_resize = None;
                    }
                }
            });
    }

    #[cfg(not(windows))]
    fn window_resize_handles(&mut self, _ctx: &egui::Context) {}

    #[cfg(windows)]
    fn update_window_resize(&mut self, ctx: &egui::Context) {
        let (Some(state), Some(hwnd), Some(cursor)) =
            (self.window_resize, self.window_hwnd(), win32_cursor_pos())
        else {
            return;
        };
        let dx = cursor.0 - state.pointer.0;
        let dy = cursor.1 - state.pointer.1;
        let ppp = ctx.pixels_per_point().max(0.5);
        let min_w = (crate::MIN_LAYOUT_WIDTH * ppp).round() as i32;
        let min_h = (crate::MIN_LAYOUT_HEIGHT * ppp).round() as i32;
        let (mut left, mut top, mut right, mut bottom) = state.rect;
        match state.edge {
            ResizeEdge::North => {
                top = (top + dy).min(bottom - min_h);
            }
            ResizeEdge::South => {
                bottom = (bottom + dy).max(top + min_h);
            }
            ResizeEdge::East => {
                right = (right + dx).max(left + min_w);
            }
            ResizeEdge::West => {
                left = (left + dx).min(right - min_w);
            }
            ResizeEdge::NorthEast => {
                top = (top + dy).min(bottom - min_h);
                right = (right + dx).max(left + min_w);
            }
            ResizeEdge::NorthWest => {
                top = (top + dy).min(bottom - min_h);
                left = (left + dx).min(right - min_w);
            }
            ResizeEdge::SouthEast => {
                right = (right + dx).max(left + min_w);
                bottom = (bottom + dy).max(top + min_h);
            }
            ResizeEdge::SouthWest => {
                left = (left + dx).min(right - min_w);
                bottom = (bottom + dy).max(top + min_h);
            }
        }
        if (left, top, right, bottom) != state.rect {
            win32_set_window_rect(hwnd, (left, top, right, bottom));
        }
    }

    /// Собственная полоса заголовка окна: логотип и название слева,
    /// перетаскивание за фон, двойной клик — развернуть/восстановить,
    /// кнопки «свернуть», «развернуть/восстановить» и «закрыть» справа.
    /// Рисуется в цветах активной темы, поэтому одинаково хорошо выглядит
    /// в тёмной и светлой теме независимо от настроек DWM в Windows.
    fn title_bar(&mut self, ctx: &egui::Context) {
        let dark = theme::theme().is_dark();
        let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
        let bar_fill = mix_color(pal().bg, pal().top_bg, 0.78);
        let bar_stroke = with_alpha(pal().border, if dark { 210 } else { 180 });

        egui::TopBottomPanel::top("window_title_bar")
            .exact_height(TITLE_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(bar_fill))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let painter = ui.painter();
                painter.line_segment(
                    [
                        egui::pos2(rect.left(), rect.bottom() - 0.5),
                        egui::pos2(rect.right(), rect.bottom() - 0.5),
                    ],
                    egui::Stroke::new(1.0_f32, bar_stroke),
                );

                let button_w = 46.0;
                let controls_w = button_w * 3.0;
                let drag_rect = egui::Rect::from_min_max(
                    rect.min,
                    egui::pos2(rect.right() - controls_w, rect.bottom()),
                );
                let drag = ui.interact(
                    drag_rect,
                    ui.id().with("window_title_drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    self.begin_window_drag(ctx);
                }
                if drag.dragged() {
                    self.update_window_drag();
                }
                if drag.drag_stopped() {
                    self.window_drag = None;
                }
                if drag.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }

                // Знак OverHUD, название и версия — по центру полосы.
                let cy = rect.center().y;
                let logo_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 23.0, cy),
                    egui::vec2(20.0, 20.0),
                );
                draw_logo(painter, logo_rect, pal().accent, self.logo_tex.as_ref());
                let title_galley = painter.layout_no_wrap(
                    "OverHUD".to_owned(),
                    egui::FontId::proportional(11.5),
                    mix_color(pal().text, pal().muted, 0.08),
                );
                let title_x = logo_rect.right() + 8.0;
                let title_w = title_galley.size().x;
                painter.galley(
                    egui::pos2(title_x, cy - title_galley.size().y * 0.5),
                    title_galley,
                    pal().text,
                );
                if rect.width() >= 520.0 {
                    let version_x = title_x + title_w + 9.0;
                    painter.line_segment(
                        [
                            egui::pos2(version_x, cy - 5.0),
                            egui::pos2(version_x, cy + 5.0),
                        ],
                        egui::Stroke::new(1.0_f32, with_alpha(pal().border, 180)),
                    );
                    painter.text(
                        egui::pos2(version_x + 9.0, cy),
                        egui::Align2::LEFT_CENTER,
                        format!("v{}", update::CURRENT_VERSION),
                        egui::FontId::proportional(9.0),
                        pal().muted_dim,
                    );
                }

                // Кнопки управления окном.
                let icon_idle = mix_color(pal().text, pal().muted, 0.35);
                let text_strong = pal().text;
                for (index, kind) in [
                    TitleButton::Minimize,
                    TitleButton::Maximize,
                    TitleButton::Close,
                ]
                .into_iter()
                .enumerate()
                {
                    let hit_rect = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - controls_w + index as f32 * button_w, rect.top()),
                        egui::vec2(button_w, rect.height()),
                    );
                    let response = ui.interact(
                        hit_rect,
                        ui.id().with(("window_title_button", index)),
                        egui::Sense::click(),
                    );
                    let hovered = response.hovered();
                    let pressed = response.is_pointer_button_down_on();
                    let visual_rect = hit_rect.shrink2(egui::vec2(4.0, 4.0));
                    let rounding = egui::Rounding::same(6.0);
                    match kind {
                        TitleButton::Close => {
                            if pressed {
                                painter.rect_filled(
                                    visual_rect,
                                    rounding,
                                    egui::Color32::from_rgb(158, 32, 32),
                                );
                            } else if hovered {
                                painter.rect_filled(
                                    visual_rect,
                                    rounding,
                                    egui::Color32::from_rgb(196, 43, 28),
                                );
                            }
                        }
                        _ => {
                            if pressed {
                                painter.rect_filled(
                                    visual_rect,
                                    rounding,
                                    with_alpha(pal().text, if dark { 26 } else { 22 }),
                                );
                            } else if hovered {
                                painter.rect_filled(
                                    visual_rect,
                                    rounding,
                                    with_alpha(pal().text, if dark { 16 } else { 12 }),
                                );
                            }
                        }
                    }
                    let icon_color = if matches!(kind, TitleButton::Close) && (hovered || pressed) {
                        egui::Color32::WHITE
                    } else if hovered {
                        text_strong
                    } else {
                        icon_idle
                    };
                    let stroke = egui::Stroke::new(1.35_f32, icon_color);
                    let c = hit_rect.center();
                    match kind {
                        TitleButton::Minimize => {
                            painter.line_segment(
                                [
                                    egui::pos2(c.x - 5.0, c.y + 0.5),
                                    egui::pos2(c.x + 5.0, c.y + 0.5),
                                ],
                                stroke,
                            );
                        }
                        TitleButton::Maximize => {
                            if maximized {
                                // Два наложенных окна: переднее и видимая часть заднего.
                                let front = egui::Rect::from_min_max(
                                    egui::pos2(c.x - 4.5, c.y - 1.5),
                                    egui::pos2(c.x + 2.5, c.y + 5.0),
                                );
                                painter.rect_stroke(front, egui::Rounding::same(1.0), stroke);
                                painter.line_segment(
                                    [
                                        egui::pos2(c.x - 2.0, c.y - 4.5),
                                        egui::pos2(c.x + 4.5, c.y - 4.5),
                                    ],
                                    stroke,
                                );
                                painter.line_segment(
                                    [
                                        egui::pos2(c.x + 4.5, c.y - 4.5),
                                        egui::pos2(c.x + 4.5, c.y + 2.0),
                                    ],
                                    stroke,
                                );
                            } else {
                                let box_rect = egui::Rect::from_min_max(
                                    egui::pos2(c.x - 4.5, c.y - 4.5),
                                    egui::pos2(c.x + 4.5, c.y + 4.5),
                                );
                                painter.rect_stroke(box_rect, egui::Rounding::same(1.0), stroke);
                            }
                        }
                        TitleButton::Close => {
                            let arm = 4.6;
                            painter.line_segment(
                                [
                                    egui::pos2(c.x - arm, c.y - arm),
                                    egui::pos2(c.x + arm, c.y + arm),
                                ],
                                stroke,
                            );
                            painter.line_segment(
                                [
                                    egui::pos2(c.x + arm, c.y - arm),
                                    egui::pos2(c.x - arm, c.y + arm),
                                ],
                                stroke,
                            );
                        }
                    }

                    if response.clicked() {
                        match kind {
                            TitleButton::Minimize => {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                            }
                            TitleButton::Maximize => {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                            }
                            TitleButton::Close => {
                                // Обычное закрытие окна: его перехватывает
                                // update() и прячет окно в трей, сохраняя настройки.
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    }
                    if hovered {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
            });
    }

    fn left_panel(&mut self, ctx: &egui::Context) {
        let mut next_view: Option<ViewState> = None;
        let rail = rail_width(ctx);
        let rail_pad = if rail < RAIL_WIDE { 6.0 } else { 10.0 };
        let dark = theme::theme().is_dark();

        egui::SidePanel::left("nav_rail")
            .exact_width(rail)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(pal().rail_bg)
                    .inner_margin(egui::Margin::symmetric(rail_pad, 14.0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();

                // Мягкое свечение в верхней части рельса.
                paint_glow(
                    ui.painter(),
                    egui::pos2(rect.center().x, rect.top() + 64.0),
                    170.0,
                    pal().glow,
                    if dark { 36 } else { 24 },
                );

                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(egui::vec2(52.0, 52.0), egui::Sense::hover());
                    draw_logo(
                        ui.painter(),
                        logo_rect,
                        pal().accent,
                        self.logo_tex.as_ref(),
                    );
                    ui.add_space(7.0);
                    ui.label(
                        egui::RichText::new("OVERHUD")
                            .size(8.2)
                            .strong()
                            .color(mix_color(pal().text, pal().muted, 0.45)),
                    );
                    ui.add_space(18.0);

                    for view in [ViewState::Library, ViewState::Designer, ViewState::Settings] {
                        if nav_button(ui, self.view == view, view.label(), view.icon()).clicked() {
                            next_view = Some(view);
                        }
                        ui.add_space(5.0);
                    }

                    // Прижимаем версию к низу рельса.
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        egui::Frame::none()
                            .fill(with_alpha(pal().accent, if dark { 14 } else { 8 }))
                            .rounding(egui::Rounding::same(9.0))
                            .inner_margin(egui::Margin::symmetric(9.0, 3.0))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!("v{}", update::CURRENT_VERSION))
                                        .size(8.5)
                                        .color(pal().muted),
                                );
                            });
                        ui.add_space(8.0);
                        let (line, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width().min(48.0), 1.0),
                            egui::Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(line, egui::Rounding::ZERO, pal().border);
                        ui.add_space(4.0);
                    });
                });

                ui.painter().line_segment(
                    [
                        egui::pos2(rect.right(), rect.top()),
                        egui::pos2(rect.right(), rect.bottom()),
                    ],
                    egui::Stroke::new(
                        1.0_f32,
                        with_alpha(pal().border, if dark { 200 } else { 180 }),
                    ),
                );
            });

        if let Some(view) = next_view {
            self.view = view;
        }
    }

    fn top_panel(&mut self, ctx: &egui::Context) {
        let mut toggle_clicked = false;
        let mut copy_clicked = false;
        let mut save_clicked = false;
        let mut reset_clicked = false;
        let mut import_clicked = false;

        let narrow = narrow_layout(ctx);
        let designer = self.view == ViewState::Designer;
        let show_copy = designer;
        let show_reset = designer;
        let show_save = designer;
        let show_insert = self.view == ViewState::Library;
        let dark = theme::theme().is_dark();
        let overlay_label = mix_color(pal().text, pal().muted, 0.35);

        egui::TopBottomPanel::top("top_bar")
            .exact_height(TOP_HEIGHT)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(pal().top_bg)
                    .inner_margin(egui::Margin::symmetric(18.0, 10.0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();

                let compact_top =
                    narrow || (designer && ctx.screen_rect().width() < 880.0);
                if compact_top {
                    let very_narrow = ctx.screen_rect().width() < 470.0;
                    ui.horizontal_centered(|ui| {
                        brand(ui, self.logo_tex.as_ref());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if show_insert && top_action(ui, t("Insert")).clicked() {
                                import_clicked = true;
                            }
                            if show_insert {
                                ui.add_space(6.0);
                            }
                            if show_copy && !very_narrow && top_action(ui, t("Copy")).clicked() {
                                copy_clicked = true;
                            }
                            if show_copy && !very_narrow {
                                ui.add_space(6.0);
                            }
                            if show_reset && !very_narrow && top_action(ui, t("Reset")).clicked() {
                                reset_clicked = true;
                            }
                            if show_reset && !very_narrow {
                                ui.add_space(6.0);
                            }
                            if show_save && !very_narrow && top_action(ui, t("Save to Library")).clicked() {
                                save_clicked = true;
                            }
                            if show_save && !very_narrow {
                                ui.add_space(6.0);
                            }
                            if toggle_pill(ui, self.overlay_on).clicked() {
                                toggle_clicked = true;
                            }
                        });
                    });
                } else {
                    ui.horizontal_centered(|ui| {
                        brand(ui, self.logo_tex.as_ref());
                        // Справа: действия текущей вкладки.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if show_insert && top_action(ui, t("Insert")).clicked() {
                                import_clicked = true;
                            }
                            if show_insert {
                                ui.add_space(6.0);
                            }
                            if show_copy && top_action(ui, t("Copy")).clicked() {
                                copy_clicked = true;
                            }
                            if show_copy {
                                ui.add_space(6.0);
                            }
                            if show_reset && top_action(ui, t("Reset")).clicked() {
                                reset_clicked = true;
                            }
                            if show_reset {
                                ui.add_space(6.0);
                            }
                            if show_save && top_action(ui, t("Save to Library")).clicked() {
                                save_clicked = true;
                            }
                        });
                    });

                    // Центр: переключатель оверлея в капсуле ровно по центру шапки.
                    let capsule = egui::Rect::from_center_size(rect.center(), egui::vec2(156.0, 38.0));
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(capsule)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        |ui| {
                            egui::Frame::none()
                                .fill(pal().card_bg)
                                .stroke(egui::Stroke::new(1.0_f32, pal().border))
                                .rounding(egui::Rounding::same(19.0))
                                .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 9.0;
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(t("Overlay").to_uppercase())
                                            .size(9.0)
                                            .strong()
                                            .color(if self.overlay_on {
                                                overlay_label
                                            } else {
                                                pal().muted_dim
                                            }),
                                    );
                                    if toggle_pill(ui, self.overlay_on).clicked() {
                                        toggle_clicked = true;
                                    }
                                });
                        },
                    );
                }

                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left(), rect.bottom()),
                        egui::pos2(rect.right(), rect.bottom()),
                    ],
                    egui::Stroke::new(
                        1.0_f32,
                        with_alpha(pal().border, if dark { 210 } else { 190 }),
                    ),
                );
            });

        if toggle_clicked {
            let visible = !self.overlay_on;
            self.set_overlay_visible(visible);
            self.notify(
                ctx,
                if visible {
                    t("Overlay enabled")
                } else {
                    t("Overlay hidden")
                },
            );
        }
        if copy_clicked {
            self.copy_current(ctx);
        }
        if save_clicked {
            self.open_save_dialog();
        }
        if reset_clicked {
            self.reset_crosshair(ctx);
        }
        if import_clicked {
            self.open_import_dialog();
        }
    }

    // -----------------------------------------------------------------------
    // My Library
    // -----------------------------------------------------------------------

    fn library_view(&mut self, ui: &mut egui::Ui) {
        let dark = theme::theme().is_dark();
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(t("My Library"))
                    .strong()
                    .size(28.0)
                    .color(pal().text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::Frame::none()
                    .fill(pal().accent_dim)
                    .rounding(egui::Rounding::same(11.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(tf(
                                "{} saved",
                                &[&self.library.saved_crosshairs.len().to_string()],
                            ))
                            .small()
                            .strong()
                            .color(pal().accent),
                        );
                    });
            });
        });
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(t("Saved crosshairs: preview, date, Use / Edit / Export / Delete."))
                    .small()
                    .color(pal().muted),
            )
            .wrap(),
        );

        ui.add_space(18.0);

        if self.library.saved_crosshairs.is_empty() {
            let mut open_designer = false;
            let response = styled_card(egui::Margin::symmetric(24.0, 46.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let (badge, _) =
                            ui.allocate_exact_size(egui::vec2(68.0, 68.0), egui::Sense::hover());
                        let painter = ui.painter();
                        painter.circle_filled(badge.center(), 34.0, pal().accent_dim);
                        painter.circle_stroke(
                            badge.center(),
                            34.0,
                            egui::Stroke::new(
                                1.0_f32,
                                with_alpha(pal().accent, if dark { 60 } else { 36 }),
                            ),
                        );
                        let icon_rect = egui::Rect::from_center_size(
                            badge.center(),
                            egui::vec2(24.0, 24.0),
                        );
                        draw_icon(painter, Icon::Library, icon_rect, pal().accent);
                        ui.add_space(14.0);

                        ui.label(
                            egui::RichText::new(t("Library is empty"))
                                .strong()
                                .size(19.0)
                                .color(pal().text),
                        );
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    t("Open Designer, tune your crosshair and press Save to Library."),
                                )
                                .small()
                                .color(pal().muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(16.0);
                        let button_width = clamp_value(ui.available_width() * 0.6, 140.0, 190.0);
                        if accent_button(ui, t("Open Designer"), button_width).clicked() {
                            open_designer = true;
                        }
                    });
                })
                .response;
            paint_card_highlight(ui.painter(), response.rect, 16.0);
            if open_designer {
                self.view = ViewState::Designer;
            }
            return;
        }

        let available = ui.available_width();
        let gap = clamp_value(available * 0.02, 8.0, 14.0);
        let columns = (((available + gap) / (CARD_MIN_WIDTH + gap)).floor() as usize).clamp(1, 4);
        let width = ((available - gap * (columns as f32 - 1.0)) / columns as f32).max(0.0);

        let items: Vec<SavedCrosshair> = self.library.saved_crosshairs.clone();
        let total = items.len();
        let mut use_preset: Option<usize> = None;
        let mut edit: Option<usize> = None;
        let mut export: Option<usize> = None;
        let mut delete: Option<usize> = None;

        for start in (0..total).step_by(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for index in start..(start + columns).min(total) {
                    if index > start {
                        ui.add_space(gap);
                    }
                    let active = self.active_preset == Some(index);
                    let slot = self.card_previews.remove(&index);
                    let (actions, slot) = library_card(
                        ui,
                        width,
                        &items[index],
                        active,
                        slot,
                        self.config.borderless_windowed,
                    );
                    if let Some(slot) = slot {
                        self.card_previews.insert(index, slot);
                    }
                    if actions.use_preset {
                        use_preset = Some(index);
                    }
                    if actions.edit {
                        edit = Some(index);
                    }
                    if actions.export {
                        export = Some(index);
                    }
                    if actions.delete {
                        delete = Some(index);
                    }
                }
            });
            ui.add_space(gap);
        }

        if let Some(index) = use_preset {
            self.use_saved(ui.ctx(), index);
        }
        if let Some(index) = edit {
            self.edit_saved(ui.ctx(), index);
        }
        if let Some(index) = export {
            self.export_saved(ui.ctx(), index);
        }
        if let Some(index) = delete {
            self.delete_saved(ui.ctx(), index);
        }
    }

    // -----------------------------------------------------------------------
    // Designer
    // -----------------------------------------------------------------------

    fn designer_view(&mut self, ui: &mut egui::Ui) {
        let before = self.crosshair;
        view_heading(
            ui,
            t("Designer"),
            t("Changes are applied to the overlay live. Save the crosshair to the library so you don't lose it."),
        );
        ui.add_space(12.0);

        let narrow = ui.available_width() < 640.0;

        if narrow {
            let width = ui.available_width();
            let preview_height = clamp_value(width * 0.85, 200.0, 300.0);
            self.designer_preview(ui, width, preview_height);
            ui.add_space(12.0);
            self.designer_controls(ui, width);
        } else {
            let gap = clamp_value(ui.available_width() * 0.02, 10.0, 16.0);
            let preview_width = clamp_value(ui.available_width() * 0.32, 260.0, 340.0);
            let settings_width = (ui.available_width() - preview_width - gap).max(0.0);
            let preview_height = 460.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(preview_width, preview_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.designer_preview(ui, preview_width, preview_height);
                    },
                );
                ui.add_space(gap);
                ui.allocate_ui_with_layout(
                    egui::vec2(settings_width, preview_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_size(egui::vec2(settings_width, preview_height));
                        self.designer_controls(ui, settings_width);
                    },
                );
            });
        }

        self.after_crosshair_change(before);
    }

    /// Карточка с живым превью прицела. Рисуется тем же tiny-skia, что и
    /// оверлей, поэтому превью на 100 % совпадает с реальным прицелом.
    fn designer_preview(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let (card_rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
        let dark = theme::theme().is_dark();
        let painter = ui.painter();
        paint_elevation(painter, card_rect, 16.0);
        painter.rect_filled(card_rect, egui::Rounding::same(16.0), pal().card_bg);
        paint_card_highlight(painter, card_rect, 16.0);
        painter.rect_stroke(
            card_rect,
            egui::Rounding::same(16.0),
            egui::Stroke::new(1.0_f32, pal().border),
        );

        let preview = egui::Rect::from_min_max(
            egui::pos2(card_rect.left() + 12.0, card_rect.top() + 12.0),
            egui::pos2(card_rect.right() - 12.0, card_rect.bottom() - 38.0),
        );
        // Живая анимация превью: импульс выстрела идёт тем же кодом,
        // что и в оверлее.
        let now = ui.ctx().input(|input| input.time);
        let dt_ms = self
            .anim_last_time
            .map(|last| ((now - last) as f32 * 1000.0).clamp(0.0, 250.0))
            .unwrap_or(0.0);
        self.anim_last_time = Some(now);
        let animation_enabled = self.crosshair.supports_animation();
        let pose = if animation_enabled {
            self.anim.advance(dt_ms, &self.crosshair.animation)
        } else {
            AnimPose::REST
        };
        let animating =
            animation_enabled && self.anim.is_animating(&self.crosshair.animation);
        if animating {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        let mut shown = self.crosshair.posed(pose);
        if self.config.borderless_windowed {
            shown.offset = (0.0, 0.0);
        }

        let zoom = if preview.width() > 8.0 && preview.height() > 8.0 {
            let ppp = ui.ctx().pixels_per_point().clamp(1.0, 3.0);
            let px_w = (preview.width() * ppp).round().max(16.0) as u32;
            let px_h = (preview.height() * ppp).round().max(16.0) as u32;
            let zoom_pts = preview_zoom(&self.crosshair, preview.width(), preview.height(), PREVIEW_MAX_ZOOM);
            let px_per_unit = zoom_pts * ppp;
            let sig = preview_signature(&shown, "designer", px_w, px_h, px_per_unit);

            let needs_render = self
                .preview_slot
                .as_ref()
                .map(|slot| slot.sig != sig)
                .unwrap_or(true);
            if needs_render {
                if let Some(image) = render_preview_image(&shown, px_w, px_h, px_per_unit) {
                    match &mut self.preview_slot {
                        Some(slot) => {
                            slot.tex.set(image, egui::TextureOptions::LINEAR);
                            slot.sig = sig;
                        }
                        None => {
                            let tex = ui.ctx().load_texture(
                                "designer_preview",
                                image,
                                egui::TextureOptions::LINEAR,
                            );
                            self.preview_slot = Some(PreviewSlot { sig, tex });
                        }
                    }
                }
            }

            let preview_rounding = egui::Rounding::same(11.0);
            painter.rect_filled(preview, preview_rounding, pal().preview_canvas);
            paint_preview_guides(painter, preview);
            if let Some(slot) = &self.preview_slot {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(slot.tex.id(), preview, uv, egui::Color32::WHITE);
            }
            painter.text(
                egui::pos2(preview.left() + 10.0, preview.top() + 10.0),
                egui::Align2::LEFT_TOP,
                t("REAL-TIME PREVIEW"),
                egui::FontId::proportional(9.0),
                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 120),
            );
            let (state_label, state_color) = if !pose.is_rest() {
                (t("Shot"), egui::Color32::from_rgb(255, 198, 132))
            } else {
                (
                    t("Idle"),
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 110),
                )
            };
            painter.text(
                egui::pos2(preview.right() - 10.0, preview.top() + 10.0),
                egui::Align2::RIGHT_TOP,
                state_label,
                egui::FontId::proportional(9.5),
                state_color,
            );
            painter.rect_stroke(
                preview,
                preview_rounding,
                egui::Stroke::new(
                    1.0_f32,
                    with_alpha(pal().glow, if dark { 70 } else { 56 }),
                ),
            );
            zoom_pts
        } else {
            PREVIEW_MAX_ZOOM
        };

        painter.text(
            egui::pos2(card_rect.center().x, card_rect.bottom() - 19.0),
            egui::Align2::CENTER_CENTER,
            tf("Preview · ×{} · 1 unit = 1 px at 1080p", &[&format!("{zoom:.1}")]),
            egui::FontId::proportional(10.5),
            pal().muted,
        );

        // Клик по превью запускает импульс выстрела — удобно проверять
        // анимацию, даже когда настройки прокручены ниже превью.
        if response.clicked() && self.crosshair.supports_animation() {
            self.anim.trigger_shot();
            self.anim_last_time = None;
            ui.ctx().request_repaint();
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
}

impl SettingsApp {
    /// Панель параметров Designer (карточка целиком).
    fn designer_controls(&mut self, ui: &mut egui::Ui, width: f32) {
        let _ = width;
        let response = styled_card(egui::Margin::symmetric(18.0, 16.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(t("Crosshair"))
                            .strong()
                            .size(16.0)
                            .color(pal().text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for (mode, label) in [
                            (DesignerMode::Advanced, t("Extended")),
                            (DesignerMode::Simple, t("Simple")),
                        ] {
                            let selected = self.designer_mode == mode;
                            if chip_button(ui, label, selected).clicked() && !selected {
                                self.designer_mode = mode;
                            }
                        }
                    });
                });
                ui.label(
                    egui::RichText::new(match self.designer_mode {
                        DesignerMode::Simple => {
                            t("Simple mode: shape, size and color in a few clicks")
                        }
                        DesignerMode::Advanced => {
                            t("Advanced mode: all layers, rays, offset, rotation and drawing")
                        }
                    })
                    .small()
                    .color(pal().muted),
                );
                ui.add_space(8.0);

                match self.designer_mode {
                    DesignerMode::Simple => self.controls_simple(ui),
                    DesignerMode::Advanced => self.controls_advanced(ui),
                }

                self.controls_appearance(ui);
                self.controls_animation(ui);
            })
            .response;
        paint_card_highlight(ui.painter(), response.rect, 16.0);
    }

    /// Анимация прицела: импульс выстрела.
    fn controls_animation(&mut self, ui: &mut egui::Ui) {
        section_title(ui, t("Animation"));
        if !self.crosshair.supports_animation() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "Animation is available for crosshairs (cross, T-cross, ring). Dot-only and pixel art stay still.",
                    ))
                    .small()
                    .color(pal().muted_dim),
                )
                .wrap(),
            );
            return;
        }
        {
            let anim = &mut self.crosshair.animation;
            let precision = self.designer_mode.precision();
            ui.add_space(2.0);
            ui.checkbox(
                &mut anim.on_shot,
                egui::RichText::new(t("Pulse on shot")).color(pal().text),
            );
            if anim.on_shot {
                unit_slider(ui, t("Pulse gap"), &mut anim.shot_gap, 0.0..=40.0, precision);
                slider_row(
                    ui,
                    t("Pulse duration"),
                    &mut anim.shot_ms,
                    40.0..=600.0,
                    precision,
                    t(" ms"),
                );
            }
        }
        self.crosshair.animation = self.crosshair.animation.sanitized();
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if accent_button(ui, t("Preview shot"), 124.0).clicked() {
                self.anim.trigger_shot();
                self.anim_last_time = None;
                ui.ctx().request_repaint();
            }
            if ghost_button(ui, t("Idle"), 84.0).clicked() {
                self.anim = AnimRuntime::new();
                self.anim_last_time = None;
                self.preview_slot = None;
            }
        });
        ui.add(
            egui::Label::new(
                egui::RichText::new(t(
                    "Pulse and its timing are stored with the crosshair and work on the overlay. Click the preview to test a shot.",
                ))
                .small()
                .color(pal().muted_dim),
            )
            .wrap(),
        );
    }

    /// Простой режим: одна основная форма и её главные размеры.
    fn controls_simple(&mut self, ui: &mut egui::Ui) {
        let precision = DesignerMode::Simple.precision();
        section_title(ui, t("Shape"));
        let current = simple_kind_of(&self.crosshair);
        let mut picked: Option<SimpleKind> = None;
        ui.horizontal_wrapped(|ui| {
            for kind in SimpleKind::ALL {
                if chip_button(ui, kind.label(), current == kind).clicked() && current != kind {
                    picked = Some(kind);
                }
            }
        });
        if let Some(kind) = picked {
            self.apply_simple_kind(kind);
        }
        ui.add_space(6.0);

        match simple_kind_of(&self.crosshair) {
            SimpleKind::Cross | SimpleKind::TCross => {
                if let Some(cross) = &mut self.crosshair.cross {
                    let mut length = (cross.len_top
                        + cross.len_bottom
                        + cross.len_left
                        + cross.len_right)
                        / 4.0;
                    if unit_slider(ui, t("Ray length"), &mut length, 0.0..=300.0, precision) {
                        cross.len_top = length;
                        cross.len_bottom = length;
                        cross.len_left = length;
                        cross.len_right = length;
                    }
                    unit_slider(ui, t("Thickness"), &mut cross.thickness, 0.5..=20.0, precision);
                    unit_slider(ui, t("Gap from center"), &mut cross.gap, 0.0..=100.0, precision);
                }
            }
            SimpleKind::Dot => {
                if let Some(dot) = &mut self.crosshair.dot {
                    unit_slider(ui, t("Radius"), &mut dot.radius, 0.5..=50.0, precision);
                }
            }
            SimpleKind::Ring => {
                if let Some(ring) = &mut self.crosshair.ring {
                    unit_slider(ui, t("Radius"), &mut ring.radius, 2.0..=200.0, precision);
                    unit_slider(ui, t("Thickness"), &mut ring.thickness, 0.5..=20.0, precision);
                }
            }
            SimpleKind::Art => {
                if let Some(art) = &mut self.crosshair.art {
                    unit_slider(ui, t("Pixel size"), &mut art.pixel_size, 0.5..=8.0, precision);
                }
                let max_width = ui.available_width();
                self.art_editor(ui, max_width);
            }
        }
    }

    /// Расширенный режим: независимые слои, лучи, рисунок, положение.
    fn controls_advanced(&mut self, ui: &mut egui::Ui) {
        let precision = DesignerMode::Advanced.precision();
        let base = primary_rgba(&self.crosshair);
        section_title(ui, t("Layers"));
        subsection_title(ui, t("Vector layers"));

        // --- Крест ---------------------------------------------------------
        let mut cross_on = self.crosshair.cross.is_some();
        if ui
            .checkbox(&mut cross_on, egui::RichText::new(t("Cross")).strong().color(pal().text))
            .changed()
        {
            self.crosshair.cross = cross_on.then(|| CrossCfg {
                color: base,
                ..CrossCfg::default()
            });
        }
        if let Some(cross) = &mut self.crosshair.cross {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(egui::RichText::new(t("Shape")).small().color(pal().muted));
                let mut shape = cross.shape;
                if chip_button(ui, t("Cross"), shape == CrossShape::Cross).clicked() {
                    shape = CrossShape::Cross;
                }
                if chip_button(ui, t("T-Cross"), shape == CrossShape::T).clicked() {
                    shape = CrossShape::T;
                }
                cross.shape = shape;
            })
            .response
            .on_hover_text(t(
                "Shape of the cross: Cross has four rays, T-Cross is a solid bar through the center with the stem pointing down.",
            ));
            unit_slider(ui, t("Thickness"), &mut cross.thickness, 0.5..=20.0, precision);
            unit_slider(ui, t("Gap from center"), &mut cross.gap, 0.0..=100.0, precision);
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(t("Rays: checkbox shows the ray, slider sets its length"))
                    .small()
                    .color(pal().muted),
            );
            ray_row(ui, t("Top"), &mut cross.top, &mut cross.len_top, precision);
            ray_row(ui, t("Bottom"), &mut cross.bottom, &mut cross.len_bottom, precision);
            ray_row(ui, t("Left"), &mut cross.left, &mut cross.len_left, precision);
            ray_row(ui, t("Right"), &mut cross.right, &mut cross.len_right, precision);
            ui.add_space(8.0);
            ui.checkbox(
                &mut cross.round_caps,
                egui::RichText::new(t("Round caps")).color(pal().text),
            );
            ui.add_space(2.0);
            layer_color_row(ui, t("Cross color"), &mut cross.color);
        }
        ui.add_space(12.0);

        // --- Точка ---------------------------------------------------------
        let mut dot_on = self.crosshair.dot.is_some();
        if ui
            .checkbox(&mut dot_on, egui::RichText::new(t("Dot")).strong().color(pal().text))
            .changed()
        {
            self.crosshair.dot = dot_on.then(|| DotCfg {
                color: base,
                ..DotCfg::default()
            });
        }
        if let Some(dot) = &mut self.crosshair.dot {
            unit_slider(ui, t("Radius"), &mut dot.radius, 0.5..=50.0, precision);
            layer_color_row(ui, t("Dot color"), &mut dot.color);
        }
        ui.add_space(12.0);

        // --- Кольцо --------------------------------------------------------
        let mut ring_on = self.crosshair.ring.is_some();
        if ui
            .checkbox(&mut ring_on, egui::RichText::new(t("Ring")).strong().color(pal().text))
            .changed()
        {
            self.crosshair.ring = ring_on.then(|| RingCfg {
                color: base,
                ..RingCfg::default()
            });
        }
        if let Some(ring) = &mut self.crosshair.ring {
            unit_slider(ui, t("Radius"), &mut ring.radius, 2.0..=200.0, precision);
            unit_slider(ui, t("Thickness"), &mut ring.thickness, 0.5..=20.0, precision);
            layer_color_row(ui, t("Ring color"), &mut ring.color);
        }
        ui.add_space(12.0);

        // --- Растровый слой: рисунок ---------------------------------------
        subsection_title(ui, t("Raster layers"));
        let mut art_on = self.crosshair.art.is_some();
        if ui
            .checkbox(
                &mut art_on,
                egui::RichText::new(t("Pixel art (raster)"))
                    .strong()
                    .color(pal().text),
            )
            .changed()
        {
            if art_on {
                let mut art = self.art_backup.unwrap_or(PixelArt {
                    color: base,
                    ..PixelArt::default()
                });
                if art.is_empty() {
                    art.color = base;
                }
                self.crosshair.art = Some(art);
            } else {
                self.crosshair.art = None;
                self.art_last_cell = None;
            }
        }
        if let Some(art) = &mut self.crosshair.art {
            unit_slider(ui, t("Pixel size"), &mut art.pixel_size, 0.5..=8.0, precision);
            layer_color_row(ui, t("Art color"), &mut art.color);
        }
        if self.crosshair.art.is_some() {
            let max_width = ui.available_width();
            self.art_editor(ui, max_width);
        } else {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        t("No raster layers yet. Enable Pixel art to draw a 32×32 sprite."),
                    )
                    .small()
                    .color(pal().muted_dim),
                )
                .wrap(),
            );
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(t(
                    "Cross / T-Cross, dot and ring are vector primitives. Pixel art is a 32×32 raster layer drawn on top of vectors (the center dot stays above everything).",
                ))
                .small()
                .color(pal().muted_dim),
            )
            .wrap(),
        );

        // --- Положение -----------------------------------------------------
        section_title(ui, t("Position"));
        unit_slider(
            ui,
            t("Offset X"),
            &mut self.crosshair.offset.0,
            -400.0..=400.0,
            precision,
        );
        unit_slider(
            ui,
            t("Offset Y"),
            &mut self.crosshair.offset.1,
            -400.0..=400.0,
            precision,
        );
        let mut rotation = self.crosshair.rotation;
        if slider_row(
            ui,
            t("Rotation"),
            &mut rotation,
            -180.0..=180.0,
            precision,
            "°",
        ) {
            self.crosshair.rotation = rotation;
        }
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    t("In Borderless Windowed mode the offset is not applied — the crosshair always stays in the center of the screen."),
                )
                .small()
                .color(pal().muted_dim),
            )
            .wrap(),
        );
    }

    /// Общие для обоих режимов параметры: цвет, прозрачность, яркость,
    /// обводка, точка в центре (в простом режиме) и кнопки сохранения.
    fn controls_appearance(&mut self, ui: &mut egui::Ui) {
        let precision = self.designer_mode.precision();
        section_title(ui, t("Color & look"));

        let current = primary_color(&self.crosshair);
        let mut picked = current;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(9.0, 8.0);
            ui.label(egui::RichText::new(t("Color")).small().color(pal().muted));
            ui.add_space(2.0);
            for palette in color_palette() {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                let center = rect.center();
                let selected = palette == current;
                ui.painter().circle_filled(center, 9.0, palette);
                if selected {
                    ui.painter()
                        .circle_stroke(center, 11.0, egui::Stroke::new(2.0_f32, pal().text));
                }
                if response.clicked() {
                    picked = palette;
                }
            }
            if ui.color_edit_button_srgba(&mut picked).changed() {
                picked = egui::Color32::from_rgb(picked.r(), picked.g(), picked.b());
            }
        });
        if picked != current {
            set_all_colors(&mut self.crosshair, picked);
        }

        let mut opacity = opacity_percent(self.crosshair.opacity);
        if slider_row(ui, t("Opacity"), &mut opacity, 0.0..=100.0, precision, "%") {
            self.crosshair.opacity = opacity_from_percent(opacity);
        }

        let mut brightness = self
            .crosshair
            .brightness
            .clamp(BRIGHTNESS_MIN, BRIGHTNESS_MAX);
        if slider_row(
            ui,
            t("Brightness"),
            &mut brightness,
            BRIGHTNESS_MIN..=BRIGHTNESS_MAX,
            precision,
            "%",
        ) {
            self.crosshair.brightness = brightness;
        }
        ui.add_space(3.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(t("Brightness 100 % — the picked color as is; lower — darker, higher — lighter."))
                    .small()
                    .color(pal().muted_dim),
            )
            .wrap(),
        );

        ui.add_space(10.0);
        ui.checkbox(
            &mut self.crosshair.outline,
            egui::RichText::new(t("Outline")).color(pal().text),
        );
        if self.crosshair.outline {
            layer_color_row(ui, t("Outline color"), &mut self.crosshair.outline_color);
            unit_slider(
                ui,
                t("Outline thickness"),
                &mut self.crosshair.outline_thickness,
                0.0..=5.0,
                precision,
            );
        }

        // Точка в центре — отдельный слой в простом режиме.
        if self.designer_mode == DesignerMode::Simple
            && simple_kind_of(&self.crosshair) != SimpleKind::Dot
        {
            ui.add_space(6.0);
            let mut dot_on = self.crosshair.dot.is_some();
            if ui
                .checkbox(&mut dot_on, egui::RichText::new(t("Center dot")).color(pal().text))
                .changed()
            {
                let color = primary_rgba(&self.crosshair);
                self.crosshair.dot = dot_on.then(|| DotCfg {
                    color,
                    ..DotCfg::default()
                });
            }
            if let Some(dot) = &mut self.crosshair.dot {
                unit_slider(ui, t("Dot radius"), &mut dot.radius, 0.5..=30.0, precision);
            }
        }

        ui.add_space(10.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(t("Changes are applied to the overlay immediately; press Save to Library to keep the preset."))
                    .small()
                    .color(pal().muted_dim),
            )
            .wrap(),
        );
    }

    /// Редактор пиксель-арта 32×32: кисть/ластик, симметрия, отражение, очистка.
    fn art_editor(&mut self, ui: &mut egui::Ui, max_width: f32) {
        let Some(mut art) = self.crosshair.art else {
            return;
        };
        let original = art;

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if chip_button(ui, t("Brush"), self.art_tool == ArtTool::Brush).clicked() {
                self.art_tool = ArtTool::Brush;
            }
            if chip_button(ui, t("Eraser"), self.art_tool == ArtTool::Eraser).clicked() {
                self.art_tool = ArtTool::Eraser;
            }
            ui.checkbox(
                &mut self.art_symmetry,
                egui::RichText::new(t("Symmetry")).color(pal().text),
            );
            if ghost_button(ui, t("Mirror"), 84.0).clicked() {
                art.symmetrize();
            }
            if delete_button(ui, t("Clear"), 84.0).clicked() {
                art.clear();
            }
        });
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    t("LMB — draw, RMB — erase. Symmetry mirrors the stroke on both axes."),
                )
                .small()
                .color(pal().muted_dim),
            )
            .wrap(),
        );
        ui.add_space(4.0);

        let side = max_width.clamp(160.0, 320.0).floor();
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click_and_drag());
        let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
        let cell = side / ART_SIZE as f32;

        let fill_color = egui::Color32::from_rgb(art.color[0], art.color[1], art.color[2]);
        {
            let painter = ui.painter();
            painter.rect_filled(rect, egui::Rounding::same(8.0), pal().preview_canvas);
            for y in 0..ART_SIZE {
                for x in 0..ART_SIZE {
                    if art.get(x, y) {
                        let min = rect.min + egui::vec2(x as f32 * cell, y as f32 * cell);
                        // +0.5 убирает щели между соседними клетками.
                        let cell_rect = egui::Rect::from_min_size(
                            min,
                            egui::vec2(cell + 0.5, cell + 0.5),
                        );
                        painter.rect_filled(cell_rect, egui::Rounding::ZERO, fill_color);
                    }
                }
            }
            for i in 0..=ART_SIZE {
                let p = i as f32 * cell;
                let strong = i % 8 == 0 || i == ART_SIZE;
                let color = if strong { pal().art_grid_strong } else { pal().art_grid_soft };
                let stroke = egui::Stroke::new(1.0_f32, color);
                painter.line_segment(
                    [rect.min + egui::vec2(p, 0.0), rect.min + egui::vec2(p, side)],
                    stroke,
                );
                painter.line_segment(
                    [rect.min + egui::vec2(0.0, p), rect.min + egui::vec2(side, p)],
                    stroke,
                );
            }
            painter.rect_stroke(
                rect,
                egui::Rounding::same(8.0),
                egui::Stroke::new(
                    1.0_f32,
                    with_alpha(pal().accent, if theme::theme().is_dark() { 46 } else { 34 }),
                ),
            );
        }

        let pointer = ui.input(|input| input.pointer.latest_pos());
        let primary = ui.input(|input| input.pointer.primary_down());
        let secondary = ui.input(|input| input.pointer.secondary_down());
        let inside = pointer.map(|p| rect.contains(p)).unwrap_or(false);

        if let Some(pos) = pointer.filter(|_| inside && (primary || secondary)) {
            let (x, y) = art_cell_at(rect, cell, pos);
            let painting = if primary {
                self.art_tool == ArtTool::Brush
            } else {
                self.art_tool == ArtTool::Eraser
            };
            if self.art_last_cell != Some((x, y)) {
                if let Some((last_x, last_y)) = self.art_last_cell {
                    paint_art_line(
                        &mut art,
                        last_x as i32,
                        last_y as i32,
                        x as i32,
                        y as i32,
                        painting,
                        self.art_symmetry,
                    );
                } else {
                    set_art_cell(&mut art, x, y, painting, self.art_symmetry);
                }
                self.art_last_cell = Some((x, y));
            }
        } else if !primary && !secondary {
            // Короткий клик мог произойти между кадрами — обрабатываем его
            // по событию click, чтобы не терять одиночные точки.
            if response.clicked() || response.secondary_clicked() {
                if let Some(pos) = response.interact_pointer_pos() {
                    if rect.contains(pos) {
                        let (x, y) = art_cell_at(rect, cell, pos);
                        let painting = if response.clicked() {
                            self.art_tool == ArtTool::Brush
                        } else {
                            self.art_tool == ArtTool::Eraser
                        };
                        set_art_cell(&mut art, x, y, painting, self.art_symmetry);
                    }
                }
            }
            self.art_last_cell = None;
        } else {
            self.art_last_cell = None;
        }

        if art != original {
            self.crosshair.art = Some(art);
            self.art_backup = Some(art);
        }
    }
}

impl SettingsApp {
    fn settings_view(&mut self, ui: &mut egui::Ui) {
        view_heading(
            ui,
            t("Settings"),
            t("Overlay options, scaling, hotkeys, updates and reset."),
        );
        ui.add_space(14.0);

        let mut borderless_clicked = false;
        let mut reset_clicked = false;
        let mut theme_clicked: Option<Theme> = None;
        let mut language_clicked: Option<Language> = None;
        let mut capture_clicked: Option<HotkeyField> = None;
        let mut hotkeys_changed = false;
        let mut check_updates = false;
        let mut open_release: Option<String> = None;

        settings_card(ui, t("Game mode"), |ui| {
            ui.horizontal(|ui| {
                if switch_pill(ui, self.config.borderless_windowed).clicked() {
                    borderless_clicked = true;
                }
                ui.add_space(4.0);

                // Текст переносится по ширине карточки, чтобы на узком окне
                // длинная подпись не уезжала за её пределы.
                let width = ui.available_width().max(80.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(t(
                                    "Game mode: Borderless Windowed (recommended)",
                                ))
                                .strong()
                                .color(pal().text),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    t("For the overlay to display correctly, run the game in Borderless Windowed mode. In this mode the crosshair always stays exactly in the center of the screen and the offset from Designer is not applied."),
                                )
                                .small()
                                .color(pal().muted),
                            )
                            .wrap(),
                        );
                    },
                );
            });
        });
        if borderless_clicked {
            let enabled = !self.config.borderless_windowed;
            self.set_borderless_windowed(ui.ctx(), enabled);
        }

        settings_card(ui, t("Scaling & resolution"), |ui| {
            match overlay::primary_screen_info() {
                Some(info) => {
                    ui.label(
                        egui::RichText::new(tf(
                            "Main monitor: {} × {}",
                            &[&info.width.to_string(), &info.height.to_string()],
                        ))
                        .strong()
                        .color(pal().text),
                    );
                    ui.label(
                        egui::RichText::new(tf(
                            "1 unit = {} px on this screen · 1 px at 1080p",
                            &[&format!("{:.2}", info.unit_scale)],
                        ))
                        .small()
                        .color(pal().muted),
                    );
                }
                None => {
                    ui.label(
                        egui::RichText::new(t("Could not read monitor information"))
                            .small()
                            .color(pal().danger),
                    );
                }
            }
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        t("The crosshair scales with the screen height and is centered on the physical center of the monitor. Standard, non-standard and custom resolutions are supported; when the resolution changes, the overlay recalculates automatically."),
                    )
                    .small()
                    .color(pal().muted),
                )
                .wrap(),
            );
        });

        // --- Оформление: тема и язык ---------------------------------------
        settings_card(ui, t("Theme and language"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(t("Theme")).small().color(pal().muted));
                for option in Theme::ALL {
                    let label = if option.is_dark() {
                        t("Dark")
                    } else {
                        t("Light")
                    };
                    if chip_button(ui, label, self.config.theme == option).clicked()
                        && self.config.theme != option
                    {
                        theme_clicked = Some(option);
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(t("Language")).small().color(pal().muted));
                for option in Language::ALL {
                    if chip_button(ui, option.native_name(), self.config.language == option).clicked()
                        && self.config.language != option
                    {
                        language_clicked = Some(option);
                    }
                }
            });
        });

        // --- Горячие клавиши -----------------------------------------------
        let hotkeys_card = settings_card(ui, t("Hotkeys"), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "Click a key button, then press the new key. Esc cancels.",
                    ))
                    .small()
                    .color(pal().muted),
                )
                .wrap(),
            );
            ui.add_space(6.0);

            let rows = [
                (
                    HotkeyField::Toggle,
                    t("Hide / show overlay"),
                    self.config.hotkeys.toggle_visible.clone(),
                    t("Hide / show overlay hotkey"),
                ),
                (
                    HotkeyField::Cycle,
                    t("Next preset"),
                    self.config.hotkeys.cycle_preset.clone(),
                    t("Next preset hotkey"),
                ),
            ];
            for (field, label, key, tooltip) in rows {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [190.0, 18.0],
                        egui::Label::new(egui::RichText::new(label).color(pal().text)),
                    );
                    let capturing = self.hotkey_capture == Some(field);
                    let text = if capturing {
                        t("Press a key…")
                    } else {
                        key.as_str()
                    };
                    if chip_button(ui, text, capturing)
                        .on_hover_text(tooltip)
                        .clicked()
                    {
                        capture_clicked = Some(field);
                    }
                });
                ui.add_space(2.0);
            }

            ui.add(
                egui::Label::new(
                    egui::RichText::new(t("Hotkeys are applied to the overlay immediately."))
                        .small()
                        .color(pal().muted),
                )
                .wrap(),
            );
        });
        if self.scroll_to_hotkeys {
            self.scroll_to_hotkeys = false;
            ui.scroll_to_rect(hotkeys_card.rect, Some(egui::Align::Min));
        }

        settings_card(ui, t("Overlay"), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        t("The overlay is drawn through GDI (CPU) and does not depend on the graphics card; the settings window uses wgpu (DX12) with an automatic fallback to OpenGL (glow) when DX12 is unavailable."),
                    )
                    .small()
                    .color(pal().muted),
                )
                .wrap(),
            );
        });

        // --- Обновления -----------------------------------------------------
        settings_card(ui, t("Updates"), |ui| {
            ui.label(
                egui::RichText::new(tf("Current version: v{}", &[&update::CURRENT_VERSION]))
                    .strong()
                    .color(pal().text),
            );
            ui.add_space(2.0);
            match &self.update_state {
                UpdateState::Idle => {
                    ui.label(
                        egui::RichText::new(t("Auto-update check is disabled."))
                            .small()
                            .color(pal().muted),
                    );
                }
                UpdateState::Checking => {
                    ui.label(
                        egui::RichText::new(t("Checking for updates…"))
                            .small()
                            .color(pal().muted),
                    );
                }
                UpdateState::UpToDate => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf(
                                "You are up to date (v{}).",
                                &[&update::CURRENT_VERSION],
                            ))
                            .small()
                            .color(pal().accent),
                        )
                        .wrap(),
                    );
                }
                UpdateState::Available(info) => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf(
                                "Update available: v{} — open the release page.",
                                &[&info.version],
                            ))
                            .small()
                            .color(pal().accent),
                        )
                        .wrap(),
                    );
                }
                UpdateState::Failed(error) => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf("Update check failed: {}", &[error]))
                                .small()
                                .color(pal().danger),
                        )
                        .wrap(),
                    );
                }
            }
            ui.add_space(8.0);

            let checking = matches!(self.update_state, UpdateState::Checking);
            ui.horizontal_wrapped(|ui| {
                let label = if checking {
                    t("Checking for updates…")
                } else {
                    t("Check for updates")
                };
                if accent_button(ui, label, 170.0).clicked() && !checking {
                    check_updates = true;
                }
                if let UpdateState::Available(info) = &self.update_state {
                    if ghost_button(ui, t("Open release page"), 170.0).clicked() {
                        open_release = Some(info.url.clone());
                    }
                }
            });

            ui.add_space(6.0);
            let mut auto = self.config.auto_update_check;
            if ui
                .checkbox(
                    &mut auto,
                    egui::RichText::new(t("Check automatically on startup")).color(pal().text),
                )
                .changed()
            {
                self.config.auto_update_check = auto;
                hotkeys_changed = true;
            }
            let last = self
                .config
                .last_update_check
                .clone()
                .unwrap_or_else(|| t("Never").to_owned());
            ui.label(
                egui::RichText::new(tf("Last checked: {}", &[&last]))
                    .small()
                    .color(pal().muted),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "The update check uses GitHub Releases over HTTPS (WinHTTP). If the network is unavailable, OverHUD keeps working and shows the error here.",
                    ))
                    .small()
                    .color(pal().muted_dim),
                )
                .wrap(),
            );
        });

        settings_card(ui, t("Danger zone"), |ui| {
            let width = clamp_value(ui.available_width() * 0.6, 150.0, 190.0);
            if delete_button_sized(ui, t("Reset all settings"), width, 12.5).clicked() {
                reset_clicked = true;
            }
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        t("Resets the crosshair and overlay options to defaults; saved presets in My Library are kept."),
                    )
                    .small()
                    .color(pal().muted_dim),
                )
                .wrap(),
            );
        });

        if let Some(theme) = theme_clicked {
            self.apply_theme(ui.ctx(), theme);
        }
        if let Some(language) = language_clicked {
            self.apply_language(ui.ctx(), language);
        }
        if let Some(field) = capture_clicked {
            self.hotkey_capture = Some(field);
            ui.ctx().request_repaint();
        }
        if hotkeys_changed {
            self.config.hotkeys.normalize();
            self.persist_config_notify(ui.ctx());
            self.push_overlay_settings();
        }
        if check_updates {
            self.start_update_check(ui.ctx());
        }
        if let Some(url) = open_release {
            if let Err(error) = update::open_url(&url) {
                self.notify(
                    ui.ctx(),
                    tf("Could not open the browser: {}", &[&format!("{error:#}")]),
                );
            }
        }
        if reset_clicked {
            self.reset_all(ui.ctx());
        }
        ui.add_space(4.0);
    }

    /// Модальное окно ввода названия пресета.
    fn save_dialog(&mut self, ctx: &egui::Context) {
        if !self.save_dialog_open {
            return;
        }

        let mut open = true;
        let mut save = false;
        let mut cancel = false;

        egui::Window::new(t("Save to Library"))
            .id(egui::Id::new("save_to_library_modal"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(pal().card_bg)
                    .rounding(egui::Rounding::same(16.0))
                    .stroke(egui::Stroke::new(1.0_f32, pal().border))
                    .inner_margin(egui::Margin::symmetric(20.0, 16.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(clamp_value(ctx.screen_rect().width() - 60.0, 240.0, 340.0));
                ui.label(egui::RichText::new(t("Preset name")).small().color(pal().muted));
                ui.add_space(4.0);

                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.save_name)
                        .hint_text(t("e.g. Neon Cross"))
                        .desired_width(f32::INFINITY),
                );
                if !self.save_focus_done {
                    response.request_focus();
                    self.save_focus_done = true;
                }

                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }

                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            t("All crosshair parameters are saved: layers, rays, color, brightness, outline, offset, rotation, animation and pixel art."),
                        )
                        .small()
                        .color(pal().muted_dim),
                    )
                    .wrap(),
                );
                ui.add_space(14.0);

                ui.horizontal(|ui| {
                    let can_save = !self.save_name.trim().is_empty();
                    let save_clicked = ui
                        .add_enabled_ui(can_save, |ui| {
                            accent_button_sized(ui, t("Save"), 110.0, 12.5)
                        })
                        .inner
                        .clicked();
                    if save_clicked {
                        save = true;
                    }
                    if ghost_button_sized(ui, t("Cancel"), 90.0, 12.5).clicked() {
                        cancel = true;
                    }
                });
            });

        if save && !self.save_name.trim().is_empty() {
            self.save_current_to_library(ctx);
        } else if cancel || !open {
            self.close_save_dialog();
        }
    }

    /// Модальное окно на случай, если буфер обмена недоступен при копировании.
    fn copy_dialog(&mut self, ctx: &egui::Context) {
        let Some(text) = self.copy_fallback.clone() else {
            return;
        };

        let mut open = true;
        let mut close = false;
        let mut retry = false;

        egui::Window::new(t("Export crosshair"))
            .id(egui::Id::new("copy_fallback_modal"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(pal().card_bg)
                    .rounding(egui::Rounding::same(16.0))
                    .stroke(egui::Stroke::new(1.0_f32, pal().border))
                    .inner_margin(egui::Margin::symmetric(20.0, 16.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(clamp_value(ctx.screen_rect().width() - 60.0, 260.0, 420.0));
                ui.label(
                    egui::RichText::new(t("Clipboard is unavailable"))
                        .strong()
                        .color(pal().text),
                );
                ui.label(
                    egui::RichText::new(t("Copy the parameters manually (Ctrl+C):"))
                        .small()
                        .color(pal().muted),
                );
                ui.add_space(6.0);

                // TextEdit только для выделения и Ctrl+C: правки не сохраняются.
                let mut shown = text.clone();
                ui.add(
                    egui::TextEdit::multiline(&mut shown)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace),
                );

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if accent_button_sized(ui, t("Copy again"), 160.0, 12.5).clicked() {
                        retry = true;
                    }
                    if ghost_button_sized(ui, t("Close"), 90.0, 12.5).clicked() {
                        close = true;
                    }
                });
            });

        if retry {
            match copy_to_clipboard(&text) {
                Ok(()) => {
                    self.copy_fallback = None;
                    self.notify(ctx, t("Crosshair parameters copied"));
                }
                Err(error) => {
                    self.notify(ctx, tf("The clipboard is still unavailable: {}", &[&error.to_string()]));
                }
            }
        } else if close || !open {
            self.copy_fallback = None;
        }
    }

    /// Модальное окно вставки параметров прицела.
    fn import_dialog(&mut self, ctx: &egui::Context) {
        if !self.import_dialog_open {
            return;
        }

        let mut open = true;
        let mut submit = false;
        let mut cancel = false;

        egui::Window::new(t("Paste crosshair parameters"))
            .id(egui::Id::new("import_code_modal"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(pal().card_bg)
                    .rounding(egui::Rounding::same(16.0))
                    .stroke(egui::Stroke::new(1.0_f32, pal().border))
                    .inner_margin(egui::Margin::symmetric(20.0, 16.0)),
            )
            .show(ctx, |ui| {
                ui.set_width(clamp_value(ctx.screen_rect().width() - 60.0, 260.0, 460.0));
                ui.label(
                    egui::RichText::new(t("Import crosshair parameters"))
                        .strong()
                        .color(pal().text),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            t("Paste the parameters copied with the Export button (JSON). Old presets and Share links (?d=…) are supported too."),
                        )
                        .small()
                        .color(pal().muted),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);

                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.import_text)
                        .hint_text("{\"format\":\"crosshair-overlay\",\"crosshair\":{…}}")
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                if !self.import_focus_done {
                    response.request_focus();
                    self.import_focus_done = true;
                }

                ui.add_space(6.0);
                if ghost_button(ui, t("Paste from clipboard"), 170.0).clicked() {
                    match read_clipboard() {
                        Ok(text) => {
                            self.import_text = text;
                            self.import_error = None;
                        }
                        Err(error) => {
                            self.import_error = Some(tf("Could not paste: {}", &[&error.to_string()]));
                        }
                    }
                }

                // Ctrl+Enter импортирует, Esc закрывает окно.
                if ui.input(|input| {
                    input.key_pressed(egui::Key::Enter) && input.modifiers.command
                }) {
                    submit = true;
                }
                if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }

                if let Some(error) = &self.import_error {
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(egui::RichText::new(error).small().color(pal().danger)).wrap(),
                    );
                }

                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(t("Ctrl+Enter — apply"))
                        .small()
                        .color(pal().muted_dim),
                );
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    let can_submit = !self.import_text.trim().is_empty();
                    let submit_clicked = ui
                        .add_enabled_ui(can_submit, |ui| {
                            accent_button_sized(ui, t("Apply"), 130.0, 12.5)
                        })
                        .inner
                        .clicked();
                    if submit_clicked {
                        submit = true;
                    }
                    if ghost_button_sized(ui, t("Cancel"), 90.0, 12.5).clicked() {
                        cancel = true;
                    }
                });
            });

        if submit {
            self.import_from_text(ctx);
        } else if cancel || !open {
            self.close_import_dialog();
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        if self.note.is_empty() {
            return;
        }
        let now = ctx.input(|input| input.time);
        if now > self.note_until {
            self.note.clear();
            self.note_hint = None;
            return;
        }

        let title = self.note.clone();
        let hint = self.note_hint.clone();
        egui::Area::new(egui::Id::new("ui_toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -22.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                notification_card(ui, &title, hint.as_deref());
            });

        ctx.request_repaint_after(Duration::from_millis(120));
    }
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.dark_titlebar_done {
            self.dark_titlebar_done = true;
            center_settings_window(frame);
            self.main_hwnd = hwnd_from_frame(frame).map(|hwnd| hwnd.0 as isize);
            if let (Some(tray), Some(hwnd)) = (&self.tray, hwnd_from_frame(frame)) {
                tray.set_main_window(hwnd.0 as isize);
                tray.set_context(ctx.clone());
            }
        }

        // Очередной запуск: окно создано скрытым и должно остаться в трее.
        // post_rendering eframe в первом кадре принудительно показывает окно,
        // поэтому сразу просим viewport скрыться (команда выполняется уже
        // после первого кадра) и дублируем это нативным ShowWindow.
        if self.start_hidden {
            self.start_hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            if let Some(hwnd) = hwnd_from_frame(frame) {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                        hwnd,
                        windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
                    );
                }
            }
        }

        // Команды из меню трея: показать окно, открыть горячие клавиши, выйти.
        let tray_request = self.tray.as_ref().and_then(|tray| tray.take_request());
        if let Some(request) = tray_request {
            if request.open_hotkeys {
                self.view = ViewState::Settings;
                self.scroll_to_hotkeys = true;
            }
            if request.show_window || request.open_hotkeys {
                if let Some(hwnd) = hwnd_from_frame(frame) {
                    unsafe {
                        use windows::Win32::UI::WindowsAndMessaging::{
                            SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
                        };
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
            if request.exit {
                self.exiting = true;
                // Если WM_CLOSE ещё не пришёл от трея (например, окно трея не
                // успело узнать HWND), закрываем окно сами — тогда eframe
                // завершится, а on_exit сохранит настройки.
                if let Some(hwnd) = hwnd_from_frame(frame) {
                    if !ctx.input(|input| input.viewport().close_requested()) {
                        unsafe {
                            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                hwnd,
                                windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                windows::Win32::Foundation::WPARAM(0),
                                windows::Win32::Foundation::LPARAM(0),
                            );
                        }
                    }
                }
            }
        }

        // Крестик окна прячет его в трей. Выход — только через «Выход» в меню
        // трея; тогда self.exiting уже выставлен и закрытие не отменяется.
        if ctx.input(|input| input.viewport().close_requested()) && !self.exiting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            if let Some(hwnd) = hwnd_from_frame(frame) {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                        hwnd,
                        windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
                    );
                }
            }
            if let Err(error) = self.persist_config() {
                eprintln!(
                    "[ui] could not save config.json while hiding to tray: {error:#}"
                );
            }
        }

        // Оформление (включая цвета собственного заголовка) следует за темой.
        let current_theme = theme::theme();
        if self.titlebar_theme != Some(current_theme) {
            self.titlebar_theme = Some(current_theme);
            configure_style(ctx);
        }

        // Забираем результат проверки обновлений и изменения от оверлея
        // (горячие клавиши: цикл пресетов, режим прицеливания, сдвиг).
        self.poll_update(ctx);
        self.poll_overlay_changes(ctx);
        self.handle_hotkey_capture(ctx);

        // Раз в 250 мс обновляем состояние — чтобы подхватить переключение F8.
        ctx.request_repaint_after(Duration::from_millis(250));

        // Полоса заголовка рисуется первой, чтобы занять верхнюю кромку окна.
        self.title_bar(ctx);
        self.left_panel(ctx);
        self.top_panel(ctx);
        self.window_resize_handles(ctx);

        let pad = content_padding(ctx);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal().bg)
                    .inner_margin(egui::Margin::symmetric(pad, 14.0)),
            )
            .show(ctx, |ui| {
                // Фон рисуем на всю рабочую область, включая внутренние поля.
                let bg_rect = ui.max_rect().expand2(egui::vec2(pad, 14.0));
                let bg_tex = &self.bg_tex[if theme::theme().is_dark() { 1 } else { 0 }];
                if let Some(texture) = bg_tex {
                    ui.painter().image(
                        texture.id(),
                        bg_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                } else {
                    ui.painter().rect_filled(bg_rect, egui::Rounding::ZERO, pal().bg);
                }
                // Мягкое цветное пятно в правом верхнем углу для глубины.
                let dark = theme::theme().is_dark();
                paint_glow(
                    ui.painter(),
                    egui::pos2(
                        bg_rect.right() - bg_rect.width() * 0.14,
                        bg_rect.top() + bg_rect.height() * 0.10,
                    ),
                    bg_rect.width() * 0.46,
                    pal().glow,
                    if dark { 20 } else { 12 },
                );

                // У каждой вкладки своя память прокрутки, чтобы Designer не
                // открывался прокрученным из-за позиции в My Library.
                let scroll_id = match self.view {
                    ViewState::Library => "scroll_library",
                    ViewState::Designer => "scroll_designer",
                    ViewState::Settings => "scroll_settings",
                };
                // ScrollArea хэширует соль как egui::Id, поэтому передаём Id, а не
                // строку — иначе id не совпадёт с тем, под которым ScrollArea
                // сохраняет своё состояние.
                let scroll_area_id = ui.make_persistent_id(egui::Id::new(scroll_id));
                let out = egui::ScrollArea::vertical()
                    .id_salt(scroll_id)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.view {
                            ViewState::Library => self.library_view(ui),
                            ViewState::Designer => self.designer_view(ui),
                            ViewState::Settings => self.settings_view(ui),
                        }
                        ui.add_space(22.0);
                    });

                // Колесо мыши должно прокручивать активную вкладку, даже если
                // курсор не над самой областью прокрутки (боковая панель,
                // верхняя полоса) или если ScrollArea не забрала дельту.
                // Встроенная прокрутка отрабатывает первой; всё, что осталось,
                // применяем к состоянию области сами.
                let modal_open = self.save_dialog_open
                    || self.copy_fallback.is_some()
                    || self.import_dialog_open;
                let leftover = if modal_open {
                    egui::Vec2::ZERO
                } else {
                    ctx.input(|i| i.smooth_scroll_delta)
                };
                if leftover != egui::Vec2::ZERO {
                    let max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
                    if leftover.y != 0.0 && max_offset > 0.0 {
                        if let Some(mut state) =
                            egui::scroll_area::State::load(ctx, scroll_area_id)
                        {
                            let offset = (state.offset.y - leftover.y).clamp(0.0, max_offset);
                            if (offset - state.offset.y).abs() > f32::EPSILON {
                                state.offset.y = offset;
                                state.store(ctx, scroll_area_id);
                                ctx.request_repaint();
                            }
                        }
                    }
                    ctx.input_mut(|input| {
                        input.smooth_scroll_delta = egui::Vec2::ZERO;
                    });
                }
            });

        // Затемнение и модальный «щит» под открытыми диалогами: слой Middle
        // перехватывает мышь, поэтому клики и колесо не проваливаются к
        // элементам фона (вкладки, тема, карточки), а окна диалогов лежат
        // выше — в Order::Foreground.
        if self.save_dialog_open || self.copy_fallback.is_some() || self.import_dialog_open {
            egui::Area::new(egui::Id::new("dialog_dim"))
                .order(egui::Order::Middle)
                .fixed_pos(egui::Pos2::ZERO)
                .interactable(true)
                .show(ctx, |ui| {
                    let (rect, _blocked) = ui.allocate_exact_size(
                        ctx.screen_rect().size(),
                        egui::Sense::click_and_drag(),
                    );
                    ui.painter().rect_filled(
                        rect,
                        egui::Rounding::ZERO,
                        egui::Color32::from_black_alpha(140),
                    );
                });
        }
        self.save_dialog(ctx);
        self.copy_dialog(ctx);
        self.import_dialog(ctx);
        self.draw_toast(ctx);

        let len = self.library.saved_crosshairs.len();
        self.card_previews.retain(|index, _| *index < len);
        // Подписи меню трея (язык, пресеты, имя активного прицела) всегда
        // синхронны с интерфейсом.
        self.publish_tray();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Err(error) = self.persist_config() {
            eprintln!("[ui] {}", tf("could not save config.json on exit: {}", &[&format!("{error:#}")]));
        }
    }
}

// ---------------------------------------------------------------------------
// Виджеты
// ---------------------------------------------------------------------------

fn nav_button(ui: &mut egui::Ui, selected: bool, tooltip: &str, icon: Icon) -> egui::Response {
    let width = ui.available_width().max(48.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 60.0), egui::Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let dark = theme::theme().is_dark();
    let painter = ui.painter();
    let rounding = egui::Rounding::same(15.0);

    if selected {
        // Мягкая тень и свечение вокруг активного пункта.
        painter.rect_filled(
            rect.translate(egui::vec2(0.0, 4.0)).expand(1.0),
            rounding,
            shadow_soft(if dark { 80 } else { 26 }),
        );
        painter.rect_filled(
            rect.expand(2.5),
            egui::Rounding::same(17.0),
            with_alpha(pal().accent, if dark { 18 } else { 10 }),
        );
        let fill = if pressed {
            mix_color(pal().accent, pal().muted, 0.30)
        } else if hovered {
            mix_color(pal().accent, pal().muted, 0.16)
        } else {
            pal().accent
        };
        painter.rect_filled(rect, rounding, fill);
    } else if hovered || pressed {
        let fill = if pressed { pal().widget_hover } else { pal().card_hover };
        painter.rect_filled(rect, rounding, fill);
        painter.rect_stroke(
            rect,
            rounding,
            egui::Stroke::new(
                1.0_f32,
                with_alpha(pal().accent, if dark { 70 } else { 46 }),
            ),
        );
    }

    let color = if selected {
        pal().on_accent
    } else if hovered {
        pal().text
    } else {
        pal().muted
    };

    // Иконка в мягкой плитке у неактивных пунктов.
    let icon_center = egui::pos2(rect.center().x, rect.top() + 21.0);
    if !selected {
        let plate = egui::Rect::from_center_size(icon_center, egui::vec2(30.0, 28.0));
        let plate_fill = if hovered {
            with_alpha(pal().accent, if dark { 22 } else { 12 })
        } else {
            with_alpha(pal().card_hover, if dark { 150 } else { 170 })
        };
        painter.rect_filled(plate, egui::Rounding::same(9.0), plate_fill);
    }
    let icon_rect = egui::Rect::from_center_size(icon_center, egui::vec2(18.0, 18.0));
    draw_icon(painter, icon, icon_rect, color);
    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - 12.5),
        egui::Align2::CENTER_CENTER,
        tooltip.to_uppercase(),
        egui::FontId::proportional(8.4),
        color,
    );

    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

/// Переключатель-тумблер: контрастная заливка в положении «включено»,
/// приглушённая — «выключено».
fn switch_pill(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(46.0, 24.0), egui::Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let dark = theme::theme().is_dark();

    if on {
        painter.rect_filled(
            rect.expand(2.0),
            egui::Rounding::same(14.0),
            with_alpha(pal().accent, if dark { 20 } else { 12 }),
        );
    }
    let fill = if on {
        if hovered {
            mix_color(pal().accent, pal().muted, 0.16)
        } else {
            pal().accent
        }
    } else if hovered {
        pal().widget_hover
    } else {
        pal().widget_bg
    };
    painter.rect_filled(rect, egui::Rounding::same(12.0), fill);
    painter.rect_stroke(
        rect,
        egui::Rounding::same(12.0),
        egui::Stroke::new(
            1.0_f32,
            if on {
                pal().accent
            } else {
                pal().switch_off_border
            },
        ),
    );

    let knob_x = if on {
        rect.right() - 12.5
    } else {
        rect.left() + 12.5
    };
    let knob_color = if on {
        pal().on_accent
    } else {
        pal().muted
    };
    painter.circle_filled(egui::pos2(knob_x, rect.center().y), 7.5, knob_color);

    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if on {
            t("Borderless Windowed mode enabled")
        } else {
            t("Borderless Windowed mode disabled")
        })
}

fn toggle_pill(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(72.0, 30.0), egui::Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let dark = theme::theme().is_dark();
    let rounding = egui::Rounding::same(15.0);

    if on {
        painter.rect_filled(
            rect.expand(2.5),
            egui::Rounding::same(17.5),
            with_alpha(pal().accent, if dark { 18 } else { 10 }),
        );
    }
    let fill = if on {
        if hovered {
            mix_color(pal().accent, pal().muted, 0.16)
        } else {
            pal().accent
        }
    } else {
        pal().widget_bg
    };
    painter.rect_filled(rect, rounding, fill);
    painter.rect_stroke(
        rect,
        rounding,
        egui::Stroke::new(
            1.0_f32,
            if on {
                pal().accent
            } else {
                pal().switch_off_border
            },
        ),
    );

    let knob_x = if on {
        rect.right() - 15.0
    } else {
        rect.left() + 15.0
    };
    painter.circle_filled(
        egui::pos2(knob_x, rect.center().y),
        10.5,
        if on { pal().on_accent } else { pal().muted },
    );

    let (label, pos) = if on {
        (t("On"), egui::pos2(rect.left() + 25.0, rect.center().y))
    } else {
        (t("Off"), egui::pos2(rect.right() - 25.0, rect.center().y))
    };
    painter.text(
        pos,
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.0),
        if on { pal().on_accent } else { pal().text },
    );

    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(t("Hide / show overlay"))
}

/// Логотип OverHUD в шапке: растровый знак «OH» с Санта-шляпой и
/// название приложения. На очень узких окнах остаётся только знак.
fn brand(ui: &mut egui::Ui, logo: Option<&egui::TextureHandle>) {
    let width = ui.ctx().screen_rect().width();
    let dark = theme::theme().is_dark();
    if width < 430.0 {
        let (logo_rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
        paint_glow(
            ui.painter(),
            logo_rect.center(),
            52.0,
            pal().glow,
            if dark { 68 } else { 44 },
        );
        draw_logo(ui.painter(), logo_rect, pal().accent, logo);
        return;
    }
    let compact = width < 620.0;
    let size = if compact { 34.0 } else { 40.0 };
    let (logo_rect, _) =
        ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    paint_glow(
        ui.painter(),
        logo_rect.center(),
        size * 1.45,
        pal().glow,
        if dark { 64 } else { 42 },
    );
    draw_logo(ui.painter(), logo_rect, pal().accent, logo);
    ui.add_space(11.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(if compact { 2.0 } else { 0.5 });
        ui.label(
            egui::RichText::new("OVERHUD")
                .strong()
                .size(if compact { 13.5 } else { 15.5 })
                .color(pal().text),
        );
        ui.label(
            egui::RichText::new("CROSSHAIR STUDIO")
                .size(if compact { 7.8 } else { 8.3 })
                .color(pal().muted),
        );
    });
}

// --- Кнопки ----------------------------------------------------------------

#[derive(Clone, Copy)]
struct ButtonPalette {
    fill: egui::Color32,
    hover: egui::Color32,
    press: egui::Color32,
    stroke: egui::Color32,
    hover_stroke: egui::Color32,
    disabled: egui::Color32,
    rounding: f32,
}

/// Кнопка с мягким скруглением и живой реакцией на наведение/нажатие.
/// Цвета состояний задаются через локальный стиль, поэтому `.fill()` не
/// блокирует hover-эффекты.
fn soft_button(
    ui: &mut egui::Ui,
    text: egui::RichText,
    min_size: egui::Vec2,
    palette: ButtonPalette,
) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        let rounding = egui::Rounding::same(palette.rounding);

        widgets.inactive.weak_bg_fill = palette.fill;
        widgets.inactive.bg_fill = palette.fill;
        widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, palette.stroke);
        widgets.inactive.rounding = rounding;

        widgets.hovered.weak_bg_fill = palette.hover;
        widgets.hovered.bg_fill = palette.hover;
        widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, palette.hover_stroke);
        widgets.hovered.rounding = rounding;
        widgets.hovered.expansion = 0.0;

        widgets.active.weak_bg_fill = palette.press;
        widgets.active.bg_fill = palette.press;
        widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, palette.hover_stroke);
        widgets.active.rounding = rounding;
        widgets.active.expansion = 0.0;

        widgets.open.weak_bg_fill = palette.hover;
        widgets.open.bg_fill = palette.hover;
        widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, palette.hover_stroke);
        widgets.open.rounding = rounding;

        widgets.noninteractive.weak_bg_fill = palette.disabled;
        widgets.noninteractive.bg_fill = palette.disabled;
        widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, palette.stroke);
        widgets.noninteractive.rounding = rounding;

        ui.add(egui::Button::new(text).min_size(min_size))
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn accent_palette() -> ButtonPalette {
    ButtonPalette {
        fill: pal().accent,
        hover: mix_color(pal().accent, pal().muted, 0.20),
        press: mix_color(pal().accent, pal().muted, 0.34),
        stroke: egui::Color32::TRANSPARENT,
        hover_stroke: egui::Color32::TRANSPARENT,
        disabled: mix_color(pal().accent, pal().card_bg, 0.62),
        rounding: 10.0,
    }
}

fn ghost_palette() -> ButtonPalette {
    let dark = theme::theme().is_dark();
    ButtonPalette {
        fill: pal().widget_bg,
        hover: pal().widget_hover,
        press: pal().selection_bg,
        stroke: pal().border,
        hover_stroke: with_alpha(pal().accent, if dark { 96 } else { 60 }),
        disabled: with_alpha(pal().widget_bg, 120),
        rounding: 10.0,
    }
}

fn delete_palette() -> ButtonPalette {
    ButtonPalette {
        fill: pal().danger_bg,
        hover: mix_color(pal().danger_bg, pal().danger, 0.16),
        press: mix_color(pal().danger_bg, pal().danger, 0.28),
        stroke: pal().danger_border,
        hover_stroke: pal().danger,
        disabled: with_alpha(pal().danger_bg, 120),
        rounding: 10.0,
    }
}

fn top_action(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let dark = theme::theme().is_dark();
    let palette = ButtonPalette {
        fill: egui::Color32::TRANSPARENT,
        hover: with_alpha(pal().accent, if dark { 18 } else { 10 }),
        press: with_alpha(pal().accent, if dark { 30 } else { 18 }),
        stroke: pal().border,
        hover_stroke: with_alpha(pal().accent, if dark { 90 } else { 60 }),
        disabled: egui::Color32::TRANSPARENT,
        rounding: 10.0,
    };
    soft_button(
        ui,
        egui::RichText::new(text.to_uppercase())
            .size(9.0)
            .strong()
            .color(mix_color(pal().text, pal().muted, 0.55)),
        egui::vec2(0.0, 32.0),
        palette,
    )
}

/// Небольшая кнопка-переключатель (чип) для выбора формы/режима/инструмента.
fn chip_button(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    if selected {
        soft_button(
            ui,
            egui::RichText::new(label)
                .size(11.5)
                .strong()
                .color(pal().on_accent),
            egui::vec2(0.0, 30.0),
            accent_palette(),
        )
    } else {
        soft_button(
            ui,
            egui::RichText::new(label).size(11.5).color(pal().text),
            egui::vec2(0.0, 30.0),
            ghost_palette(),
        )
    }
}

/// Основная контрастная кнопка (акцентная заливка).
fn accent_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    accent_button_sized(ui, label, width, 12.5)
}

fn accent_button_sized(ui: &mut egui::Ui, label: &str, width: f32, size: f32) -> egui::Response {
    soft_button(
        ui,
        egui::RichText::new(label)
            .size(size)
            .strong()
            .color(pal().on_accent),
        egui::vec2(width, 34.0),
        accent_palette(),
    )
}

/// Вторичная кнопка с нейтральной заливкой и тонкой рамкой.
fn ghost_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    ghost_button_sized(ui, label, width, 12.5)
}

fn ghost_button_sized(ui: &mut egui::Ui, label: &str, width: f32, size: f32) -> egui::Response {
    soft_button(
        ui,
        egui::RichText::new(label).size(size).color(pal().text),
        egui::vec2(width, 34.0),
        ghost_palette(),
    )
}

/// Вторичная кнопка удаления: красный текст на мягкой красной подложке.
fn delete_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    delete_button_sized(ui, label, width, 12.5)
}

fn delete_button_sized(ui: &mut egui::Ui, label: &str, width: f32, size: f32) -> egui::Response {
    soft_button(
        ui,
        egui::RichText::new(label).size(size).color(pal().danger),
        egui::vec2(width, 34.0),
        delete_palette(),
    )
}

/// Заголовок секции внутри карточки Designer.
fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 2.6, pal().accent);
        ui.label(
            egui::RichText::new(title.to_uppercase())
                .size(9.5)
                .strong()
                .color(mix_color(pal().text, pal().muted, 0.30)),
        );
    });
    ui.add_space(5.0);
}

/// Подзаголовок внутри секции (например, «Векторные слои»).
fn subsection_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(7.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (dot, _) = ui.allocate_exact_size(egui::vec2(5.0, 5.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 2.0, pal().muted_dim);
        ui.label(
            egui::RichText::new(title.to_uppercase())
                .size(9.0)
                .color(pal().muted),
        );
    });
    ui.add_space(4.0);
}

/// Строка «подпись + ползунок» с единым форматированием. Ползунок занимает
/// всю доступную ширину карточки, чтобы длинные ряды не выглядели обрезанными.
fn slider_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    precision: SliderPrecision,
    suffix: &str,
) -> bool {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(label).small().color(pal().muted));
    ui.add_space(3.0);
    let value_room = if precision.decimals >= 4 { 132.0 } else { 108.0 };
    ui.spacing_mut().slider_width = (ui.available_width() - value_room).clamp(70.0, 620.0);
    ui.add(
        egui::Slider::new(value, range)
            .suffix(suffix)
            .step_by(precision.step)
            .max_decimals(precision.decimals)
            .custom_formatter(move |value, _range| {
                format_slider_number(value, precision.decimals)
            }),
    )
    .changed()
}

/// Форматирует число с точностью до `max_decimals` знаков, убирая лишние
/// нули справа: `11.5`, а не `11.50`; `8`, а не `8.0`. Точность сохраняется,
/// пока она действительно нужна (например, `11.4963` в Extended).
fn format_slider_number(value: f64, max_decimals: usize) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let max_decimals = max_decimals.min(8);
    let mut text = format!("{value:.max_decimals$}");
    if max_decimals > 0 {
        if text.contains('.') {
            while text.ends_with('0') {
                text.pop();
            }
            if text.ends_with('.') {
                text.pop();
            }
        }
        if text == "-0" {
            text = "0".to_owned();
        }
    }
    text
}

/// Ползунок размера в условных единицах (не в пикселях).
fn unit_slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    precision: SliderPrecision,
) -> bool {
    slider_row(ui, label, value, range, precision, t(" u"))
}

/// Строка луча креста: галочка видимости + длина. Подписи выровнены по
/// фиксированной колонке, поэтому ползунки всех лучей начинаются на одной оси.
fn ray_row(
    ui: &mut egui::Ui,
    label: &str,
    enabled: &mut bool,
    length: &mut f32,
    precision: SliderPrecision,
) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.allocate_ui_with_layout(
            egui::vec2(88.0, 24.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.checkbox(enabled, egui::RichText::new(label).color(pal().text));
            },
        );
        let value_room = if precision.decimals >= 4 { 132.0 } else { 108.0 };
        ui.spacing_mut().slider_width = (ui.available_width() - value_room).clamp(70.0, 620.0);
        ui.add_enabled(
            *enabled,
            egui::Slider::new(length, 0.0..=300.0)
                .suffix(t(" u"))
                .step_by(precision.step)
                .max_decimals(precision.decimals)
                .custom_formatter(move |value, _range| {
                    format_slider_number(value, precision.decimals)
                }),
        );
    });
}

/// Строка «подпись + пикер цвета слоя» (цвет хранится в RGBA).
fn layer_color_row(ui: &mut egui::Ui, label: &str, color: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(egui::RichText::new(label).small().color(pal().muted));
        let mut picked = rgb_of(*color);
        if ui.color_edit_button_srgba(&mut picked).changed() {
            *color = [picked.r(), picked.g(), picked.b(), 255];
        }
    });
}

/// Клетка сетки 32×32 под точкой `pos` (координаты экрана).
fn art_cell_at(rect: egui::Rect, cell: f32, pos: egui::Pos2) -> (usize, usize) {
    let x = (((pos.x - rect.left()) / cell).floor() as i32).clamp(0, ART_SIZE as i32 - 1) as usize;
    let y = (((pos.y - rect.top()) / cell).floor() as i32).clamp(0, ART_SIZE as i32 - 1) as usize;
    (x, y)
}

fn set_art_cell(art: &mut PixelArt, x: usize, y: usize, on: bool, symmetric: bool) {
    if symmetric {
        art.set_symmetric(x, y, on);
    } else {
        art.set(x, y, on);
    }
}

/// Рисует линию Брезенхэма между клетками, чтобы быстрый жест мышью не
/// оставлял разрывов.
fn paint_art_line(
    art: &mut PixelArt,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    on: bool,
    symmetric: bool,
) {
    let (mut x, mut y) = (x0, y0);
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if x >= 0 && y >= 0 && (x as usize) < ART_SIZE && (y as usize) < ART_SIZE {
            set_art_cell(art, x as usize, y as usize, on, symmetric);
        }
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
}

// ---------------------------------------------------------------------------
// Карточка библиотеки
// ---------------------------------------------------------------------------

/// Кнопка-действие на карточке библиотеки.
struct LibraryAction {
    use_preset: bool,
    edit: bool,
    export: bool,
    delete: bool,
}

/// Короткое описание слоёв прицела для карточки.
fn summarize_crosshair(crosshair: &Crosshair) -> String {
    let mut names: Vec<&str> = Vec::new();
    if let Some(cross) = &crosshair.cross {
        names.push(if cross.shape == CrossShape::T {
            t("T-cross")
        } else {
            t("cross")
        });
    }
    if crosshair.dot.is_some() {
        names.push(t("dot"));
    }
    if crosshair.ring.is_some() {
        names.push(t("ring"));
    }
    if crosshair.art.is_some_and(|art| !art.is_empty()) {
        names.push(t("art"));
    }
    let layers = if names.is_empty() {
        t("empty").to_owned()
    } else {
        names.join(" + ")
    };
    tf(
        "{} · {}% · bright {}%",
        &[
            &layers,
            &format!("{:.0}", opacity_percent(crosshair.opacity)),
            &format!("{:.0}", crosshair.brightness),
        ],
    )
}

/// Карточка сохранённого прицела: превью, название, дата и кнопки.
fn library_card(
    ui: &mut egui::Ui,
    width: f32,
    item: &SavedCrosshair,
    active: bool,
    slot: Option<PreviewSlot>,
    borderless: bool,
) -> (LibraryAction, Option<PreviewSlot>) {
    let mut action = LibraryAction {
        use_preset: false,
        edit: false,
        export: false,
        delete: false,
    };
    let mut slot = slot;
    let dark = theme::theme().is_dark();

    let response = egui::Frame::none()
        .fill(pal().card_bg)
        .rounding(egui::Rounding::same(16.0))
        .stroke(egui::Stroke::new(
            if active { 1.6_f32 } else { 1.0_f32 },
            if active { pal().accent } else { pal().border },
        ))
        .shadow(card_shadow())
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width((width - 28.0).max(120.0));
            ui.vertical(|ui| {
                // Превью прицела тем же рендером, что и оверлей.
                let preview_height = clamp_value(ui.available_width() * 0.42, 100.0, 136.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), preview_height),
                    egui::Sense::hover(),
                );

                let ppp = ui.ctx().pixels_per_point().clamp(1.0, 3.0);
                let px_w = (rect.width() * ppp).round().max(16.0) as u32;
                let px_h = (rect.height() * ppp).round().max(16.0) as u32;
                let preview = preview_variant(&item.crosshair, borderless);
                let zoom = preview_zoom(&preview, rect.width(), rect.height(), CARD_PREVIEW_MAX_ZOOM);
                let px_per_unit = zoom * ppp;
                let sig = preview_signature(&preview, "card", px_w, px_h, px_per_unit);
                if slot.as_ref().map(|s| s.sig != sig).unwrap_or(true) {
                    if let Some(image) = render_preview_image(&preview, px_w, px_h, px_per_unit) {
                        match &mut slot {
                            Some(existing) => {
                                existing.tex.set(image, egui::TextureOptions::LINEAR);
                                existing.sig = sig;
                            }
                            None => {
                                let tex = ui.ctx().load_texture(
                                    "library_card_preview",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                );
                                slot = Some(PreviewSlot { sig, tex });
                            }
                        }
                    }
                }

                let painter = ui.painter();
                let preview_rounding = egui::Rounding::same(11.0);
                painter.rect_filled(rect, preview_rounding, pal().preview_canvas);
                paint_preview_guides(painter, rect);
                if let Some(existing) = &slot {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(existing.tex.id(), rect, uv, egui::Color32::WHITE);
                }
                painter.rect_stroke(
                    rect,
                    preview_rounding,
                    egui::Stroke::new(
                        1.0_f32,
                        with_alpha(pal().accent, if dark { 42 } else { 32 }),
                    ),
                );
                if active {
                    let badge = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - 76.0, rect.top() + 9.0),
                        egui::vec2(67.0, 21.0),
                    );
                    painter.rect_filled(badge, egui::Rounding::same(10.5), pal().accent);
                    painter.text(
                        badge.center(),
                        egui::Align2::CENTER_CENTER,
                        t("ACTIVE"),
                        egui::FontId::proportional(8.8),
                        pal().on_accent,
                    );
                }

                ui.add_space(11.0);
                ui.label(
                    egui::RichText::new(t("Preset").to_uppercase())
                        .size(8.5)
                        .strong()
                        .color(pal().muted_dim),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&item.name)
                            .strong()
                            .size(17.0)
                            .color(pal().text),
                    )
                    .wrap(),
                );
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(if item.created.is_empty() {
                            t("Saved crosshair").to_owned()
                        } else {
                            tf("Created {}", &[&item.created])
                        })
                        .small()
                        .color(pal().muted),
                    )
                    .wrap(),
                );
                ui.add_space(1.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(summarize_crosshair(&item.crosshair))
                            .small()
                            .color(pal().muted_dim),
                    )
                    .wrap(),
                );

                ui.add_space(13.0);
                let button_gap = 7.0;
                let button_width = ((ui.available_width() - button_gap * 3.0) / 4.0).max(40.0);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.spacing_mut().button_padding = egui::vec2(4.0, 7.0);
                    ui.horizontal(|ui| {
                        if accent_button_sized(ui, t("Use"), button_width, 11.0).clicked() {
                            action.use_preset = true;
                        }
                        ui.add_space(button_gap);
                        if ghost_button_sized(ui, t("Edit"), button_width, 11.0).clicked() {
                            action.edit = true;
                        }
                        ui.add_space(button_gap);
                        if ghost_button_sized(ui, t("Export"), button_width, 11.0).clicked() {
                            action.export = true;
                        }
                        ui.add_space(button_gap);
                        if delete_button_sized(ui, t("Delete"), button_width, 11.0).clicked() {
                            action.delete = true;
                        }
                    });
                });
            });
        })
        .response;
    paint_card_highlight(ui.painter(), response.rect, 16.0);

    (action, slot)
}

// ---------------------------------------------------------------------------
// Мелкие элементы интерфейса
// ---------------------------------------------------------------------------

/// Карточка с зелёной обводкой: жирный заголовок и необязательное
/// серое пояснение мелким шрифтом.
fn notification_card(ui: &mut egui::Ui, title: &str, hint: Option<&str>) {
    let response = egui::Frame::none()
        .fill(pal().toast_bg)
        .stroke(egui::Stroke::new(
            1.0_f32,
            with_alpha(pal().accent, if theme::theme().is_dark() { 70 } else { 46 }),
        ))
        .rounding(egui::Rounding::same(13.0))
        .shadow(card_shadow())
        .inner_margin(egui::Margin::symmetric(18.0, 12.0))
        .show(ui, |ui| {
            let screen = ui.ctx().screen_rect().width();
            ui.set_min_width(clamp_value(screen - 90.0, 220.0, 360.0));
            ui.set_max_width(clamp_value(screen - 60.0, 240.0, 520.0));

            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 3.5, pal().accent);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(title)
                            .strong()
                            .size(13.5)
                            .color(pal().text),
                    )
                    .wrap(),
                );
            });

            if let Some(hint) = hint {
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(hint).small().weak().color(pal().muted))
                        .wrap(),
                );
            }
        })
        .response;
    paint_card_highlight(ui.painter(), response.rect, 13.0);
}

fn settings_card(
    ui: &mut egui::Ui,
    title: &str,
    contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let response = styled_card(egui::Margin::symmetric(18.0, 16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            card_title(ui, title);
            ui.add_space(8.0);
            contents(ui);
        })
        .response;
    paint_card_highlight(ui.painter(), response.rect, 16.0);
    ui.add_space(14.0);
    response
}

fn view_heading(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        egui::Frame::none()
            .fill(pal().accent_dim)
            .rounding(egui::Rounding::same(9.0))
            .inner_margin(egui::Margin::symmetric(10.0, 3.0))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("OVERHUD")
                        .size(8.5)
                        .strong()
                        .color(pal().accent),
                );
            });
        let (line, _) = ui.allocate_exact_size(egui::vec2(54.0, 1.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(line, egui::Rounding::ZERO, pal().border);
    });
    ui.add_space(12.0);
    let size = if ui.available_width() < 620.0 { 30.0 } else { 38.0 };
    ui.label(
        egui::RichText::new(title)
            .strong()
            .size(size)
            .color(pal().text),
    );
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(egui::RichText::new(subtitle).size(12.0).color(pal().muted)).wrap(),
    );
}

// ---------------------------------------------------------------------------
// Рисование
// ---------------------------------------------------------------------------

/// Санта-шляпа: красный колпак с белой опушкой и помпоном.
///
/// `base_center` — середина опушки, `width` — ширина шляпы, `tilt` — наклон
/// в радианах (положительный — колпак заваливается вправо). Рисуется
/// процедурно, без картинок, и масштабируется под любой размер логотипа.
fn draw_santa_hat(painter: &egui::Painter, base_center: egui::Pos2, width: f32, tilt: f32) {
    if width < 4.0 {
        return;
    }
    let cos = tilt.cos();
    let sin = tilt.sin();
    let rot = |v: egui::Vec2| egui::vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
    let p = |x: f32, y: f32| base_center + rot(egui::vec2(x * width, y * width));

    let red = egui::Color32::from_rgb(224, 58, 62);
    let red_dark = egui::Color32::from_rgb(172, 34, 42);
    let white = egui::Color32::from_rgb(246, 247, 249);
    let white_dim = egui::Color32::from_rgb(212, 217, 224);

    let brim_left = p(-0.58, 0.0);
    let brim_right = p(0.58, 0.0);
    let tip = p(0.70, -0.98);

    // Колпак.
    painter.add(egui::Shape::convex_polygon(
        vec![brim_left, brim_right, tip],
        red,
        egui::Stroke::new((width * 0.045).max(1.0), red_dark),
    ));
    // Складка ткани для объёма.
    painter.add(egui::Shape::convex_polygon(
        vec![p(-0.28, -0.20), p(0.04, -0.22), p(0.30, -0.62)],
        red_dark,
        egui::Stroke::NONE,
    ));

    // Белая опушка с закруглёнными концами.
    let brim_w = (width * 0.27).max(2.0);
    painter.line_segment([brim_left, brim_right], egui::Stroke::new(brim_w, white));
    painter.circle_filled(brim_left, brim_w * 0.5, white);
    painter.circle_filled(brim_right, brim_w * 0.5, white);
    for index in 0..5 {
        let t = 0.1 + index as f32 * 0.2;
        let dot = brim_left + (brim_right - brim_left) * t + rot(egui::vec2(0.0, width * 0.045));
        painter.circle_filled(dot, (brim_w * 0.22).max(1.0), white_dim);
    }

    // Помпон на кончике.
    let pom = tip + rot(egui::vec2(0.02, 0.03)) * width;
    let pom_r = (width * 0.21).max(2.0);
    painter.circle_filled(pom, pom_r, white);
    painter.circle_filled(
        pom + egui::vec2(-pom_r * 0.28, -pom_r * 0.28),
        pom_r * 0.32,
        white_dim,
    );
}

/// Маленький логотип для рельса и узкой шапки: знак OverHUD с Санта-шляпой.
///
/// Если растровый ассет `assets/logo.rgba` загружен, рисуется он (это
/// присланный логотип); иначе используется векторный запасной значок.
fn draw_logo(
    painter: &egui::Painter,
    rect: egui::Rect,
    color: egui::Color32,
    texture: Option<&egui::TextureHandle>,
) {
    if let Some(texture) = texture {
        let [tw, th] = texture.size();
        if tw > 0 && th > 0 {
            // Логотип нарисован для тёмного фона: подкладываем тёмную
            // скруглённую плитку, чтобы белая опушка шапки читалась и в
            // светлой теме.
            let badge = egui::Rect::from_center_size(rect.center(), rect.size());
            painter.rect_filled(
                badge,
                egui::Rounding::same(rect.width() * 0.24),
                egui::Color32::from_rgb(15, 14, 25),
            );
            painter.rect_stroke(
                badge,
                egui::Rounding::same(rect.width() * 0.24),
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(46, 41, 72)),
            );

            let inner = badge.shrink(rect.width() * 0.06);
            let aspect = tw as f32 / th as f32;
            let mut width = inner.width();
            let mut height = width / aspect;
            if height > inner.height() {
                height = inner.height();
                width = height * aspect;
            }
            let target = egui::Rect::from_center_size(inner.center(), egui::vec2(width, height));
            painter.image(
                texture.id(),
                target,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            return;
        }
    }

    let badge = egui::Rect::from_center_size(
        rect.center() + egui::vec2(0.0, 1.5),
        egui::vec2(rect.width(), rect.height() * 0.86),
    );
    painter.rect_filled(badge, egui::Rounding::same(rect.width() * 0.26), pal().accent_dim);
    painter.rect_stroke(
        badge,
        egui::Rounding::same(rect.width() * 0.26),
        egui::Stroke::new(1.0_f32, pal().accent),
    );

    let center = badge.center() + egui::vec2(0.0, rect.height() * 0.08);
    let radius = rect.width() * 0.19;
    let sw = (rect.width() * 0.095).max(1.6);
    painter.circle_stroke(center, radius, egui::Stroke::new(sw, color));
    painter.circle_filled(center, sw * 0.62, color);
    for dir in [
        egui::vec2(0.0, -1.0),
        egui::vec2(0.0, 1.0),
        egui::vec2(-1.0, 0.0),
        egui::vec2(1.0, 0.0),
    ] {
        painter.line_segment(
            [
                center + dir * (radius + sw * 0.75),
                center + dir * (radius + sw * 1.75),
            ],
            egui::Stroke::new(sw * 0.8, color),
        );
    }

    draw_santa_hat(
        painter,
        egui::pos2(rect.center().x - rect.width() * 0.02, rect.top() + rect.height() * 0.37),
        rect.width() * 0.42,
        0.28,
    );
}

fn draw_icon(painter: &egui::Painter, icon: Icon, rect: egui::Rect, color: egui::Color32) {
    let center = rect.center();

    match icon {
        Icon::Library => {
            for offset in [
                egui::vec2(-4.0, 0.0),
                egui::vec2(0.0, 0.0),
                egui::vec2(4.0, 0.0),
            ] {
                painter.rect_stroke(
                    egui::Rect::from_center_size(center + offset, egui::vec2(14.0, 18.0)),
                    egui::Rounding::same(3.0),
                    egui::Stroke::new(1.8_f32, color),
                );
            }
        }
        Icon::Designer => {
            painter.line_segment(
                [
                    center + egui::vec2(-9.0, 9.0),
                    center + egui::vec2(7.0, -7.0),
                ],
                egui::Stroke::new(2.2_f32, color),
            );
            painter.line_segment(
                [
                    center + egui::vec2(4.0, -10.0),
                    center + egui::vec2(10.0, -4.0),
                ],
                egui::Stroke::new(2.2_f32, color),
            );
            painter.circle_filled(center + egui::vec2(-9.0, 9.0), 2.2, color);
        }
        Icon::Settings => {
            painter.circle_stroke(center, 6.0, egui::Stroke::new(2.0_f32, color));
            painter.circle_filled(center, 1.8, color);
            for index in 0..8 {
                let angle = index as f32 * std::f32::consts::TAU / 8.0;
                let dir = egui::vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [center + dir * 8.0, center + dir * 11.0],
                    egui::Stroke::new(2.0_f32, color),
                );
            }
        }
    }
}

/// Ориентиры внутри области превью: окружности и линии через центр экрана.
/// Рисуются под прозрачным изображением прицела.
fn paint_preview_guides(painter: &egui::Painter, rect: egui::Rect) {
    let center = rect.center();
    let radius = rect.width().min(rect.height()) * 0.5;
    if radius < 12.0 {
        return;
    }
    let ring = egui::Stroke::new(1.0_f32, pal().preview_grid);
    painter.circle_stroke(center, radius * 0.35, ring);
    painter.circle_stroke(center, radius * 0.7, ring);
    let axis = egui::Stroke::new(1.0_f32, pal().preview_axis);
    painter.line_segment(
        [
            egui::pos2(rect.left(), center.y),
            egui::pos2(rect.right(), center.y),
        ],
        axis,
    );
    painter.line_segment(
        [
            egui::pos2(center.x, rect.top()),
            egui::pos2(center.x, rect.bottom()),
        ],
        axis,
    );
}

// ---------------------------------------------------------------------------
// Тема и окно
// ---------------------------------------------------------------------------

/// Позиция курсора в физических пикселях экрана.
#[cfg(windows)]
fn win32_cursor_pos() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    unsafe {
        GetCursorPos(&mut point).ok()?;
    }
    Some((point.x, point.y))
}

/// Внешний прямоугольник окна (left, top, right, bottom) в физических пикселях.
#[cfg(windows)]
fn win32_window_rect(hwnd: windows::Win32::Foundation::HWND) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut rect = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut rect).ok()?;
    }
    Some((rect.left, rect.top, rect.right, rect.bottom))
}

/// Перемещает/изменяет размер окна без активации и без изменения Z-порядка.
#[cfg(windows)]
fn win32_set_window_rect(hwnd: windows::Win32::Foundation::HWND, rect: (i32, i32, i32, i32)) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    let (left, top, right, bottom) = rect;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            windows::Win32::Foundation::HWND::default(),
            left,
            top,
            (right - left).max(1),
            (bottom - top).max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(windows)]
fn hwnd_from_frame(frame: &eframe::Frame) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = frame.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(windows::Win32::Foundation::HWND(
            win32.hwnd.get() as *mut core::ffi::c_void,
        )),
        _ => None,
    }
}

/// Ставит окно настроек ровно по центру рабочей области основного монитора
/// (без вылезания за панель задач) на любом разрешении.
#[cfg(windows)]
fn center_settings_window(frame: &eframe::Frame) {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetSystemMetrics, GetWindowRect, SetWindowPos, SM_CXSCREEN, SM_CYSCREEN,
        SWP_NOACTIVATE, SWP_NOZORDER,
    };

    let Some(hwnd) = hwnd_from_frame(frame) else {
        return;
    };

    unsafe {
        let mut window_rect = RECT::default();
        let mut client_rect = RECT::default();
        if GetWindowRect(hwnd, &mut window_rect).is_err()
            || GetClientRect(hwnd, &mut client_rect).is_err()
        {
            return;
        }
        // Разница между внешним и внутренним размером: рамка + заголовок.
        let extra_w = ((window_rect.right - window_rect.left)
            - (client_rect.right - client_rect.left))
            .max(0);
        let extra_h = ((window_rect.bottom - window_rect.top)
            - (client_rect.bottom - client_rect.top))
            .max(0);

        let (work_left, work_top, work_w, work_h) = overlay::primary_work_area().unwrap_or_else(|| {
            (
                0,
                0,
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
            )
        });
        if work_w <= 0 || work_h <= 0 {
            return;
        }

        // Клиентская часть не должна вылезать за рабочую область.
        let max_client_w = (work_w - extra_w - 16).max(320);
        let max_client_h = (work_h - extra_h - 16).max(360);
        let mut client_w = (client_rect.right - client_rect.left).min(max_client_w);
        let mut client_h = (client_rect.bottom - client_rect.top).min(max_client_h);
        client_w = client_w.max(360.min(max_client_w));
        client_h = client_h.max(480.min(max_client_h));

        let outer_w = client_w + extra_w;
        let outer_h = client_h + extra_h;
        let x = work_left + (work_w - outer_w) / 2;
        let y = work_top + (work_h - outer_h) / 2;

        if let Err(error) = SetWindowPos(
            hwnd,
            HWND::default(),
            x,
            y,
            outer_w,
            outer_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) {
            eprintln!("[ui] center settings window: {error}");
        }
    }
}

#[cfg(not(windows))]
fn center_settings_window(_frame: &eframe::Frame) {}

fn configure_style(ctx: &egui::Context) {
    let dark = theme::theme().is_dark();
    let mut style = (*ctx.style()).clone();
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = pal().bg;
    visuals.window_fill = pal().card_bg;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, pal().border);
    visuals.extreme_bg_color = pal().input_bg;
    visuals.faint_bg_color = pal().card_bg;
    visuals.hyperlink_color = pal().accent;
    visuals.override_text_color = Some(pal().text);
    visuals.slider_trailing_fill = true;
    visuals.selection.bg_fill = pal().selection_bg;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, pal().accent);
    visuals.window_rounding = egui::Rounding::same(16.0);
    visuals.menu_rounding = egui::Rounding::same(12.0);

    let hover_border = with_alpha(pal().accent, if dark { 96 } else { 60 });

    visuals.widgets.noninteractive.bg_fill = pal().card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = pal().card_bg;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, pal().border);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, pal().text);
    visuals.widgets.noninteractive.rounding = egui::Rounding::same(10.0);
    visuals.widgets.noninteractive.expansion = 0.0;

    visuals.widgets.inactive.bg_fill = pal().widget_bg;
    visuals.widgets.inactive.weak_bg_fill = pal().widget_bg;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, pal().border);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, pal().text);
    visuals.widgets.inactive.rounding = egui::Rounding::same(9.0);
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = pal().widget_hover;
    visuals.widgets.hovered.weak_bg_fill = pal().widget_hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, hover_border);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, pal().accent);
    visuals.widgets.hovered.rounding = egui::Rounding::same(9.0);
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = pal().selection_bg;
    visuals.widgets.active.weak_bg_fill = pal().selection_bg;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, pal().accent);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.5_f32, pal().accent);
    visuals.widgets.active.rounding = egui::Rounding::same(9.0);
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = pal().card_hover;
    visuals.widgets.open.weak_bg_fill = pal().card_hover;
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, hover_border);
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, pal().accent);
    visuals.widgets.open.rounding = egui::Rounding::same(9.0);
    visuals.widgets.open.expansion = 0.0;

    visuals.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 18.0),
        blur: 44.0,
        spread: 0.0,
        color: shadow_soft(if dark { 150 } else { 60 }),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 30.0,
        spread: 0.0,
        color: shadow_soft(if dark { 130 } else { 52 }),
    };

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(9.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.slider_width = 200.0;
    style.spacing.window_margin = egui::Margin::same(18.0);
    style.spacing.menu_margin = egui::Margin::same(8.0);

    // Тонкий плавающий скроллбар, который слегка виден всегда и
    // проявляется при наведении — как в современных редакторах.
    let mut scroll = egui::style::ScrollStyle::floating();
    scroll.floating = true;
    scroll.bar_width = 10.0;
    scroll.floating_width = 5.0;
    scroll.bar_inner_margin = 4.0;
    scroll.bar_outer_margin = 2.0;
    scroll.handle_min_length = 36.0;
    scroll.floating_allocated_width = 4.0;
    scroll.foreground_color = true;
    scroll.dormant_handle_opacity = 0.35;
    scroll.dormant_background_opacity = 0.0;
    scroll.active_background_opacity = 0.25;
    scroll.interact_background_opacity = 0.5;
    style.spacing.scroll = scroll;

    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));

    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::{
        apply_simple_kind_to, base64_url_decode, base64_url_encode, crosshair_from_value,
        decode_share_payload, encode_crosshair_payload, extract_share_code, opacity_from_percent,
        opacity_percent, parse_import_text, preview_zoom, simple_kind_of, LibraryState, SimpleKind,
    };
    use crate::crosshair::{CrossShape, Crosshair, DotCfg, PixelArt};
    use crate::i18n::t;
    use eframe::egui;

    const SAMPLE_JSON: &str = r#"{"name":"Custom Crosshair","created":"11.12.2026","kind":"cross","thickness":2.0,"gap":6.0,"length":42.0,"color":[0,255,127,255],"opacity":255}"#;
    const SAMPLE_CODE: &str = "eyJuYW1lIjoiQ3VzdG9tIENyb3NzaGFpciIsImNyZWF0ZWQiOiIxMS4xMi4yMDI2Iiwia2luZCI6ImNyb3NzIiwidGhpY2tuZXNzIjoyLjAsImdhcCI6Ni4wLCJsZW5ndGgiOjQyLjAsImNvbG9yIjpbMCwyNTUsMTI3LDI1NV0sIm9wYWNpdHkiOjI1NX0";

    #[test]
    fn base64_url_matches_known_vectors() {
        assert_eq!(base64_url_encode(b""), "");
        assert_eq!(base64_url_encode(b"f"), "Zg");
        assert_eq!(base64_url_encode(b"fo"), "Zm8");
        assert_eq!(base64_url_encode(b"foo"), "Zm9v");
        assert_eq!(base64_url_encode(b"foob"), "Zm9vYg");
        assert_eq!(base64_url_encode(b"fooba"), "Zm9vYmE");
        assert_eq!(base64_url_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn base64_url_roundtrip_restores_json() {
        let code = base64_url_encode(SAMPLE_JSON.as_bytes());
        assert_eq!(code, SAMPLE_CODE);
        let decoded = base64_url_decode(&code).expect("код должен декодироваться");
        assert_eq!(String::from_utf8(decoded).expect("UTF-8"), SAMPLE_JSON);
    }

    #[test]
    fn base64_url_decode_tolerates_padding_and_whitespace() {
        let decoded = base64_url_decode("Zm9v\nYmFy==").expect("код должен декодироваться");
        assert_eq!(decoded, b"foobar");
    }

    #[test]
    fn base64_url_decode_rejects_garbage() {
        assert!(base64_url_decode("не-base64").is_err());
        assert!(base64_url_decode("Z").is_err());
    }

    #[test]
    fn extract_share_code_accepts_url_and_bare_code() {
        let full = format!("https://example.com/?d={SAMPLE_CODE}");
        assert_eq!(extract_share_code(&full).as_deref(), Some(SAMPLE_CODE));

        let with_extra = format!("https://example.com/?utm=1&d={SAMPLE_CODE}&x=2#top");
        assert_eq!(
            extract_share_code(&with_extra).as_deref(),
            Some(SAMPLE_CODE)
        );
        assert_eq!(extract_share_code("  ").as_deref(), None);
        assert_eq!(extract_share_code("https://example.com/?d=").as_deref(), None);
    }

    #[test]
    fn legacy_share_payload_reads_back_from_code() {
        let payload = decode_share_payload(SAMPLE_CODE).expect("payload должен читаться");
        assert_eq!(payload.kind, "cross");
        assert_eq!(payload.name, "Custom Crosshair");
        assert_eq!(payload.color, vec![0, 255, 127, 255]);
        assert!((payload.thickness - 2.0).abs() < f32::EPSILON);
        assert!((payload.gap - 6.0).abs() < f32::EPSILON);
        assert!((payload.length - 42.0).abs() < f32::EPSILON);
        // Новые поля в старом коде отсутствуют — serde подставляет дефолты.
        assert!((payload.brightness - 100.0).abs() < f32::EPSILON);
        assert!(payload.outline);
        assert_eq!(payload.outline_color, vec![0, 0, 0, 255]);
        assert!((payload.outline_thickness - 0.5).abs() < f32::EPSILON);
        assert!(!payload.dot);
    }

    #[test]
    fn copy_payload_roundtrip_keeps_only_crosshair() {
        let mut original = Crosshair::default();
        original.brightness = 170.0;
        original.opacity = 200;
        original.rotation = 30.0;
        original.offset = (5.0, -4.0);
        original.dot = Some(DotCfg {
            radius: 3.0,
            color: [10, 20, 30, 255],
        });
        if let Some(cross) = &mut original.cross {
            cross.len_top = 14.0;
            cross.len_bottom = 9.0;
            cross.round_caps = true;
        }

        let text = encode_crosshair_payload(&original).expect("сериализация");
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(value["format"], "crosshair-overlay");
        assert_eq!(value["version"], 1);
        // В буфере только параметры прицела: никаких ссылок, дат и имён.
        assert!(value.get("name").is_none());
        assert!(value.get("created").is_none());
        assert!(!text.contains("http"));

        let (_, parsed) = parse_import_text(&text).expect("разбор");
        assert_eq!(parsed, original.sanitized());
    }

    #[test]
    fn import_accepts_raw_crosshair_and_legacy_share_link() {
        let raw = serde_json::to_string(&Crosshair::default()).expect("JSON");
        let (_, parsed) = parse_import_text(&raw).expect("голый Crosshair читается");
        assert_eq!(parsed, Crosshair::default().sanitized());

        let link = format!("https://example.com/?d={SAMPLE_CODE}");
        let (name, legacy) = parse_import_text(&link).expect("старая ссылка читается");
        assert_eq!(name, "Custom Crosshair");
        let cross = legacy.cross.expect(t("cross"));
        assert!((cross.gap - 6.0).abs() < f32::EPSILON);
        assert!((cross.len_top - 42.0).abs() < f32::EPSILON);
        let _ = crosshair_from_value(serde_json::from_str(SAMPLE_JSON).expect("value"));

        assert!(parse_import_text("просто текст").is_err());
        assert!(parse_import_text("").is_err());
    }

    #[test]
    fn library_json_roundtrip_keeps_full_presets() {
        let library = LibraryState::seeded();
        let json = library.to_json().expect("сериализация библиотеки");
        let restored = LibraryState::from_json(&json).expect("разбор библиотеки");

        assert_eq!(
            restored.saved_crosshairs.len(),
            library.saved_crosshairs.len()
        );
        for (original, loaded) in library
            .saved_crosshairs
            .iter()
            .zip(restored.saved_crosshairs.iter())
        {
            assert_eq!(loaded.name, original.name);
            assert_eq!(loaded.created, original.created);
            assert_eq!(loaded.crosshair, original.crosshair);
        }
    }

    #[test]
    fn library_json_reads_old_flat_format_and_tolerates_empty_list() {
        let old = r#"[
            {"name":"Neon Fang","created":"05.12.2026","kind":"cross","thickness":2.0,"gap":6.0,"length":42.0,"color":[0,255,127,255],"opacity":255},
            {"name":"  ","kind":"dot","thickness":4.0,"gap":0.0,"length":0.0,"color":[230,232,235,255],"opacity":255,"brightness":200.0,"outline":true,"outline_color":[0,0,0,255],"outline_thickness":0.5,"dot":false,"dot_size":2.0}
        ]"#;
        let library = LibraryState::from_json(old).expect("старый формат читается");
        assert_eq!(library.saved_crosshairs.len(), 2);
        assert_eq!(library.saved_crosshairs[0].name, "Neon Fang");
        let cross = library.saved_crosshairs[0]
            .crosshair
            .cross
            .expect(t("cross"));
        assert!((cross.gap - 6.0).abs() < f32::EPSILON);
        assert!((cross.len_left - 42.0).abs() < f32::EPSILON);
        assert_eq!(library.saved_crosshairs[1].name, t("Untitled"));
        assert!(library.saved_crosshairs[1].crosshair.dot.is_some());

        let empty = LibraryState::from_json("[]").expect("пустой массив читается");
        assert!(empty.saved_crosshairs.is_empty());
    }

    #[test]
    fn library_json_rejects_unknown_kind_and_wrong_color() {
        let bad_kind = r#"[{"name":"X","kind":"star","thickness":2.0,"gap":0.0,"length":10.0,"color":[0,255,0,255],"opacity":255}]"#;
        let error = LibraryState::from_json(bad_kind).expect_err("неизвестный тип — ошибка");
        assert!(format!("{error:#}").contains("unknown type"), "{error:#}");

        let bad_color = r#"[{"name":"X","kind":"dot","color":[0,255,0],"opacity":255}]"#;
        let error = LibraryState::from_json(bad_color).expect_err("неполный цвет — ошибка");
        assert!(format!("{error:#}").contains("four RGBA channels"), "{error:#}");
    }

    #[test]
    fn legacy_presets_fill_missing_or_broken_sizes_with_defaults() {
        let missing = r#"[{"name":"Old","kind":"cross","color":[0,255,127,255],"opacity":255}]"#;
        let library = LibraryState::from_json(missing).expect("без размеров читается");
        let cross = library.saved_crosshairs[0].crosshair.cross.expect(t("cross"));
        assert!((cross.thickness - 2.0).abs() < f32::EPSILON);
        assert!((cross.gap - 3.0).abs() < f32::EPSILON);
        assert!((cross.len_top - 5.0).abs() < f32::EPSILON);

        let broken = r#"[{"name":"Broken","kind":"cross","thickness":0.0,"gap":-5.0,"length":0.0,"color":[0,255,127,255],"opacity":255}]"#;
        let library = LibraryState::from_json(broken).expect("нулевые размеры исправляются");
        let cross = library.saved_crosshairs[0].crosshair.cross.expect(t("cross"));
        assert!((cross.thickness - 2.0).abs() < f32::EPSILON);
        assert!((cross.gap - 3.0).abs() < f32::EPSILON);
        assert!((cross.len_top - 5.0).abs() < f32::EPSILON);
    }

    #[test]
    fn preview_zoom_fits_large_and_boosts_small() {
        let small = Crosshair::default();
        let small_zoom = preview_zoom(&small, 300.0, 300.0, 3.0);
        assert!((small_zoom - 3.0).abs() < 1e-6, "{small_zoom}");

        let mut huge = Crosshair::default();
        if let Some(cross) = &mut huge.cross {
            cross.len_top = 300.0;
            cross.len_bottom = 300.0;
            cross.len_left = 300.0;
            cross.len_right = 300.0;
            cross.gap = 100.0;
        }
        let huge_zoom = preview_zoom(&huge, 300.0, 300.0, 3.0);
        assert!(huge_zoom < 1.0, "{huge_zoom}");
        assert!(huge_zoom > 0.02);
    }

    #[test]
    fn simple_kind_detection() {
        assert_eq!(simple_kind_of(&Crosshair::default()), SimpleKind::Cross);
        let mut dot = Crosshair::default();
        dot.cross = None;
        dot.dot = Some(DotCfg::default());
        assert_eq!(simple_kind_of(&dot), SimpleKind::Dot);
    }

    #[test]
    fn switching_t_cross_back_to_cross_restores_a_full_four_ray_cross() {
        let mut crosshair = Crosshair::default();
        let mut backup: Option<PixelArt> = None;

        apply_simple_kind_to(&mut crosshair, SimpleKind::TCross, &mut backup);
        let t = crosshair.cross.expect("T-cross config");
        assert_eq!(t.shape, CrossShape::T);
        assert!(t.bottom && !t.top && t.left && t.right);
        assert!(t.len_bottom >= 12.0);
        assert_eq!(simple_kind_of(&crosshair), SimpleKind::TCross);

        apply_simple_kind_to(&mut crosshair, SimpleKind::Cross, &mut backup);
        let c = crosshair.cross.expect("cross config");
        assert_eq!(c.shape, CrossShape::Cross);
        assert!(c.top, "top ray must come back after T-cross");
        assert!(c.bottom && c.left && c.right);
        assert_eq!(c.len_top, c.len_bottom);
        assert_eq!(c.len_left, c.len_right);
        assert_eq!(c.len_top, c.len_left);
        assert!(c.len_top >= 8.0);
        assert_eq!(simple_kind_of(&crosshair), SimpleKind::Cross);
    }

    #[test]
    fn switching_to_t_cross_always_enables_a_solid_bar() {
        let mut crosshair = Crosshair::default();
        let mut backup: Option<PixelArt> = None;
        if let Some(cross) = &mut crosshair.cross {
            cross.left = false;
            cross.right = false;
            cross.len_bottom = 1.0;
        }

        apply_simple_kind_to(&mut crosshair, SimpleKind::TCross, &mut backup);
        let t = crosshair.cross.expect("T-cross config");
        assert_eq!(t.shape, CrossShape::T);
        assert!(t.left && t.right && !t.top && t.bottom);
        assert!(t.len_left >= 16.0 && t.len_right >= 16.0);
        assert!(t.len_bottom >= 12.0);
    }

    #[test]
    fn opacity_percent_converts_to_alpha_and_back() {
        assert_eq!(opacity_from_percent(0.0), 0);
        assert_eq!(opacity_from_percent(100.0), 255);
        assert_eq!(opacity_from_percent(50.0), 128);
        assert_eq!(opacity_from_percent(-20.0), 0);
        assert_eq!(opacity_from_percent(140.0), 255);

        assert_eq!(opacity_percent(255), 100.0);
        assert_eq!(opacity_percent(0), 0.0);
        let half = opacity_percent(128);
        assert!((half - 50.2).abs() < 0.2, "получилось {half}");
    }

    // Тип egui используется в тестах косвенно через модуль; это подавляет
    // предупреждение о неиспользуемом импорте в некоторых конфигурациях.
    #[test]
    fn palette_color_helpers_compile() {
        let color: egui::Color32 = egui::Color32::WHITE;
        assert_eq!(color.a(), 255);
    }

    #[test]
    fn art_line_and_symmetry_helpers_fill_expected_cells() {
        use super::{paint_art_line, set_art_cell};
        use crate::crosshair::PixelArt;

        let mut art = PixelArt::default();
        // Горизонтальная линия без симметрии: 5 клеток подряд.
        paint_art_line(&mut art, 2, 3, 6, 3, true, false);
        for x in 2..=6 {
            assert!(art.get(x, 3), "клетка {x},3 должна быть закрашена");
        }
        assert!(!art.get(1, 3));
        assert!(!art.get(7, 3));

        // Ластик стирает ту же линию.
        paint_art_line(&mut art, 2, 3, 6, 3, false, false);
        assert!(art.is_empty());

        // Симметрия отражает клетку по обеим осям.
        set_art_cell(&mut art, 4, 5, true, true);
        assert!(art.get(4, 5));
        assert!(art.get(27, 5));
        assert!(art.get(4, 26));
        assert!(art.get(27, 26));
    }

    #[test]
    fn slider_numbers_trim_trailing_zeros_but_keep_precision() {
        use super::format_slider_number;

        // Extended: вплоть до 4 знаков, без принудительных нулей справа.
        assert_eq!(format_slider_number(2.0, 4), "2");
        assert_eq!(format_slider_number(11.5, 4), "11.5");
        assert_eq!(format_slider_number(11.5034, 4), "11.5034");
        assert_eq!(format_slider_number(0.0001, 4), "0.0001");
        assert_eq!(format_slider_number(-0.00001, 4), "0");
        assert_eq!(format_slider_number(8.0, 4), "8");
        // Simple: шаг 0.5, но целые значения не получают лишний «.0».
        assert_eq!(format_slider_number(161.0, 1), "161");
        assert_eq!(format_slider_number(8.5, 1), "8.5");
        assert_eq!(format_slider_number(3.0, 1), "3");
        // Отрицательные и особые значения.
        assert_eq!(format_slider_number(-2.5, 4), "-2.5");
        assert_eq!(format_slider_number(f64::NAN, 4), "NaN");
    }
}

