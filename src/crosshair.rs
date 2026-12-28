//! Composite crosshair model and rendering via tiny-skia.
//!
//! A crosshair is a set of independent layers (dot, cross / T-cross,
//! ring, and hand-drawn pixel art) plus shared parameters:
//! visibility, offset, rotation, opacity, brightness, outline, and animation
//! parameters.
//!
//! # Animation
//!
//! Animation does not store frames: it is defined by [`AnimCfg`] parameters inside
//! the crosshair, and [`AnimRuntime`] computes [`AnimPose`] from elapsed time
//! (extra gap, scale). The pose is applied to a copy of the crosshair
//! via [`Crosshair::posed`], so both the overlay and the editor preview
//! draw the animated crosshair with the same renderer.
//!
//! # Units of measurement
//!
//! All sizes are stored in **arbitrary units** (u), not pixels.
//! One unit equals one pixel on a 1080 px tall screen, and at other
//! resolutions it scales proportionally to screen height
//! ([`Crosshair::unit_scale_for_height`]). Therefore the crosshair looks the same
//! on 1280×720, 1366×768, 1920×1080, 2560×1440, 3840×2160, and custom
//! resolutions.
//!
//! # Quality
//!
//! Rendering uses supersampling: a small region around the crosshair is
//! drawn into an enlarged buffer (up to 3×3 samples per pixel) and then
//! averaged into the target pixmap. This yields smooth arms and an exact center
//! even at fractional scales (for example, 1366×768 → 0.711 u/px).

use serde::{Deserialize, Serialize};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Screen height at which 1 arbitrary unit equals 1 physical pixel.
pub const REFERENCE_HEIGHT: f32 = 1080.0;
/// Minimum brightness in the editor (in percent).
pub const BRIGHTNESS_MIN: f32 = 50.0;
/// Maximum brightness (in percent).
pub const BRIGHTNESS_MAX: f32 = 300.0;
/// Default brightness: 100 % — the color is shown as selected.
pub const DEFAULT_BRIGHTNESS: f32 = 100.0;
/// Pixel-art grid size per axis.
pub const ART_SIZE: usize = 32;
/// Maximum overlay window side in physical pixels.
pub const MAX_OVERLAY_SIDE: i32 = 2048;
/// Maximum number of pixels in the temporary supersampling buffer.
/// Limits memory and render time for large crosshairs and 4K/8K.
const MAX_SUPERSAMPLE_PIXELS: u32 = 1_400_000;
/// Extra room (in arbitrary units) reserved around the crosshair when bloom
/// is enabled, so the soft glow is never clipped by the overlay window or the
/// preview texture.
pub const BLOOM_EXTENT_UNITS: f32 = 14.0;

/// Default color — red, fully opaque.
const RED: [u8; 4] = [255, 0, 0, 255];

// ---------------------------------------------------------------------------
// Layer settings
// ---------------------------------------------------------------------------

/// Settings for the "dot" layer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DotCfg {
    /// Dot radius in arbitrary units.
    #[serde(default = "default_dot_radius")]
    pub radius: f32,
    /// RGBA color (alpha is multiplied by the global `opacity`).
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

/// "Cross" layer shape: a classic cross or a T-cross.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CrossShape {
    /// Four independent arms (whichever are enabled are drawn).
    #[default]
    Cross,
    /// T-cross: a continuous horizontal bar through the center
    /// and an upper arm that meets it. The bottom arm is not drawn.
    T,
}

/// Settings for the "cross" layer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossCfg {
    /// Cross or T-cross shape.
    #[serde(default)]
    pub shape: CrossShape,
    /// Common thickness of all arms in arbitrary units.
    #[serde(default = "default_cross_thickness")]
    pub thickness: f32,
    /// Gap from the center to the start of each arm in arbitrary units.
    #[serde(default = "default_cross_gap")]
    pub gap: f32,
    /// Which arms to draw.
    #[serde(default = "default_true")]
    pub top: bool,
    #[serde(default = "default_true")]
    pub bottom: bool,
    #[serde(default = "default_true")]
    pub left: bool,
    #[serde(default = "default_true")]
    pub right: bool,
    /// Individual length of each arm.
    #[serde(default = "default_cross_len")]
    pub len_top: f32,
    #[serde(default = "default_cross_len")]
    pub len_bottom: f32,
    #[serde(default = "default_cross_len")]
    pub len_left: f32,
    #[serde(default = "default_cross_len")]
    pub len_right: f32,
    /// RGBA color.
    #[serde(default = "default_red")]
    pub color: [u8; 4],
    /// Round the outer ends of the arms.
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
    /// Length of the T-cross stem.
    ///
    /// For new presets, the stem is defined by the bottom arm (`bottom` +
    /// `len_bottom`). Old presets stored it as the top arm, so when
    /// the bottom arm is disabled, `len_top` is used — this fixes the
    /// upside-down "T" without migrating user files.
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
        // The stem reaches from the centre down to the same distance as the
        // horizontal bar (the gap plus the longer arm), so the "T" is balanced
        // instead of having a stubby tail. Old presets with a tiny stem are
        // repaired the same way, without migrating user files.
        let bar_reach = sane(self.gap) + sane(self.len_left).max(sane(self.len_right));
        raw.max(bar_reach)
    }
}

/// Settings for the "ring" layer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RingCfg {
    /// Circle radius in arbitrary units.
    #[serde(default = "default_ring_radius")]
    pub radius: f32,
    /// Line thickness in arbitrary units.
    #[serde(default = "default_cross_thickness")]
    pub thickness: f32,
    /// RGBA color.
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
// Animation
// ---------------------------------------------------------------------------

fn default_shot_gap() -> f32 {
    3.0
}

