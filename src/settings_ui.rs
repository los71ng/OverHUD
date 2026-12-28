//! OverHUD dashboard on eframe/egui.
//!
//! Tabs:
//! * **My Library** — saved crosshairs (preview, Use / Edit / Export / Delete);
//! * **Designer** — live editor: every change is applied to the overlay immediately.
//!   There is a simple mode (shape + main sizes) and an extended one (layers:
//!   vector cross/T-cross, dot, ring + 32×32 raster pixel art,
//!   arms, offset, rotation, and shot animation);
//! * **Settings** — Borderless Windowed mode, scaling, hotkeys,
//!   appearance (light/dark theme, language), updates, and reset.
//!
//! Previews in Designer and library cards are rendered by the same
//! tiny-skia engine and the same code ([`Crosshair::draw_at`]) as the overlay, so
//! color, brightness, opacity, gap, arms, and animation in the editor match
//! what is visible on screen.
//!
//! All sizes are in arbitrary units (u), not pixels: 1 u equals
//! 1 px on a 1080 px tall screen and scales proportionally at other
//! resolutions.

use crate::config::{self, AppConfig, RenderBackend};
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
// Panel sizes and constants
// ---------------------------------------------------------------------------

/// Base size of the settings window in egui points (before auto-scaling).
/// The height includes the custom title bar [`TITLE_BAR_HEIGHT`].
pub(crate) const BASE_WIDTH: f32 = 1120.0;
pub(crate) const BASE_HEIGHT: f32 = 774.0;
/// Height of the custom title bar (dragging + window buttons).
const TITLE_BAR_HEIGHT: f32 = 34.0;

const RAIL_WIDE: f32 = 116.0;
const RAIL_NARROW: f32 = 78.0;
const TOP_HEIGHT: f32 = 60.0;
/// Minimum width of a library card (analogous to `minmax(280px, 1fr)`).
const CARD_MIN_WIDTH: f32 = 280.0;
/// Format version of copied crosshair parameters.
const COPY_FORMAT: &str = "crosshair-overlay";
const COPY_VERSION: u32 = 1;

/// Clamps a value to a range (analogous to CSS `clamp()`).
fn clamp_value(value: f32, min: f32, max: f32) -> f32 {
    value.max(min).min(max)
}

/// Width of a single line of text in the current egui fonts.
fn measure_text(ctx: &egui::Context, text: &str, size: f32) -> f32 {
    ctx.fonts(|fonts| {
        fonts
            .layout_no_wrap(
                text.to_owned(),
                egui::FontId::proportional(size),
                egui::Color32::WHITE,
            )
            .size()
            .x
    })
}

/// Width of a text that stays the same when the interface language switches:
/// the wider of the English original and its Russian translation. Layouts use
/// it so buttons and chips do not move when the language changes.
fn stable_text_width(ctx: &egui::Context, en: &str, size: f32) -> f32 {
    measure_text(ctx, en, size).max(measure_text(ctx, i18n::ru(en), size))
}

/// Same as [`stable_text_width`] for labels rendered in upper case.
fn stable_upper_width(ctx: &egui::Context, en: &str, size: f32) -> f32 {
    measure_text(ctx, &en.to_uppercase(), size)
        .max(measure_text(ctx, &i18n::ru(en).to_uppercase(), size))
}

/// Small muted field caption placed above its control. Every caption starts
/// on the content left line, and the control right below it does too.
fn field_caption(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).small().color(pal().muted));
    ui.add_space(5.0);
}

/// Loads the saved crosshair presets for the initial overlay state so the
/// preset cycling hotkey works right after launch.
pub(crate) fn load_library_presets() -> Vec<Crosshair> {
    match LibraryState::load() {
        Ok(library) => library
            .saved_crosshairs
            .iter()
            .map(|saved| saved.crosshair.sanitized())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Approximate width of the brand block in the top bar (logo, name, tagline).
fn brand_width(ctx: &egui::Context) -> f32 {
    let width = ctx.screen_rect().width();
    if width < 430.0 {
        return 36.0;
    }
    let compact = width < 620.0;
    let size = if compact { 34.0 } else { 40.0 };
    let name = measure_text(ctx, "OVERHUD", if compact { 13.5 } else { 15.5 });
    let sub = if width >= 480.0 {
        8.0 + measure_text(ctx, "CROSSHAIR STUDIO", if compact { 7.8 } else { 8.3 })
    } else {
        0.0
    };
    size + 11.0 + name + sub
}

/// Left rail width: narrower on narrow windows.
fn rail_width(ctx: &egui::Context) -> f32 {
    if ctx.screen_rect().width() < 680.0 {
        RAIL_NARROW
    } else {
        RAIL_WIDE
    }
}

/// Horizontal padding of the center area: 12 px on narrow windows, 22 px on wide ones.
fn content_padding(ctx: &egui::Context) -> f32 {
    clamp_value(ctx.screen_rect().width() * 0.02, 12.0, 22.0)
}

/// Narrow layout: the header compresses into one row with compact buttons.
fn narrow_layout(ctx: &egui::Context) -> bool {
    ctx.screen_rect().width() < 720.0
}

// ---------------------------------------------------------------------------
// Palette in the spirit of Discord/Steam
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
// Old Share/library format (kind/thickness/gap/length/...) — only
// for reading old crosshairs.json and old links.
// ---------------------------------------------------------------------------

/// Type of the old simple crosshair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PresetKind {
    Cross,
    Dot,
    Ring,
}

/// Type code (`cross` / `dot` / `ring`) → `PresetKind`.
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

/// Old fields of the Share link and `crosshairs.json`.
#[derive(serde::Serialize, serde::Deserialize)]
struct SharePayload {
    #[serde(default)]
    name: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    modified: String,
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

/// Converts an old simple preset into a full [`Crosshair`].
fn crosshair_from_legacy_payload(payload: &SharePayload) -> anyhow::Result<Crosshair> {
    let kind = preset_kind_from_code(&payload.kind)?;

    if payload.color.len() != 4 {
        anyhow::bail!(t("color must have four RGBA channels"));
    }
    let red = payload.color[0];
    let green = payload.color[1];
    let blue = payload.color[2];
    let color = [red, green, blue, 255];

    // Old records could contain zero, negative, or non-numeric
    // sizes — substitute safe values so the crosshair does not disappear.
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

    // A separate center dot is an independent layer with its own size.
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
// Library: the new format stores the complete Crosshair
// ---------------------------------------------------------------------------

/// One saved preset.
#[derive(Debug, Clone)]
struct SavedCrosshair {
    name: String,
    created: String,
    modified: String,
    crosshair: Crosshair,
}

impl SavedCrosshair {
    /// JSON representation: `{ "name", "created", "modified", "crosshair": { ... } }`.
    fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "created": self.created,
            "modified": self.modified,
            "crosshair": self.crosshair,
        })
    }

    /// Reads both the new format (`crosshair`) and an old flat preset.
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
                .trim()
                .to_owned();
            let modified_raw = value
                .get("modified")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_owned();
            // Presets saved before the modification date existed fall back to
            // their creation date instead of showing an empty value.
            let modified = if modified_raw.is_empty() {
                created.clone()
            } else {
                modified_raw
            };
            let crosshair: Crosshair =
                serde_json::from_value(inner.clone()).context(t("could not parse the crosshair"))?;
            return Ok(Self {
                name: if name.is_empty() {
                    t("Untitled").to_owned()
                } else {
                    name.to_owned()
                },
                created,
                modified,
                crosshair: crosshair.sanitized(),
            });
        }

        // Old flat format (kind/thickness/gap/...).
        let payload: SharePayload =
            serde_json::from_value(value).context(t("could not parse the old preset"))?;
        let crosshair = crosshair_from_legacy_payload(&payload)?;
        let name = payload.name.trim();
        let created = payload.created.trim().to_owned();
        let modified = if payload.modified.trim().is_empty() {
            created.clone()
        } else {
            payload.modified.trim().to_owned()
        };
        Ok(Self {
            name: if name.is_empty() {
                t("Untitled").to_owned()
            } else {
                name.to_owned()
            },
            created,
            modified,
            crosshair,
        })
    }
}

/// Global library state.
#[derive(Debug, Default)]
struct LibraryState {
    saved_crosshairs: Vec<SavedCrosshair>,
}


impl LibraryState {
    /// The library is empty on first launch: no starter samples.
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

    /// Path to the library file: `%APPDATA%\crosshair-overlay\crosshairs.json`.
    fn path() -> anyhow::Result<PathBuf> {
        let appdata = std::env::var("APPDATA")
            .context(t("the APPDATA environment variable is not set (Windows expected)"))?;
        Ok(PathBuf::from(appdata)
            .join("crosshair-overlay")
            .join("crosshairs.json"))
    }

    /// Reads the library from disk; if the file does not exist yet — creates the starter set.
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

    /// Removes starter samples installed by early versions.
    /// User presets with other names are not affected.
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

    /// Writes the library to disk via a temporary file.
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

    /// Parses a JSON array of crosshairs (new or old format of each element).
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

    /// Serializes the library to readable JSON.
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
// Tab and editor mode state
// ---------------------------------------------------------------------------

/// Which tab is open in the CentralPanel.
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

/// State of manual window dragging by the custom title bar.
#[derive(Clone, Copy)]
struct WindowDragState {
    pointer: (i32, i32),
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

/// Window resize direction from an edge or corner.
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

/// State of manual window resizing from the transparent border.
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

/// Designer slider precision: coarse step in simple mode,
/// very fine in extended mode, so every parameter can be adjusted precisely.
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

/// Main crosshair shape in simple mode.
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

    /// English localization key (also used for language-stable chip widths).
    fn key(self) -> &'static str {
        match self {
            Self::Cross => "Cross",
            Self::TCross => "T-Cross",
            Self::Dot => "Dot",
            Self::Ring => "Ring",
            Self::Art => "Art",
        }
    }

}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArtTool {
    Brush,
    Eraser,
}

/// Determines the main shape from the enabled layers.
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

