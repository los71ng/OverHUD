//! Составная модель прицела и его отрисовка через tiny-skia.
//!
//! Прицел — это набор независимых слоёв (точка, крест / Т-образный крест,
//! кольцо и нарисованный вручную пиксель-арт) плюс общие параметры:
//! видимость, смещение, поворот, прозрачность, яркость, обводка и анимация
//! (импульс при выстреле и сжатие при прицеливании).
//!
//! # Анимация
//!
//! Анимация не хранит кадры: она задаётся параметрами [`AnimCfg`] внутри
//! прицела, а [`AnimRuntime`] по прошедшему времени вычисляет [`AnimPose`]
//! (дополнительный зазор, масштаб). Поза применяется к копии прицела
//! методом [`Crosshair::posed`], поэтому и оверлей, и превью редактора
//! рисуют оживлённый прицел одним и тем же рендерером.
//!
//! # Единицы измерения
//!
//! Все размеры хранятся в **условных единицах** (у.е.), а не в пикселях.
//! Одна единица равна одному пикселю на экране высотой 1080 px, а на других
//! разрешениях масштабируется пропорционально высоте экрана
//! ([`Crosshair::unit_scale_for_height`]). Поэтому прицел выглядит одинаково
//! на 1280×720, 1366×768, 1920×1080, 2560×1440, 3840×2160 и на кастомных
//! разрешениях.
//!
//! # Качество
//!
//! Отрисовка идёт с суперсэмплингом: небольшой участок вокруг прицела
//! рисуется в увеличенном буфере (до 3×3 выборок на пиксель) и затем
//! усредняется в целевой pixmap. Это даёт гладкие лучи и точное положение
//! центра даже на дробных масштабах (например, 1366×768 → 0.711 у.е./px).

use serde::{Deserialize, Serialize};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Высота экрана, для которой 1 условная единица равна 1 физическому пикселю.
pub const REFERENCE_HEIGHT: f32 = 1080.0;
/// Минимальная яркость в редакторе (в процентах).
pub const BRIGHTNESS_MIN: f32 = 50.0;
/// Максимальная яркость (в процентах).
pub const BRIGHTNESS_MAX: f32 = 300.0;
/// Яркость по умолчанию: 100 % — цвет отображается как выбран.
pub const DEFAULT_BRIGHTNESS: f32 = 100.0;
/// Размер сетки пиксель-арта по каждой оси.
pub const ART_SIZE: usize = 32;
/// Максимальная сторона окна оверлея в физических пикселях.
pub const MAX_OVERLAY_SIDE: i32 = 2048;
/// Максимальное количество пикселей во временном буфере суперсэмплинга.
/// Ограничивает память и время отрисовки на больших прицелах и 4K/8K.
const MAX_SUPERSAMPLE_PIXELS: u32 = 1_400_000;

/// Цвет по умолчанию — красный, полностью непрозрачный.
const RED: [u8; 4] = [255, 0, 0, 255];

// ---------------------------------------------------------------------------
// Настройки слоёв
// ---------------------------------------------------------------------------

/// Настройки слоя «точка».
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DotCfg {
    /// Радиус точки в условных единицах.
    #[serde(default = "default_dot_radius")]
    pub radius: f32,
    /// RGBA-цвет (альфа умножается на глобальную `opacity`).
    #[serde(default = "default_red")]
    pub color: [u8; 4],
}

fn default_dot_radius() -> f32 {
    2.5
}

fn default_red() -> [u8; 4] {
    RED
}

fn default_white() -> [u8; 4] {
    [255, 255, 255, 255]
}

impl Default for DotCfg {
    fn default() -> Self {
        Self {
            radius: default_dot_radius(),
            color: RED,
        }
    }
}

/// Форма слоя «крест»: классический крест или Т-образный.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CrossShape {
    /// Четыре независимых луча (какие включены — те и рисуются).
    #[default]
    Cross,
    /// Т-образный прицел: сплошная горизонтальная перекладина через центр
    /// и верхний луч, который упирается в неё. Нижний луч не рисуется.
    T,
}

/// Настройки слоя «крест».
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossCfg {
    /// Крест или Т-образная форма.
    #[serde(default)]
    pub shape: CrossShape,
    /// Общая толщина всех лучей в условных единицах.
    #[serde(default = "default_cross_thickness")]
    pub thickness: f32,
    /// Отступ от центра до начала каждого луча в условных единицах.
    #[serde(default = "default_cross_gap")]
    pub gap: f32,
    /// Какие лучи рисовать.
    #[serde(default = "default_true")]
    pub top: bool,
    #[serde(default = "default_true")]
    pub bottom: bool,
    #[serde(default = "default_true")]
    pub left: bool,
    #[serde(default = "default_true")]
    pub right: bool,
    /// Длина каждого луча по отдельности.
    #[serde(default = "default_cross_len")]
    pub len_top: f32,
    #[serde(default = "default_cross_len")]
    pub len_bottom: f32,
    #[serde(default = "default_cross_len")]
    pub len_left: f32,
    #[serde(default = "default_cross_len")]
    pub len_right: f32,
    /// RGBA-цвет.
    #[serde(default = "default_red")]
    pub color: [u8; 4],
    /// Скруглять внешние концы лучей.
    #[serde(default)]
    pub round_caps: bool,
}

fn default_cross_thickness() -> f32 {
    2.0
}

fn default_cross_gap() -> f32 {
    3.0
}

fn default_cross_len() -> f32 {
    8.0
}

fn default_true() -> bool {
    true
}

impl Default for CrossCfg {
    fn default() -> Self {
        Self {
            shape: CrossShape::Cross,
            thickness: default_cross_thickness(),
            gap: default_cross_gap(),
            top: true,
            bottom: true,
            left: true,
            right: true,
            len_top: default_cross_len(),
            len_bottom: default_cross_len(),
            len_left: default_cross_len(),
            len_right: default_cross_len(),
            color: RED,
            round_caps: false,
        }
    }
}

impl CrossCfg {
    /// Длина ножки Т-образного прицела.
    ///
    /// Для новых пресетов ножка задаётся нижним лучом (`bottom` +
    /// `len_bottom`). Старые пресеты хранили её как верхний луч, поэтому
    /// при выключенном нижнем используется `len_top` — так исправляется
    /// перевёрнутая «Т» без миграции пользовательских файлов.
    fn t_stem_len(&self) -> f32 {
        let raw = if self.bottom && sane(self.len_bottom) > 0.0 {
            sane(self.len_bottom)
        } else if self.top {
            sane(self.len_top)
        } else if self.bottom {
            sane(self.len_bottom)
        } else {
            0.0
        };
        // Старые пресеты хранили совсем короткую ножку (3 у.е.). Не даём
        // «Т» превратиться в точку: ножка почти равна половине перекладины.
        let bar = sane(self.len_left).max(sane(self.len_right));
        raw.max(bar * 0.85)
    }
}

/// Настройки слоя «кольцо».
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RingCfg {
    /// Радиус окружности в условных единицах.
    #[serde(default = "default_ring_radius")]
    pub radius: f32,
    /// Толщина линии в условных единицах.
    #[serde(default = "default_cross_thickness")]
    pub thickness: f32,
    /// RGBA-цвет.
    #[serde(default = "default_red")]
    pub color: [u8; 4],
}

fn default_ring_radius() -> f32 {
    24.0
}

impl Default for RingCfg {
    fn default() -> Self {
        Self {
            radius: default_ring_radius(),
            thickness: default_cross_thickness(),
            color: RED,
        }
    }
}

// ---------------------------------------------------------------------------
// Анимация
// ---------------------------------------------------------------------------

fn default_shot_gap() -> f32 {
    3.0
}

fn default_shot_ms() -> f32 {
    140.0
}

fn default_ads_scale() -> f32 {
    0.75
}

fn default_ads_ms() -> f32 {
    180.0
}

/// Параметры анимации прицела (хранятся вместе с прицелом).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimCfg {
    /// Импульс при выстреле (нажатии ЛКМ/ПКМ): лучи на миг разлетаются.
    #[serde(default = "default_true")]
    pub on_shot: bool,
    /// Насколько раздвинуть лучи в пике импульса, в условных единицах.
    #[serde(default = "default_shot_gap")]
    pub shot_gap: f32,
    /// Длительность импульса в миллисекундах.
    #[serde(default = "default_shot_ms")]
    pub shot_ms: f32,
    /// Сжатие при прицеливании (ADS).
    #[serde(default = "default_true")]
    pub on_ads: bool,
    /// Масштаб прицела в режиме прицеливания, 1.0 — без изменений.
    #[serde(default = "default_ads_scale")]
    pub ads_scale: f32,
    /// Длительность перехода в режим прицеливания и обратно, мс.
    #[serde(default = "default_ads_ms")]
    pub ads_ms: f32,
}