fn default_shot_ms() -> f32 {
    140.0
}

/// Crosshair animation parameters (stored together with the crosshair).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimCfg {
    /// Pulse on shot (LMB/RMB press): arms briefly move apart.
    #[serde(default = "default_true")]
    pub on_shot: bool,
    /// How far to push the arms apart at the peak of the pulse, in arbitrary units.
    #[serde(default = "default_shot_gap")]
    pub shot_gap: f32,
    /// Pulse duration in milliseconds.
    #[serde(default = "default_shot_ms")]
    pub shot_ms: f32,
}

impl Default for AnimCfg {
    fn default() -> Self {
        Self {
            on_shot: true,
            shot_gap: default_shot_gap(),
            shot_ms: default_shot_ms(),
        }
    }
}

impl AnimCfg {
    /// Normalizes parameters to safe ranges.
    pub fn sanitized(mut self) -> Self {
        self.shot_gap = finite(self.shot_gap).clamp(0.0, 200.0);
        self.shot_ms = if self.shot_ms.is_finite() {
            self.shot_ms.clamp(20.0, 2000.0)
        } else {
            default_shot_ms()
        };
        self
    }
}

/// Instantaneous crosshair "pose" produced by the animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimPose {
    /// Extra gap added to the crosshair center gap (shot pulse).
    pub gap_extra: f32,
    /// Overall scale of all crosshair sizes.
    pub scale: f32,
    /// Extra rotation in degrees.
    pub rot_extra: f32,
    /// Opacity multiplier 0..1.
    pub opacity_mul: f32,
}

impl AnimPose {
    /// Rest state: crosshair as configured.
    pub const REST: AnimPose = AnimPose {
        gap_extra: 0.0,
        scale: 1.0,
        rot_extra: 0.0,
        opacity_mul: 1.0,
    };

    /// Whether the pose matches the rest state.
    pub fn is_rest(&self) -> bool {
        self.gap_extra.abs() < 1e-4
            && (self.scale - 1.0).abs() < 1e-4
            && self.rot_extra.abs() < 1e-4
            && (self.opacity_mul - 1.0).abs() < 1e-4
    }
}

/// Computes the pose from time: `shot_age` is ms since the last shot
/// (`None` when there is no pulse).
pub fn compute_pose(cfg: &AnimCfg, shot_age: Option<f32>) -> AnimPose {
    let cfg = cfg.sanitized();
    let mut pose = AnimPose::REST;

    if cfg.on_shot {
        if let Some(age) = shot_age {
            if age >= 0.0 && age < cfg.shot_ms {
                let t = (age / cfg.shot_ms).clamp(0.0, 1.0);
                // Quick snap outward and smooth return.
                let pulse = (1.0 - t) * (1.0 - t);
                pose.gap_extra = cfg.shot_gap * pulse;
            }
        }
    }

    pose
}

/// Runtime animation state for the overlay and editor preview.
///
/// Not serialized: the crosshair starts at rest.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnimRuntime {
    /// Milliseconds elapsed since the last shot (`None` — no pulse).
    shot_age: Option<f32>,
}

impl AnimRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts the shot pulse from the beginning.
    pub fn trigger_shot(&mut self) {
        self.shot_age = Some(0.0);
    }

    /// Whether the animation is currently running (whether a timer/repaint is needed).
    pub fn is_animating(&self, cfg: &AnimCfg) -> bool {
        cfg.on_shot && self.shot_age.is_some()
    }

    /// Advances the animation by `dt_ms` milliseconds and returns the pose.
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

        compute_pose(&cfg_sane, self.shot_age)
    }

    /// Current pose without advancing time.
    pub fn pose(&self, cfg: &AnimCfg) -> AnimPose {
        let cfg_sane = cfg.sanitized();
        compute_pose(&cfg_sane, self.shot_age)
    }
}

/// Crosshair pixel art: a 32×32 grid drawn by the user with the mouse.
///
/// The mask is stored as 32 rows of 32 bits (`rows[y]` is row `y`, the least
/// significant bit is pixel `x = 0`). The struct stays `Copy` so `Crosshair`
/// can still be copied from shared state without cloning.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PixelArt {
    /// 32 rows of 32 bits.
    #[serde(default)]
    pub rows: [u32; 32],
    /// Color of filled pixels (RGBA).
    #[serde(default = "default_white")]
    pub color: [u8; 4],
    /// Size of one art pixel in arbitrary units.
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
    /// Whether the pixel at `(x, y)` is filled.
    pub fn get(&self, x: usize, y: usize) -> bool {
        if x >= ART_SIZE || y >= ART_SIZE {
            return false;
        }
        self.rows[y] & (1u32 << x) != 0
    }

    /// Sets or clears a pixel, returning `true` if the state changed.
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

    /// Sets or clears a pixel together with its three mirrored reflections
    /// around the grid center (symmetry on both axes).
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

    /// Whether the mask contains at least one filled pixel.
    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(|row| *row == 0)
    }

    /// Clears the mask completely.
    pub fn clear(&mut self) {
        self.rows = [0u32; 32];
    }

    /// Mirrors the drawing vertically and horizontally.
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
// Complete crosshair model
// ---------------------------------------------------------------------------