/// Switches the main shape in simple mode without losing the drawing (`art_backup`)
/// and color. Returns a crosshair with exactly one main vector layer.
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
                // For "T" the bar is always continuous (both arms enabled), and
                // the stem goes down and is noticeably longer — otherwise the crosshair looks like
                // a dot or an upside-down letter.
                cfg.top = false;
                cfg.bottom = true;
                cfg.left = true;
                cfg.right = true;
                cfg.len_bottom = cfg.len_bottom.max(16.0);
                cfg.len_left = cfg.len_left.max(16.0);
                cfg.len_right = cfg.len_right.max(16.0);
            } else {
                cfg.shape = CrossShape::Cross;
                if old_cross.map(|c| c.shape) == Some(CrossShape::T) {
                    // Switching from "T" back to a regular cross: "T" stored the top
                    // arm disabled and the bottom one longer. Without resetting all
                    // four arms the cross remained T-shaped (no top arm)
                    // and looked "stuck" in T-cross mode.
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
// Preview cache (same rendering for Designer and cards)
// ---------------------------------------------------------------------------

struct PreviewSlot {
    sig: u64,
    tex: egui::TextureHandle,
}

/// Hash of the crosshair state and render parameters for the texture cache.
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

/// Draws the crosshair on a transparent background with the same code as the overlay.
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

/// The crosshair as the overlay actually draws it.
///
/// In Borderless Windowed mode the offset is not applied, so the preview must not
/// shift the crosshair either — otherwise cards and Designer show it somewhere other
/// than it will appear on screen.
fn preview_variant(crosshair: &Crosshair, borderless: bool) -> Crosshair {
    let mut preview = *crosshair;
    if borderless {
        preview.offset = (0.0, 0.0);
    }
    preview
}

/// Physical pixels per arbitrary unit for every preview (Designer and library
/// cards): exactly the same scale as the overlay on the primary monitor, so a
/// crosshair is identical in the editor, in My Library and on screen.
fn preview_px_per_unit() -> f32 {
    overlay::primary_screen_info()
        .map(|info| info.unit_scale)
        .unwrap_or(1.0)
}

// ---------------------------------------------------------------------------
// Image import → 32×32 pixel art
// ---------------------------------------------------------------------------

/// Decoded source image of the last import, bounded to a sane size.
struct ArtImportSource {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// Opens the native Windows "Open file" dialog filtered to image files.
#[cfg(windows)]
fn pick_image_file(
    owner: Option<windows::Win32::Foundation::HWND>,
) -> anyhow::Result<Option<PathBuf>> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OPENFILENAMEW, OFN_EXPLORER, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    };

    let filter: Vec<u16> = "Images\0*.png;*.jpg;*.jpeg;*.jpe;*.webp;*.bmp;*.tif;*.tiff\0All files\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = t("Choose an image")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let default_ext: Vec<u16> = "png\0".encode_utf16().collect();
    let mut buffer = vec![0u16; 4096];
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | OFN_HIDEREADONLY,
        lpstrDefExt: PCWSTR(default_ext.as_ptr()),
        ..Default::default()
    };
    let selected = unsafe { GetOpenFileNameW(&mut ofn) }.as_bool();
    if !selected {
        let code = unsafe { CommDlgExtendedError() }.0;
        if code != 0 {
            anyhow::bail!(tf("file dialog error: {}", &[&format!("0x{code:x}")]));
        }
        return Ok(None);
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Ok(Some(PathBuf::from(String::from_utf16_lossy(&buffer[..len]))))
}

#[cfg(not(windows))]
fn pick_image_file(_owner: Option<()>) -> anyhow::Result<Option<PathBuf>> {
    Ok(None)
}

/// Reads and decodes an image file (PNG, JPEG, WebP, BMP, TIFF).
fn load_art_source(path: &std::path::Path) -> anyhow::Result<ArtImportSource> {
    let bytes = fs::read(path).with_context(|| {
        tf(
            "could not read the image file: {}",
            &[&path.display().to_string()],
        )
    })?;
    let mut decoded =
        image::load_from_memory(&bytes).context(t("could not decode the image"))?;
    const MAX_SIDE: u32 = 1024;
    if decoded.width() > MAX_SIDE || decoded.height() > MAX_SIDE {
        decoded = decoded.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    let rgba = decoded.to_rgba8();
    let (width, height) = (rgba.width() as usize, rgba.height() as usize);
    Ok(ArtImportSource {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

/// Target visual size (in arbitrary units) of auto-scaled pixel art.
const ART_AUTO_TARGET: f32 = 32.0;

/// Picks a pixel size so the drawn part of the pixel art is about
/// [`ART_AUTO_TARGET`] units wide/tall, within the editor's slider range.
fn art_auto_scale(art: &PixelArt) -> f32 {
    let mut min_x = ART_SIZE;
    let mut min_y = ART_SIZE;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any = false;
    for y in 0..ART_SIZE {
        for x in 0..ART_SIZE {
            if art.get(x, y) {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !any {
        return 1.0;
    }
    let span = (max_x - min_x + 1).max(max_y - min_y + 1) as f32;
    let size = (ART_AUTO_TARGET / span).clamp(0.5, 8.0);
    (size * 100.0).round() / 100.0
}

/// Converts RGBA pixels into a 32×32 single-color pixel-art mask.
///
/// The foreground is cropped to its bounding box, centered and fitted into the
/// 32×32 grid preserving aspect ratio. With `remove_background` the uniform
/// background connected to the image edges becomes transparent (flood fill),
/// so only the artwork itself stays; fully transparent pixels are always empty.
fn convert_image_to_art(
    rgba: &[u8],
    width: usize,
    height: usize,
    remove_background: bool,
) -> anyhow::Result<PixelArt> {
    use std::collections::{HashMap, VecDeque};

    anyhow::ensure!(
        width > 0 && height > 0 && rgba.len() >= width * height * 4,
        t("the image has no visible pixels")
    );
    let count = width * height;
    let alpha_at = |index: usize| rgba[index * 4 + 3];
    let mut foreground = vec![false; count];
    for (index, fg) in foreground.iter_mut().enumerate() {
        *fg = alpha_at(index) >= 16;
    }

    if remove_background {
        // Average color of the opaque border pixels is treated as background.
        let mut sum = [0u64; 3];
        let mut samples = 0u64;
        let mut sample = |x: usize, y: usize| {
            let index = y * width + x;
            if alpha_at(index) >= 128 {
                sum[0] += rgba[index * 4] as u64;
                sum[1] += rgba[index * 4 + 1] as u64;
                sum[2] += rgba[index * 4 + 2] as u64;
                samples += 1;
            }
        };
        for x in 0..width {
            sample(x, 0);
            sample(x, height - 1);
        }
        for y in 1..height.saturating_sub(1) {
            sample(0, y);
            sample(width - 1, y);
        }
        if samples > 0 {
            let bg = [
                (sum[0] / samples) as i32,
                (sum[1] / samples) as i32,
                (sum[2] / samples) as i32,
            ];
            let similar = |index: usize| -> bool {
                if alpha_at(index) < 16 {
                    return true;
                }
                let r = rgba[index * 4] as i32;
                let g = rgba[index * 4 + 1] as i32;
                let b = rgba[index * 4 + 2] as i32;
                (r - bg[0]).abs() <= 48 && (g - bg[1]).abs() <= 48 && (b - bg[2]).abs() <= 48
            };
            let mut visited = vec![false; count];
            let mut queue = VecDeque::new();
            let seed = |x: usize, y: usize, visited: &mut [bool], queue: &mut VecDeque<usize>| {
                let index = y * width + x;
                if !visited[index] && similar(index) {
                    visited[index] = true;
                    queue.push_back(index);
                }
            };
            for x in 0..width {
                seed(x, 0, &mut visited, &mut queue);
                seed(x, height - 1, &mut visited, &mut queue);
            }
            for y in 0..height {
                seed(0, y, &mut visited, &mut queue);
                seed(width - 1, y, &mut visited, &mut queue);
            }
            while let Some(index) = queue.pop_front() {
                foreground[index] = false;
                let x = index % width;
                let y = index / width;
                if x > 0 {
                    seed(x - 1, y, &mut visited, &mut queue);
                }
                if x + 1 < width {
                    seed(x + 1, y, &mut visited, &mut queue);
                }
                if y > 0 {
                    seed(x, y - 1, &mut visited, &mut queue);
                }
                if y + 1 < height {
                    seed(x, y + 1, &mut visited, &mut queue);
                }
            }
        }
    }

    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any = false;
    for y in 0..height {
        for x in 0..width {
            if foreground[y * width + x] {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    anyhow::ensure!(any, t("the image has no visible pixels"));
    let box_w = max_x - min_x + 1;
    let box_h = max_y - min_y + 1;

    // Fit into 31 cells so there is always a 1-cell free margin.
    let fit = 31.0 / box_w.max(box_h) as f32;
    let dest_w = ((box_w as f32 * fit).round() as usize).clamp(1, ART_SIZE);
    let dest_h = ((box_h as f32 * fit).round() as usize).clamp(1, ART_SIZE);
    let off_x = (ART_SIZE - dest_w) / 2;
    let off_y = (ART_SIZE - dest_h) / 2;

    let mut art = PixelArt::default();
    const SUB: usize = 4;
    for dy in 0..dest_h {
        for dx in 0..dest_w {
            let sx0 = min_x as f32 + dx as f32 / dest_w as f32 * box_w as f32;
            let sx1 = min_x as f32 + (dx + 1) as f32 / dest_w as f32 * box_w as f32;
            let sy0 = min_y as f32 + dy as f32 / dest_h as f32 * box_h as f32;
            let sy1 = min_y as f32 + (dy + 1) as f32 / dest_h as f32 * box_h as f32;
            let mut hits = 0usize;
            for sy in 0..SUB {
                let y = ((sy0 + (sy as f32 + 0.5) / SUB as f32 * (sy1 - sy0)) as usize)
                    .min(height - 1);
                for sx in 0..SUB {
                    let x = ((sx0 + (sx as f32 + 0.5) / SUB as f32 * (sx1 - sx0)) as usize)
                        .min(width - 1);
                    if foreground[y * width + x] {
                        hits += 1;
                    }
                }
            }
            // Also count a cell as filled when the exact center is foreground
            // (keeps very thin lines that fall between supersamples).
            let cxs = ((sx0 + sx1) * 0.5) as usize;
            let cys = ((sy0 + sy1) * 0.5) as usize;
            let center = foreground[cys.min(height - 1) * width + cxs.min(width - 1)];
            let coverage = hits as f32 / (SUB * SUB) as f32;
            if coverage >= 0.3 || (coverage > 0.0 && center) {
                art.set(off_x + dx, off_y + dy, true);
            }
        }
    }
    anyhow::ensure!(!art.is_empty(), t("the image has no visible pixels"));

    // Dominant color of the foreground pixels (16-level RGB histogram).
    let mut buckets: HashMap<u16, (f64, f64, f64, f64)> = HashMap::new();
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            if !foreground[index] {
                continue;
            }
            let alpha = alpha_at(index);
            let weight = (alpha as f64 / 255.0).max(0.05);
            let (r, g, b) = (
                rgba[index * 4] as f64,
                rgba[index * 4 + 1] as f64,
                rgba[index * 4 + 2] as f64,
            );
            let key = (((rgba[index * 4] >> 4) as u16) << 8)
                | (((rgba[index * 4 + 1] >> 4) as u16) << 4)
                | ((rgba[index * 4 + 2] >> 4) as u16);
            let entry = buckets.entry(key).or_insert((0.0, 0.0, 0.0, 0.0));
            entry.0 += weight;
            entry.1 += r * weight;
            entry.2 += g * weight;
            entry.3 += b * weight;
        }
    }
    let color = buckets
        .values()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(weight, r, g, b)| {
            [
                (r / weight).round().clamp(0.0, 255.0) as u8,
                (g / weight).round().clamp(0.0, 255.0) as u8,
                (b / weight).round().clamp(0.0, 255.0) as u8,
                255,
            ]
        })
        .unwrap_or([255, 255, 255, 255]);
    art.color = color;
    art.pixel_size = 1.0;
    Ok(art)
}

// ---------------------------------------------------------------------------
// Layer colors
// ---------------------------------------------------------------------------

/// Same color with the given opacity (0..=255).
fn with_alpha(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn rgb_of(color: [u8; 4]) -> egui::Color32 {
    egui::Color32::from_rgb(color[0], color[1], color[2])
}

fn rgba_of(color: egui::Color32) -> [u8; 4] {
    color.to_array()
}

/// Blends two colors: `t = 0` — `a`, `t = 1` — `b`.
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

/// Soft shadow color: black in the dark theme, cool blue-gray in the light one.
fn shadow_soft(alpha: u8) -> egui::Color32 {
    if theme::theme().is_dark() {
        egui::Color32::from_rgba_unmultiplied(0, 0, 0, alpha)
    } else {
        egui::Color32::from_rgba_unmultiplied(26, 52, 92, ((alpha as f32) * 0.85) as u8)
    }
}

/// Soft radial glow: a triangle fan with color from `peak_alpha`
/// at the center to fully transparent at the circle of `radius`.
/// Unlike nested circles, the gradient is smooth, without steps or rings.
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
        // with_alpha(..., 0) yields a fully transparent premultiplied color,
        // so the glow fades smoothly to zero toward the edge.
        mesh.colored_vertex(point, with_alpha(color, 0));
    }
    for index in 0..SEGMENTS {
        let next = (index + 1) % SEGMENTS;
        mesh.add_triangle(0, 1 + index as u32, 1 + next as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Soft shadow under a card drawn manually (without egui::Frame).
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

/// Unified "glass" app card: 16 rounding, thin border,
/// soft shadow and inner padding.
fn styled_card(inner_margin: egui::Margin) -> egui::Frame {
    egui::Frame::none()
        .fill(pal().card_bg)
        .rounding(egui::Rounding::same(16.0))
        .stroke(egui::Stroke::new(1.0_f32, pal().border))
        .shadow(card_shadow())
        .inner_margin(inner_margin)
}

/// Thin highlight along the top edge of a card (visible in the dark theme).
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

/// Card header: a short accent bar in the card's left padding (centred on the
/// title line) so the title text starts exactly on the content left line,
/// level with the card's captions, controls and hints.
fn card_title(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (marker, _) = ui.allocate_exact_size(egui::vec2(0.0, 21.0), egui::Sense::hover());
        let bar = egui::Rect::from_center_size(
            egui::pos2(marker.left() - 10.0, marker.center().y),
            egui::vec2(3.5, 14.0),
        );
        ui.painter()
            .rect_filled(bar, egui::Rounding::same(1.75), pal().accent);
        // Wrap long titles on narrow cards instead of clipping them.
        ui.add(
            egui::Label::new(
                egui::RichText::new(title)
                    .strong()
                    .size(16.0)
                    .color(pal().text),
            )
            .wrap(),
        );
    });
}

/// Main crosshair color — the color of the first enabled layer.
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

/// Paints all enabled layers in one color (shared picker in the editor).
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

/// Whether crosshairs look the same (ignoring visibility).
fn same_visual(a: &Crosshair, b: &Crosshair) -> bool {
    let mut left = *a;
    let mut right = *b;
    left.visible = true;
    right.visible = true;
    left == right
}

/// Name for a newly added/imported preset: keeps `desired` if it is free,
/// otherwise appends " (2)", " (3)", ... so library names stay unique.
fn unique_preset_name(existing: &[SavedCrosshair], desired: &str) -> String {
    let base = desired.trim();
    let base = if base.is_empty() {
        t("Imported crosshair")
    } else {
        base
    };
    let taken = |candidate: &str| {
        existing
            .iter()
            .any(|item| item.name.eq_ignore_ascii_case(candidate))
    };
    if !taken(base) {
        return base.to_owned();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base} ({suffix})");
        if !taken(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

// ---------------------------------------------------------------------------
// Crosshair parameter import/export (parameters, name, creation/modification dates)
// ---------------------------------------------------------------------------

/// Metadata carried together with an exported/imported crosshair.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ImportMetadata {
    name: String,
    created: String,
    modified: String,
}

/// Builds metadata for an imported preset: a missing creation date takes the
/// modification date and vice versa; when both are absent today's date is
/// used for both.
fn imported_metadata(name: &str, created: &str, modified: &str) -> ImportMetadata {
    let created = created.trim();
    let modified = modified.trim();
    let (created, modified) = match (created.is_empty(), modified.is_empty()) {
        (true, true) => {
            let today = today_label();
            (today.clone(), today)
        }
        (true, false) => (modified.to_owned(), modified.to_owned()),
        (false, true) => (created.to_owned(), created.to_owned()),
        (false, false) => (created.to_owned(), modified.to_owned()),
    };
    ImportMetadata {
        name: if name.trim().is_empty() {
            t("Imported crosshair").to_owned()
        } else {
            name.trim().to_owned()
        },
        created,
        modified,
    }
}

/// Builds JSON with the crosshair parameters, its name, creation date and
/// modification date for copying to the clipboard.
fn encode_crosshair_payload(
    name: &str,
    created: &str,
    modified: &str,
    crosshair: &Crosshair,
) -> anyhow::Result<String> {
    let mut clean = crosshair.sanitized();
    clean.visible = true;
    let value = serde_json::json!({
        "format": COPY_FORMAT,
        "version": COPY_VERSION,
        "name": name,
        "created": created,
        "modified": modified,
        "crosshair": clean,
    });
    serde_json::to_string(&value).context(t("could not serialize the crosshair parameters"))
}

/// Parses pasted text: JSON with parameters, a bare Crosshair,
/// an old preset (kind/...) or an old Share link/code (`?d=base64`).
/// Returns the preset metadata (name and dates) and the crosshair.
fn parse_import_text(input: &str) -> anyhow::Result<(ImportMetadata, Crosshair)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        anyhow::bail!(t("Insert crosshair parameters"));
    }

    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return crosshair_from_value(value);
    }

    // Old Share format: a link with ?d=... or the base64 code itself.
    if let Some(code) = extract_share_code(trimmed) {
        if let Ok(payload) = decode_share_payload(&code) {
            let crosshair = crosshair_from_legacy_payload(&payload)?;
            let meta = imported_metadata(&payload.name, &payload.created, &payload.modified);
            return Ok((meta, crosshair));
        }
    }

    anyhow::bail!(t("Could not recognize crosshair parameters"))
}

/// Parses a JSON value into [`Crosshair`]: a `crosshair` wrapper, a bare
/// crosshair, or an old flat preset.
fn crosshair_from_value(value: serde_json::Value) -> anyhow::Result<(ImportMetadata, Crosshair)> {
    if let Some(inner) = value.get("crosshair") {
        let crosshair: Crosshair = serde_json::from_value(inner.clone())
            .context(t("could not parse the crosshair parameters"))?;
        let name = value.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let created = value
            .get("created")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let modified = value
            .get("modified")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        return Ok((
            imported_metadata(name, created, modified),
            crosshair.sanitized(),
        ));
    }

    // A bare Crosshair (new format) has the layer/geometry fields; an old flat
    // preset has "kind" and a boolean "dot". Checking those precisely matters
    // because Crosshair ignores unknown fields and would otherwise swallow an
    // old preset with "opacity"/"brightness" as an empty default crosshair,
    // losing its name, dates and geometry.
    let has_kind = value.get("kind").and_then(|v| v.as_str()).is_some();
    let has_new_field = ["cross", "ring", "art", "offset", "rotation", "animation"]
        .iter()
        .any(|key| value.get(*key).is_some());
    let dot_is_layer = value
        .get("dot")
        .map(|dot| !dot.is_boolean())
        .unwrap_or(false);
    if !has_kind && (has_new_field || dot_is_layer) {
        let crosshair: Crosshair =
            serde_json::from_value(value).context(t("could not parse the crosshair parameters"))?;
        return Ok((imported_metadata("", "", ""), crosshair.sanitized()));
    }

    // Old flat preset (kind/thickness/gap/...).
    let payload: SharePayload =
        serde_json::from_value(value).context(t("JSON does not look like crosshair parameters"))?;
    let crosshair = crosshair_from_legacy_payload(&payload)?;
    let meta = imported_metadata(&payload.name, &payload.created, &payload.modified);
    Ok((meta, crosshair))
}

// ---------------------------------------------------------------------------
// Miscellaneous
// ---------------------------------------------------------------------------

/// Converts opacity in percent (100 — fully visible) into
/// `Crosshair::opacity` alpha (0..=255).
fn opacity_from_percent(percent: f32) -> u8 {
    let percent = percent.clamp(0.0, 100.0);
    (255.0 * percent / 100.0).round() as u8
}

/// Inverse conversion: alpha 255 → 100 %, alpha 0 → 0 %.
fn opacity_percent(opacity: u8) -> f32 {
    (100.0 * opacity as f32 / 255.0).clamp(0.0, 100.0)
}

/// Current local date in `DD.MM.YYYY` format.
fn today_label() -> String {
    // SAFETY: GetLocalTime takes no pointers and cannot fail.
    let time = unsafe { GetLocalTime() };
    format!("{:02}.{:02}.{}", time.wDay, time.wMonth, time.wYear)
}

/// URL-safe base64 without padding — the same format as in old `share.ts`.
/// Used only by tests (the app itself copies parameters
/// as regular JSON).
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

/// URL-safe base64 → bytes (also accepts regular base64 with `+`, `/`, `=`).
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

/// Extracts the `d` code from a link or accepts it as is.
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

/// Parses an old Share code: base64 → JSON → `SharePayload`.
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

/// Copies text to the system clipboard.
fn copy_to_clipboard(text: &str) -> anyhow::Result<()> {
    let mut clipboard = arboard::Clipboard::new().context(t("could not open the clipboard"))?;
    clipboard
        .set_text(text.to_owned())
        .context(t("could not write to the clipboard"))?;
    Ok(())
}

/// Reads text from the system clipboard.
fn read_clipboard() -> anyhow::Result<String> {
    let mut clipboard = arboard::Clipboard::new().context(t("could not open the clipboard"))?;
    clipboard
        .get_text()
        .context(t("there is no text in the clipboard"))
}

// ---------------------------------------------------------------------------
// Application
// ---------------------------------------------------------------------------

pub struct SettingsApp {
    view: ViewState,
    /// Current crosshair — the single source of truth for Designer and the overlay.
    crosshair: Crosshair,
    shared: Arc<Mutex<OverlaySettings>>,
    tx: Sender<OverlaySettings>,
    config: AppConfig,
    overlay_on: bool,
    note: String,
    note_hint: Option<String>,
    note_until: f64,
    dark_titlebar_done: bool,
    /// Theme for which the window title has already been applied (changes with theme).
    titlebar_theme: Option<Theme>,
    /// Global library state (saved crosshairs).
    library: LibraryState,
    /// Index of the preset currently applied to the overlay.
    active_preset: Option<usize>,
    /// Preset opened with "Edit" in the library: its unsaved Designer changes
    /// are written back to this preset by the Save button. Cleared when a new
    /// crosshair is started or another preset is applied.
    editing_preset: Option<usize>,
    /// Renderer the current process was actually started with (differs from
    /// `config.renderer` after the user picks another one until Restart).
    running_renderer: RenderBackend,
    save_dialog_open: bool,
    save_name: String,
    save_focus_done: bool,
    /// Parameter text that could not be copied automatically.
    copy_fallback: Option<String>,
    import_dialog_open: bool,
    import_text: String,
    import_error: Option<String>,
    import_focus_done: bool,
    designer_mode: DesignerMode,
    /// Drawing tool: brush or eraser (RMB inverts).
    art_tool: ArtTool,
    /// Symmetry while drawing (mirror on both axes).
    art_symmetry: bool,
    /// Last stroke cell for mouse line interpolation.
    art_last_cell: Option<(usize, usize)>,
    /// Last non-empty drawing: kept when switching shapes.
    art_backup: Option<PixelArt>,
    /// Cache of the large Designer preview.
    preview_slot: Option<PreviewSlot>,
    /// Cache of library card previews by index (`None` until first rendered).
    card_previews: HashMap<usize, Option<PreviewSlot>>,
    /// Textures removed from `card_previews` are kept alive until exit:
    /// dropping a `TextureHandle` at runtime frees the GPU texture and can
    /// crash wgpu in the middle of a frame.
    retired_textures: Vec<egui::TextureHandle>,
    /// Source pixels of the last imported picture (for background removal and
    /// re-conversion), kept in memory only.
    art_source: Option<ArtImportSource>,
    /// Whether background removal is applied when converting `art_source`.
    art_remove_bg: bool,
    /// Channel for background update checks.
    update_rx: Option<StdReceiver<anyhow::Result<Option<update::UpdateInfo>>>>,
    /// Channel for the background update installer download.
    update_download_rx: Option<StdReceiver<update::DownloadEvent>>,
    /// Last update offered by a successful check (used for retrying a download).
    last_update_info: Option<update::UpdateInfo>,
    /// Update check and download state for the Settings tab.
    update_state: UpdateState,
    /// Whether the current check was started manually (then show a notification).
    update_manual: bool,
    /// Hotkey field waiting for a new key press.
    hotkey_capture: Option<HotkeyField>,
    /// Shared state revision already seen by the UI.
    overlay_rev: u64,
    /// Live preview animation in the editor.
    anim: AnimRuntime,
    /// Time of the previous preview animation frame (egui seconds).
    anim_last_time: Option<f64>,
    /// Last shown hotkey registration error.
    hotkey_failure_seen: Option<String>,
    /// OverHUD logo (raster mark with Santa hat) for the header and rail.
    logo_tex: Option<egui::TextureHandle>,
    /// Procedural work-area background (marble in the light theme, smoke in the dark).
    ///
    /// Both theme textures are loaded once at startup and live until the window closes:
    /// recreating a texture on theme switch is not allowed — the old texture
    /// would be freed in the middle of a frame, and wgpu would fail with
    /// "Texture ... has been destroyed" on the next submit.
    bg_tex: [Option<egui::TextureHandle>; 2],
    /// System tray controller (icon, menu, quick actions).
    tray: Option<crate::tray::Tray>,
    /// Keeps the tray thread alive while the settings window is open.
    _tray_handle: Option<crate::tray::TrayHandle>,
    /// This is a later launch: the window must stay hidden in the tray.
    start_hidden: bool,
    /// Exit was requested from the tray menu: do not cancel window closing.
    exiting: bool,
    /// Scroll the Settings tab to the hotkeys card.
    scroll_to_hotkeys: bool,
    /// Main window handle for the custom drag/resize frame.
    main_hwnd: Option<isize>,
    /// Active window dragging by the title bar.
    window_drag: Option<WindowDragState>,
    /// Active window resizing by an edge/corner.
    window_resize: Option<WindowResizeState>,
    /// Interface zoom factor chosen at startup (egui points per OS point).
    zoom: f32,
    /// Interactive crosshair position mode (Settings → Crosshair position).
    position_mode: Option<PositionMode>,
    /// Window rectangle (left, top, width, height in physical pixels) to
    /// restore when leaving position mode.
    window_rect_before_position: Option<(i32, i32, i32, i32)>,
    /// Pending smooth wheel scroll for the active tab, in points.
    scroll_pending: f32,
}

/// Size of the compact position bar in egui points (multiplied by the pixel
/// ratio when the window is resized for position mode).
const POSITION_BAR_WIDTH: f32 = 580.0;
const POSITION_BAR_HEIGHT: f32 = 198.0;
/// Normal minimum window size in layout points (before the interface zoom),
/// restored after leaving position mode.
const MIN_WINDOW_LAYOUT_WIDTH: f32 = 360.0;
const MIN_WINDOW_LAYOUT_HEIGHT: f32 = 480.0;

/// State of the interactive crosshair position mode.
struct PositionMode {
    /// Crosshair offset to restore when the user cancels.
    prev_offset: (f32, f32),
    /// Borderless Windowed flag to restore when the user cancels.
    prev_borderless: bool,
    /// Overlay visibility to restore when the user cancels.
    prev_visible: bool,
    /// Coordinate fields in screen pixels (origin: monitor top-left).
    x: f32,
    y: f32,
    /// Monitor size in physical pixels and units per pixel.
    screen_w: f32,
    screen_h: f32,
    scale: f32,
    /// True while a coordinate field is being typed in or dragged, so the
    /// live cursor does not overwrite the typed numbers.
    editing: bool,
}

/// Hotkey field currently capturing a key press.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HotkeyField {
    Toggle,
    Cycle,
}

/// Update check and installer download state.
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(update::UpdateInfo),
    Downloading {
        info: update::UpdateInfo,
        received: u64,
        total: Option<u64>,
    },
    Installing {
        version: String,
    },
    Failed(String),
    DownloadFailed(String),
}

/// Size and pixels of the OverHUD logo (RGBA, no PNG decoder in dependencies).
const LOGO_SIZE: [usize; 2] = [320, 320];
const LOGO_RGBA: &[u8] = include_bytes!("../assets/logo.rgba");

/// Loads the logo as an egui texture. If the asset is damaged, the interface
/// falls back to the vector mark.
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

/// Deterministic noise for the procedural background.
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

/// Generates a soft marble/smoke background for the work area.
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
            // Soft glow left of center, like a cloud in the reference.
            let dx = u - 0.56;
            let dy = v - 0.42;
            let halo = (1.0 - (dx * dx + dy * dy).sqrt() / 0.55).clamp(0.0, 1.0);
            let halo = halo * halo * 0.55;
            let mut color = mix(base, cloud, clouds * 0.72);
            color = mix(color, deep, smoothstep(0.62, 0.92, n2) * 0.30);
            color = mix(color, glow, halo);
            // Faint marble vein.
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

/// Starts an update check in a background thread and returns a channel for the response.
fn spawn_update_check() -> StdReceiver<anyhow::Result<Option<update::UpdateInfo>>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(update::check_for_update());
    });
    rx
}

/// Egui key name in `config::vk_code` format (`F8`, `A`, `Space`, …).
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

/// Current local date and time for the last update check timestamp.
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
        renderer: RenderBackend,
        start_hidden: bool,
        zoom: f32,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        // Scale is set before the first frame: the window has already been created at the
        // target size, and egui recalculates layout points via zoom_factor.
        ctx.set_zoom_factor(zoom.clamp(0.5, 2.0));
        configure_style(ctx);

        let initial = overlay::lock(&shared).clone();
        let crosshair = initial.crosshair.sanitized();
        let overlay_on = crosshair.visible;
        let overlay_rev = initial.rev;
        let hotkey_failure_seen = overlay::last_hotkey_failure();

        // Library from disk; on error do not crash — start with the starter
        // set, and write the reason to stderr.
        let library = match LibraryState::load() {
            Ok(library) => library,
            Err(error) => {
                eprintln!("[library] {error:#} — {}", tf("using the {} set", &[t("starting set")]));
                LibraryState::seeded()
            }
        };

        // Restore the applied library preset from config (if it still exists).
        let active_preset = config
            .active_preset
            .filter(|index| *index < library.saved_crosshairs.len());

        // Automatic update check on startup (if enabled).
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

        // System tray icon and its menu. If the tray failed to start,
        // the app keeps working as a regular window.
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
            active_preset,
            editing_preset: None,
            running_renderer: renderer,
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
            retired_textures: Vec::new(),
            art_source: None,
            art_remove_bg: true,
            update_rx,
            update_download_rx: None,
            last_update_info: None,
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
            zoom,
            position_mode: None,
            window_rect_before_position: None,
            scroll_pending: 0.0,
        }
    }

    /// Fresh tray menu labels in the current language and with the current library.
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
            restart: t("Restart").to_owned(),
            exit: t("Exit").to_owned(),
            header: "OverHUD".to_owned(),
        }
    }

    /// Publishes menu labels to the tray thread (if the tray is running).
    fn publish_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.set_snapshot(self.tray_snapshot());
        }
    }

    /// Saves config.json, showing a notification on error.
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

    /// Starts a manual update check (if one is not already running).
    fn start_update_check(&mut self, ctx: &egui::Context) {
        if self.update_rx.is_some() {
            return;
        }
        self.update_rx = Some(spawn_update_check());
        self.update_state = UpdateState::Checking;
        self.update_manual = true;
        ctx.request_repaint();
    }

    /// Takes the background update check result if it is ready.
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
                        let hint = if info.has_download() {
                            t("open Settings to download and install it").to_owned()
                        } else {
                            tf("open the release page: {}", &[&info.url])
                        };
                        self.notify_card(
                            ctx,
                            tf("Update available: v{}", &[&info.version]),
                            hint,
                        );
                        self.last_update_info = Some(info.clone());
                        self.update_state = UpdateState::Available(info);
                    }
                    Ok(None) => {
                        self.last_update_info = None;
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
                // Do not show a save error notification here so as not to
                // cover up the update check result message.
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

    /// Starts downloading the setup installer of the available update.
    fn start_update_download(&mut self, ctx: &egui::Context, info: update::UpdateInfo) {
        let Some(url) = info.asset_url.clone() else {
            self.notify(
                ctx,
                t("This release has no setup installer to download"),
            );
            return;
        };
        if self.update_download_rx.is_some() {
            return;
        }
        self.update_download_rx = Some(update::spawn_update_download(
            &info.version,
            &url,
            info.asset_size,
        ));
        self.update_state = UpdateState::Downloading {
            info,
            received: 0,
            total: None,
        };
        ctx.request_repaint();
    }

    /// Takes progress and the final result of the background installer download.
    fn poll_update_download(&mut self, ctx: &egui::Context) {
        if self.update_download_rx.is_none() {
            return;
        }
        let event = match self.update_download_rx.as_ref() {
            Some(rx) => rx.try_recv(),
            None => return,
        };
        match event {
            Ok(update::DownloadEvent::Progress { received, total }) => {
                if let UpdateState::Downloading {
                    received: current,
                    total: current_total,
                    ..
                } = &mut self.update_state
                {
                    *current = received;
                    *current_total = total;
                }
                ctx.request_repaint();
            }
            Ok(update::DownloadEvent::Finished(result)) => {
                self.update_download_rx = None;
                match result {
                    Ok(path) => self.launch_downloaded_installer(ctx, &path),
                    Err(message) => {
                        eprintln!("[update] download failed: {message}");
                        self.notify_card(
                            ctx,
                            t("Could not download the update"),
                            message.clone(),
                        );
                        self.update_state = UpdateState::DownloadFailed(message);
                    }
                }
                ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.update_download_rx = None;
                let message = t("the update download thread stopped").to_owned();
                self.notify_card(ctx, t("Could not download the update"), message.clone());
                self.update_state = UpdateState::DownloadFailed(message);
                ctx.request_repaint();
            }
        }
    }

    /// Runs the downloaded setup silently; it installs the new version, restarts
    /// OverHUD and the current process exits.
    fn launch_downloaded_installer(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        let version = match &self.update_state {
            UpdateState::Downloading { info, .. } => info.version.clone(),
            UpdateState::Available(info) => info.version.clone(),
            _ => String::new(),
        };
        // Persist the settings before leaving: the installer restarts the app.
        if let Err(error) = self.persist_config() {
            eprintln!("[ui] could not save config.json before updating: {error:#}");
        }
        match std::process::Command::new(path).args(["/S", "/R"]).spawn() {
            Ok(_) => {
                self.update_state = UpdateState::Installing { version };
                // The setup closes the running app itself before replacing the
                // exe; exiting now avoids a race and releases the single-instance lock.
                self.exiting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            }
            Err(error) => {
                let message = format!("could not start the setup: {error}");
                self.notify_card(ctx, t("Could not start the update installer"), message.clone());
                self.update_state = UpdateState::DownloadFailed(message);
            }
        }
    }

    /// Restarts OverHUD (new renderer, or the tray menu "Restart" item).
    /// The new process waits for this one to exit and release the
    /// single-instance mutex, then opens its settings window.
    fn restart_now(&mut self, ctx: &egui::Context) {
        if let Err(error) = self.persist_config() {
            eprintln!("[ui] could not save config.json before restarting: {error:#}");
        }
        match crate::spawn_restart_process() {
            Ok(()) => {
                self.exiting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            }
            Err(error) => {
                eprintln!("[ui] could not restart OverHUD: {error:#}");
                self.notify_card(
                    ctx,
                    t("Could not restart OverHUD"),
                    format!("{error}"),
                );
            }
        }
    }

    /// Switches the interface language and saves the choice.
    fn apply_language(&mut self, ctx: &egui::Context, language: Language) {
        if self.config.language == language {
            return;
        }
        self.config.language = language;
        i18n::set_language(language);
        self.persist_config_notify(ctx);
        self.notify(ctx, t("Language changed"));
    }

    /// Switches the appearance theme, recolors the window, and saves the choice.
    fn apply_theme(&mut self, ctx: &egui::Context, theme: Theme) {
        if self.config.theme == theme {
            return;
        }
        self.config.theme = theme;
        theme::set_theme(theme);
        configure_style(ctx);
        self.persist_config_notify(ctx);
    }

    // -----------------------------------------------------------------------
    // Crosshair position mode
    // -----------------------------------------------------------------------

    /// Enters position mode: the window shrinks into a compact always-on-top
    /// bar at the top of the screen and the overlay crosshair follows the
    /// mouse cursor. Nothing is saved until the user presses Save.
    fn enter_position_mode(&mut self, ctx: &egui::Context) {
        if self.position_mode.is_some() {
            return;
        }
        let Some(info) = overlay::primary_screen_info() else {
            self.notify(ctx, t("Could not read monitor information"));
            return;
        };
        let scale = info.unit_scale;
        let screen_w = info.width as f32;
        let screen_h = info.height as f32;
        let prev_offset = self.crosshair.offset;
        let start_px = (prev_offset.0 * scale, prev_offset.1 * scale);
        let mode = PositionMode {
            prev_offset,
            prev_borderless: self.config.borderless_windowed,
            prev_visible: self.overlay_on,
            x: screen_w / 2.0 + start_px.0,
            y: screen_h / 2.0 + start_px.1,
            screen_w,
            screen_h,
            scale,
            editing: false,
        };
        if let Some(hwnd) = self.window_hwnd() {
            if let Some(rect) = win32_window_rect(hwnd) {
                self.window_rect_before_position =
                    Some((rect.0, rect.1, rect.2 - rect.0, rect.3 - rect.1));
            }
        }
        // Allow the window to become much smaller than the normal minimum;
        // the position bar rectangle is applied from the next frame on.
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
            1.0, 1.0,
        )));
        self.position_mode = Some(mode);
        // Show the overlay during positioning even if it was hidden before.
        self.overlay_on = true;
        self.crosshair.visible = true;
        {
            let mut shared = overlay::lock(&self.shared);
            shared.crosshair.visible = true;
            shared.positioning = true;
            shared.position_px = start_px;
            shared.position_pinned = false;
            shared.position_bar = (0, 0, 0, 0);
        }
        let next = overlay::lock(&self.shared).clone();
        if let Err(error) = self.tx.send(next) {
            eprintln!("[ui] position mode: could not notify the overlay: {error}");
        }
        ctx.request_repaint();
    }

    /// Moves the window into the compact position bar at the top centre of
    /// the work area while the rectangle does not match yet.
    fn apply_position_bar_window(&self, ctx: &egui::Context, hwnd: windows::Win32::Foundation::HWND) {
        if self.position_mode.is_none() {
            return;
        }
        let ppp = ctx.pixels_per_point().max(0.5);
        let bar_w = (POSITION_BAR_WIDTH * ppp).round() as i32;
        let bar_h = (POSITION_BAR_HEIGHT * ppp).round() as i32;
        let (work_left, work_top, work_w, _) =
            overlay::primary_work_area().unwrap_or((0, 0, bar_w, bar_h));
        let left = work_left + ((work_w - bar_w) / 2).max(0);
        let top = work_top + 10;
        let wanted = (left, top, left + bar_w, top + bar_h);
        if win32_window_rect(hwnd) != Some(wanted) {
            win32_position_bar_rect(hwnd, wanted, true);
        }
    }

    /// Leaves position mode: saves the placed position (and turns Borderless
    /// Windowed off) or restores everything that was there before.
    fn leave_position_mode(&mut self, ctx: &egui::Context, save: bool) {
        let Some(mode) = self.position_mode.take() else {
            return;
        };
        if save {
            let off_x = ((mode.x - mode.screen_w / 2.0) / mode.scale * 100.0).round() / 100.0;
            let off_y = ((mode.y - mode.screen_h / 2.0) / mode.scale * 100.0).round() / 100.0;
            self.crosshair.offset = (off_x, off_y);
            self.config.borderless_windowed = false;
            self.overlay_on = true;
        } else {
            self.crosshair.offset = mode.prev_offset;
            self.config.borderless_windowed = mode.prev_borderless;
            self.overlay_on = mode.prev_visible;
        }
        {
            let mut shared = overlay::lock(&self.shared);
            shared.positioning = false;
            shared.position_pinned = false;
            shared.position_px = (0.0, 0.0);
            shared.position_bar = (0, 0, 0, 0);
        }
        // Restore the window size, position and minimum size.
        if let Some(hwnd) = self.window_hwnd() {
            let rect = match self.window_rect_before_position.take() {
                Some((left, top, width, height)) => (left, top, left + width, top + height),
                None => (100, 60, 100 + 1211, 60 + 837),
            };
            win32_position_bar_rect(hwnd, rect, false);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(egui::vec2(
            MIN_WINDOW_LAYOUT_WIDTH * self.zoom,
            MIN_WINDOW_LAYOUT_HEIGHT * self.zoom,
        )));
        self.push_overlay_settings();
        if save {
            self.autosave_config();
            self.notify(
                ctx,
                tf(
                    "Position saved: X {}, Y {} px",
                    &[
                        &format!("{}", mode.x.round() as i32),
                        &format!("{}", mode.y.round() as i32),
                    ],
                ),
            );
        }
        ctx.request_repaint();
    }

    /// Compact always-on-top bar shown while the crosshair is being placed.
    fn position_mode_ui(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(33));
        let live_px = overlay::lock(&self.shared).position_px;
        // The cursor is over this bar: pin the crosshair at the last position.
        let over_window = ctx.input(|input| input.pointer.hover_pos().is_some());
        let escape = ctx.input(|input| input.key_pressed(egui::Key::Escape));
        let enter = ctx.input(|input| input.key_pressed(egui::Key::Enter));
        let mut reset = false;
        let mut save = false;
        let mut cancel = false;
        let mut changed = false;
        let mut pinned = over_window;
        // A field that was being edited during the previous frame: Enter
        // commits the typed number and must not leave position mode at once.
        let was_editing = self
            .position_mode
            .as_ref()
            .map(|mode| mode.editing)
            .unwrap_or(false);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal().card_bg)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                let Some(mode) = self.position_mode.as_mut() else {
                    return;
                };
                if !mode.editing {
                    mode.x = (mode.screen_w / 2.0 + live_px.0).clamp(0.0, mode.screen_w);
                    mode.y = (mode.screen_h / 2.0 + live_px.1).clamp(0.0, mode.screen_h);
                }
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(t("Crosshair position"))
                            .strong()
                            .size(15.0)
                            .color(pal().text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(tf(
                                "Screen: {} × {} px",
                                &[
                                    &format!("{}", mode.screen_w.round() as i32),
                                    &format!("{}", mode.screen_h.round() as i32),
                                ],
                            ))
                            .small()
                            .color(pal().muted),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t(
                            "Move the mouse to place the crosshair. Over this bar the crosshair stays still; you can also type exact X and Y coordinates in screen pixels.",
                        ))
                        .small()
                        .color(pal().muted),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("X (px)")).small().color(pal().muted));
                    let x_resp = ui.add(
                        egui::DragValue::new(&mut mode.x)
                            .range(0.0..=mode.screen_w)
                            .speed(1.0)
                            .max_decimals(0),
                    );
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(t("Y (px)")).small().color(pal().muted));
                    let y_resp = ui.add(
                        egui::DragValue::new(&mut mode.y)
                            .range(0.0..=mode.screen_h)
                            .speed(1.0)
                            .max_decimals(0),
                    );
                    let editing_now = x_resp.has_focus()
                        || y_resp.has_focus()
                        || x_resp.dragged()
                        || y_resp.dragged()
                        || x_resp.is_pointer_button_down_on()
                        || y_resp.is_pointer_button_down_on();
                    if x_resp.changed() || y_resp.changed() {
                        changed = true;
                    }
                    if editing_now {
                        pinned = true;
                    }
                    mode.editing = editing_now;
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if accent_button_sized(ui, t("Save"), 120.0, 12.5).clicked() {
                        save = true;
                    }
                    if ghost_button_sized(ui, t("Reset"), 104.0, 12.5).clicked() {
                        reset = true;
                    }
                    if ghost_button_sized(ui, t("Cancel"), 104.0, 12.5).clicked() {
                        cancel = true;
                    }
                });
            });
        let editing = self
            .position_mode
            .as_ref()
            .map(|mode| mode.editing)
            .unwrap_or(false);
        if let Some(mode) = self.position_mode.as_mut() {
            if reset {
                mode.x = mode.screen_w / 2.0;
                mode.y = mode.screen_h / 2.0;
                mode.editing = false;
                changed = true;
            }
            let mut shared = overlay::lock(&self.shared);
            if changed {
                shared.position_px = (
                    mode.x - mode.screen_w / 2.0,
                    mode.y - mode.screen_h / 2.0,
                );
            }
            shared.position_pinned = pinned;
        }
        if cancel || (escape && !editing && !was_editing) {
            self.leave_position_mode(ctx, false);
        } else if save || (enter && !editing && !was_editing) {
            self.leave_position_mode(ctx, true);
        }
    }

    /// Handles a key press while capturing a hotkey.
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

    /// Notices changes made by the overlay via hotkeys
    /// (preset cycling, arrow-key nudging).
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
            let crosshair_changed = crosshair != self.crosshair;
            if crosshair_changed {
                self.crosshair = crosshair;
                self.art_backup = crosshair.art;
                self.art_last_cell = None;
            }
            let preset_changed = self.active_preset != active_preset;
            self.active_preset = active_preset;
            if preset_changed || crosshair_changed {
                // A hotkey changed the crosshair or picked another preset: the
                // old "Edit" target is no longer what is shown in Designer.
                self.editing_preset = active_preset;
            }
            let visibility_changed = self.overlay_on != crosshair.visible;
            self.overlay_on = crosshair.visible;
            // Autosave hotkey-driven changes (preset cycling, visibility toggle,
            // nudging) so the exact state survives a crash or exit.
            if preset_changed || crosshair_changed || visibility_changed {
                self.autosave_config();
            }
            if let Some(index) = active_preset {
                if let Some(item) = self.library.saved_crosshairs.get(index) {
                    self.notify(ctx, tf("Preset «{}» selected by hotkey", &[&item.name]));
                }
            }
            if let Some(tray) = &self.tray {
                tray.refresh_tooltip();
            }
        }
        // Notification about a taken hotkey (after registration in the overlay).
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

    /// Shows a toast notification for a few seconds.
    fn notify(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.note = text.into();
        self.note_hint = None;
        self.note_until = ctx.input(|input| input.time) + 3.0;
        ctx.request_repaint();
    }

    /// Toast card: bold title + small gray description.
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

    /// Current state for the overlay: crosshair and Borderless Windowed mode.
    fn overlay_settings(&self) -> OverlaySettings {
        let presets: Vec<Crosshair> = self
            .library
            .saved_crosshairs
            .iter()
            .map(|saved| saved.crosshair.sanitized())
            .collect();
        let rev = overlay::lock(&self.shared).rev;
        let (positioning, position_px, position_pinned, position_bar) = {
            let shared = overlay::lock(&self.shared);
            (
                shared.positioning,
                shared.position_px,
                shared.position_pinned,
                shared.position_bar,
            )
        };
        OverlaySettings {
            crosshair: self.crosshair,
            borderless_windowed: self.config.borderless_windowed,
            hotkeys: self.config.hotkeys.clone(),
            presets,
            active_preset: self.active_preset,
            rev,
            positioning,
            position_px,
            position_pinned,
            position_bar,
        }
    }

    /// Sends current settings to shared state and the overlay thread.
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

    /// Toggles overlay visibility and persists it immediately.
    fn set_overlay_visible(&mut self, visible: bool) {
        self.overlay_on = visible;
        self.crosshair.visible = visible;
        self.push_overlay_settings();
        self.autosave_config();
    }

    /// Saves the current crosshair to the active profile in `config.json`.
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
        self.config.active_preset = self
            .active_preset
            .filter(|index| *index < self.library.saved_crosshairs.len());
        config::save_config(&self.config)
    }

    /// Silent autosave used after edits: errors go to stderr instead of a toast
    /// so continuous slider drags do not spam notifications.
    fn autosave_config(&mut self) {
        if let Err(error) = self.persist_config() {
            eprintln!("[ui] autosave config.json: {error:#}");
        }
    }

    /// Enables/disables Borderless Windowed mode, saves the flag
    /// to `config.json`, and immediately applies centering in the overlay.
    fn set_borderless_windowed(&mut self, ctx: &egui::Context, enabled: bool) {
        let previous = self.config.borderless_windowed;
        if previous == enabled {
            return;
        }

        self.config.borderless_windowed = enabled;
        match self.persist_config() {
            Ok(()) => {
                self.push_overlay_settings();
                // Never drop the preview texture at runtime (wgpu crash):
                // invalidate the cache signature so it is re-rendered in place.
                if let Some(slot) = &mut self.preview_slot {
                    slot.sig = 0;
                }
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
                // If writing failed, revert the toggle back
                // so the UI stays consistent with the settings file.
                self.config.borderless_windowed = previous;
                eprintln!("[ui] {}", tf("could not save config.json: {}", &[&format!("{error:#}")]));
                self.notify_card(ctx, t("Could not save settings"), format!("{error}"));
            }
        }
    }

    /// Resets the crosshair and overlay options to defaults.
    fn reset_all(&mut self, ctx: &egui::Context) {
        let visible = self.overlay_on;
        self.crosshair = Crosshair::default();
        self.crosshair.visible = visible;
        self.art_backup = None;
        self.art_last_cell = None;
        self.art_source = None;
        self.active_preset = None;
        self.editing_preset = None;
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
        self.art_source = None;
        self.after_crosshair_change(before);
        self.notify(ctx, t("Crosshair reset to defaults"));
    }

    /// Reaction to any crosshair change in Designer: immediately updates
    /// the overlay and clears the active preset mark if the crosshair was modified.
    fn after_crosshair_change(&mut self, before: Crosshair) {
        // Remember the drawing in any state, including cleared: otherwise after
        // "Clear" → switch shape → switch back would restore the old drawing.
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
            // Autosave every editor change (including applied preset) so work
            // is never lost after a crash or unexpected exit.
            self.autosave_config();
        }
    }

    /// Switches the main shape in simple mode, preserving color and
    /// the drawing (stored in `art_backup`).
    fn apply_simple_kind(&mut self, kind: SimpleKind) {
        apply_simple_kind_to(&mut self.crosshair, kind, &mut self.art_backup);
        self.art_last_cell = None;
    }

    // -----------------------------------------------------------------------
    // Library
    // -----------------------------------------------------------------------

    /// Moves preview textures of deleted library cards into `retired_textures`
    /// instead of dropping them (dropping a live GPU texture can crash wgpu).
    fn purge_card_previews(&mut self) {
        let len = self.library.saved_crosshairs.len();
        let stale: Vec<usize> = self
            .card_previews
            .keys()
            .copied()
            .filter(|index| *index >= len)
            .collect();
        for index in stale {
            if let Some(Some(slot)) = self.card_previews.remove(&index) {
                self.retired_textures.push(slot.tex);
            }
        }
    }

    /// Writes the library to disk. Shows a toast on error.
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

    /// Loads a saved preset into Designer and applies it to the overlay immediately.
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
        self.editing_preset = Some(index);
        self.push_overlay_settings();
        self.autosave_config();
        self.view = ViewState::Designer;
        self.notify_card(
            ctx,
            tf("Edit «{}»", &[&item.name]),
            t("preset loaded into Designer and applied to the overlay"),
        );
    }

    /// Applies a saved preset to the overlay.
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
        self.editing_preset = None;
        self.push_overlay_settings();
        self.autosave_config();
        self.notify_card(
            ctx,
            tf("Using «{}»", &[&item.name]),
            t("crosshair applied to the overlay"),
        );
    }

    /// Exports the saved preset parameters and metadata to the clipboard (JSON).
    fn export_saved(&mut self, ctx: &egui::Context, index: usize) {
        let Some(item) = self.library.saved_crosshairs.get(index).cloned() else {
            return;
        };
        let created = if item.created.is_empty() {
            item.modified.clone()
        } else {
            item.created.clone()
        };
        let modified = if item.modified.is_empty() {
            created.clone()
        } else {
            item.modified.clone()
        };
        match encode_crosshair_payload(&item.name, &created, &modified, &item.crosshair) {
            Ok(text) => match copy_to_clipboard(&text) {
                Ok(()) => self.notify_card(
                    ctx,
                    tf("Export «{}»", &[&item.name]),
                    t("crosshair parameters, name and dates copied to clipboard as JSON"),
                ),
                Err(error) => {
                    eprintln!("[ui] clipboard: {error:#}");
                    self.copy_fallback = Some(text);
                }
            },
            Err(error) => self.notify(ctx, tf("Could not copy: {}", &[&error.to_string()])),
        }
    }

    /// Deletes a preset from the library.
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
        self.editing_preset = match self.editing_preset {
            Some(editing) if editing == index => None,
            Some(editing) if editing > index => Some(editing - 1),
            other => other,
        };
        if self.persist_library(ctx) {
            self.push_overlay_settings();
            self.autosave_config();
            self.purge_card_previews();
            self.notify(ctx, tf("{} deleted from My Library", &[&name]));
        }
    }

    /// Saves the current Designer crosshair to the library.
    fn save_current_to_library(&mut self, ctx: &egui::Context) {
        let name = self.save_name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let today = today_label();
        let mut crosshair = self.crosshair.sanitized();
        crosshair.visible = true;
        self.library.add(SavedCrosshair {
            name: name.clone(),
            created: today.clone(),
            modified: today,
            crosshair,
        });
        let new_index = self.library.saved_crosshairs.len() - 1;
        self.active_preset = Some(new_index);
        self.editing_preset = Some(new_index);
        self.close_save_dialog();
        self.view = ViewState::Library;
        if self.persist_library(ctx) {
            self.push_overlay_settings();
            self.autosave_config();
            self.notify_card(
                ctx,
                tf("Saved «{}»", &[&name]),
                t("preset added to My Library"),
            );
        }
    }

    /// Writes the current Designer crosshair back into the preset opened
    /// with "Edit" (the Save button shown while editing an existing preset).
    fn save_edited_preset(&mut self, ctx: &egui::Context) {
        let Some(index) = self.editing_preset else {
            return;
        };
        let Some(name) = self
            .library
            .saved_crosshairs
            .get(index)
            .map(|item| item.name.clone())
        else {
            self.editing_preset = None;
            return;
        };
        let before = self.library.saved_crosshairs[index].clone();
        let mut crosshair = self.crosshair.sanitized();
        crosshair.visible = true;
        self.library.saved_crosshairs[index].crosshair = crosshair;
        // Saving an edited preset updates its modification date; the creation
        // date and the name stay untouched.
        self.library.saved_crosshairs[index].modified = today_label();
        if self.persist_library(ctx) {
            self.active_preset = Some(index);
            self.push_overlay_settings();
            self.autosave_config();
            self.notify_card(
                ctx,
                tf("Saved «{}»", &[&name]),
                t("changes saved to the preset"),
            );
        } else {
            // Keep the library and the active marker consistent if the disk
            // write failed.
            self.library.saved_crosshairs[index] = before;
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
    // Copying and pasting crosshair parameters
    // -----------------------------------------------------------------------

    /// Copies the current crosshair parameters, its name and dates (JSON) to
    /// the clipboard. For a saved preset its stored metadata is used; for an
    /// unsaved crosshair the name is "Custom crosshair" and both dates are today.
    fn copy_current(&mut self, ctx: &egui::Context) {
        let today = today_label();
        let (name, created, modified) = self
            .editing_preset
            .or(self.active_preset)
            .and_then(|index| self.library.saved_crosshairs.get(index))
            .map(|item| {
                let created = if item.created.is_empty() {
                    today.clone()
                } else {
                    item.created.clone()
                };
                let modified = if item.modified.is_empty() {
                    created.clone()
                } else {
                    item.modified.clone()
                };
                (item.name.clone(), created, modified)
            })
            .unwrap_or_else(|| {
                (
                    t("Custom crosshair").to_owned(),
                    today.clone(),
                    today,
                )
            });
        match encode_crosshair_payload(&name, &created, &modified, &self.crosshair) {
            Ok(text) => match copy_to_clipboard(&text) {
                Ok(()) => self.notify_card(
                    ctx,
                    t("Crosshair parameters copied"),
                    t("crosshair settings, name and dates are in the clipboard — paste them into Import"),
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

    /// Parses pasted text and applies the settings to the crosshair and overlay.
    fn import_from_text(&mut self, ctx: &egui::Context) {
        let input = self.import_text.trim().to_owned();
        if input.is_empty() {
            self.import_error = Some(t("Insert crosshair parameters").to_owned());
            return;
        }

        match parse_import_text(&input) {
            Ok((meta, mut crosshair)) => {
                crosshair.visible = self.overlay_on;
                self.crosshair = crosshair;
                self.art_backup = self.crosshair.art;
                self.art_last_cell = None;

                // Import adds the crosshair to My Library as a new preset (with
                // a unique name) and keeps the transferred creation/modification
                // dates, so it is visible in the current tab right away.
                let mut stored = crosshair.sanitized();
                stored.visible = true;
                let saved_name = unique_preset_name(&self.library.saved_crosshairs, &meta.name);
                self.library.add(SavedCrosshair {
                    name: saved_name.clone(),
                    created: meta.created,
                    modified: meta.modified,
                    crosshair: stored,
                });
                let new_index = self.library.saved_crosshairs.len() - 1;
                if self.persist_library(ctx) {
                    self.active_preset = Some(new_index);
                    self.editing_preset = Some(new_index);
                    self.push_overlay_settings();
                    self.autosave_config();
                    self.close_import_dialog();
                    // Keep the current tab (import is started from My Library):
                    // the parameters are applied to the overlay and the new
                    // preset is shown in the library, not thrown into Designer.
                    self.notify_card(
                        ctx,
                        tf("Imported «{}»", &[&saved_name]),
                        t("added to My Library and applied to the overlay"),
                    );
                } else {
                    // Could not write crosshairs.json: do not keep a phantom entry.
                    self.library.remove(new_index);
                    self.active_preset = None;
                    self.editing_preset = None;
                    self.push_overlay_settings();
                    self.autosave_config();
                }
            }
            Err(error) => {
                self.import_error = Some(format!("{error:#}"));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Panels
// ---------------------------------------------------------------------------

impl SettingsApp {
    #[cfg(windows)]
    fn window_hwnd(&self) -> Option<windows::Win32::Foundation::HWND> {
        self.main_hwnd
            .map(|raw| windows::Win32::Foundation::HWND(raw as *mut core::ffi::c_void))
    }

    /// Starts dragging the window by the title bar. Native `StartDrag` on a
    /// frameless window on Windows does not move the window, so
    /// we move it ourselves via `SetWindowPos` following the mouse cursor.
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
            // Dragged the title bar of a maximized window — restore it
            // and keep moving so the cursor stays on the title bar.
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

    /// Invisible grab zones along the edges and corners of the frameless window:
    /// change the cursor and manually resize the window via `SetWindowPos`.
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

    /// Custom window title bar: logo and name on the left,
    /// drag by the background, double-click to maximize/restore,
    /// minimize, maximize/restore, and close buttons on the right.
    /// Drawn in the active theme colors, so it looks equally good
    /// in dark and light themes regardless of Windows DWM settings.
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

                // OverHUD mark, name, and version — centered in the bar.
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

                // Window control buttons.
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
                                // Two overlapping windows: the front one and the visible part of the back one.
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
                                // Regular window close: intercepted by
                                // update(), which hides the window to the tray while saving settings.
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

                // Soft glow at the top of the rail.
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
                });

                // Version badge pinned to the bottom of the rail. Drawn manually
                // inside the panel so it can never overflow or be clipped.
                let chip_text = format!("v{}", update::CURRENT_VERSION);
                let chip_galley = ui.painter().layout_no_wrap(
                    chip_text,
                    egui::FontId::proportional(8.5),
                    pal().muted,
                );
                let chip_height = 20.0_f32;
                let chip_width = (chip_galley.size().x + 18.0).min(rect.width().max(20.0));
                let chip_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.bottom() - 8.0 - chip_height * 0.5),
                    egui::vec2(chip_width, chip_height),
                );
                ui.painter().rect_filled(
                    chip_rect,
                    egui::Rounding::same(9.0),
                    with_alpha(pal().accent, if dark { 14 } else { 8 }),
                );
                ui.painter().galley(
                    egui::pos2(
                        chip_rect.center().x - chip_galley.size().x * 0.5,
                        chip_rect.center().y - chip_galley.size().y * 0.5,
                    ),
                    chip_galley,
                    pal().muted,
                );
                let line_w = 48.0_f32.min((rect.width() - 4.0).max(0.0));
                let line_y = chip_rect.top() - 8.0;
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.center().x - line_w * 0.5, line_y),
                        egui::pos2(rect.center().x + line_w * 0.5, line_y),
                    ],
                    egui::Stroke::new(1.0_f32, pal().border),
                );

                // Divider on the real right edge of the rail, full height.
                let screen = ctx.screen_rect();
                let divider_x = rail - 0.5;
                ui.painter().line_segment(
                    [
                        egui::pos2(divider_x, TITLE_BAR_HEIGHT),
                        egui::pos2(divider_x, screen.bottom()),
                    ],
                    egui::Stroke::new(
                        1.0_f32,
                        with_alpha(pal().border, if dark { 200 } else { 180 }),
                    ),
                );
            });

        if let Some(view) = next_view {
            if self.view != view {
                // Do not carry a pending smooth scroll over to another tab.
                self.scroll_pending = 0.0;
            }
            self.view = view;
        }
    }

    fn top_panel(&mut self, ctx: &egui::Context) {
        let mut toggle_clicked = false;
        let mut copy_clicked = false;
        let mut save_clicked = false;
        let mut save_library_clicked = false;
        let mut reset_clicked = false;
        let mut import_clicked = false;

        let narrow = narrow_layout(ctx);
        let designer = self.view == ViewState::Designer;
        let show_copy = designer;
        let show_reset = designer;
        let show_save = designer;
        // "Save" overwrites the preset opened with Edit and is shown for the
        // whole editing session (from the moment the editor opens); a new
        // crosshair has no Edit target, so it only offers "Save to Library"
        // (asks for a name) and never creates duplicates when editing.
        let show_save_edit = designer && self.editing_preset.is_some();
        let show_insert = self.view == ViewState::Library;
        let dark = theme::theme().is_dark();
        let overlay_label = mix_color(pal().text, pal().muted, 0.35);

        // Decide whether the brand, overlay switch and tab actions fit in one
        // row; on narrow windows the actions move to a second row instead of
        // being hidden or overlapping the brand.
        #[derive(Clone, Copy)]
        enum TopAction {
            Insert,
            Save,
            SaveLibrary,
            Reset,
            Copy,
        }

        // Labels are stored as English localization keys so widths are computed
        // from the widest of both languages and do not shift when switching.
        // Order is left to right on screen.
        let actions: Vec<(TopAction, &'static str)> = if designer {
            let mut actions = Vec::new();
            if show_save_edit {
                actions.push((TopAction::Save, "Save"));
            }
            if show_save {
                actions.push((TopAction::SaveLibrary, "Save to Library"));
            }
            if show_reset {
                actions.push((TopAction::Reset, "Reset"));
            }
            if show_copy {
                actions.push((TopAction::Copy, "Copy"));
            }
            actions
        } else if show_insert {
            vec![(TopAction::Insert, "Insert")]
        } else {
            Vec::new()
        };
        let action_pad = ctx.style().spacing.button_padding.x * 2.0 + 8.0;
        let action_widths: Vec<f32> = actions
            .iter()
            .map(|(_, label)| stable_upper_width(ctx, label, 9.0) + action_pad)
            .collect();
        let actions_width: f32 = action_widths.iter().sum::<f32>()
            + 6.0 * actions.len().saturating_sub(1) as f32;

        // The top bar lives to the right of the navigation rail and uses the
        // same horizontal padding as the page content, so the brand and the
        // action buttons line up with the headings and cards below.
        let pad_x = content_padding(ctx);
        let screen_w = ctx.screen_rect().width();
        let inner_w = (screen_w - rail_width(ctx) - 2.0 * pad_x).max(0.0);
        let brand_w = brand_width(ctx);
        let pill_w = 72.0; // toggle_pill
        let capsule_w = 156.0;
        // Three layouts, chosen by measuring everything up front so nothing
        // can ever overlap:
        //  * wide: brand left, actions right, labeled overlay pill centered;
        //  * compact: brand left, plain overlay pill and actions on the right;
        //  * two rows: brand + pill on the first row, actions on rows below.
        let side_room = inner_w * 0.5 - capsule_w * 0.5;
        let wide_ok = !narrow
            && brand_w + 12.0 <= side_room
            && (actions.is_empty() || actions_width + 12.0 <= side_room);
        let compact_ok = !wide_ok
            && brand_w
                + 10.0
                + pill_w
                + if actions.is_empty() {
                    0.0
                } else {
                    12.0 + actions_width
                }
                <= inner_w;
        let two_rows = !wide_ok && !compact_ok;
        // Group the actions into the minimum number of rows that fit the header.
        let mut action_row_groups: Vec<Vec<usize>> = if two_rows {
            vec![Vec::new()]
        } else {
            vec![(0..actions.len()).collect()]
        };
        if two_rows {
            let mut row_width = 0.0_f32;
            for (index, width) in action_widths.iter().enumerate() {
                let last_is_empty = action_row_groups
                    .last()
                    .map(|row| row.is_empty())
                    .unwrap_or(true);
                if !last_is_empty && row_width + 6.0 + *width > inner_w {
                    action_row_groups.push(vec![index]);
                    row_width = *width;
                } else {
                    if !last_is_empty {
                        row_width += 6.0;
                    }
                    if let Some(row) = action_row_groups.last_mut() {
                        row.push(index);
                    }
                    row_width += *width;
                }
            }
        }
        let action_rows = action_row_groups.len();
        let brand_h = if screen_w < 430.0 {
            36.0
        } else if screen_w < 620.0 {
            34.0
        } else {
            40.0
        };
        let bar_height = if two_rows {
            // 10 px top margin + brand row + 2 px gap + 32 px action rows
            // (+6 px between rows) + 10 px bottom margin.
            brand_h + 20.0 + 2.0 + 32.0 + 38.0 * (action_rows as f32 - 1.0) + 2.0
        } else {
            TOP_HEIGHT
        };

        egui::TopBottomPanel::top("top_bar")
            .exact_height(bar_height)
            .show_separator_line(false)
            .frame(
                egui::Frame::none()
                    .fill(pal().top_bg)
                    .inner_margin(egui::Margin::symmetric(pad_x, 10.0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();

                if two_rows {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            brand(ui, self.logo_tex.as_ref());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if toggle_pill(ui, self.overlay_on, t("Hide / show overlay"))
                                        .clicked()
                                    {
                                        toggle_clicked = true;
                                    }
                                },
                            );
                        });
                        ui.add_space(2.0);
                        for (row_index, row) in action_row_groups.iter().enumerate() {
                            if row.is_empty() {
                                continue;
                            }
                            if row_index > 0 {
                                ui.add_space(6.0);
                            }
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for &index in row {
                                    let (kind, label) = actions[index];
                                    if top_action(ui, t(label), action_widths[index]).clicked() {
                                        match kind {
                                            TopAction::Insert => import_clicked = true,
                                            TopAction::Save => save_clicked = true,
                                            TopAction::SaveLibrary => save_library_clicked = true,
                                            TopAction::Reset => reset_clicked = true,
                                            TopAction::Copy => copy_clicked = true,
                                        }
                                    }
                                }
                            });
                        }
                    });
                } else if compact_ok {
                    ui.horizontal_centered(|ui| {
                        brand(ui, self.logo_tex.as_ref());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // right_to_left places the first widget on the right,
                            // so iterate the left-to-right action list in reverse.
                            for index in (0..actions.len()).rev() {
                                let (kind, label) = actions[index];
                                if top_action(ui, t(label), action_widths[index]).clicked() {
                                    match kind {
                                        TopAction::Insert => import_clicked = true,
                                        TopAction::Save => save_clicked = true,
                                        TopAction::SaveLibrary => save_library_clicked = true,
                                        TopAction::Reset => reset_clicked = true,
                                        TopAction::Copy => copy_clicked = true,
                                    }
                                }
                                ui.add_space(6.0);
                            }
                            if toggle_pill(ui, self.overlay_on, t("Hide / show overlay")).clicked() {
                                toggle_clicked = true;
                            }
                        });
                    });
                } else {
                    ui.horizontal_centered(|ui| {
                        brand(ui, self.logo_tex.as_ref());
                        // On the right: actions for the current tab.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            for index in (0..actions.len()).rev() {
                                let (kind, label) = actions[index];
                                if top_action(ui, t(label), action_widths[index]).clicked() {
                                    match kind {
                                        TopAction::Insert => import_clicked = true,
                                        TopAction::Save => save_clicked = true,
                                        TopAction::SaveLibrary => save_library_clicked = true,
                                        TopAction::Reset => reset_clicked = true,
                                        TopAction::Copy => copy_clicked = true,
                                    }
                                }
                                if index > 0 {
                                    ui.add_space(6.0);
                                }
                            }
                        });
                    });

                    // Center: overlay toggle in a pill exactly at the center of the header.
                    let capsule = egui::Rect::from_center_size(rect.center(), egui::vec2(capsule_w, 38.0));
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
                                    let label_width =
                                        stable_upper_width(ui.ctx(), "Overlay", 9.0) + 2.0;
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(label_width, 18.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_min_width(label_width);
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
                                        },
                                    );
                                    if toggle_pill(ui, self.overlay_on, t("Hide / show overlay")).clicked() {
                                        toggle_clicked = true;
                                    }
                                });
                        },
                    );
                }

                // Bottom border on the real panel edge: from the rail edge to
                // the right screen edge, at the panel's bottom (not the inner margin).
                let screen = ctx.screen_rect();
                let line_y = TITLE_BAR_HEIGHT + bar_height - 0.5;
                ui.painter().line_segment(
                    [
                        egui::pos2(rail_width(ctx), line_y),
                        egui::pos2(screen.right(), line_y),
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
            self.save_edited_preset(ctx);
        }
        if save_library_clicked {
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
        let heading = t("My Library");
        let count = tf(
            "{} saved",
            &[&self.library.saved_crosshairs.len().to_string()],
        );
        let heading_width = measure_text(ui.ctx(), heading, 28.0) + 8.0;
        let badge_width = measure_text(ui.ctx(), &count, 11.5) + 24.0 + 8.0;
        let badge = |ui: &mut egui::Ui| {
            egui::Frame::none()
                .fill(pal().accent_dim)
                .rounding(egui::Rounding::same(11.0))
                .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(&count)
                            .small()
                            .strong()
                            .color(pal().accent),
                    );
                });
        };
        if heading_width + badge_width + 12.0 > ui.available_width() {
            // On narrow windows the counter goes below the heading instead of
            // overlapping it.
            ui.label(
                egui::RichText::new(heading)
                    .strong()
                    .size(28.0)
                    .color(pal().text),
            );
            ui.add_space(4.0);
            badge(ui);
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(heading)
                        .strong()
                        .size(28.0)
                        .color(pal().text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(ui);
                });
            });
        }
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
                    let slot = self.card_previews.entry(index).or_insert(None);
                    let actions = library_card(
                        ui,
                        width,
                        &items[index],
                        active,
                        slot,
                        self.config.borderless_windowed,
                    );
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

            // The controls card must get the normal item spacing, otherwise
            // every chip, button and checkbox inside it would touch its
            // neighbour. The left column is reserved here; the preview itself
            // is drawn afterwards so it can stick to the scrolling viewport.
            let viewport_clip = ui.clip_rect();
            let card_spacing_x = ui.spacing().item_spacing.x;
            let row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(preview_width + gap);
                ui.allocate_ui_with_layout(
                    egui::vec2(settings_width, preview_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = card_spacing_x;
                        ui.set_min_size(egui::vec2(settings_width, preview_height));
                        self.designer_controls(ui, settings_width);
                    },
                );
            });
            let row_rect = row.response.rect;
            // Sticky preview: at the top of the page it sits level with the
            // controls; when the page is scrolled down it follows the viewport
            // (goes down with the content) instead of disappearing above it.
            let sticky_top = (viewport_clip.top() + 2.0).max(row_rect.top());
            let sticky_top =
                sticky_top.min((row_rect.bottom() - preview_height).max(row_rect.top()));
            let preview_rect = egui::Rect::from_min_size(
                egui::pos2(row_rect.left(), sticky_top),
                egui::vec2(preview_width, preview_height),
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(preview_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(viewport_clip);
                    self.designer_preview(ui, preview_width, preview_height);
                },
            );
        }

        self.after_crosshair_change(before);
    }

    /// Card with a live crosshair preview. Drawn with the same tiny-skia as the
    /// overlay, so the preview matches the real crosshair 100 %.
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
        // Live preview animation: the shot pulse uses the same code
        // as in the overlay.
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

        // The overlay draws 1 unit = `unit_scale` physical pixels on the
        // primary monitor. The preview is rendered at exactly the same physical
        // scale and shown 1:1 in physical pixels, so the crosshair is the same
        // size in the preview and on screen. It never shrinks for large values:
        // anything beyond the preview canvas is simply clipped there.
        let unit_scale = preview_px_per_unit();
        let zoom = if preview.width() > 8.0 && preview.height() > 8.0 {
            let ppp = ui.ctx().pixels_per_point().clamp(1.0, 3.0);
            let px_w = (preview.width() * ppp).round().max(16.0) as u32;
            let px_h = (preview.height() * ppp).round().max(16.0) as u32;
            let px_per_unit = unit_scale;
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
            painter.rect_stroke(
                preview,
                preview_rounding,
                egui::Stroke::new(
                    1.0_f32,
                    with_alpha(pal().glow, if dark { 70 } else { 56 }),
                ),
            );
            unit_scale
        } else {
            unit_scale
        };

        painter.text(
            egui::pos2(card_rect.center().x, card_rect.bottom() - 19.0),
            egui::Align2::CENTER_CENTER,
            tf("Preview · ×{} · 1 unit = 1 px at 1080p", &[&format!("{zoom:.2}")]),
            egui::FontId::proportional(10.5),
            pal().muted,
        );

        // Clicking the preview starts the shot pulse — handy for testing
        // the animation even when the settings are scrolled below the preview.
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
    /// Designer parameters panel (the whole card).
    fn designer_controls(&mut self, ui: &mut egui::Ui, width: f32) {
        let _ = width;
        let response = styled_card(egui::Margin::symmetric(18.0, 16.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                let title = t("Crosshair");
                let chips = [
                    (DesignerMode::Advanced, "Extended"),
                    (DesignerMode::Simple, "Simple"),
                ];
                let chips_width: f32 = chips
                    .iter()
                    .map(|(_, key)| stable_text_width(ui.ctx(), key, 11.5) + 28.0 + 6.0)
                    .sum::<f32>()
                    + 12.0;
                let title_width = measure_text(ui.ctx(), title, 16.0) + 8.0;
                // Keep the mode switch visible even on narrow cards.
                if title_width + chips_width + 12.0 <= ui.available_width() {
                    // Fixed-height row: the title and the 30 px mode chips share
                    // one vertical centre line.
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 30.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                egui::RichText::new(title)
                                    .strong()
                                    .size(16.0)
                                    .color(pal().text),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    for (mode, key) in chips {
                                        let selected = self.designer_mode == mode;
                                        if chip_button_key(ui, key, selected).clicked()
                                            && !selected
                                        {
                                            self.designer_mode = mode;
                                        }
                                    }
                                },
                            );
                        },
                    );
                } else {
                    ui.label(
                        egui::RichText::new(title)
                            .strong()
                            .size(16.0)
                            .color(pal().text),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        // Same order as in the wide layout: Simple, then Extended.
                        for (mode, key) in chips.into_iter().rev() {
                            let selected = self.designer_mode == mode;
                            if chip_button_key(ui, key, selected).clicked() && !selected {
                                self.designer_mode = mode;
                            }
                        }
                    });
                }
                ui.add(
                    egui::Label::new(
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
                    )
                    .wrap(),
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

    /// Crosshair animation: a single Off/On toggle with gap and duration.
    /// For crosshairs that cannot animate (dot only, pixel art only, or no
    /// vector cross/ring at all) the whole section is hidden: there is
    /// nothing to configure, so no heading and no note are shown.
    fn controls_animation(&mut self, ui: &mut egui::Ui) {
        if !self.crosshair.supports_animation() {
            return;
        }
        let mut toggle_clicked = false;
        ui.add_space(16.0);
        // Fixed-height row: the heading, its bullet and the 30 px toggle all
        // share the same vertical centre line.
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 30.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // The bullet lives in the card padding so the heading text
                // starts on the same left line as every caption below it.
                let (marker, _) =
                    ui.allocate_exact_size(egui::vec2(0.0, 16.0), egui::Sense::hover());
                ui.painter().circle_filled(
                    egui::pos2(marker.left() - 10.0, marker.center().y),
                    2.6,
                    pal().accent,
                );
                ui.label(
                    egui::RichText::new(t("Animation").to_uppercase())
                        .size(9.5)
                        .strong()
                        .color(mix_color(pal().text, pal().muted, 0.30)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if toggle_pill(ui, self.crosshair.animation.on_shot, t("Animation"))
                        .clicked()
                    {
                        toggle_clicked = true;
                    }
                });
            },
        );
        ui.add_space(5.0);
        if toggle_clicked {
            self.crosshair.animation.on_shot = !self.crosshair.animation.on_shot;
            self.anim = AnimRuntime::new();
            self.anim_last_time = None;
        }
        if self.crosshair.animation.on_shot {
            let anim = &mut self.crosshair.animation;
            let precision = self.designer_mode.precision();
            unit_slider(ui, t("Gap"), &mut anim.shot_gap, 0.0..=40.0, precision);
            slider_row(
                ui,
                t("Duration"),
                &mut anim.shot_ms,
                40.0..=600.0,
                precision,
                t(" ms"),
            );
        }
        self.crosshair.animation = self.crosshair.animation.sanitized();
        ui.add(
            egui::Label::new(
                egui::RichText::new(t(
                    "Animation is stored with the crosshair and works on the overlay. Click the preview to test it.",
                ))
                .small()
                .color(pal().muted_dim),
            )
            .wrap(),
        );
    }

    /// Simple mode: one main shape and its main sizes.
    fn controls_simple(&mut self, ui: &mut egui::Ui) {
        let precision = DesignerMode::Simple.precision();
        section_title(ui, t("Shape"));
        let current = simple_kind_of(&self.crosshair);
        let mut picked: Option<SimpleKind> = None;
        ui.horizontal_wrapped(|ui| {
            for kind in SimpleKind::ALL {
                if chip_button_key(ui, kind.key(), current == kind).clicked() && current != kind {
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
                    // For the T-cross "Ray length" is the length of the bar
                    // arms; the stem hangs down to the same reach (gap + arm),
                    // so the T stays balanced while the slider moves.
                    let mut length = if cross.shape == CrossShape::T {
                        (cross.len_left + cross.len_right) / 2.0
                    } else {
                        (cross.len_top + cross.len_bottom + cross.len_left + cross.len_right)
                            / 4.0
                    };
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

    /// Extended mode: independent layers, arms, drawing, position.
    fn controls_advanced(&mut self, ui: &mut egui::Ui) {
        let precision = DesignerMode::Advanced.precision();
        let base = primary_rgba(&self.crosshair);
        section_title(ui, t("Layers"));
        subsection_title(ui, t("Vector layers"));

        // --- Cross ---------------------------------------------------------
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
            // Caption above the chips, like every other control in the card.
            field_caption(ui, t("Shape"));
            let mut shape = cross.shape;
            ui.horizontal_wrapped(|ui| {
                if chip_button_key(ui, "Cross", shape == CrossShape::Cross).clicked() {
                    shape = CrossShape::Cross;
                }
                if chip_button_key(ui, "T-Cross", shape == CrossShape::T).clicked() {
                    shape = CrossShape::T;
                }
            });
            cross.shape = shape;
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
            layer_color_row(ui, "Cross color", &mut cross.color);
        }
        ui.add_space(12.0);

        // --- Dot -----------------------------------------------------------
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
            layer_color_row(ui, "Dot color", &mut dot.color);
        }
        ui.add_space(12.0);

        // --- Ring ----------------------------------------------------------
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
            layer_color_row(ui, "Ring color", &mut ring.color);
        }
        ui.add_space(12.0);

        // --- Raster layer: drawing -----------------------------------------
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
            layer_color_row(ui, "Art color", &mut art.color);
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

        // --- Position ------------------------------------------------------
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

    /// Parameters shared by both modes: color, opacity, brightness,
    /// outline, center dot (in simple mode), and save buttons.
    fn controls_appearance(&mut self, ui: &mut egui::Ui) {
        let precision = self.designer_mode.precision();
        section_title(ui, t("Color & look"));

        let current = primary_color(&self.crosshair);
        let mut picked = current;
        ui.horizontal_wrapped(|ui| {
            // Slightly tighter than the default rhythm so the palette and the
            // custom color button stay on one line on narrow windows.
            ui.spacing_mut().item_spacing = egui::vec2(7.0, 6.0);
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

        let mut bloom = if self.crosshair.bloom.is_finite() {
            self.crosshair.bloom.clamp(0.0, 100.0)
        } else {
            0.0
        };
        if slider_row(ui, t("Bloom"), &mut bloom, 0.0..=100.0, precision, "%") {
            self.crosshair.bloom = bloom;
        }
        ui.add_space(3.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(t("Bloom adds a soft glow around the crosshair; 0 % turns it off."))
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
            layer_color_row(ui, "Outline color", &mut self.crosshair.outline_color);
            unit_slider(
                ui,
                t("Outline thickness"),
                &mut self.crosshair.outline_thickness,
                0.0..=5.0,
                precision,
            );
        }

        // Center dot — a separate layer in simple mode.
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
        let hint = if self.editing_preset.is_some() {
            t("Changes are applied to the overlay immediately; press Save to update the preset or Save to Library to create a new one.")
        } else {
            t("Changes are applied to the overlay immediately; press Save to Library to keep the preset.")
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(hint)
                    .small()
                    .color(pal().muted_dim),
            )
            .wrap(),
        );
    }

    /// 32×32 pixel-art editor: brush/eraser, symmetry, mirror, clear.
    fn art_editor(&mut self, ui: &mut egui::Ui, max_width: f32) {
        let Some(mut art) = self.crosshair.art else {
            return;
        };
        let original = art;

        ui.add_space(6.0);
        let mut import_clicked = false;
        let mut auto_scale_clicked = false;
        let mut remove_bg_changed = false;
        ui.horizontal_wrapped(|ui| {
            let import_w = stable_text_width(ui.ctx(), "Import image", 12.5) + 30.0;
            if ghost_button(ui, t("Import image"), import_w).clicked() {
                import_clicked = true;
            }
            let scale_w = stable_text_width(ui.ctx(), "Auto-scale", 12.5) + 30.0;
            if ghost_button(ui, t("Auto-scale"), scale_w).clicked() {
                auto_scale_clicked = true;
            }
            if ui
                .checkbox(
                    &mut self.art_remove_bg,
                    egui::RichText::new(t("Remove background")).color(pal().text),
                )
                .changed()
            {
                remove_bg_changed = true;
            }
        });
        if import_clicked {
            match pick_image_file(self.window_hwnd()) {
                Ok(Some(path)) => match load_art_source(&path) {
                    Ok(source) => {
                        let result = convert_image_to_art(
                            &source.rgba,
                            source.width,
                            source.height,
                            self.art_remove_bg,
                        );
                        match result {
                            Ok(mut converted) => {
                                converted.pixel_size = art_auto_scale(&converted);
                                art = converted;
                                self.art_source = Some(source);
                                self.art_tool = ArtTool::Brush;
                                self.notify(ui.ctx(), t("Image imported"));
                            }
                            Err(error) => {
                                self.notify(
                                    ui.ctx(),
                                    tf(
                                        "Could not import the image: {}",
                                        &[&format!("{error:#}")],
                                    ),
                                );
                            }
                        }
                    }
                    Err(error) => {
                        self.notify(
                            ui.ctx(),
                            tf(
                                "Could not import the image: {}",
                                &[&format!("{error:#}")],
                            ),
                        );
                    }
                },
                Ok(None) => {}
                Err(error) => {
                    self.notify(
                        ui.ctx(),
                        tf(
                            "Could not import the image: {}",
                            &[&format!("{error:#}")],
                        ),
                    );
                }
            }
        }
        if auto_scale_clicked {
            art.pixel_size = art_auto_scale(&art);
        }
        if remove_bg_changed {
            if let Some(source) = &self.art_source {
                if let Ok(mut converted) = convert_image_to_art(
                    &source.rgba,
                    source.width,
                    source.height,
                    self.art_remove_bg,
                ) {
                    converted.pixel_size = art.pixel_size;
                    art = converted;
                }
            }
        }
        ui.add(
            egui::Label::new(
                egui::RichText::new(t(
                    "Import a picture and it becomes a 32×32 pixel-art crosshair. Remove background makes a plain background transparent; Auto-scale fits it to a comfortable size.",
                ))
                .small()
                .color(pal().muted_dim),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if chip_button_key(ui, "Brush", self.art_tool == ArtTool::Brush).clicked() {
                self.art_tool = ArtTool::Brush;
            }
            if chip_button_key(ui, "Eraser", self.art_tool == ArtTool::Eraser).clicked() {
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
                        // +0.5 removes seams between adjacent cells.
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
            // A quick click could happen between frames — handle it
            // via the click event so single dots are not lost.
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
        let mut position_clicked = false;
        let mut reset_clicked = false;
        let mut theme_clicked: Option<Theme> = None;
        let mut language_clicked: Option<Language> = None;
        let mut renderer_clicked: Option<RenderBackend> = None;
        let mut restart_clicked = false;
        let mut capture_clicked: Option<HotkeyField> = None;
        let mut hotkeys_changed = false;
        let mut check_updates = false;
        let mut download_update: Option<update::UpdateInfo> = None;
        let mut open_release: Option<String> = None;

        settings_card(ui, t("Game mode"), |ui| {
            let borderless_tip = if self.config.borderless_windowed {
                t("Borderless Windowed mode enabled")
            } else {
                t("Borderless Windowed mode disabled")
            };
            // The switch and its title share one line and are centred on each
            // other; the explanation sits below on the content left line.
            ui.horizontal(|ui| {
                if switch_pill(ui, self.config.borderless_windowed, borderless_tip).clicked() {
                    borderless_clicked = true;
                }
                ui.add_space(5.0);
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
            });
            ui.add_space(5.0);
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
        });
        if borderless_clicked {
            let enabled = !self.config.borderless_windowed;
            self.set_borderless_windowed(ui.ctx(), enabled);
        }

        settings_card(ui, t("Scaling & resolution"), |ui| {
            match overlay::primary_screen_info() {
                Some(info) => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf(
                                "Main monitor: {} × {}",
                                &[&info.width.to_string(), &info.height.to_string()],
                            ))
                            .strong()
                            .color(pal().text),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf(
                                "1 unit = {} px on this screen · 1 px at 1080p",
                                &[&format!("{:.2}", info.unit_scale)],
                            ))
                            .small()
                            .color(pal().muted),
                        )
                        .wrap(),
                    );
                }
                None => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t("Could not read monitor information"))
                                .small()
                                .color(pal().danger),
                        )
                        .wrap(),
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

        // --- Crosshair position --------------------------------------------
        settings_card(ui, t("Crosshair position"), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "Place the crosshair anywhere on the screen. Position mode shrinks this window into a small bar at the top: move the mouse to move the crosshair, or type exact X and Y coordinates in screen pixels, then press Save. Reset returns the crosshair to the screen centre.",
                    ))
                    .small()
                    .color(pal().muted),
                )
                .wrap(),
            );
            if self.config.borderless_windowed {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(t(
                            "Borderless Windowed mode keeps the crosshair in the centre. Saving a position turns Borderless Windowed mode off.",
                        ))
                        .small()
                        .color(pal().muted_dim),
                    )
                    .wrap(),
                );
            }
            ui.add_space(8.0);
            let position_w = stable_text_width(ui.ctx(), "Change position", 12.5) + 36.0;
            if ghost_button(ui, t("Change position"), position_w).clicked() {
                position_clicked = true;
            }
        });

        // --- Appearance: theme and language --------------------------------
        settings_card(ui, t("Theme and language"), |ui| {
            field_caption(ui, t("Theme"));
            ui.horizontal_wrapped(|ui| {
                for option in Theme::ALL {
                    let key = if option.is_dark() { "Dark" } else { "Light" };
                    if chip_button_key(ui, key, self.config.theme == option).clicked()
                        && self.config.theme != option
                    {
                        theme_clicked = Some(option);
                    }
                }
            });
            ui.add_space(12.0);
            field_caption(ui, t("Language"));
            ui.horizontal_wrapped(|ui| {
                for option in Language::ALL {
                    let width = stable_text_width(ui.ctx(), option.native_name(), 11.5) + 28.0;
                    if chip_button_sized(ui, option.native_name(), self.config.language == option, width)
                        .clicked()
                        && self.config.language != option
                    {
                        language_clicked = Some(option);
                    }
                }
            });
        });

        // --- Renderer ------------------------------------------------------
        settings_card(ui, t("Renderer"), |ui| {
            field_caption(ui, t("Graphics backend"));
            ui.horizontal_wrapped(|ui| {
                for option in RenderBackend::ALL {
                    let width = stable_text_width(ui.ctx(), option.label(), 11.5) + 28.0;
                    if chip_button_sized(
                        ui,
                        option.label(),
                        self.config.renderer == option,
                        width,
                    )
                    .clicked()
                        && self.config.renderer != option
                    {
                        renderer_clicked = Some(option);
                    }
                }
            });
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(t(
                        "The renderer is used by the settings window. DX12 works on most Windows 10/11 systems; Vulkan can help on some drivers; OpenGL is the most compatible fallback. Restart OverHUD to apply. If the selected renderer is unavailable, OverHUD automatically falls back to OpenGL.",
                    ))
                    .small()
                    .color(pal().muted),
                )
                .wrap(),
            );
            if self.config.renderer != self.running_renderer {
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if accent_button_sized(ui, t("Restart"), 132.0, 12.0).clicked() {
                        restart_clicked = true;
                    }
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t(
                                "Restart OverHUD to apply the selected renderer.",
                            ))
                            .small()
                            .color(pal().muted),
                        )
                        .wrap(),
                    );
                });
            }
        });
        if let Some(option) = renderer_clicked {
            self.config.renderer = option;
            self.persist_config_notify(ui.ctx());
            self.notify(ui.ctx(), t("Renderer changed. Restart OverHUD to apply."));
        }
        if restart_clicked {
            self.restart_now(ui.ctx());
        }

        // --- Hotkeys -------------------------------------------------------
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
                    "Hide / show overlay",
                    self.config.hotkeys.toggle_visible.clone(),
                    "Hide / show overlay hotkey",
                ),
                (
                    HotkeyField::Cycle,
                    "Next preset",
                    self.config.hotkeys.cycle_preset.clone(),
                    "Next preset hotkey",
                ),
            ];
            let body_size = ui
                .style()
                .text_styles
                .get(&egui::TextStyle::Body)
                .map(|font| font.size)
                .unwrap_or(13.5);
            // Widths come from the widest of both languages, so the columns
            // do not move when the interface language changes. All hotkey
            // labels share one left-aligned column, and all key buttons start
            // at the same x.
            let label_column = rows
                .iter()
                .map(|(_, label_key, _, _)| stable_text_width(ui.ctx(), label_key, body_size))
                .fold(0.0_f32, f32::max)
                .ceil();
            for (field, label_key, key, tooltip_key) in rows {
                let capturing = self.hotkey_capture == Some(field);
                let label = t(label_key);
                let tooltip = t(tooltip_key);
                let text = if capturing {
                    t("Press a key…")
                } else {
                    key.as_str()
                };
                let chip_width = stable_text_width(ui.ctx(), "Press a key…", 11.5)
                    .max(measure_text(ui.ctx(), text, 11.5))
                    + 36.0;
                let same_row = label_column + 12.0 + chip_width <= ui.available_width();
                let mut chip_clicked = false;
                if same_row {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.allocate_ui_with_layout(
                            egui::vec2(label_column, 30.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_width(label_column);
                                ui.add(
                                    egui::Label::new(egui::RichText::new(label).color(pal().text))
                                        .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            },
                        );
                        chip_clicked = chip_button_sized(ui, text, capturing, chip_width)
                            .on_hover_text(tooltip)
                            .clicked();
                    });
                } else {
                    // Narrow cards: label above its button instead of clipping it.
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(label).color(pal().text)).wrap(),
                        );
                        ui.add_space(2.0);
                        chip_clicked = chip_button_sized(ui, text, capturing, chip_width)
                            .on_hover_text(tooltip)
                            .clicked();
                    });
                }
                if chip_clicked {
                    capture_clicked = Some(field);
                }
                ui.add_space(6.0);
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
                        t("The overlay is drawn through GDI (CPU) and does not depend on the graphics card; the settings window uses the selected renderer (DX12, Vulkan or OpenGL) with an automatic fallback to OpenGL."),
                    )
                    .small()
                    .color(pal().muted),
                )
                .wrap(),
            );
        });

        // --- Updates -------------------------------------------------------
        settings_card(ui, t("Updates"), |ui| {
            ui.label(
                egui::RichText::new(tf("Current version: v{}", &[&update::CURRENT_VERSION]))
                    .strong()
                    .color(pal().text),
            );
            ui.add_space(2.0);
            match &self.update_state {
                UpdateState::Idle => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t("Auto-update check is disabled."))
                                .small()
                                .color(pal().muted),
                        )
                        .wrap(),
                    );
                }
                UpdateState::Checking => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(t("Checking for updates…"))
                                .small()
                                .color(pal().muted),
                        )
                        .wrap(),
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
                    let message = if info.has_download() {
                        tf(
                            "Update available: v{} — download and install it right here.",
                            &[&info.version],
                        )
                    } else {
                        tf(
                            "Update available: v{} — open the release page.",
                            &[&info.version],
                        )
                    };
                    ui.add(
                        egui::Label::new(egui::RichText::new(message).small().color(pal().accent))
                            .wrap(),
                    );
                }
                UpdateState::Downloading {
                    info,
                    received,
                    total,
                } => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf(
                                "Downloading update v{}…",
                                &[&info.version],
                            ))
                            .small()
                            .color(pal().accent),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    let fraction = total
                        .filter(|total| *total > 0)
                        .map(|total| (*received as f32 / total as f32).clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                    let bar_width = ui.available_width().clamp(120.0, 360.0);
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .desired_width(bar_width)
                            .show_percentage(),
                    );
                    ui.add_space(2.0);
                    let detail = match total.filter(|total| *total > 0) {
                        Some(total) => tf(
                            "{} of {} MB",
                            &[
                                &format!("{:.1}", *received as f64 / (1024.0 * 1024.0)),
                                &format!("{:.1}", total as f64 / (1024.0 * 1024.0)),
                            ],
                        ),
                        None => tf(
                            "{} MB received",
                            &[&format!("{:.1}", *received as f64 / (1024.0 * 1024.0))],
                        ),
                    };
                    ui.add(
                        egui::Label::new(egui::RichText::new(detail).small().color(pal().muted))
                            .wrap(),
                    );
                }
                UpdateState::Installing { version } => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf(
                                "Installing update v{}… OverHUD will restart automatically.",
                                &[version],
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
                UpdateState::DownloadFailed(error) => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tf("Update download failed: {}", &[error]))
                                .small()
                                .color(pal().danger),
                        )
                        .wrap(),
                    );
                }
            }
            ui.add_space(8.0);

            let busy = matches!(
                self.update_state,
                UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Installing { .. }
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                let label = if matches!(self.update_state, UpdateState::Checking) {
                    t("Checking for updates…")
                } else {
                    t("Check for updates")
                };
                if accent_button(ui, label, 170.0).clicked() && !busy {
                    check_updates = true;
                }
                match &self.update_state {
                    UpdateState::Available(info) => {
                        if info.has_download() {
                            if accent_button(
                                ui,
                                &tf("Download v{}", &[&info.version]),
                                160.0,
                            )
                            .on_hover_text(t(
                                "Downloads the setup installer and installs the update automatically",
                            ))
                            .clicked()
                                && !busy
                            {
                                download_update = Some(info.clone());
                            }
                        }
                        if ghost_button(ui, t("Open release page"), 170.0).clicked() {
                            open_release = Some(info.url.clone());
                        }
                    }
                    UpdateState::DownloadFailed(_) | UpdateState::Failed(_) => {
                        if let Some(info) = self.last_update_info.as_ref() {
                            if info.has_download()
                                && accent_button(
                                    ui,
                                    &tf("Download v{}", &[&info.version]),
                                    160.0,
                                )
                                .clicked()
                                && !busy
                            {
                                download_update = Some(info.clone());
                            }
                        }
                    }
                    _ => {}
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
        if position_clicked {
            self.enter_position_mode(ui.ctx());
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
        if let Some(info) = download_update {
            self.start_update_download(ui.ctx(), info);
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

    /// Modal window for entering a preset name.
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

    /// Modal window in case the clipboard is unavailable when copying.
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

                // TextEdit is for selection and Ctrl+C only: edits are not saved.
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

    /// Modal window for pasting crosshair parameters.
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
                            t("Paste the parameters copied with the Export button (JSON). Old presets and Share links (?d=…) are supported too. The imported crosshair is added to My Library and applied to the overlay."),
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

                // Ctrl+Enter imports, Esc closes the window.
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

        // Later launch: the window is created hidden and must stay in the tray.
        // eframe's post_rendering forces the window visible on the first frame,
        // so we immediately ask the viewport to hide (the command runs
        // after the first frame) and reinforce it with native ShowWindow.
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

        // Commands from the tray menu: show window, open hotkeys, exit.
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
            if request.restart {
                self.restart_now(ctx);
            }
            if request.exit {
                self.exiting = true;
                // If WM_CLOSE has not yet arrived from the tray (for example, the tray window
                // has not learned the HWND yet), close the window ourselves — then eframe
                // exits and on_exit saves the settings.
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

        // The window close button hides the window to the tray. Exit is only via "Exit"
        // in the tray menu; then self.exiting is already set and closing is not cancelled.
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

        // Appearance (including custom title bar colors) follows the theme.
        let current_theme = theme::theme();
        if self.titlebar_theme != Some(current_theme) {
            self.titlebar_theme = Some(current_theme);
            configure_style(ctx);
        }

        // Position mode: the window is a compact always-on-top bar at the top
        // of the screen and the overlay crosshair follows the mouse cursor.
        if self.position_mode.is_some() {
            if ctx.input(|input| input.viewport().close_requested()) && !self.exiting {
                // Alt+F4 / close during position mode cancels it; the normal
                // close handling below then hides the window to the tray.
                self.leave_position_mode(ctx, false);
            } else {
                if let Some(hwnd) = self.window_hwnd() {
                    self.apply_position_bar_window(ctx, hwnd);
                    // Let the overlay know where the bar is, so the crosshair
                    // is pinned as soon as the cursor reaches the bar.
                    if let Some(rect) = win32_window_rect(hwnd) {
                        overlay::lock(&self.shared).position_bar = rect;
                    }
                }
                self.position_mode_ui(ctx);
                self.draw_toast(ctx);
                return;
            }
        }

        // Mouse wheel: the active tab scrolls from anywhere in the window
        // (rail, top bar, over the cards). The raw wheel delta is taken here
        // and egui's own scroll queue is cleared, so the ScrollArea does not
        // scroll a second time. The pending amount is applied smoothly below.
        // This does not depend on hover state or on egui's scroll smoothing,
        // which could stall after focus changes (Alt+Tab and back).
        let modal_open = self.save_dialog_open
            || self.copy_fallback.is_some()
            || self.import_dialog_open;
        let (wheel_y, frame_dt) = ctx.input(|input| (input.raw_scroll_delta.y, input.stable_dt));
        ctx.input_mut(|input| {
            input.raw_scroll_delta = egui::Vec2::ZERO;
            input.smooth_scroll_delta = egui::Vec2::ZERO;
        });
        if modal_open {
            self.scroll_pending = 0.0;
        } else if wheel_y != 0.0 {
            self.scroll_pending = (self.scroll_pending + wheel_y).clamp(-4000.0, 4000.0);
            ctx.request_repaint();
        }

        // Take the update check result and changes from the overlay
        // (hotkeys: preset cycling, nudging).
        self.poll_update(ctx);
        self.poll_update_download(ctx);
        self.poll_overlay_changes(ctx);
        self.handle_hotkey_capture(ctx);

        // Refresh state every 250 ms to pick up the F8 toggle.
        ctx.request_repaint_after(Duration::from_millis(250));

        // The title bar is drawn first to occupy the top edge of the window.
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
                // Draw the background across the whole work area, including inner margins.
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
                // Soft colored blob in the upper-right corner for depth.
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

                // Each tab has its own scroll memory so Designer does not
                // open scrolled because of the position in My Library.
                let scroll_id = match self.view {
                    ViewState::Library => "scroll_library",
                    ViewState::Designer => "scroll_designer",
                    ViewState::Settings => "scroll_settings",
                };
                // ScrollArea hashes the salt as egui::Id, so pass an Id, not a
                // string — otherwise the id will not match the one under which ScrollArea
                // stores its state.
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

                // Apply the pending wheel scroll smoothly to the active tab.
                if self.scroll_pending != 0.0 && !modal_open {
                    let max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
                    if let Some(mut state) = egui::scroll_area::State::load(ctx, scroll_area_id) {
                        // Exponential approach (≈45 ms half-life), at least 15 %
                        // per frame; small remainders are applied at once.
                        let dt = frame_dt.clamp(0.001, 0.1);
                        let factor = (1.0 - 0.5_f32.powf(dt / 0.045)).clamp(0.15, 1.0);
                        let mut step = self.scroll_pending * factor;
                        if self.scroll_pending.abs() < 1.0
                            || (step - self.scroll_pending).abs() < 0.5
                        {
                            step = self.scroll_pending;
                        }
                        let before = state.offset.y;
                        let target = (before - step).clamp(0.0, max_offset);
                        state.offset.y = target;
                        if (target - before).abs() > f32::EPSILON {
                            state.store(ctx, scroll_area_id);
                        }
                        self.scroll_pending -= before - target;
                        // Drop what cannot be applied: the end of the tab is reached.
                        if (target <= 0.0 && self.scroll_pending < 0.0)
                            || (target >= max_offset && self.scroll_pending > 0.0)
                        {
                            self.scroll_pending = 0.0;
                        }
                        if self.scroll_pending.abs() > 0.25 {
                            ctx.request_repaint();
                        } else {
                            self.scroll_pending = 0.0;
                        }
                    } else {
                        self.scroll_pending = 0.0;
                    }
                }
            });

        // Dimming and a modal "shield" under open dialogs: the Middle layer
        // intercepts the mouse, so clicks and wheel events do not leak to
        // background elements (tabs, theme, cards), while dialog windows sit
        // above — in Order::Foreground.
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

        self.purge_card_previews();
        // Tray menu labels (language, presets, active crosshair name) are always
        // in sync with the interface.
        self.publish_tray();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Err(error) = self.persist_config() {
            eprintln!("[ui] {}", tf("could not save config.json on exit: {}", &[&format!("{error:#}")]));
        }
    }
}

// ---------------------------------------------------------------------------
// Widgets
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
        // Soft shadow and glow around the active item.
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

    // Icon in a soft tile for inactive items.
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
    let font = egui::FontId::proportional(8.4);
    let mut job = egui::text::LayoutJob::simple(
        tooltip.to_uppercase(),
        font,
        color,
        (rect.width() - 4.0).max(24.0),
    );
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    // With `halign = Center` the galley is laid out around its origin, so it is
    // enough to move the origin to the horizontal center of the button.
    let label_pos = egui::pos2(
        rect.center().x,
        rect.bottom() - 5.0 - galley.size().y,
    );
    painter.galley(label_pos, galley, color);

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Toggle switch: contrasting fill in the "on" position,
/// muted — in the "off" position.
fn switch_pill(ui: &mut egui::Ui, on: bool, tooltip: &str) -> egui::Response {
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
        .on_hover_text(tooltip)
}

fn toggle_pill(ui: &mut egui::Ui, on: bool, tooltip: &str) -> egui::Response {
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
        .on_hover_text(tooltip)
}

/// OverHUD logo in the header: raster "OH" mark with a Santa hat and
/// the app name. On very narrow windows only the mark remains.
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
    // One row inside the top bar's own horizontal layout: the logo, the name
    // and the tagline are all centred on the same line as the overlay pill and
    // the action buttons (no nested vertical/horizontal blocks, which would
    // shift the text block below the centre line and make the bar taller).
    let spacing_x = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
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
    ui.add(
        egui::Label::new(
            egui::RichText::new("OVERHUD")
                .strong()
                .size(if compact { 13.5 } else { 15.5 })
                .color(pal().text),
        )
        .wrap_mode(egui::TextWrapMode::Extend),
    );
    if width >= 480.0 {
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new("CROSSHAIR STUDIO")
                    .size(if compact { 7.8 } else { 8.3 })
                    .color(pal().muted),
            )
            .wrap_mode(egui::TextWrapMode::Extend),
        );
    }
    ui.spacing_mut().item_spacing.x = spacing_x;
}