impl Default for AnimCfg {
    fn default() -> Self {
        Self {
            on_shot: true,
            shot_gap: default_shot_gap(),
            shot_ms: default_shot_ms(),
            on_ads: true,
            ads_scale: default_ads_scale(),
            ads_ms: default_ads_ms(),
        }
    }
}

impl AnimCfg {
    /// Приводит параметры к безопасным диапазонам.
    pub fn sanitized(mut self) -> Self {
        self.shot_gap = finite(self.shot_gap).clamp(0.0, 200.0);
        self.shot_ms = if self.shot_ms.is_finite() {
            self.shot_ms.clamp(20.0, 2000.0)
        } else {
            default_shot_ms()
        };
        self.ads_scale = if self.ads_scale.is_finite() {
            self.ads_scale.clamp(0.1, 2.0)
        } else {
            default_ads_scale()
        };
        self.ads_ms = if self.ads_ms.is_finite() {
            self.ads_ms.clamp(0.0, 2000.0)
        } else {
            default_ads_ms()
        };
        self
    }
}

/// Мгновенная «поза» прицела, которую даёт анимация.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimPose {
    /// Добавка к зазору креста от центра (импульс выстрела).
    pub gap_extra: f32,
    /// Общий масштаб всех размеров прицела.
    pub scale: f32,
    /// Дополнительный поворот в градусах.
    pub rot_extra: f32,
    /// Множитель прозрачности 0..1.
    pub opacity_mul: f32,
}

impl AnimPose {
    /// Состояние покоя: прицел как в настройках.
    pub const REST: AnimPose = AnimPose {
        gap_extra: 0.0,
        scale: 1.0,
        rot_extra: 0.0,
        opacity_mul: 1.0,
    };

    /// Совпадает ли поза с состоянием покоя.
    pub fn is_rest(&self) -> bool {
        self.gap_extra.abs() < 1e-4
            && (self.scale - 1.0).abs() < 1e-4
            && self.rot_extra.abs() < 1e-4
            && (self.opacity_mul - 1.0).abs() < 1e-4
    }
}

/// Вычисляет позу по времени: `shot_age` — мс с последнего выстрела
/// (`None`, если импульса нет), `ads_t` — прогресс прицеливания 0..1.
pub fn compute_pose(cfg: &AnimCfg, shot_age: Option<f32>, ads_t: f32) -> AnimPose {
    let cfg = cfg.sanitized();
    let mut pose = AnimPose::REST;

    if cfg.on_shot {
        if let Some(age) = shot_age {
            if age >= 0.0 && age < cfg.shot_ms {
                let t = (age / cfg.shot_ms).clamp(0.0, 1.0);
                // Быстрый «щелчок» наружу и плавное возвращение.
                let pulse = (1.0 - t) * (1.0 - t);
                pose.gap_extra = cfg.shot_gap * pulse;
            }
        }
    }

    if cfg.on_ads {
        let t = ads_t.clamp(0.0, 1.0);
        // Плавная S-образная кривая.
        let smooth = t * t * (3.0 - 2.0 * t);
        pose.scale = 1.0 + (cfg.ads_scale - 1.0) * smooth;
    }

    pose
}

/// Runtime-состояние анимации для оверлея и превью редактора.
///
/// Не сериализуется: при запуске прицел в покое.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnimRuntime {
    /// Сколько миллисекунд прошло с последнего выстрела (`None` — импульса нет).
    shot_age: Option<f32>,
    /// Цель по прицеливанию: `true` — прицеливаемся.
    aiming: bool,
    /// Текущий прогресс прицеливания 0..1.
    ads_t: f32,
}

impl AnimRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// Запускает импульс выстрела с начала.
    pub fn trigger_shot(&mut self) {
        self.shot_age = Some(0.0);
    }

    /// Включает или выключает режим прицеливания.
    pub fn set_aiming(&mut self, aiming: bool) {
        self.aiming = aiming;
    }

    pub fn is_aiming(&self) -> bool {
        self.aiming
    }

    /// Идёт ли сейчас анимация (нужен ли таймер/перерисовка).
    pub fn is_animating(&self, cfg: &AnimCfg) -> bool {
        let shot = cfg.on_shot && self.shot_age.is_some();
        let ads_target = if self.aiming { 1.0 } else { 0.0 };
        let ads = cfg.on_ads && (self.ads_t - ads_target).abs() > 1e-4;
        shot || ads
    }

    /// Продвигает анимацию на `dt_ms` миллисекунд и возвращает позу.
    pub fn advance(&mut self, dt_ms: f32, cfg: &AnimCfg) -> AnimPose {
        let dt = if dt_ms.is_finite() {
            dt_ms.clamp(0.0, 250.0)
        } else {
            0.0
        };
        let cfg_sane = cfg.sanitized();

        if let Some(age) = &mut self.shot_age {
            *age += dt;
            if *age >= cfg_sane.shot_ms || !cfg_sane.on_shot {
                self.shot_age = None;
            }
        }

        let target = if self.aiming { 1.0 } else { 0.0 };
        if cfg_sane.ads_ms <= 0.0 || !cfg_sane.on_ads {
            self.ads_t = if cfg_sane.on_ads { target } else { 0.0 };
        } else if (self.ads_t - target).abs() > 1e-4 {
            let step = dt / cfg_sane.ads_ms;
            self.ads_t = if self.ads_t < target {
                (self.ads_t + step).min(target)
            } else {
                (self.ads_t - step).max(target)
            };
        }

        compute_pose(&cfg_sane, self.shot_age, self.ads_t)
    }

    /// Текущая поза без продвижения времени.
    pub fn pose(&self, cfg: &AnimCfg) -> AnimPose {
        let cfg_sane = cfg.sanitized();
        let t = if cfg_sane.on_ads { self.ads_t } else { 0.0 };
        compute_pose(&cfg_sane, self.shot_age, t)
    }
}

/// Пиксель-арт прицела: сетка 32×32, которую пользователь рисует мышью.
///
/// Маска хранится как 32 строки по 32 бита (`rows[y]` — строка `y`, младший
/// бит — пиксель `x = 0`). Структура остаётся `Copy`, чтобы `Crosshair`
/// по-прежнему можно было копировать из общего состояния без клонирования.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PixelArt {
    /// 32 строки по 32 бита.
    #[serde(default)]
    pub rows: [u32; 32],
    /// Цвет закрашенных пикселей (RGBA).
    #[serde(default = "default_white")]
    pub color: [u8; 4],
    /// Размер одного пикселя рисунка в условных единицах.
    #[serde(default = "default_art_pixel_size")]
    pub pixel_size: f32,
}

fn default_art_pixel_size() -> f32 {
    1.0
}

impl Default for PixelArt {
    fn default() -> Self {
        Self {
            rows: [0u32; 32],
            color: default_white(),
            pixel_size: default_art_pixel_size(),
        }
    }
}

impl PixelArt {
    /// Включён ли пиксель с координатами `(x, y)`.
    pub fn get(&self, x: usize, y: usize) -> bool {
        if x >= ART_SIZE || y >= ART_SIZE {
            return false;
        }
        self.rows[y] & (1u32 << x) != 0
    }

    /// Ставит или снимает пиксель, возвращая `true`, если состояние изменилось.
    pub fn set(&mut self, x: usize, y: usize, on: bool) -> bool {
        if x >= ART_SIZE || y >= ART_SIZE {
            return false;
        }
        let mask = 1u32 << x;
        let was_on = self.rows[y] & mask != 0;
        if on {
            self.rows[y] |= mask;
        } else {
            self.rows[y] &= !mask;
        }
        was_on != on
    }

    /// Ставит или снимает пиксель вместе с тремя зеркальными отражениями
    /// относительно центра сетки (симметрия по обеим осям).
    pub fn set_symmetric(&mut self, x: usize, y: usize, on: bool) -> bool {
        if x >= ART_SIZE || y >= ART_SIZE {
            return false;
        }
        let mx = ART_SIZE - 1 - x;
        let my = ART_SIZE - 1 - y;
        let a = self.set(x, y, on);
        let b = self.set(mx, y, on);
        let c = self.set(x, my, on);
        let d = self.set(mx, my, on);
        a || b || c || d
    }

