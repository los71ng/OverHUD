//! Loading and saving OverHUD settings in `%APPDATA%\crosshair-overlay\config.json`.
//!
//! The file stores [`AppConfig`] — a set of named profiles, the active profile
//! name, game mode, language, theme, hotkeys, and update check settings.
//! The old format (a single `Crosshair` without a wrapper) is still read:
//! on load it is automatically converted into the `Default` profile.

use crate::crosshair::Crosshair;
use crate::i18n::Language;
use crate::theme::Theme;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

/// Name of the profile created on first launch and during migration.
pub const DEFAULT_PROFILE: &str = "Default";

/// Borderless Windowed mode is enabled by default: it is recommended for
/// correct overlay operation. Also used as `serde(default)` for old
/// `config.json` files where the field did not exist yet.
fn default_borderless_windowed() -> bool {
    true
}

fn default_true() -> bool {
    true
}

fn default_hotkey_toggle() -> String {
    "F8".to_owned()
}

fn default_hotkey_cycle() -> String {
    "F9".to_owned()
}

fn default_nudge_step() -> f32 {
    1.0
}

/// Graphics backend used by the settings window (the overlay itself is GDI/CPU).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RenderBackend {
    /// Direct3D 12 (default; includes software WARP).
    #[default]
    Dx12,
    /// Vulkan.
    Vulkan,
    /// OpenGL (glow).
    OpenGl,
}

impl RenderBackend {
    pub const ALL: [RenderBackend; 3] = [
        RenderBackend::Dx12,
        RenderBackend::Vulkan,
        RenderBackend::OpenGl,
    ];

    /// Human-readable backend name (not translated).
    pub fn label(self) -> &'static str {
        match self {
            RenderBackend::Dx12 => "DX12",
            RenderBackend::Vulkan => "Vulkan",
            RenderBackend::OpenGl => "OpenGL",
        }
    }

    /// Stable identifier used in `config.json` and CLI arguments.
    #[allow(dead_code)]
    pub fn code(self) -> &'static str {
        match self {
            RenderBackend::Dx12 => "dx12",
            RenderBackend::Vulkan => "vulkan",
            RenderBackend::OpenGl => "opengl",
        }
    }
}

/// Overlay hotkeys and arrow-key nudge step.
///
/// Keys are stored as names (`F8`, `Left`, `A`, `Space`, …) so they are
/// easy to read in `config.json` and select in the interface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotkeyCfg {
    /// Show / hide the overlay.
    #[serde(default = "default_hotkey_toggle")]
    pub toggle_visible: String,
    /// Switch to the next preset from the library.
    #[serde(default = "default_hotkey_cycle")]
    pub cycle_preset: String,
    /// Arrow-key nudge step in arbitrary units.
    #[serde(default = "default_nudge_step")]
    pub nudge_step: f32,
}

impl Default for HotkeyCfg {
    fn default() -> Self {
        Self {
            toggle_visible: default_hotkey_toggle(),
            cycle_preset: default_hotkey_cycle(),
            nudge_step: default_nudge_step(),
        }
    }
}

impl HotkeyCfg {
    /// Normalizes values to valid ones: unknown keys are replaced with
    /// defaults, and the nudge step is clamped.
    pub fn normalize(&mut self) {
        let defaults = Self::default();
        if vk_code(&self.toggle_visible).is_none() {
            self.toggle_visible = defaults.toggle_visible.clone();
        }
        if vk_code(&self.cycle_preset).is_none() {
            self.cycle_preset = defaults.cycle_preset.clone();
        }
        self.nudge_step = if self.nudge_step.is_finite() {
            self.nudge_step.clamp(0.1, 100.0)
        } else {
            default_nudge_step()
        };
    }
}