// --- Buttons --------------------------------------------------------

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

/// Button with soft rounding and live hover/press feedback.
/// State colors are set via local style, so `.fill()` does not
/// block hover effects.
fn soft_button(
    ui: &mut egui::Ui,
    text: egui::RichText,
    min_size: egui::Vec2,
    palette: ButtonPalette,
) -> egui::Response {
    // The style is changed on the current `Ui` instead of inside `ui.scope(...)`:
    // a scoped child never takes part in the parent's wrapping layout, so
    // buttons inside `horizontal_wrapped` would overflow narrow cards instead
    // of moving to the next row. The previous widget visuals are restored
    // right after the button is added.
    let previous = ui.style().visuals.widgets.clone();
    {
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
    }
    let response = ui.add(
        egui::Button::new(text)
            .min_size(min_size)
            .wrap_mode(egui::TextWrapMode::Extend),
    );
    ui.style_mut().visuals.widgets = previous;
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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

fn top_action(ui: &mut egui::Ui, text: &str, width: f32) -> egui::Response {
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
        egui::vec2(width, 32.0),
        palette,
    )
}

/// Small toggle button (chip) for selecting shape/mode/tool.
fn chip_button_sized(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    width: f32,
) -> egui::Response {
    if selected {
        soft_button(
            ui,
            egui::RichText::new(label)
                .size(11.5)
                .strong()
                .color(pal().on_accent),
            egui::vec2(width, 30.0),
            accent_palette(),
        )
    } else {
        soft_button(
            ui,
            egui::RichText::new(label).size(11.5).color(pal().text),
            egui::vec2(width, 30.0),
            ghost_palette(),
        )
    }
}