    /// Есть ли в маске хотя бы один закрашенный пиксель.
    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(|row| *row == 0)
    }

    /// Полностью очищает маску.
    pub fn clear(&mut self) {
        self.rows = [0u32; 32];
    }

    /// Симметрично отражает нарисованное по вертикали и горизонтали.
    pub fn symmetrize(&mut self) {
        let mut rows = self.rows;
        for row in rows.iter_mut() {
            let mut mirrored = 0u32;
            for x in 0..ART_SIZE {
                if *row & (1u32 << x) != 0 {
                    mirrored |= 1u32 << (ART_SIZE - 1 - x);
                }
            }
            *row |= mirrored;
        }
        for y in 0..ART_SIZE / 2 {
            let top = rows[y];
            let bottom = rows[ART_SIZE - 1 - y];
            rows[y] = top | bottom;
            rows[ART_SIZE - 1 - y] = top | bottom;
        }
        self.rows = rows;
    }
}

// ---------------------------------------------------------------------------
// Полная модель прицела
// ---------------------------------------------------------------------------

/// Полное описание прицела. Сериализуется в `config.json` как есть.
///
/// `#[serde(default)]` на каждом поле нужен для обратной совместимости:
/// старый `config.json` читается без ошибок, а недостающие новые поля
/// получают значения по умолчанию.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crosshair {
    #[serde(default = "default_visible")]
    pub visible: bool,
    /// Сдвиг всего прицела от центра экрана в условных единицах.
    #[serde(default)]
    pub offset: (f32, f32),
    /// Поворот вокруг центра прицела в градусах.
    #[serde(default)]
    pub rotation: f32,
    /// Глобальная непрозрачность 0..255.
    #[serde(default = "default_opacity")]
    pub opacity: u8,
    /// Яркость цвета в процентах, 50..300 (100 — без изменений).
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    /// Рисовать ли контур вокруг линий.
    #[serde(default = "default_outline_enabled")]
    pub outline: bool,
    /// Цвет контура RGBA.
    #[serde(default = "default_outline_color")]
    pub outline_color: [u8; 4],
    /// Толщина контура в условных единицах, 0..10.
    #[serde(default = "default_outline_thickness")]
    pub outline_thickness: f32,
    #[serde(default)]
    pub dot: Option<DotCfg>,
    #[serde(default = "default_cross")]
    pub cross: Option<CrossCfg>,
    #[serde(default)]
    pub ring: Option<RingCfg>,
    /// Нарисованный вручную пиксель-арт (растровый слой).
    #[serde(default)]
    pub art: Option<PixelArt>,
    /// Анимация: импульс при выстреле и сжатие при прицеливании.
    #[serde(default)]
    pub animation: AnimCfg,
}

fn default_visible() -> bool {
    true
}

fn default_opacity() -> u8 {
    255
}

fn default_brightness() -> f32 {
    DEFAULT_BRIGHTNESS
}

fn default_outline_enabled() -> bool {
    true
}

fn default_outline_color() -> [u8; 4] {
    [0, 0, 0, 255]
}

fn default_outline_thickness() -> f32 {
    0.5
}

fn default_cross() -> Option<CrossCfg> {
    Some(CrossCfg::default())
}

impl Default for Crosshair {
    fn default() -> Self {
        Self {
            visible: true,
            offset: (0.0, 0.0),
            rotation: 0.0,
            opacity: 255,
            brightness: DEFAULT_BRIGHTNESS,
            outline: default_outline_enabled(),
            outline_color: default_outline_color(),
            outline_thickness: default_outline_thickness(),
            dot: None,
            cross: Some(CrossCfg::default()),
            ring: None,
            art: None,
            animation: AnimCfg::default(),
        }
    }
}

impl Crosshair {
    /// Масштаб «условных единиц» в физические пиксели для экрана данной
    /// высоты. 1080 px → 1.0; 1440 px → 1.333; 720 px → 0.667.
    pub fn unit_scale_for_height(height_px: i32) -> f32 {
        if height_px <= 0 {
            return 1.0;
        }
        (height_px as f32 / REFERENCE_HEIGHT).clamp(0.25, 8.0)
    }

    /// Приводит значения к безопасным диапазонам (защита от битых конфигов,
    /// NaN и ручных правок JSON). Вызывается после загрузки и импорта.
    pub fn sanitized(mut self) -> Self {
        self.offset = (
            finite(self.offset.0).clamp(-1000.0, 1000.0),
            finite(self.offset.1).clamp(-1000.0, 1000.0),
        );
        self.rotation = finite(self.rotation);
        self.brightness = if self.brightness.is_finite() {
            self.brightness.clamp(BRIGHTNESS_MIN, BRIGHTNESS_MAX)
        } else {
            DEFAULT_BRIGHTNESS
        };
        self.outline_thickness = if self.outline_thickness.is_finite() {
            self.outline_thickness.clamp(0.0, 10.0)
        } else {
            default_outline_thickness()
        };
        if let Some(dot) = &mut self.dot {
            dot.radius = sane(dot.radius).clamp(0.0, 400.0);
        }
        if let Some(cross) = &mut self.cross {
            cross.thickness = sane(cross.thickness).clamp(0.0, 200.0);
            cross.gap = sane(cross.gap).clamp(0.0, 500.0);
            cross.len_top = sane(cross.len_top).clamp(0.0, 1000.0);
            cross.len_bottom = sane(cross.len_bottom).clamp(0.0, 1000.0);
            cross.len_left = sane(cross.len_left).clamp(0.0, 1000.0);
            cross.len_right = sane(cross.len_right).clamp(0.0, 1000.0);
        }
        if let Some(ring) = &mut self.ring {
            ring.radius = sane(ring.radius).clamp(0.0, 1000.0);
            ring.thickness = sane(ring.thickness).clamp(0.0, 200.0);
        }
        if let Some(art) = &mut self.art {
            art.pixel_size = sane(art.pixel_size).clamp(0.0, 64.0);
        }
        self.animation = self.animation.sanitized();
        self
    }

    /// Возвращает копию прицела с применённой анимационной позой.
    ///
    /// Импульс выстрела увеличивает зазор креста, масштаб умножает все
    /// размеры слоёв, `rot_extra` добавляется к повороту, а `opacity_mul`
    /// ???????????? ?? ???? ?????? ????????.
    ///
    /// ??????? ???????? ? ?????? ADS ??????????? ?????? ? ???????? ??????
    /// ? ??????. ??? ?-??????, ????????? ????? ? ???????-???? ????????
    /// ????????? ? ??? ?????? ?????? ?? ?????.
    pub fn supports_animation(&self) -> bool {
        if let Some(cross) = &self.cross {
            if cross.thickness > 0.0 {
                return true;
            }
        }
        self.ring.is_some()
    }

    /// уменьшает прозрачность.
    pub fn posed(&self, pose: AnimPose) -> Crosshair {
        if pose.is_rest() || !self.supports_animation() {
            return *self;
        }
        let mut out = *self;
        let scale = if pose.scale.is_finite() {
            pose.scale.clamp(0.05, 4.0)
        } else {
            1.0
        };
        out.offset = (out.offset.0 * scale, out.offset.1 * scale);
        out.rotation += finite(pose.rot_extra);
        if pose.opacity_mul.is_finite() {
            let mul = pose.opacity_mul.clamp(0.0, 1.0);
            out.opacity = ((out.opacity as f32) * mul).round().clamp(0.0, 255.0) as u8;
        }
        if let Some(cross) = &mut out.cross {
            cross.thickness *= scale;
            cross.gap = cross.gap * scale + sane(pose.gap_extra);
            cross.len_top *= scale;
            cross.len_bottom *= scale;
            cross.len_left *= scale;
            cross.len_right *= scale;
        }
        if let Some(ring) = &mut out.ring {
            ring.radius *= scale;
            ring.thickness *= scale;
            ring.radius += sane(pose.gap_extra);
            ring.thickness = ring.thickness.max(0.0);
        }
        out
    }

    /// Максимальный «размах» прицела с учётом анимации: по нему оверлей
    /// выбирает размер окна, чтобы импульс выстрела не обрезался краем.
    pub fn extent_units_with_animation(&self) -> f32 {
        if !self.supports_animation() {
            return self.extent_units();
        }
        let anim = self.animation.sanitized();
        let pose = AnimPose {
            gap_extra: if anim.on_shot { anim.shot_gap } else { 0.0 },
            scale: if anim.on_ads {
                anim.ads_scale.max(1.0)
            } else {
                1.0
            },
            rot_extra: 0.0,
            opacity_mul: 1.0,
        };
        self.posed(pose).extent_units()
    }