/// Full description of a crosshair. Serialized to `config.json` as is.
///
/// `#[serde(default)]` on every field is needed for backward compatibility:
/// an old `config.json` is read without errors, and missing new fields
/// receive default values.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Crosshair {
    #[serde(default = "default_visible")]
    pub visible: bool,
    /// Offset of the whole crosshair from the screen center in arbitrary units.
    #[serde(default)]
    pub offset: (f32, f32),
    /// Rotation around the crosshair center in degrees.
    #[serde(default)]
    pub rotation: f32,
    /// Global opacity 0..255.
    #[serde(default = "default_opacity")]
    pub opacity: u8,
    /// Color brightness in percent, 50..300 (100 — unchanged).
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    /// Whether to draw an outline around lines.
    #[serde(default = "default_outline_enabled")]
    pub outline: bool,
    /// Outline RGBA color.
    #[serde(default = "default_outline_color")]
    pub outline_color: [u8; 4],
    /// Outline thickness in arbitrary units, 0..10.
    #[serde(default = "default_outline_thickness")]
    pub outline_thickness: f32,
    /// Bloom (soft glow around the crosshair) strength in percent, 0..100.
    /// 0 turns bloom off.
    #[serde(default)]
    pub bloom: f32,
    #[serde(default)]
    pub dot: Option<DotCfg>,
    #[serde(default = "default_cross")]
    pub cross: Option<CrossCfg>,
    #[serde(default)]
    pub ring: Option<RingCfg>,
    /// Hand-drawn pixel art (raster layer).
    #[serde(default)]
    pub art: Option<PixelArt>,
    /// Animation: shot pulse.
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
            bloom: 0.0,
            dot: None,
            cross: Some(CrossCfg::default()),
            ring: None,
            art: None,
            animation: AnimCfg::default(),
        }
    }
}

impl Crosshair {
    /// Scale of "arbitrary units" to physical pixels for a screen of the given
    /// height. 1080 px → 1.0; 1440 px → 1.333; 720 px → 0.667.
    pub fn unit_scale_for_height(height_px: i32) -> f32 {
        if height_px <= 0 {
            return 1.0;
        }
        (height_px as f32 / REFERENCE_HEIGHT).clamp(0.25, 8.0)
    }

    /// Normalizes values to safe ranges (protection against broken configs,
    /// NaN, and manual JSON edits). Called after loading and import.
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
        self.bloom = if self.bloom.is_finite() {
            self.bloom.clamp(0.0, 100.0)
        } else {
            0.0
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

    /// Returns a copy of the crosshair with the animation pose applied.
    ///
    /// The shot pulse increases the crosshair gap, scale multiplies all
    /// layer sizes, `rot_extra` is added to rotation, and `opacity_mul`
    /// reduces opacity.
    ///
    /// A regular cross (not the T shape) or a ring animates on shot. The
    /// T-cross, dot, pixel art and offset stay still.
    pub fn supports_animation(&self) -> bool {
        if let Some(cross) = &self.cross {
            if cross.shape == CrossShape::Cross && cross.thickness > 0.0 {
                return true;
            }
        }
        self.ring.is_some()
    }

    /// Applies the pose: stronger gap, scaled layers, extra rotation, and reduced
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
            // The T-cross never animates; only a regular cross pulses.
            if cross.shape == CrossShape::Cross {
                cross.thickness *= scale;
                cross.gap = cross.gap * scale + sane(pose.gap_extra);
                cross.len_top *= scale;
                cross.len_bottom *= scale;
                cross.len_left *= scale;
                cross.len_right *= scale;
            }
        }
        if let Some(ring) = &mut out.ring {
            ring.radius *= scale;
            ring.thickness *= scale;
            ring.radius += sane(pose.gap_extra);
            ring.thickness = ring.thickness.max(0.0);
        }
        out
    }

    /// Maximum "span" of the crosshair including animation: the overlay uses it
    /// to choose the window size so the shot pulse is not clipped at the edge.
    pub fn extent_units_with_animation(&self) -> f32 {
        if !self.supports_animation() {
            return self.extent_units();
        }
        let anim = self.animation.sanitized();
        let pose = AnimPose {
            gap_extra: if anim.on_shot { anim.shot_gap } else { 0.0 },
            scale: 1.0,
            rot_extra: 0.0,
            opacity_mul: 1.0,
        };
        self.posed(pose).extent_units()
    }

    /// Maximum distance from the crosshair center to the edge of any shape
    /// in arbitrary units (including thickness and outline, excluding offset).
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
                    // T-cross: bar left/right and stem down.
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
                    // The round cap at the arm end may protrude sideways by half.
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

        // Bloom adds a soft halo outside the shapes; reserve room for it so
        // the overlay window and preview textures never cut the glow off.
        if max > 0.0 && self.bloom.is_finite() && self.bloom > 0.0 {
            max += BLOOM_EXTENT_UNITS;
        }
        max
    }

    /// Draws the crosshair at the center of `pixmap` at 1 unit = 1 pixel scale.
    /// Convenient for tests; the overlay and editor use
    /// [`Crosshair::draw_at`] with the real screen scale.
    #[cfg(test)]
    pub fn draw(&self, pixmap: &mut Pixmap) {
        self.draw_at(
            pixmap,
            pixmap.width() as f32 / 2.0,
            pixmap.height() as f32 / 2.0,
            1.0,
        );
    }

    /// Draws the crosshair centered at `(center_x, center_y)` (coordinates in
    /// pixels of the target `pixmap`) with a scale of `scale` pixels per unit.
    ///
    /// Offset and rotation are applied around `(center_x, center_y)`.
    /// Rendering uses supersampling of a bounded region around the
    /// crosshair, so quality does not depend on the total image size.
    pub fn draw_at(&self, target: &mut Pixmap, center_x: f32, center_y: f32, scale: f32) {
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        let scale = scale.clamp(0.02, 16.0);
        let target_w = target.width() as i32;
        let target_h = target.height() as i32;

        let cx = center_x + finite(self.offset.0) * scale;
        let cy = center_y + finite(self.offset.1) * scale;

        // Region around the crosshair that needs to be redrawn.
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

        // Choose the supersampling factor so the temporary buffer
        // stays small (the factor is reduced for large crosshairs).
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

        // Bloom: a blurred copy of the rendered layers is composited under
        // the crisp crosshair, so the shapes get a soft glowing halo.
        let bloom = if self.bloom.is_finite() {
            self.bloom.clamp(0.0, 100.0)
        } else {
            0.0
        };
        if bloom > 0.0 {
            composite_bloom(
                target,
                &sub,
                bx0,
                by0,
                region_w,
                region_h,
                ss,
                scale,
                bloom / 100.0,
            );
        }

        composite_downsampled(target, &sub, bx0, by0, region_w, region_h, ss);
    }

    /// Draws all layers into a prepared buffer (without supersampling).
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

        // Layer order: ring → cross → art → dot.
        // The dot is always on top.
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
// Layer rendering
// ---------------------------------------------------------------------------