/// Chip whose label is a localization key: the width is the same in English
/// and Russian so neighbouring controls do not move when the language changes.
fn chip_button_key(ui: &mut egui::Ui, key: &'static str, selected: bool) -> egui::Response {
    let width = stable_text_width(ui.ctx(), key, 11.5) + 28.0;
    chip_button_sized(ui, t(key), selected, width)
}

/// Primary contrasting button (accent fill).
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

/// Secondary button with neutral fill and a thin border.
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

/// Secondary delete button: red text on a soft red background.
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

/// Draws a uppercase heading whose bullet is placed in the card's left padding,
/// so the heading text starts exactly on the content left line (the same line
/// as captions, chips, sliders and hints under it).
fn section_heading(ui: &mut egui::Ui, title: &str, size: f32, dot_radius: f32, dot_color: egui::Color32, text_color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (marker, _) =
            ui.allocate_exact_size(egui::vec2(0.0, size + 6.0), egui::Sense::hover());
        ui.painter().circle_filled(
            egui::pos2(marker.left() - 10.0, marker.center().y),
            dot_radius,
            dot_color,
        );
        ui.label(
            egui::RichText::new(title.to_uppercase())
                .size(size)
                .strong()
                .color(text_color),
        );
    });
}

/// Section heading inside the Designer card.
fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(16.0);
    section_heading(
        ui,
        title,
        9.5,
        2.6,
        pal().accent,
        mix_color(pal().text, pal().muted, 0.30),
    );
    ui.add_space(6.0);
}