    /// Максимальное расстояние от центра прицела до края любой фигуры
    /// в условных единицах (с учётом толщины и обводки, без смещения).
    pub fn extent_units(&self) -> f32 {
        let outline = if self.outline {
            sane(self.outline_thickness)
        } else {
            0.0
        };
        let mut max: f32 = 0.0;

        if let Some(dot) = &self.dot {
            max = max.max(sane(dot.radius) + outline);
        }
        if let Some(cross) = &self.cross {
            let thickness = sane(cross.thickness);
            if thickness > 0.0 {
                let half = thickness / 2.0;
                let gap = sane(cross.gap);
                if cross.shape == CrossShape::T {
                    // Т-образный: перекладина влево/вправо и ножка вниз.
                    max = max.max(cross.t_stem_len() + outline);
                    if cross.left {
                        max = max.max(gap + sane(cross.len_left) + outline);
                    }
                    if cross.right {
                        max = max.max(gap + sane(cross.len_right) + outline);
                    }
                } else {
                    if cross.top {
                        max = max.max(gap + sane(cross.len_top) + outline);
                    }
                    if cross.bottom {
                        max = max.max(gap + sane(cross.len_bottom) + outline);
                    }
                    if cross.left {
                        max = max.max(gap + sane(cross.len_left) + outline);
                    }
                    if cross.right {
                        max = max.max(gap + sane(cross.len_right) + outline);
                    }
                }
                if cross.round_caps {
                    // Кружок на конце луча может выступать вбок на half.
                    max = max.max(half + outline);
                }
            }
        }
        if let Some(ring) = &self.ring {
            let thickness = sane(ring.thickness);
            if thickness > 0.0 {
                max = max.max(sane(ring.radius) + thickness / 2.0 + outline);
            }
        }
        if let Some(art) = &self.art {
            if !art.is_empty() && sane(art.pixel_size) > 0.0 {
                max = max.max((ART_SIZE as f32 / 2.0) * sane(art.pixel_size) + outline);
            }
        }

        max
    }

    /// Рисует прицел по центру `pixmap` в масштабе 1 единица = 1 пиксель.
    /// Удобно для тестов; оверлей и редактор используют
    /// [`Crosshair::draw_at`] с реальным масштабом экрана.
    #[cfg(test)]
    pub fn draw(&self, pixmap: &mut Pixmap) {
        self.draw_at(
            pixmap,
            pixmap.width() as f32 / 2.0,
            pixmap.height() as f32 / 2.0,
            1.0,
        );
    }

    /// Рисует прицел с центром в `(center_x, center_y)` (координаты в
    /// пикселях целевого `pixmap`) и масштабом `scale` пикселей на единицу.
    ///
    /// Смещение и поворот применяются вокруг `(center_x, center_y)`.
    /// Отрисовка идёт через суперсэмплинг ограниченного участка вокруг
    /// прицела, поэтому качество не зависит от размера всего изображения.
    pub fn draw_at(&self, target: &mut Pixmap, center_x: f32, center_y: f32, scale: f32) {
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        let scale = scale.clamp(0.02, 16.0);
        let target_w = target.width() as i32;
        let target_h = target.height() as i32;

        let cx = center_x + finite(self.offset.0) * scale;
        let cy = center_y + finite(self.offset.1) * scale;

        // Участок вокруг прицела, который нужно перерисовать.
        let reach = (self.extent_units() * scale + 3.0).ceil();
        if !reach.is_finite() || reach <= 0.0 {
            return;
        }
        let bx0 = ((cx - reach).floor() as i32).max(0);
        let by0 = ((cy - reach).floor() as i32).max(0);
        let bx1 = ((cx + reach).ceil() as i32).min(target_w);
        let by1 = ((cy + reach).ceil() as i32).min(target_h);
        if bx1 <= bx0 || by1 <= by0 {
            return;
        }
        let region_w = (bx1 - bx0) as u32;
        let region_h = (by1 - by0) as u32;

        // Выбираем кратность суперсэмплинга так, чтобы временный буфер
        // оставался небольшим (для крупных прицелов кратность снижается).
        let mut ss: u32 = 3;
        while ss > 1 && region_w * region_h * ss * ss > MAX_SUPERSAMPLE_PIXELS {
            ss -= 1;
        }

        let sub_w = region_w * ss;
        let sub_h = region_h * ss;
        let Some(mut sub) = Pixmap::new(sub_w, sub_h) else {
            return;
        };

        let sub_cx = (cx - bx0 as f32) * ss as f32;
        let sub_cy = (cy - by0 as f32) * ss as f32;
        let sub_scale = scale * ss as f32;

        self.draw_layers(&mut sub, sub_cx, sub_cy, sub_scale);

        composite_downsampled(target, &sub, bx0, by0, region_w, region_h, ss);
    }

    /// Рисует все слои в уже подготовленный буфер (без суперсэмплинга).
    fn draw_layers(&self, pixmap: &mut Pixmap, cx: f32, cy: f32, scale: f32) {
        let rotation = finite(self.rotation);
        let transform = if rotation == 0.0 {
            Transform::identity()
        } else {
            Transform::from_rotate_at(rotation, cx, cy)
        };

        let opacity = self.opacity;
        let brightness = sane_brightness(self.brightness);
        let outline = if self.outline {
            let width = sane(self.outline_thickness) * scale;
            (width > 0.0).then_some(OutlineStyle {
                color: self.outline_color,
                width,
            })
        } else {
            None
        };

        // Порядок слоёв: кольцо → крест → рисунок → точка.
        // Точка всегда оказывается сверху.
        if let Some(ring) = &self.ring {
            draw_ring(pixmap, ring, opacity, brightness, outline, cx, cy, scale, transform);
        }
        if let Some(cross) = &self.cross {
            draw_cross(pixmap, cross, opacity, brightness, outline, cx, cy, scale, transform);
        }
        if let Some(art) = &self.art {
            draw_art(pixmap, art, opacity, brightness, outline, cx, cy, scale, transform);
        }
        if let Some(dot) = &self.dot {
            draw_dot(pixmap, dot, opacity, brightness, outline, cx, cy, scale, transform);
        }
    }
}

// ---------------------------------------------------------------------------
// Отрисовка слоёв
// ---------------------------------------------------------------------------

/// Параметры контура вокруг линий.
#[derive(Clone, Copy)]
struct OutlineStyle {
    color: [u8; 4],
    /// Толщина уже умножена на масштаб (в пикселях буфера).
    width: f32,
}

impl OutlineStyle {
    /// Кисть контура. Яркость к обводке не применяется: пользователь
    /// выбирает её цвет напрямую, обычно это чёрный контур.
    fn paint(self, opacity: u8) -> Option<Paint<'static>> {
        paint_with(self.color, opacity, 100.0, true)
    }
}

/// Рисует залитую точку.
#[allow(clippy::too_many_arguments)]
fn draw_dot(
    pixmap: &mut Pixmap,
    dot: &DotCfg,
    opacity: u8,
    brightness: f32,
    outline: Option<OutlineStyle>,
    cx: f32,
    cy: f32,
    scale: f32,
    transform: Transform,
) {
    let radius = sane(dot.radius) * scale;
    if radius <= 0.0 {
        return;
    }
    let Some(paint) = paint_with(dot.color, opacity, brightness, true) else {
        return;
    };

    if let Some(outline) = outline {
        if let Some(outline_paint) = outline.paint(opacity) {
            fill_circle(pixmap, &outline_paint, cx, cy, radius + outline.width, transform);
        }
    }
    fill_circle(pixmap, &paint, cx, cy, radius, transform);
}

/// Один луч: прямоугольник и (для скруглённых концов) кружок на внешнем конце.
#[derive(Clone, Copy)]
struct Beam {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// Круглый конец №1 (обычно внешний конец луча).
    cap: Option<(f32, f32)>,
    /// Круглый конец №2: нужен перекладине Т-образного прицела.
    cap2: Option<(f32, f32)>,
}

