//! OverHUD appearance themes: dark (deep navy) and light.
//!
//! The palette is stored in a global variable (an atomic index) so any
//! drawing function can obtain the current colors via [`pal`] without
//! threading the palette through every signature.

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

/// Appearance theme of the settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    #[default]
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 2] = [Theme::Light, Theme::Dark];

    pub fn is_dark(self) -> bool {
        matches!(self, Theme::Dark)
    }
}

/// Complete set of interface colors.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub rail_bg: Color32,
    pub top_bg: Color32,
    pub card_bg: Color32,
    pub card_hover: Color32,
    pub preview_canvas: Color32,
    pub preview_grid: Color32,
    pub preview_axis: Color32,
    pub art_grid_strong: Color32,
    pub art_grid_soft: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub muted_dim: Color32,
    pub accent: Color32,
    pub accent_dim: Color32,
    /// Text/slider drawn on top of the accent fill.
    pub on_accent: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub danger_border: Color32,
    pub toast_bg: Color32,
    pub switch_off_border: Color32,
    pub input_bg: Color32,
    pub widget_bg: Color32,
    pub widget_hover: Color32,
    pub selection_bg: Color32,
    /// Thin highlight along the top edge of cards.
    pub card_top: Color32,
    /// Soft colored glow of the background/logo.
    pub glow: Color32,
}

impl Palette {
    fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(5, 10, 18),
            rail_bg: Color32::from_rgb(8, 16, 28),
            top_bg: Color32::from_rgb(8, 16, 28),
            card_bg: Color32::from_rgb(12, 24, 40),
            card_hover: Color32::from_rgb(19, 38, 60),
            preview_canvas: Color32::from_rgb(4, 9, 17),
            preview_grid: Color32::from_rgb(30, 47, 68),
            preview_axis: Color32::from_rgb(21, 35, 52),
            art_grid_strong: Color32::from_rgb(59, 80, 106),
            art_grid_soft: Color32::from_rgb(23, 39, 59),
            border: Color32::from_rgb(29, 47, 69),
            text: Color32::from_rgb(244, 248, 252),
            muted: Color32::from_rgb(152, 169, 189),
            muted_dim: Color32::from_rgb(102, 120, 142),
            accent: Color32::from_rgb(232, 239, 247),
            accent_dim: Color32::from_rgb(28, 47, 70),
            on_accent: Color32::from_rgb(8, 18, 31),
            danger: Color32::from_rgb(248, 145, 145),
            danger_bg: Color32::from_rgb(38, 19, 27),
            danger_border: Color32::from_rgb(86, 40, 50),
            toast_bg: Color32::from_rgb(13, 28, 46),
            switch_off_border: Color32::from_rgb(80, 100, 124),
            input_bg: Color32::from_rgb(9, 21, 35),
            widget_bg: Color32::from_rgb(17, 35, 55),
            widget_hover: Color32::from_rgb(26, 49, 73),
            selection_bg: Color32::from_rgb(40, 66, 96),
            card_top: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            glow: Color32::from_rgb(126, 186, 255),
        }
    }

    fn light() -> Self {
        Self {
            bg: Color32::from_rgb(241, 245, 250),
            rail_bg: Color32::from_rgb(248, 250, 253),
            top_bg: Color32::from_rgb(248, 250, 253),
            card_bg: Color32::from_rgb(255, 255, 255),
            card_hover: Color32::from_rgb(240, 245, 250),
            preview_canvas: Color32::from_rgb(9, 20, 33),
            preview_grid: Color32::from_rgb(31, 49, 70),
            preview_axis: Color32::from_rgb(20, 35, 52),
            art_grid_strong: Color32::from_rgb(154, 170, 190),
            art_grid_soft: Color32::from_rgb(223, 230, 239),
            border: Color32::from_rgb(214, 223, 234),
            text: Color32::from_rgb(12, 24, 39),
            muted: Color32::from_rgb(88, 104, 125),
            muted_dim: Color32::from_rgb(134, 149, 167),
            accent: Color32::from_rgb(15, 34, 56),
            accent_dim: Color32::from_rgb(229, 236, 244),
            on_accent: Color32::from_rgb(255, 255, 255),
            danger: Color32::from_rgb(185, 28, 28),
            danger_bg: Color32::from_rgb(254, 242, 242),
            danger_border: Color32::from_rgb(252, 202, 202),
            toast_bg: Color32::from_rgb(255, 255, 255),
            switch_off_border: Color32::from_rgb(180, 192, 206),
            input_bg: Color32::from_rgb(255, 255, 255),
            widget_bg: Color32::from_rgb(240, 245, 250),
            widget_hover: Color32::from_rgb(231, 238, 246),
            selection_bg: Color32::from_rgb(211, 224, 238),
            card_top: Color32::from_rgba_unmultiplied(255, 255, 255, 0),
            glow: Color32::from_rgb(124, 164, 224),
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(1);

/// Sets the current theme.
pub fn set_theme(theme: Theme) {
    CURRENT.store(if theme.is_dark() { 1 } else { 0 }, Ordering::Relaxed);
}

/// Current theme.
pub fn theme() -> Theme {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Theme::Dark
    } else {
        Theme::Light
    }
}

/// Palette of the current theme.
pub fn pal() -> Palette {
    match theme() {
        Theme::Dark => Palette::dark(),
        Theme::Light => Palette::light(),
    }
}