/// Subheading inside a section (for example, "Vector layers").
fn subsection_title(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    section_heading(ui, title, 9.0, 2.0, pal().muted_dim, pal().muted);
    ui.add_space(5.0);
}

/// Width of the value column to the right of a slider track: the text of the
/// widest value in the range plus the button padding and a small gap. The
/// column has the same width for every row, and the value box is right-aligned
/// inside it, so all value boxes end on the same right line and the slider
/// handle can never touch a box.
fn slider_value_column(
    ui: &egui::Ui,
    range: &std::ops::RangeInclusive<f32>,
    precision: SliderPrecision,
    suffix: &str,
) -> f32 {
    let button_size = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Button)
        .map(|font| font.size)
        .unwrap_or(13.5);
    let decimals = precision.decimals.min(8);
    let mut candidates = vec![*range.start(), *range.end(), 0.0, 100.0];
    if decimals > 0 {
        // Values between -1 and 1 have a leading "0." and can be wider than
        // the rounded range endpoints (for example "0.9999" in Extended).
        candidates.push(0.9);
        candidates.push(-0.9);
    }
    let text_width = candidates
        .iter()
        .filter(|value| value.is_finite())
        .map(|value| {
            let text = format!(
                "{}{}",
                format_slider_number(*value as f64, decimals),
                suffix
            );
            measure_text(ui.ctx(), &text, button_size)
        })
        .fold(0.0_f32, f32::max);
    let value_box = (text_width + 2.0 * ui.spacing().button_padding.x)
        .max(ui.spacing().interact_size.x);
    value_box + 8.0
}