/// Рисует крест: каждый включённый луч — отдельный прямоугольник.
///
/// Все размеры умножаются на `scale`. Лучи симметричны относительно `(cx, cy)`:
/// верхний идёт от `cy - gap - len` до `cy - gap`, нижний — от `cy + gap`
/// до `cy + gap + len`, левый и правый устроены так же по горизонтали.
#[allow(clippy::too_many_arguments)]
fn draw_cross(
    pixmap: &mut Pixmap,
    cross: &CrossCfg,
    opacity: u8,
    brightness: f32,
    outline: Option<OutlineStyle>,
    cx: f32,
    cy: f32,
    scale: f32,
    transform: Transform,
) {
    let thickness = sane(cross.thickness) * scale;
    let gap = sane(cross.gap) * scale;
    if thickness <= 0.0 {
        return;
    }
    let Some(paint) = paint_with(cross.color, opacity, brightness, true) else {
        return;
    };
    let half = thickness / 2.0;
    let caps = cross.round_caps;

    let mut beams: Vec<Beam> = Vec::with_capacity(4);

    if cross.shape == CrossShape::T {
        // Горизонтальная перекладина проходит через центр: от левого края
        // (cx - gap - len_left) до правого (cx + gap + len_right).
        let left = if cross.left {
            sane(cross.len_left) * scale
        } else {
            0.0
        };
        let right = if cross.right {
            sane(cross.len_right) * scale
        } else {
            0.0
        };
        if left + right > 0.0 {
            let x0 = cx - gap - left;
            let x1 = cx + gap + right;
            beams.push(Beam {
                x: x0,
                y: cy - half,
                width: x1 - x0,
                height: thickness,
                cap: (caps && left > 0.0).then_some((x0, cy)),
                cap2: (caps && right > 0.0).then_some((x1, cy)),
            });
        }
        // Ножка «Т» идёт вниз от перекладины (а не вверх, как в
        // перевёрнутом варианте), поэтому прицел читается как буква T.
        let stem = cross.t_stem_len() * scale;
        if stem > 0.0 {
            let bottom = cy + stem;
            beams.push(Beam {
                x: cx - half,
                y: cy,
                width: thickness,
                height: stem,
                cap: caps.then_some((cx, bottom)),
                cap2: None,
            });
        }
        draw_beams(pixmap, &beams, &paint, outline, half, opacity, transform);
        return;
    }

    if cross.top {
        let len = sane(cross.len_top) * scale;
        if len > 0.0 {
            beams.push(Beam {
                x: cx - half,
                y: cy - gap - len,
                width: thickness,
                height: len,
                cap: caps.then_some((cx, cy - gap - len)),
                cap2: None,
            });
        }
    }
    if cross.bottom {
        let len = sane(cross.len_bottom) * scale;
        if len > 0.0 {
            beams.push(Beam {
                x: cx - half,
                y: cy + gap,
                width: thickness,
                height: len,
                cap: caps.then_some((cx, cy + gap + len)),
                cap2: None,
            });
        }
    }
    if cross.left {
        let len = sane(cross.len_left) * scale;
        if len > 0.0 {
            beams.push(Beam {
                x: cx - gap - len,
                y: cy - half,
                width: len,
                height: thickness,
                cap: caps.then_some((cx - gap - len, cy)),
                cap2: None,
            });
        }
    }
    if cross.right {
        let len = sane(cross.len_right) * scale;
        if len > 0.0 {
            beams.push(Beam {
                x: cx + gap,
                y: cy - half,
                width: len,
                height: thickness,
                cap: caps.then_some((cx + gap + len, cy)),
                cap2: None,
            });
        }
    }

    draw_beams(pixmap, &beams, &paint, outline, half, opacity, transform);
}

/// Рисует список балок: сначала все контуры, затем все основные фигуры.
/// Так контур не перекрывает соседние лучи и не двоит полупрозрачность.
fn draw_beams(
    pixmap: &mut Pixmap,
    beams: &[Beam],
    paint: &Paint<'_>,
    outline: Option<OutlineStyle>,
    half: f32,
    opacity: u8,
    transform: Transform,
) {
    if let Some(outline) = outline {
        if let Some(outline_paint) = outline.paint(opacity) {
            let ow = outline.width;
            for beam in beams {
                fill_rect(
                    pixmap,
                    &outline_paint,
                    beam.x - ow,
                    beam.y - ow,
                    beam.width + ow * 2.0,
                    beam.height + ow * 2.0,
                    transform,
                    true,
                );
                for (cap_x, cap_y) in [beam.cap, beam.cap2].into_iter().flatten() {
                    fill_circle(pixmap, &outline_paint, cap_x, cap_y, half + ow, transform);
                }
            }
        }
    }
    for beam in beams {
        fill_rect(
            pixmap,
            paint,
            beam.x,
            beam.y,
            beam.width,
            beam.height,
            transform,
            true,
        );
        for (cap_x, cap_y) in [beam.cap, beam.cap2].into_iter().flatten() {
            fill_circle(pixmap, paint, cap_x, cap_y, half, transform);
        }
    }
}

/// Рисует кольцо.
#[allow(clippy::too_many_arguments)]
fn draw_ring(
    pixmap: &mut Pixmap,
    ring: &RingCfg,
    opacity: u8,
    brightness: f32,
    outline: Option<OutlineStyle>,
    cx: f32,
    cy: f32,
    scale: f32,
    transform: Transform,
) {
    let radius = sane(ring.radius) * scale;
    let thickness = sane(ring.thickness) * scale;
    if radius <= 0.0 || thickness <= 0.0 {
        return;
    }
    let Some(paint) = paint_with(ring.color, opacity, brightness, true) else {
        return;
    };

    let mut builder = PathBuilder::new();
    builder.push_circle(cx, cy, radius);
    let Some(path) = builder.finish() else {
        return;
    };

    if let Some(outline) = outline {
        if let Some(outline_paint) = outline.paint(opacity) {
            let stroke = Stroke {
                width: thickness + outline.width * 2.0,
                ..Default::default()
            };
            pixmap.stroke_path(&path, &outline_paint, &stroke, transform, None);
        }
    }

    let stroke = Stroke {
        width: thickness,
        ..Default::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, transform, None);
}

/// Рисует пиксель-арт: закрашенные пиксели объединяются в горизонтальные
/// полосы, чтобы между соседними клетками не было швов.
#[allow(clippy::too_many_arguments)]
fn draw_art(
    pixmap: &mut Pixmap,
    art: &PixelArt,
    opacity: u8,
    brightness: f32,
    outline: Option<OutlineStyle>,
    cx: f32,
    cy: f32,
    scale: f32,
    transform: Transform,
) {
    let pixel = sane(art.pixel_size) * scale;
    if pixel <= 0.0 || art.is_empty() {
        return;
    }
    // Пиксель-арт рисуется без сглаживания на уровне буфера: сглаживание
    // получается за счёт суперсэмплинга, а соседние клетки не дают швов.
    let Some(paint) = paint_with(art.color, opacity, brightness, false) else {
        return;
    };
    let outline_style = outline.and_then(|style| {
        paint_with(style.color, opacity, 100.0, false).map(|paint| (paint, style.width))
    });

    let origin_x = cx - (ART_SIZE as f32 / 2.0) * pixel;
    let origin_y = cy - (ART_SIZE as f32 / 2.0) * pixel;

    let mut runs: Vec<(f32, f32, f32, f32)> = Vec::new();
    for y in 0..ART_SIZE {
        let mut x = 0usize;
        while x < ART_SIZE {
            if !art.get(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < ART_SIZE && art.get(x, y) {
                x += 1;
            }
            runs.push((
                origin_x + start as f32 * pixel,
                origin_y + y as f32 * pixel,
                (x - start) as f32 * pixel,
                pixel,
            ));
        }
    }

    if let Some((outline_paint, ow)) = &outline_style {
        for &(x, y, width, height) in &runs {
            fill_rect(
                pixmap,
                outline_paint,
                x - ow,
                y - ow,
                width + ow * 2.0,
                height + ow * 2.0,
                transform,
                false,
            );
        }
    }
    for &(x, y, width, height) in &runs {
        fill_rect(pixmap, &paint, x, y, width, height, transform, false);
    }
}

// ---------------------------------------------------------------------------
// Примитивы
// ---------------------------------------------------------------------------

/// Создаёт кисть с учётом глобальной прозрачности и яркости.
///
/// Альфа умножается на `opacity / 255` заранее, а не через `Paint::opacity`,
/// чтобы не получить двойной учёт прозрачности. Яркость осветляет/затемняет
/// каналы RGB (см. [`brighten_channel`]), 100 % — исходный цвет.
fn paint_with(
    color: [u8; 4],
    opacity: u8,
    brightness: f32,
    anti_alias: bool,
) -> Option<Paint<'static>> {
    // Округление к ближайшему целому при делении на 255.
    let alpha = ((color[3] as u16 * opacity as u16 + 127) / 255) as u8;
    if alpha == 0 {
        return None;
    }

    let factor = sane_brightness(brightness) / 100.0;
    let red = brighten_channel(color[0], factor);
    let green = brighten_channel(color[1], factor);
    let blue = brighten_channel(color[2], factor);

    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(red, green, blue, alpha));
    paint.anti_alias = anti_alias;
    Some(paint)
}