/// Parameters of the outline around lines.
#[derive(Clone, Copy)]
struct OutlineStyle {
    color: [u8; 4],
    /// Thickness is already multiplied by scale (in buffer pixels).
    width: f32,
}

impl OutlineStyle {
    /// Outline brush. Brightness is not applied to the outline: the user
    /// chooses its color directly; usually it is a black outline.
    fn paint(self, opacity: u8) -> Option<Paint<'static>> {
        paint_with(self.color, opacity, 100.0, true)
    }
}

/// Draws a filled dot.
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

/// One arm: a rectangle and (for rounded caps) a circle at the outer end.
#[derive(Clone, Copy)]
struct Beam {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// Round cap #1 (usually the outer end of the arm).
    cap: Option<(f32, f32)>,
    /// Round cap #2: needed for the T-cross bar.
    cap2: Option<(f32, f32)>,
}

/// Draws a cross: each enabled arm is a separate rectangle.
///
/// All sizes are multiplied by `scale`. Arms are symmetric about `(cx, cy)`:
/// the top goes from `cy - gap - len` to `cy - gap`, the bottom from `cy + gap`
/// to `cy + gap + len`; left and right are arranged the same way horizontally.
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
        // Horizontal bar passes through the center: from the left edge
        // (cx - gap - len_left) to the right edge (cx + gap + len_right).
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
        // The "T" stem goes down from the bar (not up as in the
        // upside-down variant), so the crosshair reads as the letter T.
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

/// Draws a list of beams: first all outlines, then all main shapes.
/// This way the outline does not cover neighboring arms or double alpha.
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

/// Draws a ring.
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

/// Draws pixel art: filled pixels are merged into horizontal
/// strips so there are no seams between adjacent cells.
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
    // Pixel art is drawn without antialiasing at the buffer level: smoothing
    // comes from supersampling, and adjacent cells produce no seams.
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
// Primitives
// ---------------------------------------------------------------------------

/// Creates a brush taking global opacity and brightness into account.
///
/// Alpha is multiplied by `opacity / 255` in advance, not via `Paint::opacity`,
/// to avoid double-counting opacity. Brightness lightens/darkens
/// RGB channels (see [`brighten_channel`]); 100 % is the original color.
fn paint_with(
    color: [u8; 4],
    opacity: u8,
    brightness: f32,
    anti_alias: bool,
) -> Option<Paint<'static>> {
    // Rounded to the nearest integer when dividing by 255.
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

/// Fills a rectangle if it has positive dimensions.
///
/// We fill a path rather than use `Pixmap::fill_rect`: in tiny-skia 0.11 its
/// AA fast path triggers a `debug_assert` for a rectangle 1 px wide
/// aligned to a half-pixel (a typical crosshair with thickness 1.0).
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

/// Fills a circle.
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