/// Track + right-aligned value box. The track takes all the remaining width,
/// the value box sits in a fixed-width column flush with the content right
/// line. The box is a normal DragValue: drag it or click it to type a value.
fn slider_with_value(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    precision: SliderPrecision,
    suffix: &str,
) -> bool {
    let column = slider_value_column(ui, &range, precision, suffix);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let track = (ui.available_width() - column).max(56.0);
        ui.allocate_ui_with_layout(
            egui::vec2(track, 30.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().slider_width = track;
                changed |= ui
                    .add(
                        egui::Slider::new(value, range.clone())
                            .show_value(false)
                            .step_by(precision.step)
                            .max_decimals(precision.decimals),
                    )
                    .changed();
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(column, 30.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                changed |= ui
                    .add(
                        egui::DragValue::new(value)
                            .range(range.clone())
                            .speed(precision.step)
                            .max_decimals(precision.decimals)
                            .suffix(suffix)
                            .custom_formatter(move |value, _decimals| {
                                format_slider_number(value, precision.decimals)
                            }),
                    )
                    .changed();
            },
        );
    });
    changed
}

/// "Caption + slider" row with unified formatting.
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
    ui.add_space(5.0);
    slider_with_value(ui, value, range, precision, suffix)
}

/// Formats a number to `max_decimals` decimal places, trimming extra
/// trailing zeros: `11.5`, not `11.50`; `8`, not `8.0`. Precision is kept
/// only where actually needed (for example, `11.4963` in Extended).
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