/// Заливает прямоугольник, если он имеет положительные размеры.
///
/// Заливаем именно путь, а не `Pixmap::fill_rect`: в tiny-skia 0.11 его
/// AA-быстрый путь срабатывает на `debug_assert` для прямоугольника шириной
/// 1 px, выровненного на полпикселя (типичный крест толщиной 1.0).
#[allow(clippy::too_many_arguments)]
fn fill_rect(
    pixmap: &mut Pixmap,
    paint: &Paint<'_>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    transform: Transform,
    _anti_alias: bool,
) {
    if !(width > 0.0 && height > 0.0) || !x.is_finite() || !y.is_finite() {
        return;
    }
    if let Some(rect) = Rect::from_xywh(x, y, width, height) {
        let path = PathBuilder::from_rect(rect);
        pixmap.fill_path(&path, paint, FillRule::Winding, transform, None);
    }
}

/// Заливает круг.
fn fill_circle(
    pixmap: &mut Pixmap,
    paint: &Paint<'_>,
    cx: f32,
    cy: f32,
    radius: f32,
    transform: Transform,
) {
    if !(radius > 0.0) || !cx.is_finite() || !cy.is_finite() {
        return;
    }
    let mut builder = PathBuilder::new();
    builder.push_circle(cx, cy, radius);
    if let Some(path) = builder.finish() {
        pixmap.fill_path(&path, paint, FillRule::Winding, transform, None);
    }
}

/// Усредняет суперсэмплированный буфер `sub` в область целевого `target`
/// и накладывает результат по правилу source-over (данные предумножены).
fn composite_downsampled(
    target: &mut Pixmap,
    sub: &Pixmap,
    x0: i32,
    y0: i32,
    width: u32,
    height: u32,
    ss: u32,
) {
    if ss == 0 || width == 0 || height == 0 || x0 < 0 || y0 < 0 {
        return;
    }
    let sub_w = sub.width() as usize;
    let sub_h = sub.height() as usize;
    let sub_data = sub.data();
    let tgt_w = target.width() as usize;
    let tgt_h = target.height() as usize;
    let tgt_data = target.data_mut();

    let x0 = x0 as usize;
    let y0 = y0 as usize;
    if x0 + width as usize > tgt_w || y0 + height as usize > tgt_h {
        return;
    }
    let n = ss * ss;
    let half_n = n / 2;

    for py in 0..height as usize {
        for px in 0..width as usize {
            if ss == 1 {
                let si = ((py) * sub_w + px) * 4;
                let sr = sub_data[si] as u32;
                let sg = sub_data[si + 1] as u32;
                let sb = sub_data[si + 2] as u32;
                let sa = sub_data[si + 3] as u32;
                if sa == 0 && sr == 0 && sg == 0 && sb == 0 {
                    continue;
                }
                let di = ((y0 + py) * tgt_w + (x0 + px)) * 4;
                let inv = 255 - sa;
                tgt_data[di] = (sr + (tgt_data[di] as u32 * inv + 127) / 255).min(255) as u8;
                tgt_data[di + 1] =
                    (sg + (tgt_data[di + 1] as u32 * inv + 127) / 255).min(255) as u8;
                tgt_data[di + 2] =
                    (sb + (tgt_data[di + 2] as u32 * inv + 127) / 255).min(255) as u8;
                tgt_data[di + 3] =
                    (sa + (tgt_data[di + 3] as u32 * inv + 127) / 255).min(255) as u8;
                continue;
            }

            let mut acc = [0u32; 4];
            for sy in 0..ss as usize {
                let row = (py * ss as usize + sy) * sub_w;
                for sx in 0..ss as usize {
                    let sx_abs = px * ss as usize + sx;
                    if row + sx_abs >= sub_w * sub_h {
                        continue;
                    }
                    let si = (row + sx_abs) * 4;
                    acc[0] += sub_data[si] as u32;
                    acc[1] += sub_data[si + 1] as u32;
                    acc[2] += sub_data[si + 2] as u32;
                    acc[3] += sub_data[si + 3] as u32;
                }
            }
            if acc == [0, 0, 0, 0] {
                continue;
            }
            let sr = (acc[0] + half_n) / n;
            let sg = (acc[1] + half_n) / n;
            let sb = (acc[2] + half_n) / n;
            let sa = (acc[3] + half_n) / n;
            if sa == 0 && sr == 0 && sg == 0 && sb == 0 {
                continue;
            }
            let di = ((y0 + py) * tgt_w + (x0 + px)) * 4;
            let inv = 255 - sa;
            tgt_data[di] = (sr + (tgt_data[di] as u32 * inv + 127) / 255).min(255) as u8;
            tgt_data[di + 1] = (sg + (tgt_data[di + 1] as u32 * inv + 127) / 255).min(255) as u8;
            tgt_data[di + 2] = (sb + (tgt_data[di + 2] as u32 * inv + 127) / 255).min(255) as u8;
            tgt_data[di + 3] = (sa + (tgt_data[di + 3] as u32 * inv + 127) / 255).min(255) as u8;
        }
    }
}

/// Любое конечное число (отрицательные допустимы — это смещения).
fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// Неотрицательное конечное число (длины, радиусы, толщины).
fn sane(value: f32) -> f32 {
    finite(value).max(0.0)
}

/// Яркость в процентах: конечное число в диапазоне 0..300.
///
/// 100 — исходный цвет, поэтому именно это значение стоит по умолчанию:
/// при 100 % выбранный в редакторе цвет совпадает с тем, что видно на экране.
fn sane_brightness(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, BRIGHTNESS_MAX)
    } else {
        DEFAULT_BRIGHTNESS
    }
}