/// Key name (`F8`, `Left`, `K`, `Space`, …) → WinAPI virtual key code (VK).
pub fn vk_code(name: &str) -> Option<u32> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let upper = name.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(number) = rest.parse::<u32>() {
            if (1..=24).contains(&number) {
                return Some(0x70 + number - 1);
            }
        }
    }
    let code = match upper.as_str() {
        "LEFT" | "ARROWLEFT" => 0x25,
        "UP" | "ARROWUP" => 0x26,
        "RIGHT" | "ARROWRIGHT" => 0x27,
        "DOWN" | "ARROWDOWN" => 0x28,
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "BACKSPACE" => 0x08,
        "INSERT" => 0x2D,
        "DELETE" => 0x2E,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "PAUSE" => 0x13,
        "SCROLLLOCK" => 0x91,
        _ => {
            let bytes = upper.as_bytes();
            if bytes.len() == 1
                && (bytes[0].is_ascii_uppercase() || bytes[0].is_ascii_digit())
            {
                return Some(bytes[0] as u32);
            }
            return None;
        }
    };
    Some(code)
}

/// WinAPI virtual key code → key name (reverse of [`vk_code`]).
#[allow(dead_code)]
pub fn vk_name(code: u32) -> Option<&'static str> {
    match code {
        0x25 => Some("Left"),
        0x26 => Some("Up"),
        0x27 => Some("Right"),
        0x28 => Some("Down"),
        0x20 => Some("Space"),
        0x09 => Some("Tab"),
        0x08 => Some("Backspace"),
        0x2D => Some("Insert"),
        0x2E => Some("Delete"),
        0x24 => Some("Home"),
        0x23 => Some("End"),
        0x21 => Some("PageUp"),
        0x22 => Some("PageDown"),
        0x13 => Some("Pause"),
        0x91 => Some("ScrollLock"),
        0x70..=0x87 => Some(match code {
            0x70 => "F1",
            0x71 => "F2",
            0x72 => "F3",
            0x73 => "F4",
            0x74 => "F5",
            0x75 => "F6",
            0x76 => "F7",
            0x77 => "F8",
            0x78 => "F9",
            0x79 => "F10",
            0x7A => "F11",
            0x7B => "F12",
            0x7C => "F13",
            0x7D => "F14",
            0x7E => "F15",
            0x7F => "F16",
            0x80 => "F17",
            0x81 => "F18",
            0x82 => "F19",
            0x83 => "F20",
            0x84 => "F21",
            0x85 => "F22",
            0x86 => "F23",
            _ => "F24",
        }),
        0x41..=0x5A => Some(match code {
            0x41 => "A",
            0x42 => "B",
            0x43 => "C",
            0x44 => "D",
            0x45 => "E",
            0x46 => "F",
            0x47 => "G",
            0x48 => "H",
            0x49 => "I",
            0x4A => "J",
            0x4B => "K",
            0x4C => "L",
            0x4D => "M",
            0x4E => "N",
            0x4F => "O",
            0x50 => "P",
            0x51 => "Q",
            0x52 => "R",
            0x53 => "S",
            0x54 => "T",
            0x55 => "U",
            0x56 => "V",
            0x57 => "W",
            0x58 => "X",
            0x59 => "Y",
            0x5A => "Z",
            _ => "A",
        }),
        0x30..=0x39 => Some(match code {
            0x30 => "0",
            0x31 => "1",
            0x32 => "2",
            0x33 => "3",
            0x34 => "4",
            0x35 => "5",
            0x36 => "6",
            0x37 => "7",
            0x38 => "8",
            _ => "9",
        }),
        _ => None,
    }
}