/// Size slider in arbitrary units (not pixels).
fn unit_slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    precision: SliderPrecision,
) -> bool {
    slider_row(ui, label, value, range, precision, t(" u"))
}

/// Cross arm row: visibility checkbox + length. Labels are aligned to
/// a fixed column, so all arm sliders start on the same axis.
fn ray_row(
    ui: &mut egui::Ui,
    label: &str,
    enabled: &mut bool,
    length: &mut f32,
    precision: SliderPrecision,
) {
    ui.add_space(6.0);
    let label_column = 92.0_f32;
    let range = 0.0..=300.0;
    let suffix = t(" u");
    let column = slider_value_column(ui, &range, precision, suffix);
    let stacked = ui.available_width() < label_column + 10.0 + column + 90.0;
    if stacked {
        // Narrow cards: put the checkbox above the slider so it gets full width.
        ui.checkbox(enabled, egui::RichText::new(label).color(pal().text));
        ui.add_space(2.0);
        ui.add_enabled_ui(*enabled, |ui| {
            let _ = slider_with_value(ui, length, range, precision, suffix);
        });
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.allocate_ui_with_layout(
            egui::vec2(label_column, 30.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(label_column);
                ui.checkbox(enabled, egui::RichText::new(label).color(pal().text));
            },
        );
        ui.add_enabled_ui(*enabled, |ui| {
            let _ = slider_with_value(ui, length, range, precision, suffix);
        });
    });
}

/// "Label + layer color picker" row (color is stored as RGBA). The caption
/// starts on the content left line and the picker follows it directly.
fn layer_color_row(ui: &mut egui::Ui, label_key: &'static str, color: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.label(egui::RichText::new(t(label_key)).small().color(pal().muted));
        let mut picked = rgb_of(*color);
        if ui.color_edit_button_srgba(&mut picked).changed() {
            *color = [picked.r(), picked.g(), picked.b(), 255];
        }
    });
}

/// 32×32 grid cell under point `pos` (screen coordinates).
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

/// Draws a Bresenham line between cells so a quick mouse gesture does not
/// leave gaps.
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
// Library card
// ---------------------------------------------------------------------------

/// Action button on a library card.
struct LibraryAction {
    use_preset: bool,
    edit: bool,
    export: bool,
    delete: bool,
}

/// Short summary of the crosshair layers for the card.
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

/// Saved crosshair card: preview, name, date, and buttons.
fn library_card(
    ui: &mut egui::Ui,
    width: f32,
    item: &SavedCrosshair,
    active: bool,
    slot: &mut Option<PreviewSlot>,
    borderless: bool,
) -> LibraryAction {
    let mut action = LibraryAction {
        use_preset: false,
        edit: false,
        export: false,
        delete: false,
    };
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
            // Cards sit in a zero-spacing grid row; restore the normal spacing
            // inside the card so its own rows are padded consistently.
            ui.spacing_mut().item_spacing.x = ui.ctx().style().spacing.item_spacing.x;
            ui.vertical(|ui| {
                // Crosshair preview with the same renderer as the overlay.
                let preview_height = clamp_value(ui.available_width() * 0.42, 100.0, 136.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), preview_height),
                    egui::Sense::hover(),
                );

                let ppp = ui.ctx().pixels_per_point().clamp(1.0, 3.0);
                let px_w = (rect.width() * ppp).round().max(16.0) as u32;
                let px_h = (rect.height() * ppp).round().max(16.0) as u32;
                let preview = preview_variant(&item.crosshair, borderless);
                // Same physical scale as the Designer preview and the overlay:
                // the crosshair in My Library is identical to the editor one.
                let px_per_unit = preview_px_per_unit();
                let sig = preview_signature(&preview, "card", px_w, px_h, px_per_unit);
                if slot.as_ref().map(|s| s.sig != sig).unwrap_or(true) {
                    if let Some(image) = render_preview_image(&preview, px_w, px_h, px_per_unit) {
                        match slot {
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
                                *slot = Some(PreviewSlot { sig, tex });
                            }
                        }
                    }
                }

                let painter = ui.painter();
                let preview_rounding = egui::Rounding::same(11.0);
                painter.rect_filled(rect, preview_rounding, pal().preview_canvas);
                paint_preview_guides(painter, rect);
                if let Some(existing) = slot.as_ref() {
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
                let created = if item.created.is_empty() {
                    item.modified.as_str()
                } else {
                    item.created.as_str()
                };
                let modified = if item.modified.is_empty() {
                    created
                } else {
                    item.modified.as_str()
                };
                let date_line = if created.is_empty() {
                    t("Saved crosshair").to_owned()
                } else {
                    tf("Created {} · Modified {}", &[&created, &modified])
                };
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(date_line)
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
                let button_size = 11.0;
                let button_labels = ["Use", "Edit", "Export", "Delete"];
                let needed_width: f32 = button_labels
                    .iter()
                    .map(|key| stable_text_width(ui.ctx(), key, button_size) + 28.0)
                    .sum::<f32>()
                    + button_gap * 3.0;
                let inner_width = ui.available_width();
                let two_by_two = needed_width > inner_width;
                let columns = if two_by_two { 2.0 } else { 4.0 };
                let button_width =
                    ((inner_width - button_gap * (columns - 1.0)) / columns).max(40.0);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.spacing_mut().button_padding = egui::vec2(4.0, 7.0);
                    if two_by_two {
                        ui.horizontal(|ui| {
                            if accent_button_sized(ui, t("Use"), button_width, button_size).clicked()
                            {
                                action.use_preset = true;
                            }
                            ui.add_space(button_gap);
                            if ghost_button_sized(ui, t("Edit"), button_width, button_size).clicked()
                            {
                                action.edit = true;
                            }
                        });
                        ui.add_space(button_gap);
                        ui.horizontal(|ui| {
                            if ghost_button_sized(ui, t("Export"), button_width, button_size)
                                .clicked()
                            {
                                action.export = true;
                            }
                            ui.add_space(button_gap);
                            if delete_button_sized(ui, t("Delete"), button_width, button_size)
                                .clicked()
                            {
                                action.delete = true;
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            if accent_button_sized(ui, t("Use"), button_width, button_size).clicked()
                            {
                                action.use_preset = true;
                            }
                            ui.add_space(button_gap);
                            if ghost_button_sized(ui, t("Edit"), button_width, button_size).clicked()
                            {
                                action.edit = true;
                            }
                            ui.add_space(button_gap);
                            if ghost_button_sized(ui, t("Export"), button_width, button_size)
                                .clicked()
                            {
                                action.export = true;
                            }
                            ui.add_space(button_gap);
                            if delete_button_sized(ui, t("Delete"), button_width, button_size)
                                .clicked()
                            {
                                action.delete = true;
                            }
                        });
                    }
                });
            });
        })
        .response;
    paint_card_highlight(ui.painter(), response.rect, 16.0);

    action
}

// ---------------------------------------------------------------------------
// Small UI elements
// ---------------------------------------------------------------------------

/// Card with a green outline: bold title and an optional
/// gray description in small type.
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
// Drawing
// ---------------------------------------------------------------------------

/// Santa hat: red cap with white trim and a pom-pom.
///
/// `base_center` — middle of the trim, `width` — hat width, `tilt` — tilt
/// in radians (positive tilts the cap to the right). Drawn
/// procedurally, without images, and scales to any logo size.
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

    // Cap.
    painter.add(egui::Shape::convex_polygon(
        vec![brim_left, brim_right, tip],
        red,
        egui::Stroke::new((width * 0.045).max(1.0), red_dark),
    ));
    // Fabric fold for depth.
    painter.add(egui::Shape::convex_polygon(
        vec![p(-0.28, -0.20), p(0.04, -0.22), p(0.30, -0.62)],
        red_dark,
        egui::Stroke::NONE,
    ));

    // White trim with rounded ends.
    let brim_w = (width * 0.27).max(2.0);
    painter.line_segment([brim_left, brim_right], egui::Stroke::new(brim_w, white));
    painter.circle_filled(brim_left, brim_w * 0.5, white);
    painter.circle_filled(brim_right, brim_w * 0.5, white);
    for index in 0..5 {
        let t = 0.1 + index as f32 * 0.2;
        let dot = brim_left + (brim_right - brim_left) * t + rot(egui::vec2(0.0, width * 0.045));
        painter.circle_filled(dot, (brim_w * 0.22).max(1.0), white_dim);
    }

    // Pom-pom at the tip.
    let pom = tip + rot(egui::vec2(0.02, 0.03)) * width;
    let pom_r = (width * 0.21).max(2.0);
    painter.circle_filled(pom, pom_r, white);
    painter.circle_filled(
        pom + egui::vec2(-pom_r * 0.28, -pom_r * 0.28),
        pom_r * 0.32,
        white_dim,
    );
}