/// Осветляет или затемняет один канал цвета.
///
/// `factor` — это `brightness / 100`. При `factor >= 1` канал «тянется» к
/// белому (`255 - (255-c)/factor`), поэтому полностью насыщенный цвет
/// (например, чистый красный) при 200 % действительно становится светлее, а не
/// упирается в отсечку. При `factor < 1` канал линейно темнеет к чёрному.
fn brighten_channel(channel: u8, factor: f32) -> u8 {
    let value = channel as f32;
    let result = if factor >= 1.0 {
        255.0 - (255.0 - value) / factor
    } else {
        value * factor
    };
    result.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn centroid(pixmap: &Pixmap) -> (f64, f64, f64) {
        let w = pixmap.width() as usize;
        let h = pixmap.height() as usize;
        let data = pixmap.data();
        let mut sum = 0.0f64;
        let mut sx = 0.0f64;
        let mut sy = 0.0f64;
        for y in 0..h {
            for x in 0..w {
                let a = data[(y * w + x) * 4 + 3] as f64;
                if a > 0.0 {
                    sum += a;
                    sx += a * (x as f64 + 0.5);
                    sy += a * (y as f64 + 0.5);
                }
            }
        }
        (sx / sum, sy / sum, sum)
    }

    #[test]
    fn defaults_are_clean_red_cross() {
        let crosshair = Crosshair::default();

        assert!(crosshair.visible);
        assert_eq!(crosshair.offset, (0.0, 0.0));
        assert_eq!(crosshair.rotation, 0.0);
        assert_eq!(crosshair.opacity, 255);
        assert_eq!(crosshair.brightness, DEFAULT_BRIGHTNESS);
        assert_eq!(crosshair.brightness, 100.0);
        assert!(crosshair.outline);
        assert_eq!(crosshair.outline_color, [0, 0, 0, 255]);
        assert_eq!(crosshair.outline_thickness, 0.5);
        assert!(crosshair.dot.is_none());
        assert!(crosshair.ring.is_none());
        assert!(crosshair.art.is_none());
        assert_eq!(crosshair.animation, AnimCfg::default());

        let cross = crosshair.cross.expect("по умолчанию крест включён");
        assert_eq!(cross.thickness, 2.0);
        assert_eq!(cross.gap, 3.0);
        assert!(cross.top && cross.bottom && cross.left && cross.right);
        assert_eq!(cross.len_top, 8.0);
        assert_eq!(cross.color, RED);
        assert_eq!(cross.shape, CrossShape::Cross);
    }

    #[test]
    fn old_config_without_new_fields_is_readable() {
        let json = r#"{
            "size": 20.0,
            "thickness": 2.0,
            "gap": 4.0,
            "color": [255, 0, 0, 255],
            "visible": true,
            "kind": "Cross"
        }"#;

        let crosshair: Crosshair =
            serde_json::from_str(json).expect("старый config.json должен читаться");
        assert!(crosshair.visible);
        assert_eq!(crosshair.offset, (0.0, 0.0));
        assert_eq!(crosshair.rotation, 0.0);
        assert_eq!(crosshair.opacity, 255);
        assert_eq!(crosshair.brightness, 100.0);
        assert!(crosshair.outline);
        assert_eq!(crosshair.outline_thickness, 0.5);
        assert!(crosshair.cross.is_some());
        assert!(crosshair.dot.is_none());
        assert!(crosshair.ring.is_none());
        assert!(crosshair.art.is_none());
        assert_eq!(crosshair.animation, AnimCfg::default());
    }

    #[test]
    fn art_roundtrip_and_legacy_art_without_pixel_size() {
        let mut art = PixelArt::default();
        art.set(0, 0, true);
        art.set(15, 15, true);
        art.pixel_size = 2.0;
        let crosshair = Crosshair {
            art: Some(art),
            ..Crosshair::default()
        };
        let json = serde_json::to_string(&crosshair).expect("сериализация");
        let parsed: Crosshair = serde_json::from_str(&json).expect("разбор");
        assert_eq!(parsed, crosshair);

        // Старый art без поля pixel_size получает размер 1.0.
        let json = r#"{"rows":[1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"color":[255,255,255,255]}"#;
        let art: PixelArt = serde_json::from_str(json).expect("старый art должен читаться");
        assert_eq!(art.pixel_size, 1.0);
        assert!(art.get(0, 0));
    }

    #[test]
    fn new_config_roundtrip_keeps_all_fields() {
        let mut crosshair = Crosshair::default();
        crosshair.offset = (12.5, -7.0);
        crosshair.rotation = 45.0;
        crosshair.opacity = 128;
        crosshair.brightness = 175.0;
        crosshair.dot = Some(DotCfg::default());
        crosshair.ring = Some(RingCfg::default());
        crosshair.animation.shot_gap = 7.0;
        crosshair.animation.ads_scale = 0.6;
        if let Some(cross) = &mut crosshair.cross {
            cross.shape = CrossShape::T;
        }
        let mut art = PixelArt::default();
        art.set_symmetric(3, 4, true);
        crosshair.art = Some(art);

        let json = serde_json::to_string(&crosshair).expect("сериализация");
        let parsed: Crosshair = serde_json::from_str(&json).expect("разбор");
        assert_eq!(parsed, crosshair);
    }

    #[test]
    fn brightness_semantics() {
        // 100 % — цвет не меняется.
        for channel in [0u8, 1, 64, 128, 254, 255] {
            assert_eq!(brighten_channel(channel, 1.0), channel);
        }
        // Ниже 100 % — темнее, выше — светлее, но не больше 255.
        assert!(brighten_channel(128, 0.5) < 128);
        assert!(brighten_channel(128, 2.0) > 128);
        assert!(brighten_channel(128, 100.0) >= 253);
        assert_eq!(brighten_channel(128, 1000.0), 255);
        assert_eq!(brighten_channel(255, 2.0), 255);
        assert_eq!(sane_brightness(f32::NAN), 100.0);
        assert_eq!(sane_brightness(1000.0), 300.0);
        // paint_with: при 100 % цвет остаётся видимым, при нулевой
        // прозрачности кисть не создаётся вовсе.
        assert!(paint_with([10, 20, 30, 255], 255, 100.0, true).is_some());
        assert!(paint_with([10, 20, 30, 255], 0, 100.0, true).is_none());
        assert!(paint_with([10, 20, 30, 0], 255, 100.0, true).is_none());
    }

    #[test]
    fn tiny_cross_renders_without_panic() {
        let mut crosshair = Crosshair::default();
        if let Some(cross) = &mut crosshair.cross {
            cross.thickness = 0.5;
            cross.len_top = 1.0;
            cross.len_bottom = 1.0;
            cross.len_left = 1.0;
            cross.len_right = 1.0;
        }
        let mut pixmap = Pixmap::new(64, 64).expect("pixmap");
        crosshair.draw(&mut pixmap);
    }

    #[test]
    fn crosshair_renders_at_many_resolutions_and_stays_centered() {
        // Разные разрешения, включая нечётные и кастомные: центр масс
        // непрозрачных пикселей должен совпадать с центром экрана.
        let resolutions = [
            (1920u32, 1080u32),
            (1366, 768),
            (1280, 720),
            (2560, 1440),
            (3840, 2160),
            (1365, 769),
            (1600, 900),
            (3440, 1440),
            (1024, 768),
            (800, 600),
        ];
        let mut crosshair = Crosshair::default();
        if let Some(cross) = &mut crosshair.cross {
            cross.thickness = 2.0;
            cross.gap = 4.0;
            cross.len_top = 10.0;
            cross.len_bottom = 10.0;
            cross.len_left = 10.0;
            cross.len_right = 10.0;
        }

        for (w, h) in resolutions {
            // Для больших экранов достаточно центрального фрагмента:
            // рисуем в буфер размером с экран только для небольших, иначе
            // проверяем центр в окне 512×512.
            let (pw, ph) = if w <= 1920 { (w, h) } else { (512, 512) };
            let mut pixmap = Pixmap::new(pw, ph).expect("pixmap");
            let scale = Crosshair::unit_scale_for_height(h as i32);
            let cx = pw as f32 / 2.0;
            let cy = ph as f32 / 2.0;
            crosshair.draw_at(&mut pixmap, cx, cy, scale);
            let (mx, my, sum) = centroid(&pixmap);
            assert!(sum > 0.0, "{w}x{h}: прицел не нарисован");
            assert!(
                (mx - cx as f64).abs() < 0.05,
                "{w}x{h}: центр X = {mx}, ожидался {cx}"
            );
            assert!(
                (my - cy as f64).abs() < 0.05,
                "{w}x{h}: центр Y = {my}, ожидался {cy}"
            );
        }
    }

    #[test]
    fn center_is_exact_for_odd_thickness() {
        let mut crosshair = Crosshair::default();
        if let Some(cross) = &mut crosshair.cross {
            cross.thickness = 1.0;
            cross.gap = 3.0;
            cross.len_top = 7.0;
            cross.len_bottom = 7.0;
            cross.len_left = 7.0;
            cross.len_right = 7.0;
            cross.color = [255, 255, 255, 255];
        }
        crosshair.outline = false;
        let mut pixmap = Pixmap::new(300, 300).expect("pixmap");
        crosshair.draw_at(&mut pixmap, 150.0, 150.0, 1.0);
        let (mx, my, _) = centroid(&pixmap);
        assert!((mx - 150.0).abs() < 0.05, "X = {mx}");
        assert!((my - 150.0).abs() < 0.05, "Y = {my}");
    }

    #[test]
    fn gap_slider_only_moves_beam_starts() {
        // Увеличение зазора не должно менять яркость/цвет и должно сдвигать
        // внутренние концы лучей симметрично.
        let make = |gap: f32| {
            let mut c = Crosshair::default();
            c.outline = false;
            if let Some(cross) = &mut c.cross {
                cross.thickness = 2.0;
                cross.gap = gap;
                cross.len_top = 10.0;
                cross.len_bottom = 10.0;
                cross.len_left = 10.0;
                cross.len_right = 10.0;
                cross.color = [200, 100, 50, 255];
            }
            c
        };
        let mut a = Pixmap::new(200, 200).expect("pixmap");
        make(2.0).draw_at(&mut a, 100.0, 100.0, 1.0);
        let mut b = Pixmap::new(200, 200).expect("pixmap");
        make(10.0).draw_at(&mut b, 100.0, 100.0, 1.0);

        // Пиксель в зазоре (100, 95) пуст при gap=10 и занят при gap=2
        // (верхний луч при gap=2 идёт от y=89 до y=98).
        let alpha_at = |pm: &Pixmap, x: usize, y: usize| pm.data()[(y * 200 + x) * 4 + 3];
        assert_eq!(alpha_at(&a, 100, 95), 255);
        assert_eq!(alpha_at(&b, 100, 95), 0);
        // Цвет пикселя луча не зависит от зазора.
        let idx = (95 * 200 + 100) * 4;
        assert_eq!(&a.data()[idx..idx + 3], &[200, 100, 50]);
    }

    #[test]
    fn per_ray_lengths_are_independent() {
        let mut c = Crosshair::default();
        c.outline = false;
        if let Some(cross) = &mut c.cross {
            cross.thickness = 2.0;
            cross.gap = 2.0;
            cross.len_top = 20.0;
            cross.len_bottom = 4.0;
            cross.len_left = 12.0;
            cross.len_right = 0.0;
            cross.color = [255, 255, 255, 255];
        }
        let mut pm = Pixmap::new(100, 100).expect("pixmap");
        c.draw_at(&mut pm, 50.0, 50.0, 1.0);
        let alpha = |x: usize, y: usize| pm.data()[(y * 100 + x) * 4 + 3];
        assert_eq!(alpha(50, 35), 255); // верхний луч длинный
        assert_eq!(alpha(50, 64), 0); // нижний короткий (до y=56)
        assert_eq!(alpha(50, 55), 255);
        assert_eq!(alpha(40, 50), 255); // левый луч
        assert_eq!(alpha(60, 50), 0); // правый луч выключен (длина 0)
    }

    #[test]
    fn art_symmetry_and_extent() {
        let mut art = PixelArt::default();
        art.set_symmetric(1, 2, true);
        assert!(art.get(1, 2));
        assert!(art.get(30, 2));
        assert!(art.get(1, 29));
        assert!(art.get(30, 29));
        art.set_symmetric(1, 2, false);
        assert!(art.is_empty());

        let mut c = Crosshair::default();
        c.cross = None;
        let mut art = PixelArt::default();
        art.pixel_size = 2.0;
        art.set(16, 16, true);
        c.art = Some(art);
        assert_eq!(c.extent_units(), 16.0 * 2.0 + 0.5);
    }

    #[test]
    fn sanitized_clamps_broken_values() {
        let c = Crosshair {
            offset: (f32::NAN, 99999.0),
            brightness: f32::INFINITY,
            outline_thickness: -5.0,
            cross: Some(CrossCfg {
                thickness: f32::NAN,
                gap: -10.0,
                ..CrossCfg::default()
            }),
            ..Crosshair::default()
        }
        .sanitized();
        assert_eq!(c.offset, (0.0, 1000.0));
        assert_eq!(c.brightness, 100.0);
        assert_eq!(c.outline_thickness, 0.0);
        let cross = c.cross.expect("крест");
        assert_eq!(cross.thickness, 0.0);
        assert_eq!(cross.gap, 0.0);
    }

    #[test]
    fn t_shape_has_bar_through_center_and_stem_down() {
        let mut c = Crosshair::default();
        c.outline = false;
        if let Some(cross) = &mut c.cross {
            cross.shape = CrossShape::T;
            cross.thickness = 2.0;
            cross.gap = 4.0;
            cross.len_top = 0.0;
            cross.top = false;
            cross.len_left = 12.0;
            cross.len_right = 12.0;
            cross.len_bottom = 10.0;
            cross.bottom = true;
            cross.color = [255, 255, 255, 255];
        }
        let mut pm = Pixmap::new(100, 100).expect("pixmap");
        c.draw_at(&mut pm, 50.0, 50.0, 1.0);
        let alpha = |x: usize, y: usize| pm.data()[(y * 100 + x) * 4 + 3];
        // Перекладина непрерывна через центр.
        // Перекладина толщиной 2 px занимает две строки пикселей (49 и 50).
        assert_eq!(alpha(50, 49), 255);
        assert_eq!(alpha(50, 50), 255);
        assert_eq!(alpha(36, 50), 255);
        assert_eq!(alpha(63, 49), 255);
        // Ножка уходит вниз от перекладины — прицел выглядит как «T».
        assert_eq!(alpha(50, 51), 255);
        assert_eq!(alpha(50, 56), 255);
        assert!(alpha(50, 60) < 255);
        assert_eq!(alpha(50, 61), 0);
        // Сверху луча нет: не перевёрнутая «⊥».
        assert_eq!(alpha(50, 44), 0);
        assert_eq!(alpha(50, 37), 0);
    }

    #[test]
    fn t_shape_old_top_only_preset_also_draws_stem_down() {
        // Старые пресеты хранили ножку в верхнем луче. Она должна
        // рисоваться вниз, чтобы «T» не была перевёрнутой.
        let mut c = Crosshair::default();
        c.outline = false;
        if let Some(cross) = &mut c.cross {
            cross.shape = CrossShape::T;
            cross.thickness = 2.0;
            cross.gap = 4.0;
            cross.len_top = 10.0;
            cross.top = true;
            cross.bottom = false;
            cross.len_left = 12.0;
            cross.len_right = 12.0;
            cross.color = [255, 255, 255, 255];
        }
        let mut pm = Pixmap::new(100, 100).expect("pixmap");
        c.draw_at(&mut pm, 50.0, 50.0, 1.0);
        let alpha = |x: usize, y: usize| pm.data()[(y * 100 + x) * 4 + 3];
        assert_eq!(alpha(50, 56), 255);
        assert_eq!(alpha(50, 44), 0);
    }

    #[test]
    fn legacy_corners_field_is_ignored_on_load() {
        let json = r#"{"visible":true,"corners":{"length":10.0,"thickness":2.0,"gap":10.0,"color":[255,0,0,255]}}"#;
        let parsed: Crosshair =
            serde_json::from_str(json).expect("старый конфиг с уголками читается");
        assert!(parsed.cross.is_some());
        assert!(parsed.ring.is_none());
    }

    #[test]
    fn animation_pose_pulses_gap_and_ads_scales() {
        let cfg = AnimCfg {
            on_shot: true,
            shot_gap: 4.0,
            shot_ms: 100.0,
            on_ads: true,
            ads_scale: 0.5,
            ads_ms: 100.0,
        };
        let mut rt = AnimRuntime::new();
        assert!(rt.pose(&cfg).is_rest());
        rt.trigger_shot();
        let first = rt.advance(0.0, &cfg);
        assert!((first.gap_extra - 4.0).abs() < 1e-4);
        let mid = rt.advance(50.0, &cfg);
        assert!((mid.gap_extra - 1.0).abs() < 1e-4);
        let end = rt.advance(60.0, &cfg);
        assert!(end.is_rest());
        assert!(!rt.is_animating(&cfg));

        rt.set_aiming(true);
        assert!(rt.is_animating(&cfg));
        let start = rt.advance(0.0, &cfg);
        assert!((start.scale - 1.0).abs() < 1e-4);
        let mid = rt.advance(50.0, &cfg);
        assert!((mid.scale - 0.75).abs() < 1e-4);
        let done = rt.advance(60.0, &cfg);
        assert!((done.scale - 0.5).abs() < 1e-4);
        assert!(!rt.is_animating(&cfg));

        // Поза применяется к геометрии: зазор и масштаб.
        let mut c = Crosshair::default();
        c.outline = false;
        c.opacity = 200;
        let posed = c.posed(AnimPose {
            gap_extra: 5.0,
            scale: 2.0,
            rot_extra: 10.0,
            opacity_mul: 0.5,
        });
        let cross = posed.cross.expect("крест");
        assert!((cross.gap - 11.0).abs() < 1e-4);
        assert!((cross.thickness - 4.0).abs() < 1e-4);
        assert!((posed.rotation - 10.0).abs() < 1e-4);
        assert_eq!(posed.opacity, 100);
    }

    #[test]
    fn t_shape_animates_gap_and_extent() {
        let mut c = Crosshair::default();
        c.cross = Some(CrossCfg {
            shape: CrossShape::T,
            top: true,
            bottom: false,
            left: true,
            right: true,
            len_top: 20.0,
            len_left: 20.0,
            len_right: 5.0,
            gap: 2.0,
            thickness: 2.0,
            ..CrossCfg::default()
        });
        c.outline = false;
        c.animation = AnimCfg {
            on_shot: true,
            shot_gap: 3.0,
            on_ads: true,
            ads_scale: 0.5,
            ..AnimCfg::default()
        };
        assert!(c.supports_animation());
        assert!((c.extent_units() - 22.0).abs() < 1e-4);
        // T-cross reacts to the shot pulse and ADS scale just like a normal cross.
        assert!((c.extent_units_with_animation() - 25.0).abs() < 1e-4);
        let posed = c
            .posed(AnimPose {
                gap_extra: 3.0,
                scale: 0.5,
                rot_extra: 0.0,
                opacity_mul: 1.0,
            })
            .cross
            .unwrap();
        assert!((posed.gap - 4.0).abs() < 1e-4);
        assert!((posed.len_left - 10.0).abs() < 1e-4);
        assert!((posed.len_top - 10.0).abs() < 1e-4);
        assert!((posed.thickness - 1.0).abs() < 1e-4);
    }

    #[test]
    fn animation_is_disabled_for_dot_and_art_only_crosshairs() {
        let mut dot = Crosshair::default();
        dot.cross = None;
        dot.dot = Some(DotCfg::default());
        dot.art = None;
        assert!(!dot.supports_animation());

        let mut art = Crosshair::default();
        art.cross = None;
        art.art = Some(PixelArt::default());
        assert!(!art.supports_animation());

        let mut cross = Crosshair::default();
        cross.cross.as_mut().unwrap().shape = CrossShape::Cross;
        assert!(cross.supports_animation());

        let mut t_cross = Crosshair::default();
        t_cross.cross.as_mut().unwrap().shape = CrossShape::T;
        assert!(t_cross.supports_animation());
    }
}