/// Blurs the rendered layers and composites a soft glow under the crisp
/// crosshair. The glow is built at a reduced resolution for large regions.
#[allow(clippy::too_many_arguments)]
fn composite_bloom(
    target: &mut Pixmap,
    sub: &Pixmap,
    x0: i32,
    y0: i32,
    width: u32,
    height: u32,
    ss: u32,
    scale: f32,
    strength: f32,
) {
    if ss == 0 || width == 0 || height == 0 || x0 < 0 || y0 < 0 || strength <= 0.0 {
        return;
    }
    let max_dim = width.max(height);
    let ds: u32 = if max_dim > 720 {
        4
    } else if max_dim > 300 {
        2
    } else {
        1
    };
    let gw = ((width + ds - 1) / ds) as usize;
    let gh = ((height + ds - 1) / ds) as usize;
    let sw = sub.width() as usize;
    let sh = sub.height() as usize;
    let data = sub.data();
    let mut glow = vec![[0.0f32; 4]; gw * gh];

    // Downsample the supersampled layers into premultiplied RGBA values.
    for gy in 0..gh {
        let py0 = gy * ds as usize;
        let py1 = ((gy + 1) * ds as usize).min(height as usize);
        for gx in 0..gw {
            let px0 = gx * ds as usize;
            let px1 = ((gx + 1) * ds as usize).min(width as usize);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for py in py0..py1 {
                for px in px0..px1 {
                    for sy in 0..ss as usize {
                        let row = (py * ss as usize + sy) * sw;
                        if row >= sw * sh {
                            continue;
                        }
                        for sx in 0..ss as usize {
                            let si = (row + px * ss as usize + sx) * 4;
                            if si + 3 >= data.len() {
                                continue;
                            }
                            sum[0] += data[si] as u32;
                            sum[1] += data[si + 1] as u32;
                            sum[2] += data[si + 2] as u32;
                            sum[3] += data[si + 3] as u32;
                            count += 1;
                        }
                    }
                }
            }
            if count > 0 {
                let inv = 1.0 / (count as f32 * 255.0);
                glow[gy * gw + gx] = [
                    sum[0] as f32 * inv,
                    sum[1] as f32 * inv,
                    sum[2] as f32 * inv,
                    sum[3] as f32 * inv,
                ];
            }
        }
    }

    // Blur radius follows the render scale, so the glow has the same size
    // relative to the crosshair on the overlay and on zoomed previews.
    let radius_px = (5.0 * scale).clamp(1.5, 28.0);
    let r = ((radius_px / ds as f32).round() as i32).max(1);
    for _ in 0..2 {
        box_blur_rgba(&mut glow, gw, gh, r);
    }

    let tgt_w = target.width() as usize;
    let tgt_h = target.height() as usize;
    let tgt = target.data_mut();
    let gain = strength * 1.4;
    for py in 0..height as usize {
        let ty = y0 as usize + py;
        if ty >= tgt_h {
            break;
        }
        for px in 0..width as usize {
            let tx = x0 as usize + px;
            if tx >= tgt_w {
                break;
            }
            // Bilinear sample from the (possibly downsampled) glow buffer.
            let fx = ((px as f32 + 0.5) / ds as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
            let fy = ((py as f32 + 0.5) / ds as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
            let gx0 = fx.floor() as usize;
            let gy0 = fy.floor() as usize;
            let gx1 = (gx0 + 1).min(gw - 1);
            let gy1 = (gy0 + 1).min(gh - 1);
            let mix_x = fx - gx0 as f32;
            let mix_y = fy - gy0 as f32;
            let mut src = [0.0f32; 4];
            for c in 0..4 {
                let top = glow[gy0 * gw + gx0][c] * (1.0 - mix_x)
                    + glow[gy0 * gw + gx1][c] * mix_x;
                let bottom = glow[gy1 * gw + gx0][c] * (1.0 - mix_x)
                    + glow[gy1 * gw + gx1][c] * mix_x;
                src[c] = (top * (1.0 - mix_y) + bottom * mix_y) * gain;
            }
            src[3] = src[3].clamp(0.0, 1.0);
            let alpha = src[3];
            for channel in 0..3 {
                src[channel] = src[channel].clamp(0.0, alpha);
            }
            if src[3] <= 1.0 / 512.0 && src[0] + src[1] + src[2] <= 1.0 / 512.0 {
                continue;
            }
            let di = (ty * tgt_w + tx) * 4;
            let inv = 1.0 - src[3];
            for c in 0..3 {
                let dst = tgt[di + c] as f32 / 255.0;
                tgt[di + c] = ((src[c] + dst * inv).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            let dst_a = tgt[di + 3] as f32 / 255.0;
            tgt[di + 3] = ((src[3] + dst_a * inv).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }
}

/// In-place separable box blur of a premultiplied RGBA buffer with zero
/// borders. Two calls approximate a smooth Gaussian-like bloom falloff.
fn box_blur_rgba(buf: &mut [[f32; 4]], w: usize, h: usize, radius: i32) {
    if radius <= 0 || w == 0 || h == 0 {
        return;
    }
    let r = radius as usize;
    let win = (2 * r + 1) as f32;
    let mut tmp = vec![[0.0f32; 4]; w * h];

    // Horizontal pass: buf -> tmp.
    for y in 0..h {
        let row = y * w;
        let mut sum = [0.0f32; 4];
        for i in 0..=r.min(w - 1) {
            let p = buf[row + i];
            for c in 0..4 {
                sum[c] += p[c];
            }
        }
        for x in 0..w {
            tmp[row + x] = [sum[0] / win, sum[1] / win, sum[2] / win, sum[3] / win];
            if x >= r {
                let p = buf[row + x - r];
                for c in 0..4 {
                    sum[c] -= p[c];
                }
            }
            let add = x + r + 1;
            if add < w {
                let p = buf[row + add];
                for c in 0..4 {
                    sum[c] += p[c];
                }
            }
        }
    }

    // Vertical pass: tmp -> buf.
    for x in 0..w {
        let mut sum = [0.0f32; 4];
        for i in 0..=r.min(h - 1) {
            let p = tmp[i * w + x];
            for c in 0..4 {
                sum[c] += p[c];
            }
        }
        for y in 0..h {
            buf[y * w + x] = [sum[0] / win, sum[1] / win, sum[2] / win, sum[3] / win];
            if y >= r {
                let p = tmp[(y - r) * w + x];
                for c in 0..4 {
                    sum[c] -= p[c];
                }
            }
            let add = y + r + 1;
            if add < h {
                let p = tmp[add * w + x];
                for c in 0..4 {
                    sum[c] += p[c];
                }
            }
        }
    }
}

/// Averages the supersampled buffer `sub` into the target `target` region
/// and composites the result using source-over (data is premultiplied).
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

/// Any finite number (negative values are allowed — they are offsets).
fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// Non-negative finite number (lengths, radii, thicknesses).
fn sane(value: f32) -> f32 {
    finite(value).max(0.0)
}

/// Brightness in percent: a finite number in the 0..300 range.
///
/// 100 means the original color, so that is the default value:
/// at 100 % the color selected in the editor matches what is shown on screen.
fn sane_brightness(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, BRIGHTNESS_MAX)
    } else {
        DEFAULT_BRIGHTNESS
    }
}

/// Lightens or darkens a single color channel.
///
/// `factor` is `brightness / 100`. For `factor >= 1`, the channel is pulled toward
/// white (`255 - (255-c)/factor`), so a fully saturated color
/// (for example, pure red) really does become lighter at 200 % instead of
/// hitting a clamp. For `factor < 1`, the channel darkens linearly toward black.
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

        let cross = crosshair.cross.expect("cross is enabled by default");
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
            serde_json::from_str(json).expect("old config.json must be readable");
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
        let json = serde_json::to_string(&crosshair).expect("serialization");
        let parsed: Crosshair = serde_json::from_str(&json).expect("parse");
        assert_eq!(parsed, crosshair);

        // Old art without the pixel_size field gets size 1.0.
        let json = r#"{"rows":[1,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"color":[255,255,255,255]}"#;
        let art: PixelArt = serde_json::from_str(json).expect("old art must be readable");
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
        if let Some(cross) = &mut crosshair.cross {
            cross.shape = CrossShape::T;
        }
        let mut art = PixelArt::default();
        art.set_symmetric(3, 4, true);
        crosshair.art = Some(art);

        let json = serde_json::to_string(&crosshair).expect("serialization");
        let parsed: Crosshair = serde_json::from_str(&json).expect("parse");
        assert_eq!(parsed, crosshair);
    }

    #[test]
    fn brightness_semantics() {
        // 100 % — color unchanged.
        for channel in [0u8, 1, 64, 128, 254, 255] {
            assert_eq!(brighten_channel(channel, 1.0), channel);
        }
        // Below 100 % — darker, above — lighter, but never more than 255.
        assert!(brighten_channel(128, 0.5) < 128);
        assert!(brighten_channel(128, 2.0) > 128);
        assert!(brighten_channel(128, 100.0) >= 253);
        assert_eq!(brighten_channel(128, 1000.0), 255);
        assert_eq!(brighten_channel(255, 2.0), 255);
        assert_eq!(sane_brightness(f32::NAN), 100.0);
        assert_eq!(sane_brightness(1000.0), 300.0);
        // paint_with: at 100 % the color remains visible; at zero
        // opacity the brush is not created at all.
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
        // Different resolutions, including odd and custom ones: the center of mass
        // of opaque pixels must match the screen center.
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
            // For large screens a central fragment is enough:
            // render into a screen-sized buffer only for small ones; otherwise
            // check the center in a 512×512 window.
            let (pw, ph) = if w <= 1920 { (w, h) } else { (512, 512) };
            let mut pixmap = Pixmap::new(pw, ph).expect("pixmap");
            let scale = Crosshair::unit_scale_for_height(h as i32);
            let cx = pw as f32 / 2.0;
            let cy = ph as f32 / 2.0;
            crosshair.draw_at(&mut pixmap, cx, cy, scale);
            let (mx, my, sum) = centroid(&pixmap);
            assert!(sum > 0.0, "{w}x{h}: crosshair was not drawn");
            assert!(
                (mx - cx as f64).abs() < 0.05,
                "{w}x{h}: center X = {mx}, expected {cx}"
            );
            assert!(
                (my - cy as f64).abs() < 0.05,
                "{w}x{h}: center Y = {my}, expected {cy}"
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
        // Increasing the gap must not change brightness/color and must move the
        // inner ends of the arms symmetrically.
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

        // The pixel in the gap (100, 95) is empty at gap=10 and filled at gap=2
        // (with gap=2 the top arm goes from y=89 to y=98).
        let alpha_at = |pm: &Pixmap, x: usize, y: usize| pm.data()[(y * 200 + x) * 4 + 3];
        assert_eq!(alpha_at(&a, 100, 95), 255);
        assert_eq!(alpha_at(&b, 100, 95), 0);
        // The color of an arm pixel does not depend on the gap.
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
        assert_eq!(alpha(50, 35), 255); // top arm is long
        assert_eq!(alpha(50, 64), 0); // bottom arm is short (up to y=56)
        assert_eq!(alpha(50, 55), 255);
        assert_eq!(alpha(40, 50), 255); // left arm
        assert_eq!(alpha(60, 50), 0); // right arm is disabled (length 0)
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
    fn bloom_adds_a_symmetric_halo_and_is_clamped() {
        let mut c = Crosshair::default();
        c.outline = false;
        c.cross = None;
        c.dot = Some(DotCfg {
            radius: 2.0,
            color: [255, 255, 255, 255],
        });
        assert_eq!(c.bloom, 0.0);
        let base_extent = c.extent_units();

        let mut plain = Pixmap::new(96, 96).expect("pixmap");
        c.draw_at(&mut plain, 48.0, 48.0, 1.0);
        let alpha_plain = |x: usize, y: usize| plain.data()[(y * 96 + x) * 4 + 3];
        assert_eq!(alpha_plain(54, 48), 0, "no halo without bloom");

        c.bloom = 100.0;
        assert!(c.extent_units() >= base_extent + BLOOM_EXTENT_UNITS - 0.01);
        let mut glow = Pixmap::new(96, 96).expect("pixmap");
        c.draw_at(&mut glow, 48.0, 48.0, 1.0);
        let alpha = |x: usize, y: usize| glow.data()[(y * 96 + x) * 4 + 3];
        assert_eq!(alpha(48, 48), 255, "core stays opaque");
        let halo = alpha(54, 48);
        assert!(halo > 0, "bloom must draw a halo outside the dot");
        let near = alpha(53, 48);
        let far = alpha(62, 48);
        assert!(near > far, "halo fades with distance: near={near} far={far}");
        // The dot is centered on the pixel boundary at 48.0, so pixel 54
        // (center 54.5) mirrors pixel 41 (center 41.5).
        assert!(
            (alpha(54, 48) as i32 - alpha(41, 48) as i32).abs() <= 1,
            "bloom must be symmetric around the center: {} vs {}",
            alpha(54, 48),
            alpha(41, 48)
        );

        c.bloom = 40.0;
        let mut soft = Pixmap::new(96, 96).expect("pixmap");
        c.draw_at(&mut soft, 48.0, 48.0, 1.0);
        let soft_halo = soft.data()[(48 * 96 + 54) * 4 + 3];
        assert!(soft_halo > 0 && soft_halo < halo, "soft={soft_halo} halo={halo}");

        let mut broken = c;
        broken.bloom = 999.0;
        assert_eq!(broken.sanitized().bloom, 100.0);
        broken.bloom = f32::NAN;
        assert_eq!(broken.sanitized().bloom, 0.0);
    }

    #[test]
    fn bloom_follows_animation_pose_without_being_lost() {
        let mut c = Crosshair::default();
        c.outline = false;
        c.bloom = 80.0;
        c.animation.on_shot = true;
        c.animation.shot_gap = 12.0;
        c.animation.shot_ms = 140.0;
        if let Some(cross) = &mut c.cross {
            cross.thickness = 2.0;
            cross.gap = 3.0;
            cross.len_top = 10.0;
            cross.len_bottom = 10.0;
            cross.len_left = 10.0;
            cross.len_right = 10.0;
        }
        let rest = c.posed(AnimPose::REST);
        assert_eq!(rest.bloom, 80.0);
        let rest_extent = rest.extent_units();

        let pose = AnimPose {
            gap_extra: c.animation.shot_gap,
            ..AnimPose::REST
        };
        let posed = c.posed(pose);
        assert_eq!(posed.bloom, 80.0, "the pose keeps the bloom setting");
        let animated_extent = posed.extent_units();
        assert!(
            animated_extent > rest_extent,
            "animated={animated_extent} rest={rest_extent}"
        );
        assert!(c.extent_units_with_animation() + 1e-3 >= animated_extent);

        let gap = 3.0 + c.animation.shot_gap;
        let arm_end_y = 110.0 - gap - 10.0; // top edge of the top arm
        let mid_y = (110.0 - gap - 5.0) as usize;
        let halo_y = (arm_end_y - 3.0) as usize;
        let mut pm = Pixmap::new(220, 220).expect("pixmap");
        posed.draw_at(&mut pm, 110.0, 110.0, 1.0);
        let alpha = |pm: &Pixmap, x: usize, y: usize| pm.data()[(y * 220 + x) * 4 + 3];
        assert_eq!(alpha(&pm, 110, mid_y), 255, "arm moved with the animation");
        assert!(
            alpha(&pm, 110, halo_y) > 0,
            "bloom halo must follow the animated arm"
        );

        let mut no_bloom = posed;
        no_bloom.bloom = 0.0;
        let mut plain = Pixmap::new(220, 220).expect("pixmap");
        no_bloom.draw_at(&mut plain, 110.0, 110.0, 1.0);
        assert_eq!(
            alpha(&plain, 110, halo_y),
            0,
            "without bloom the probe pixel is outside the shape"
        );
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
        let cross = c.cross.expect("cross");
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
        // The bar is continuous through the center.
        // A bar with thickness 2 px occupies two pixel rows (49 and 50).
        assert_eq!(alpha(50, 49), 255);
        assert_eq!(alpha(50, 50), 255);
        assert_eq!(alpha(36, 50), 255);
        assert_eq!(alpha(63, 49), 255);
        // The stem goes down from the bar — the crosshair looks like "T".
        // It is balanced: the stem reaches as far down (gap 4 + arm 12 = 16)
        // as the bar reaches sideways.
        assert_eq!(alpha(50, 51), 255);
        assert_eq!(alpha(50, 56), 255);
        assert_eq!(alpha(50, 62), 255);
        assert_eq!(alpha(50, 65), 255);
        assert_eq!(alpha(50, 66), 0);
        // There is no arm above: not an upside-down "⊥".
        assert_eq!(alpha(50, 44), 0);
        assert_eq!(alpha(50, 37), 0);
    }

    #[test]
    fn t_shape_old_top_only_preset_also_draws_stem_down() {
        // Old presets stored the stem in the top arm. It must
        // be drawn downward so the "T" is not upside-down, and it gets the
        // same balanced length as a new preset.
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
        assert_eq!(alpha(50, 64), 255);
        assert_eq!(alpha(50, 66), 0);
        assert_eq!(alpha(50, 44), 0);
    }

    #[test]
    fn legacy_corners_field_is_ignored_on_load() {
        let json = r#"{"visible":true,"corners":{"length":10.0,"thickness":2.0,"gap":10.0,"color":[255,0,0,255]}}"#;
        let parsed: Crosshair =
            serde_json::from_str(json).expect("old config with corners is readable");
        assert!(parsed.cross.is_some());
        assert!(parsed.ring.is_none());
    }

    #[test]
    fn animation_pose_pulses_gap() {
        let cfg = AnimCfg {
            on_shot: true,
            shot_gap: 4.0,
            shot_ms: 100.0,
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

        // The pose is applied to geometry: gap and scale.
        let mut c = Crosshair::default();
        c.outline = false;
        c.opacity = 200;
        let posed = c.posed(AnimPose {
            gap_extra: 5.0,
            scale: 2.0,
            rot_extra: 10.0,
            opacity_mul: 0.5,
        });
        let cross = posed.cross.expect("cross");
        assert!((cross.gap - 11.0).abs() < 1e-4);
        assert!((cross.thickness - 4.0).abs() < 1e-4);
        assert!((posed.rotation - 10.0).abs() < 1e-4);
        assert_eq!(posed.opacity, 100);
    }

    #[test]
    fn legacy_ads_animation_fields_are_ignored() {
        let json = r#"{"on_shot":true,"shot_gap":5.0,"shot_ms":120.0,"on_ads":true,"ads_scale":0.5,"ads_ms":180.0}"#;
        let cfg: AnimCfg = serde_json::from_str(json).expect("old animation fields must parse");
        assert!(cfg.on_shot);
        assert_eq!(cfg.shot_gap, 5.0);
        assert_eq!(cfg.shot_ms, 120.0);
    }

    #[test]
    fn t_cross_is_not_animated_and_has_balanced_stem() {
        let mut c = Crosshair::default();
        c.outline = false;
        c.cross = Some(CrossCfg {
            shape: CrossShape::T,
            top: false,
            bottom: true,
            left: true,
            right: true,
            len_top: 0.0,
            len_bottom: 12.0,
            len_left: 16.0,
            len_right: 16.0,
            gap: 3.0,
            thickness: 2.0,
            ..CrossCfg::default()
        });
        c.animation = AnimCfg {
            on_shot: true,
            shot_gap: 6.0,
            shot_ms: 140.0,
        };
        // T-cross never animates: no shot pulse and no animated extent.
        assert!(!c.supports_animation());
        assert!((c.extent_units_with_animation() - c.extent_units()).abs() < 1e-4);
        // Stem = gap + arm = 19 -> the T is balanced and the extent covers it.
        assert!((c.extent_units() - 19.0).abs() < 1e-4, "extent {}", c.extent_units());
        let before = c.cross.expect("cross");
        let posed = c
            .posed(AnimPose {
                gap_extra: 6.0,
                scale: 0.5,
                rot_extra: 10.0,
                opacity_mul: 1.0,
            })
            .cross
            .expect("cross");
        assert_eq!(posed.gap, before.gap);
        assert_eq!(posed.thickness, before.thickness);
        assert_eq!(posed.len_top, before.len_top);
        assert_eq!(posed.len_bottom, before.len_bottom);
        assert_eq!(posed.len_left, before.len_left);
        assert_eq!(posed.len_right, before.len_right);

        // A ring layer still animates; the T-cross stays still next to it.
        let mut with_ring = c;
        with_ring.ring = Some(RingCfg::default());
        assert!(with_ring.supports_animation());
        let posed = with_ring.posed(AnimPose {
            gap_extra: 6.0,
            scale: 1.0,
            rot_extra: 0.0,
            opacity_mul: 1.0,
        });
        assert!((posed.cross.expect("cross").gap - 3.0).abs() < 1e-4);
        assert!((posed.ring.expect("ring").radius - (RingCfg::default().radius + 6.0)).abs() < 1e-4);
    }

    /// Bounding box (left, right, top, bottom pixel indices) of all visible
    /// pixels of a drawn crosshair.
    fn drawn_bounds(pixmap: &Pixmap) -> (usize, usize, usize, usize) {
        let width = pixmap.width() as usize;
        let (mut left, mut right, mut top, mut bottom) = (usize::MAX, 0usize, usize::MAX, 0usize);
        for (index, pixel) in pixmap.data().chunks_exact(4).enumerate() {
            if pixel[3] > 0 {
                let x = index % width;
                let y = index / width;
                left = left.min(x);
                right = right.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
        assert!(left != usize::MAX, "nothing was drawn");
        (left, right, top, bottom)
    }

    #[test]
    fn t_cross_renders_balanced_stem_and_stays_inside_extent() {
        let mut c = Crosshair::default();
        c.dot = None;
        c.outline = true;
        c.outline_thickness = 0.5;
        c.cross = Some(CrossCfg {
            shape: CrossShape::T,
            top: false,
            bottom: true,
            left: true,
            right: true,
            len_top: 0.0,
            len_bottom: 12.0,
            len_left: 16.0,
            len_right: 16.0,
            gap: 3.0,
            thickness: 2.0,
            color: [255, 255, 255, 255],
            ..CrossCfg::default()
        });
        c.animation = AnimCfg {
            on_shot: true,
            shot_gap: 6.0,
            shot_ms: 140.0,
        };
        assert!(!c.supports_animation());
        let extent = c.extent_units_with_animation();
        assert!((extent - c.extent_units()).abs() < 1e-4);

        let scale = 4.0_f32;
        let half = (extent * scale).ceil() as usize + 10;
        let side = (half * 2) as u32;
        let mut pm = Pixmap::new(side, side).expect("pixmap");
        c.draw_at(&mut pm, half as f32, half as f32, scale);
        let (left, right, top, bottom) = drawn_bounds(&pm);
        let center = half as f32;
        let reach_x = (right as f32 - center).max(center - left as f32);
        let reach_down = bottom as f32 - center;
        let reach_up = center - top as f32;

        // Stem reaches down about as far as the bar reaches sideways
        // (gap 3 + arm 16 = 19 units).
        assert!(reach_down >= 19.0 * scale - 3.0, "stem reach {reach_down}");
        assert!(reach_down <= 19.5 * scale + 2.0, "stem reach {reach_down}");
        // No arm above the bar: only half the thickness plus the outline.
        assert!(reach_up <= 1.5 * scale + 3.0, "arm above: {reach_up}");
        // Everything stays inside the extent (the overlay window is sized from it).
        let limit = extent * scale + 2.0;
        assert!(reach_x <= limit && reach_down <= limit, "x {reach_x}, down {reach_down}, limit {limit}");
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

        // The T-cross never animates.
        let mut t_cross = Crosshair::default();
        t_cross.cross.as_mut().unwrap().shape = CrossShape::T;
        assert!(!t_cross.supports_animation());

        // A ring alone animates.
        let mut ring = Crosshair::default();
        ring.cross = None;
        ring.dot = None;
        ring.art = None;
        ring.ring = Some(RingCfg::default());
        assert!(ring.supports_animation());
    }
}