/// Small logo for the rail and narrow header: OverHUD mark with a Santa hat.
///
/// If the raster asset `assets/logo.rgba` is loaded, it is drawn (this is
/// the provided logo); otherwise the vector fallback mark is used.
fn draw_logo(
    painter: &egui::Painter,
    rect: egui::Rect,
    color: egui::Color32,
    texture: Option<&egui::TextureHandle>,
) {
    if let Some(texture) = texture {
        let [tw, th] = texture.size();
        if tw > 0 && th > 0 {
            // The logo is drawn for a dark background: place a dark
            // rounded tile behind it so the white hat trim stays visible in
            // the light theme too.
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

/// Guides inside the preview area: circles and lines through the screen center.
/// Drawn underneath the transparent crosshair image.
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
// Theme and window
// ---------------------------------------------------------------------------

/// Cursor position in physical screen pixels.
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

/// Outer window rectangle (left, top, right, bottom) in physical pixels.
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

/// Moves/resizes the window without activation or changing Z-order.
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

/// Places the window at `rect` (left, top, right, bottom in physical pixels),
/// shows it and puts it on top of other windows (or back to normal Z-order).
/// Used by the compact position bar.
fn win32_position_bar_rect(hwnd: windows::Win32::Foundation::HWND, rect: (i32, i32, i32, i32), topmost: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    };
    let (left, top, right, bottom) = rect;
    let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            after,
            left,
            top,
            (right - left).max(1),
            (bottom - top).max(1),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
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

/// Places the settings window exactly at the center of the primary monitor work area
/// (without overlapping the taskbar) at any resolution.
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
        // Difference between outer and inner size: frame + title bar.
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

        // The client area must not extend beyond the work area.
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
    // Interface text (titles, captions, hints, values) is not selectable and
    // cannot be copied by accident: only real input fields (dialogs, numeric
    // editors) accept selection and the clipboard shortcuts.
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = egui::vec2(9.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.slider_width = 200.0;
    style.spacing.window_margin = egui::Margin::same(18.0);
    style.spacing.menu_margin = egui::Margin::same(8.0);

    // Thin floating scrollbar that is always slightly visible and
    // becomes prominent on hover — like in modern editors.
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
        apply_simple_kind_to, art_auto_scale, base64_url_decode, base64_url_encode,
        convert_image_to_art, crosshair_from_value, decode_share_payload, encode_crosshair_payload,
        extract_share_code, opacity_from_percent, opacity_percent, parse_import_text,
        preview_px_per_unit, render_preview_image, simple_kind_of, unique_preset_name,
        LibraryState, SavedCrosshair, SimpleKind, ART_SIZE,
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
        let decoded = base64_url_decode(&code).expect("code must decode");
        assert_eq!(String::from_utf8(decoded).expect("UTF-8"), SAMPLE_JSON);
    }

    #[test]
    fn base64_url_decode_tolerates_padding_and_whitespace() {
        let decoded = base64_url_decode("Zm9v\nYmFy==").expect("code must decode");
        assert_eq!(decoded, b"foobar");
    }

    #[test]
    fn base64_url_decode_rejects_garbage() {
        assert!(base64_url_decode("not*base64").is_err());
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
        let payload = decode_share_payload(SAMPLE_CODE).expect("payload must be readable");
        assert_eq!(payload.kind, "cross");
        assert_eq!(payload.name, "Custom Crosshair");
        assert_eq!(payload.color, vec![0, 255, 127, 255]);
        assert!((payload.thickness - 2.0).abs() < f32::EPSILON);
        assert!((payload.gap - 6.0).abs() < f32::EPSILON);
        assert!((payload.length - 42.0).abs() < f32::EPSILON);
        // New fields are absent in old code — serde substitutes defaults.
        assert!((payload.brightness - 100.0).abs() < f32::EPSILON);
        assert!(payload.outline);
        assert_eq!(payload.outline_color, vec![0, 0, 0, 255]);
        assert!((payload.outline_thickness - 0.5).abs() < f32::EPSILON);
        assert!(!payload.dot);
    }

    #[test]
    fn copy_payload_roundtrip_keeps_name_and_dates() {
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

        let text = encode_crosshair_payload("Neon Cross", "01.12.2026", "28.12.2026", &original)
            .expect("serialization");
        let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(value["format"], "crosshair-overlay");
        assert_eq!(value["version"], 1);
        assert_eq!(value["name"], "Neon Cross");
        assert_eq!(value["created"], "01.12.2026");
        assert_eq!(value["modified"], "28.12.2026");
        assert!(!text.contains("http"));

        let (meta, parsed) = parse_import_text(&text).expect("parse");
        assert_eq!(meta.name, "Neon Cross");
        assert_eq!(meta.created, "01.12.2026");
        assert_eq!(meta.modified, "28.12.2026");
        assert_eq!(parsed, original.sanitized());
    }

    #[test]
    fn import_metadata_restores_dates_and_falls_back_when_missing() {
        let today = super::today_label();
        let raw = serde_json::to_string(&Crosshair::default()).expect("JSON");
        let (meta, _) = parse_import_text(&raw).expect("bare Crosshair is readable");
        assert_eq!(meta.name, t("Imported crosshair"));
        assert_eq!(meta.created, today);
        assert_eq!(meta.modified, today);

        // Only the creation date is present: the modification date mirrors it.
        let only_created = serde_json::json!({
            "name": "Old name",
            "created": "05.12.2026",
            "crosshair": Crosshair::default().sanitized(),
        })
        .to_string();
        let (meta, _) = parse_import_text(&only_created).expect("wrapper with created");
        assert_eq!(meta.name, "Old name");
        assert_eq!(meta.created, "05.12.2026");
        assert_eq!(meta.modified, "05.12.2026");

        // Only the modification date is present: the creation date mirrors it.
        let only_modified = serde_json::json!({
            "name": "New name",
            "modified": "28.12.2026",
            "crosshair": Crosshair::default().sanitized(),
        })
        .to_string();
        let (meta, _) = parse_import_text(&only_modified).expect("wrapper with modified");
        assert_eq!(meta.created, "28.12.2026");
        assert_eq!(meta.modified, "28.12.2026");
    }

    #[test]
    fn import_accepts_raw_crosshair_and_legacy_share_link() {
        let raw = serde_json::to_string(&Crosshair::default()).expect("JSON");
        let (_, parsed) = parse_import_text(&raw).expect("bare Crosshair is readable");
        assert_eq!(parsed, Crosshair::default().sanitized());

        let link = format!("https://example.com/?d={SAMPLE_CODE}");
        let (meta, legacy) = parse_import_text(&link).expect("old link is readable");
        assert_eq!(meta.name, "Custom Crosshair");
        assert_eq!(meta.created, "11.12.2026");
        assert_eq!(meta.modified, "11.12.2026");
        let cross = legacy.cross.expect(t("cross"));
        assert!((cross.gap - 6.0).abs() < f32::EPSILON);
        assert!((cross.len_top - 42.0).abs() < f32::EPSILON);
        let (meta, _) = crosshair_from_value(serde_json::from_str(SAMPLE_JSON).expect("value"))
            .expect("old flat preset");
        assert_eq!(meta.name, "Custom Crosshair");
        assert_eq!(meta.created, "11.12.2026");
        assert_eq!(meta.modified, "11.12.2026");

        assert!(parse_import_text("just text").is_err());
        assert!(parse_import_text("").is_err());
    }

    #[test]
    fn imported_presets_get_unique_names() {
        let preset = |name: &str| SavedCrosshair {
            name: name.to_owned(),
            created: String::new(),
            modified: String::new(),
            crosshair: Crosshair::default(),
        };
        let existing = vec![preset("Imported crosshair"), preset("Imported crosshair (2)")];
        assert_eq!(unique_preset_name(&[], "Neon"), "Neon");
        assert_eq!(
            unique_preset_name(&existing, "Imported crosshair"),
            "Imported crosshair (3)"
        );
        assert_eq!(
            unique_preset_name(&existing, "imported CROSSHAIR"),
            "imported CROSSHAIR (3)"
        );
        assert_eq!(unique_preset_name(&existing, "Other"), "Other");
    }

    #[test]
    fn library_json_roundtrip_keeps_full_presets() {
        let mut library = LibraryState::seeded();
        library.add(SavedCrosshair {
            name: "Neon Cross".to_owned(),
            created: "24.12.2026".to_owned(),
            modified: "28.12.2026".to_owned(),
            crosshair: Crosshair::default().sanitized(),
        });
        let mut second = Crosshair::default();
        second.brightness = 150.0;
        library.add(SavedCrosshair {
            name: "Second".to_owned(),
            created: "01.12.2026".to_owned(),
            modified: "02.12.2026".to_owned(),
            crosshair: second.sanitized(),
        });
        let json = library.to_json().expect("library serialization");
        let restored = LibraryState::from_json(&json).expect("library parse");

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
            assert_eq!(loaded.modified, original.modified);
            assert_eq!(loaded.crosshair, original.crosshair);
        }
    }

    #[test]
    fn library_json_keeps_and_migrates_modified_date() {
        let preset = SavedCrosshair {
            name: "Old".to_owned(),
            created: "05.12.2026".to_owned(),
            modified: "28.12.2026".to_owned(),
            crosshair: Crosshair::default().sanitized(),
        };
        let value = preset.to_json_value();
        assert_eq!(value["created"], "05.12.2026");
        assert_eq!(value["modified"], "28.12.2026");
        let restored = SavedCrosshair::from_json_value(value.clone()).expect("new format");
        assert_eq!(restored.modified, "28.12.2026");

        // A preset saved before the modification date existed gets its
        // creation date as the modification date.
        let mut without = value;
        without.as_object_mut().expect("object").remove("modified");
        let migrated = SavedCrosshair::from_json_value(without).expect("migrated preset");
        assert_eq!(migrated.created, "05.12.2026");
        assert_eq!(migrated.modified, "05.12.2026");
    }

    #[test]
    fn library_json_reads_old_flat_format_and_tolerates_empty_list() {
        let old = r#"[
            {"name":"Neon Fang","created":"05.12.2026","kind":"cross","thickness":2.0,"gap":6.0,"length":42.0,"color":[0,255,127,255],"opacity":255},
            {"name":"  ","kind":"dot","thickness":4.0,"gap":0.0,"length":0.0,"color":[230,232,235,255],"opacity":255,"brightness":200.0,"outline":true,"outline_color":[0,0,0,255],"outline_thickness":0.5,"dot":false,"dot_size":2.0}
        ]"#;
        let library = LibraryState::from_json(old).expect("old format is readable");
        assert_eq!(library.saved_crosshairs.len(), 2);
        assert_eq!(library.saved_crosshairs[0].name, "Neon Fang");
        assert_eq!(library.saved_crosshairs[0].created, "05.12.2026");
        assert_eq!(library.saved_crosshairs[0].modified, "05.12.2026");
        let cross = library.saved_crosshairs[0]
            .crosshair
            .cross
            .expect(t("cross"));
        assert!((cross.gap - 6.0).abs() < f32::EPSILON);
        assert!((cross.len_left - 42.0).abs() < f32::EPSILON);
        assert_eq!(library.saved_crosshairs[1].name, t("Untitled"));
        assert!(library.saved_crosshairs[1].crosshair.dot.is_some());

        let empty = LibraryState::from_json("[]").expect("empty array is readable");
        assert!(empty.saved_crosshairs.is_empty());
    }

    #[test]
    fn library_json_rejects_unknown_kind_and_wrong_color() {
        let bad_kind = r#"[{"name":"X","kind":"star","thickness":2.0,"gap":0.0,"length":10.0,"color":[0,255,0,255],"opacity":255}]"#;
        let error = LibraryState::from_json(bad_kind).expect_err("unknown type — error");
        assert!(format!("{error:#}").contains("unknown type"), "{error:#}");

        let bad_color = r#"[{"name":"X","kind":"dot","color":[0,255,0],"opacity":255}]"#;
        let error = LibraryState::from_json(bad_color).expect_err("incomplete color — error");
        assert!(format!("{error:#}").contains("four RGBA channels"), "{error:#}");
    }

    #[test]
    fn legacy_presets_fill_missing_or_broken_sizes_with_defaults() {
        let missing = r#"[{"name":"Old","kind":"cross","color":[0,255,127,255],"opacity":255}]"#;
        let library = LibraryState::from_json(missing).expect("readable without sizes");
        let cross = library.saved_crosshairs[0].crosshair.cross.expect(t("cross"));
        assert!((cross.thickness - 2.0).abs() < f32::EPSILON);
        assert!((cross.gap - 3.0).abs() < f32::EPSILON);
        assert!((cross.len_top - 5.0).abs() < f32::EPSILON);

        let broken = r#"[{"name":"Broken","kind":"cross","thickness":0.0,"gap":-5.0,"length":0.0,"color":[0,255,127,255],"opacity":255}]"#;
        let library = LibraryState::from_json(broken).expect("zero sizes are fixed");
        let cross = library.saved_crosshairs[0].crosshair.cross.expect(t("cross"));
        assert!((cross.thickness - 2.0).abs() < f32::EPSILON);
        assert!((cross.gap - 3.0).abs() < f32::EPSILON);
        assert!((cross.len_top - 5.0).abs() < f32::EPSILON);
    }

    #[test]
    fn card_and_designer_previews_render_the_same_crosshair_size() {
        let mut c = Crosshair::default();
        c.outline = false;
        c.bloom = 60.0;
        if let Some(cross) = &mut c.cross {
            cross.thickness = 2.0;
            cross.gap = 4.0;
            cross.len_top = 12.0;
            cross.len_bottom = 12.0;
            cross.len_left = 12.0;
            cross.len_right = 12.0;
        }
        let scale = preview_px_per_unit();
        // Library card preview canvas and Designer preview canvas (different
        // aspect ratios, same physical scale and center).
        let card = render_preview_image(&c, 313, 136, scale).expect("card preview");
        let designer = render_preview_image(&c, 308, 386, scale).expect("designer preview");
        let opaque_bbox = |image: &egui::ColorImage| -> (usize, usize) {
            let (w, h) = (image.size[0], image.size[1]);
            let mut min_x = usize::MAX;
            let mut max_x = 0usize;
            let mut min_y = usize::MAX;
            let mut max_y = 0usize;
            for y in 0..h {
                for x in 0..w {
                    if image.pixels[y * w + x].a() >= 180 {
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
            (max_x - min_x + 1, max_y - min_y + 1)
        };
        let card_box = opaque_bbox(&card);
        let designer_box = opaque_bbox(&designer);
        assert!(card_box.0 > 10 && card_box.1 > 10, "card preview drawn: {card_box:?}");
        // Canvas dimensions differ by a fraction of a pixel at the center, so
        // the opaque bounding box may differ by one antialiasing pixel.
        assert!(
            (card_box.0 as i32 - designer_box.0 as i32).abs() <= 1
                && (card_box.1 as i32 - designer_box.1 as i32).abs() <= 1,
            "card {card_box:?} and Designer {designer_box:?} previews must show the same crosshair at the same size"
        );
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
        assert!((half - 50.2).abs() < 0.2, "got {half}");
    }

    // The egui type is used in tests indirectly through the module; this suppresses
    // the unused import warning in some configurations.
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
        // Horizontal line without symmetry: 5 cells in a row.
        paint_art_line(&mut art, 2, 3, 6, 3, true, false);
        for x in 2..=6 {
            assert!(art.get(x, 3), "cell {x},3 must be filled");
        }
        assert!(!art.get(1, 3));
        assert!(!art.get(7, 3));

        // The eraser removes the same line.
        paint_art_line(&mut art, 2, 3, 6, 3, false, false);
        assert!(art.is_empty());

        // Symmetry mirrors the cell on both axes.
        set_art_cell(&mut art, 4, 5, true, true);
        assert!(art.get(4, 5));
        assert!(art.get(27, 5));
        assert!(art.get(4, 26));
        assert!(art.get(27, 26));
    }

    #[test]
    fn slider_numbers_trim_trailing_zeros_but_keep_precision() {
        use super::format_slider_number;

        // Extended: up to 4 decimals, without forced trailing zeros.
        assert_eq!(format_slider_number(2.0, 4), "2");
        assert_eq!(format_slider_number(11.5, 4), "11.5");
        assert_eq!(format_slider_number(11.5034, 4), "11.5034");
        assert_eq!(format_slider_number(0.0001, 4), "0.0001");
        assert_eq!(format_slider_number(-0.00001, 4), "0");
        assert_eq!(format_slider_number(8.0, 4), "8");
        // Simple: step 0.5, but integer values do not get an extra ".0".
        assert_eq!(format_slider_number(161.0, 1), "161");
        assert_eq!(format_slider_number(8.5, 1), "8.5");
        assert_eq!(format_slider_number(3.0, 1), "3");
        // Negative and special values.
        assert_eq!(format_slider_number(-2.5, 4), "-2.5");
        assert_eq!(format_slider_number(f64::NAN, 4), "NaN");
    }

    fn art_cell_count(art: &PixelArt) -> usize {
        let mut count = 0;
        for y in 0..ART_SIZE {
            for x in 0..ART_SIZE {
                if art.get(x, y) {
                    count += 1;
                }
            }
        }
        count
    }

    #[test]
    fn image_import_converts_picture_and_removes_plain_background() {
        let (width, height) = (16usize, 16usize);
        let mut rgba = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let index = (y * width + x) * 4;
                // A plus-shaped mark on a plain white background: its bounding
                // box includes the white corners.
                let horizontal = (4..12).contains(&x) && (7..9).contains(&y);
                let vertical = (7..9).contains(&x) && (4..12).contains(&y);
                let color = if horizontal || vertical {
                    [10, 20, 30, 255]
                } else {
                    [255, 255, 255, 255]
                };
                rgba[index..index + 4].copy_from_slice(&color);
            }
        }

        let plain = convert_image_to_art(&rgba, width, height, false).expect("plain conversion");
        let removed = convert_image_to_art(&rgba, width, height, true).expect("with bg removal");
        let plain_cells = art_cell_count(&plain);
        let removed_cells = art_cell_count(&removed);
        assert!(removed_cells > 0, "artwork must not be empty");
        assert!(
            removed_cells < plain_cells,
            "background removal must drop the white background: {removed_cells} vs {plain_cells}"
        );
        assert!(!removed.get(0, 0), "white corners must become transparent");
        assert!(removed.get(16, 16), "the mark center must stay filled");
        assert_eq!(removed.color, [10, 20, 30, 255], "foreground color is kept");
        let scale = art_auto_scale(&removed);
        assert!((0.5..=8.0).contains(&scale), "auto scale {scale}");
    }

    #[test]
    fn image_import_uses_transparency_and_rejects_empty_pictures() {
        let (width, height) = (8usize, 8usize);
        let mut empty = vec![0u8; width * height * 4];
        assert!(convert_image_to_art(&empty, width, height, false).is_err());

        for y in 3..5 {
            for x in 3..5 {
                let index = (y * width + x) * 4;
                empty[index..index + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let art = convert_image_to_art(&empty, width, height, false).expect("transparent png");
        assert_eq!(art.color, [255, 0, 0, 255]);
        assert!(art_cell_count(&art) > 0);
    }

    #[test]
    fn image_import_keeps_aspect_ratio_and_auto_scale_fits_extent() {
        let (width, height) = (16usize, 16usize);
        let mut rgba = vec![0u8; width * height * 4];
        for x in 4..12 {
            for y in 7..9 {
                let index = (y * width + x) * 4;
                rgba[index..index + 4].copy_from_slice(&[0, 255, 0, 255]);
            }
        }
        let art = convert_image_to_art(&rgba, width, height, false).expect("wide bar");
        let mut min_x = ART_SIZE;
        let mut max_x = 0;
        let mut min_y = ART_SIZE;
        let mut max_y = 0;
        for y in 0..ART_SIZE {
            for x in 0..ART_SIZE {
                if art.get(x, y) {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        let span_x = max_x - min_x + 1;
        let span_y = max_y - min_y + 1;
        assert!(span_x > span_y * 2, "bar must stay wide: {span_x}x{span_y}");
        let scale = art_auto_scale(&art);
        assert!(
            (scale - (32.0 / span_x.max(span_y) as f32).clamp(0.5, 8.0)).abs() < 0.02,
            "scale {scale} for span {span_x}x{span_y}"
        );

        let mut single = PixelArt::default();
        single.set(16, 16, true);
        assert_eq!(art_auto_scale(&single), 8.0);
    }
}