/// The whole configuration file: profiles, appearance, hotkeys, and updates.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    /// Name of the profile that was selected on the last exit.
    #[serde(default)]
    pub active_profile: String,
    /// All profiles by name. Names are non-empty and unique.
    #[serde(default)]
    pub profiles: HashMap<String, Crosshair>,
    /// Borderless Windowed game mode: the overlay is automatically centered
    /// on the screen. Missing in old configs — treated as enabled.
    #[serde(default = "default_borderless_windowed")]
    pub borderless_windowed: bool,
    /// Interface language (English by default).
    #[serde(default)]
    pub language: Language,
    /// Appearance theme (dark by default).
    #[serde(default)]
    pub theme: Theme,
    /// Overlay hotkeys.
    #[serde(default)]
    pub hotkeys: HotkeyCfg,
    /// Graphics backend for the settings window (DX12 by default).
    #[serde(default)]
    pub renderer: RenderBackend,
    /// Index of the library preset currently applied to the overlay, if any.
    /// Persisted so the same crosshair/preset is restored after exit or crash.
    #[serde(default)]
    pub active_preset: Option<usize>,
    /// Check for updates on startup.
    #[serde(default = "default_true")]
    pub auto_update_check: bool,
    /// When updates were last checked (local date and time).
    #[serde(default)]
    pub last_update_check: Option<String>,
    /// Whether the first launch has already happened: the window was shown, and all
    /// subsequent launches start directly in the system tray. Missing in old
    /// `config.json` files — treated as `false`, so the first launch of a new
    /// version shows the window and afterwards the app stays in the tray.
    #[serde(default)]
    pub first_run_complete: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut profiles = HashMap::new();
        profiles.insert(DEFAULT_PROFILE.to_owned(), Crosshair::default());
        Self {
            active_profile: DEFAULT_PROFILE.to_owned(),
            profiles,
            borderless_windowed: default_borderless_windowed(),
            language: Language::default(),
            theme: Theme::default(),
            hotkeys: HotkeyCfg::default(),
            renderer: RenderBackend::default(),
            active_preset: None,
            auto_update_check: true,
            last_update_check: None,
            first_run_complete: false,
        }
    }
}

impl AppConfig {
    /// Brings the config into a consistent state after reading or editing.
    ///
    /// If there are no profiles — creates `Default`. If the active profile is not
    /// in the list — picks the first one alphabetically. Hotkeys are validated
    /// for correct names.
    pub fn normalize(&mut self) {
        if self.profiles.is_empty() {
            *self = Self::default();
            return;
        }

        if !self.profiles.contains_key(&self.active_profile) {
            if let Some(first) = self.profiles.keys().min() {
                self.active_profile = first.clone();
            }
        }
        self.hotkeys.normalize();
        if self.active_preset == Some(usize::MAX) {
            self.active_preset = None;
        }
    }

    /// Settings of the active profile (or defaults if the profile is missing).
    pub fn active_crosshair(&self) -> Crosshair {
        self.profiles
            .get(&self.active_profile)
            .copied()
            .unwrap_or_default()
    }
}

/// Path to the configuration file.
pub fn config_path() -> Result<PathBuf> {
    let appdata = std::env::var("APPDATA").context(
        crate::i18n::t("the APPDATA environment variable is not set (Windows expected)"),
    )?;
    Ok(PathBuf::from(appdata)
        .join("crosshair-overlay")
        .join("config.json"))
}

/// Reads profiles from disk.
///
/// If the file does not exist — creates a default config and writes it immediately.
/// The old format (a bare `Crosshair`) is wrapped into the `Default` profile.
pub fn load_config() -> Result<AppConfig> {
    let path = config_path()?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let config = AppConfig::default();
            save_config(&config)?;
            return Ok(config);
        }
        Err(error) => {
            return Err(error)
                .with_context(|| crate::i18n::ru("could not read {}").replace("{}", &path.display().to_string()));
        }
    };

    parse_config(&text).with_context(|| {
        crate::i18n::ru("invalid file {}").replace("{}", &path.display().to_string())
    })
}

/// Saves profiles to disk, creating the directory if necessary.
pub fn save_config(config: &AppConfig) -> Result<()> {
    let path = config_path()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| {
            crate::i18n::ru("could not create the directory {}")
                .replace("{}", &dir.display().to_string())
        })?;
    }
    let text = serde_json::to_string_pretty(config).context("serialize config")?;
    fs::write(&path, text).with_context(|| {
        crate::i18n::ru("could not write {}").replace("{}", &path.display().to_string())
    })?;
    Ok(())
}

/// Parses JSON into [`AppConfig`], supporting the old format.
///
/// The presence of the `profiles` key unambiguously indicates the new format.
/// This way we cannot mistake it for the old `Crosshair`: all its fields are
/// optional, and serde could silently parse the new file as an empty crosshair.
fn parse_config(text: &str) -> Result<AppConfig> {
    let value: serde_json::Value = serde_json::from_str(text).context("invalid JSON")?;

    if value.get("profiles").is_some() {
        let mut config: AppConfig =
            serde_json::from_value(value).context("could not parse profiles")?;
        config.normalize();
        Ok(config)
    } else {
        let crosshair: Crosshair =
            serde_json::from_value(value).context("could not parse the old config")?;
        let mut profiles = HashMap::new();
        profiles.insert(DEFAULT_PROFILE.to_owned(), crosshair);
        let mut config = AppConfig {
            active_profile: DEFAULT_PROFILE.to_owned(),
            profiles,
            ..AppConfig::default()
        };
        config.normalize();
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_single_default_profile() {
        let config = AppConfig::default();
        assert_eq!(config.active_profile, DEFAULT_PROFILE);
        assert_eq!(config.profiles.len(), 1);
        assert_eq!(
            config.profiles.get(DEFAULT_PROFILE).copied(),
            Some(Crosshair::default())
        );
        assert_eq!(config.language, Language::English);
        assert_eq!(config.theme, Theme::Dark);
        assert!(config.auto_update_check);
        assert_eq!(config.hotkeys, HotkeyCfg::default());
    }

    #[test]
    fn old_single_crosshair_becomes_default_profile() {
        let json = r#"{
            "size": 30.0,
            "thickness": 7.0,
            "gap": 9.0,
            "color": [0, 255, 0, 255],
            "visible": true,
            "kind": "Cross"
        }"#;

        let config = parse_config(json).expect("old config must be readable");
        assert_eq!(config.active_profile, DEFAULT_PROFILE);
        assert_eq!(config.profiles.len(), 1);
        let crosshair = config.active_crosshair();
        assert_eq!(crosshair, Crosshair::default());
        assert_eq!(config.language, Language::English);
    }

    #[test]
    fn new_format_roundtrip() {
        let mut config = AppConfig::default();
        let second = Crosshair {
            rotation: 45.0,
            ..Crosshair::default()
        };
        config.profiles.insert("AWP".to_owned(), second);
        config.active_profile = "AWP".to_owned();
        config.language = Language::Russian;
        config.theme = Theme::Light;
        config.hotkeys.cycle_preset = "F7".to_owned();

        let json = serde_json::to_string(&config).expect("serialization");
        let parsed = parse_config(&json).expect("parse");
        assert_eq!(parsed.active_profile, "AWP");
        assert_eq!(parsed.profiles.len(), 2);
        assert_eq!(parsed.active_crosshair(), second);
        assert_eq!(parsed.language, Language::Russian);
        assert_eq!(parsed.theme, Theme::Light);
        assert_eq!(parsed.hotkeys.cycle_preset, "F7");
    }

    #[test]
    fn legacy_aim_fields_are_ignored() {
        let json = r#"{
            "active_profile": "Default",
            "profiles": { "Default": {"visible": true} },
            "hotkeys": { "toggle_visible": "F6", "cycle_preset": "F7", "aim": "F10", "nudge_step": 2.0 },
            "aim_preset": "AWP"
        }"#;
        let parsed = parse_config(json).expect("old config with aim fields must still parse");
        assert_eq!(parsed.hotkeys.toggle_visible, "F6");
        assert_eq!(parsed.hotkeys.cycle_preset, "F7");
        assert_eq!(parsed.hotkeys.nudge_step, 2.0);
    }

    #[test]
    fn missing_active_profile_falls_back_to_sorted_first() {
        let json = r#"{
            "active_profile": "nope",
            "profiles": {
                "Zulu": {"visible": true},
                "Alpha": {"visible": true}
            }
        }"#;

        let config = parse_config(json).expect("config must be readable");
        assert_eq!(config.active_profile, "Alpha");
        assert_eq!(config.theme, Theme::Dark);
        assert_eq!(config.language, Language::English);
    }

    #[test]
    fn empty_profiles_are_replaced_with_default() {
        let json = r#"{ "active_profile": "X", "profiles": {} }"#;
        let config = parse_config(json).expect("config must be readable");
        assert_eq!(config.active_profile, DEFAULT_PROFILE);
        assert_eq!(config.profiles.len(), 1);
    }

    #[test]
    fn missing_borderless_flag_defaults_to_enabled() {
        let json = r#"{
            "active_profile": "Default",
            "profiles": { "Default": {"visible": true} }
        }"#;
        let config = parse_config(json).expect("old config must be readable");
        assert!(config.borderless_windowed);
    }

    #[test]
    fn borderless_flag_roundtrip() {
        let mut config = AppConfig::default();
        assert!(config.borderless_windowed);
        config.borderless_windowed = false;

        let json = serde_json::to_string(&config).expect("serialization");
        let parsed = parse_config(&json).expect("parse");
        assert!(!parsed.borderless_windowed);
    }

    #[test]
    fn hotkey_names_map_to_virtual_keys_and_back() {
        assert_eq!(vk_code("F8"), Some(0x77));
        assert_eq!(vk_code("f10"), Some(0x79));
        assert_eq!(vk_code("Left"), Some(0x25));
        assert_eq!(vk_code("K"), Some(0x4B));
        assert_eq!(vk_code("7"), Some(0x37));
        assert_eq!(vk_code("Space"), Some(0x20));
        assert_eq!(vk_code("F25"), None);
        assert_eq!(vk_code(""), None);
        assert_eq!(vk_code("Nope"), None);
        for name in ["F1", "F8", "F12", "F24", "Left", "Up", "Right", "Down", "Space", "Tab", "Insert", "Delete", "Home", "End", "PageUp", "PageDown", "A", "Z", "0", "9"] {
            let code = vk_code(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(vk_name(code), Some(name), "roundtrip {name}");
        }
    }

    #[test]
    fn first_run_flag_is_false_for_new_and_old_configs_and_roundtrips() {
        assert!(!AppConfig::default().first_run_complete);
        let old = r#"{
            "active_profile": "Default",
            "profiles": { "Default": {"visible": true} }
        }"#;
        let parsed = parse_config(old).expect("old config");
        assert!(!parsed.first_run_complete, "old configs must show the window once");

        let mut config = AppConfig::default();
        config.first_run_complete = true;
        let json = serde_json::to_string(&config).expect("serialize");
        let parsed = parse_config(&json).expect("parse");
        assert!(parsed.first_run_complete);
    }

    #[test]
    fn renderer_and_active_preset_roundtrip() {
        let default = AppConfig::default();
        assert_eq!(default.renderer, RenderBackend::Dx12);
        assert_eq!(default.active_preset, None);

        for backend in RenderBackend::ALL {
            let mut config = AppConfig::default();
            config.renderer = backend;
            config.active_preset = Some(4);
            let json = serde_json::to_string(&config).expect("serialize");
            assert!(
                json.contains(&format!("\"renderer\":\"{}\"", backend.code())),
                "{json}"
            );
            let parsed = parse_config(&json).expect("parse");
            assert_eq!(parsed.renderer, backend);
            assert_eq!(parsed.active_preset, Some(4));
        }
    }

    #[test]
    fn old_config_defaults_to_dx12_and_clears_broken_active_preset() {
        let old = r#"{
            "active_profile": "Default",
            "profiles": { "Default": {"visible": true} }
        }"#;
        let parsed = parse_config(old).expect("old config");
        assert_eq!(parsed.renderer, RenderBackend::Dx12);
        assert_eq!(parsed.active_preset, None);

        let broken = r#"{
            "active_profile": "Default",
            "profiles": { "Default": {"visible": true} },
            "active_preset": 18446744073709551615
        }"#;
        let parsed = parse_config(broken).expect("broken preset index");
        assert_eq!(parsed.active_preset, None);
    }

    #[test]
    fn normalize_repairs_broken_hotkeys() {
        let mut cfg = HotkeyCfg {
            toggle_visible: "Nope".to_owned(),
            cycle_preset: "F7".to_owned(),
            nudge_step: f32::NAN,
        };
        cfg.normalize();
        assert_eq!(cfg.toggle_visible, "F8");
        assert_eq!(cfg.cycle_preset, "F7");
        assert_eq!(cfg.nudge_step, 1.0);
    }
}
