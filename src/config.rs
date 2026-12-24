//! Загрузка и сохранение настроек OverHUD в `%APPDATA%\crosshair-overlay\config.json`.
//!
//! В файле хранится [`AppConfig`] — набор именованных профилей, имя активного
//! профиля, режим игры, язык, тема, горячие клавиши и параметры проверки
//! обновлений. Старый формат (один `Crosshair` без обёртки) по-прежнему
//! читается: при загрузке он автоматически превращается в профиль `Default`.

use crate::crosshair::Crosshair;
use crate::i18n::Language;
use crate::theme::Theme;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

/// Имя профиля, который создаётся при первом запуске и при миграции.
pub const DEFAULT_PROFILE: &str = "Default";

/// Режим Borderless Windowed включён по умолчанию: он рекомендуется для
/// корректной работы оверлея. Используется и как `serde(default)` для старых
/// `config.json`, где поля ещё не было.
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

fn default_hotkey_aim() -> String {
    "F10".to_owned()
}

fn default_nudge_step() -> f32 {
    1.0
}

/// Горячие клавиши оверлея и шаг сдвига стрелками.
///
/// Клавиши хранятся именами (`F8`, `Left`, `A`, `Space`, …), чтобы их было
/// удобно читать в `config.json` и выбирать в интерфейсе.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotkeyCfg {
    /// Показать / скрыть оверлей.
    #[serde(default = "default_hotkey_toggle")]
    pub toggle_visible: String,
    /// Переключить пресет на следующий из библиотеки.
    #[serde(default = "default_hotkey_cycle")]
    pub cycle_preset: String,
    /// Режим прицеливания (ADS): сжатие прицела и смена пресета.
    #[serde(default = "default_hotkey_aim")]
    pub aim: String,
    /// Шаг сдвига стрелками в условных единицах.
    #[serde(default = "default_nudge_step")]
    pub nudge_step: f32,
}

impl Default for HotkeyCfg {
    fn default() -> Self {
        Self {
            toggle_visible: default_hotkey_toggle(),
            cycle_preset: default_hotkey_cycle(),
            aim: default_hotkey_aim(),
            nudge_step: default_nudge_step(),
        }
    }
}

impl HotkeyCfg {
    /// Приводит значения к допустимым: неизвестные клавиши заменяются
    /// значениями по умолчанию, шаг сдвига ограничивается.
    pub fn normalize(&mut self) {
        let defaults = Self::default();
        if vk_code(&self.toggle_visible).is_none() {
            self.toggle_visible = defaults.toggle_visible.clone();
        }
        if vk_code(&self.cycle_preset).is_none() {
            self.cycle_preset = defaults.cycle_preset.clone();
        }
        if vk_code(&self.aim).is_none() {
            self.aim = defaults.aim.clone();
        }
        self.nudge_step = if self.nudge_step.is_finite() {
            self.nudge_step.clamp(0.1, 100.0)
        } else {
            default_nudge_step()
        };
    }
}

/// Имя клавиши (`F8`, `Left`, `K`, `Space`, …) → виртуальный код WinAPI (VK).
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

/// Виртуальный код WinAPI → имя клавиши (обратное к [`vk_code`]).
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

/// Весь файл конфигурации: профили, оформление, горячие клавиши и обновления.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    /// Имя профиля, который был выбран при последнем выходе.
    #[serde(default)]
    pub active_profile: String,
    /// Все профили по именам. Имена непустые и уникальные.
    #[serde(default)]
    pub profiles: HashMap<String, Crosshair>,
    /// Режим игры Borderless Windowed: оверлей автоматически центрируется
    /// на экране. В старых конфигах поля нет — считается включённым.
    #[serde(default = "default_borderless_windowed")]
    pub borderless_windowed: bool,
    /// Язык интерфейса (по умолчанию английский).
    #[serde(default)]
    pub language: Language,
    /// Тема оформления (по умолчанию тёмная).
    #[serde(default)]
    pub theme: Theme,
    /// Горячие клавиши оверлея.
    #[serde(default)]
    pub hotkeys: HotkeyCfg,
    /// Имя пресета из библиотеки, который включается в режиме прицеливания.
    #[serde(default)]
    pub aim_preset: Option<String>,
    /// Проверять обновления при запуске.
    #[serde(default = "default_true")]
    pub auto_update_check: bool,
    /// Когда последний раз проверялись обновления (локальные дата и время).
    #[serde(default)]
    pub last_update_check: Option<String>,
    /// Первый запуск уже состоялся: окно показывалось, а все следующие
    /// запуски стартуют сразу в системном трее. В старых `config.json` поля
    /// нет — считается `false`, поэтому первый запуск новой версии покажет
    /// окно, а дальше приложение уйдёт в трей.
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
            aim_preset: None,
            auto_update_check: true,
            last_update_check: None,
            first_run_complete: false,
        }
    }
}

impl AppConfig {
    /// Приводит конфиг в согласованное состояние после чтения или правки.
    ///
    /// Если профилей нет — создаёт `Default`. Если активного профиля нет
    /// в списке — выбирает первый по алфавиту. Горячие клавиши проверяются
    /// на корректность имён.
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
    }

    /// Настройки активного профиля (или дефолтные, если профиль пропал).
    pub fn active_crosshair(&self) -> Crosshair {
        self.profiles
            .get(&self.active_profile)
            .copied()
            .unwrap_or_default()
    }
}

/// Путь к файлу конфигурации.
pub fn config_path() -> Result<PathBuf> {
    let appdata = std::env::var("APPDATA").context(
        crate::i18n::t("the APPDATA environment variable is not set (Windows expected)"),
    )?;
    Ok(PathBuf::from(appdata)
        .join("crosshair-overlay")
        .join("config.json"))
}

/// Читает профили с диска.
///
/// Если файла нет — создаёт конфиг по умолчанию и сразу записывает его.
/// Старый формат (просто `Crosshair`) оборачивается в профиль `Default`.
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

/// Сохраняет профили на диск, создавая каталог при необходимости.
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

/// Разбирает JSON в [`AppConfig`], поддерживая старый формат.
///
/// Наличие ключа `profiles` однозначно указывает на новый формат. Так мы не
/// перепутаем его со старым `Crosshair`: у того все поля необязательные, и
/// serde мог бы молча разобрать новый файл как пустой прицел.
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

        let config = parse_config(json).expect("старый конфиг должен читаться");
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
        config.aim_preset = Some("AWP".to_owned());

        let json = serde_json::to_string(&config).expect("сериализация");
        let parsed = parse_config(&json).expect("разбор");
        assert_eq!(parsed.active_profile, "AWP");
        assert_eq!(parsed.profiles.len(), 2);
        assert_eq!(parsed.active_crosshair(), second);
        assert_eq!(parsed.language, Language::Russian);
        assert_eq!(parsed.theme, Theme::Light);
        assert_eq!(parsed.hotkeys.cycle_preset, "F7");
        assert_eq!(parsed.aim_preset.as_deref(), Some("AWP"));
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

        let config = parse_config(json).expect("конфиг должен читаться");
        assert_eq!(config.active_profile, "Alpha");
        assert_eq!(config.theme, Theme::Dark);
        assert_eq!(config.language, Language::English);
    }

    #[test]
    fn empty_profiles_are_replaced_with_default() {
        let json = r#"{ "active_profile": "X", "profiles": {} }"#;
        let config = parse_config(json).expect("конфиг должен читаться");
        assert_eq!(config.active_profile, DEFAULT_PROFILE);
        assert_eq!(config.profiles.len(), 1);
    }

    #[test]
    fn missing_borderless_flag_defaults_to_enabled() {
        let json = r#"{
            "active_profile": "Default",
            "profiles": { "Default": {"visible": true} }
        }"#;
        let config = parse_config(json).expect("старый конфиг должен читаться");
        assert!(config.borderless_windowed);
    }

    #[test]
    fn borderless_flag_roundtrip() {
        let mut config = AppConfig::default();
        assert!(config.borderless_windowed);
        config.borderless_windowed = false;

        let json = serde_json::to_string(&config).expect("сериализация");
        let parsed = parse_config(&json).expect("разбор");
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
    fn normalize_repairs_broken_hotkeys() {
        let mut cfg = HotkeyCfg {
            toggle_visible: "Nope".to_owned(),
            cycle_preset: "F7".to_owned(),
            aim: "".to_owned(),
            nudge_step: f32::NAN,
        };
        cfg.normalize();
        assert_eq!(cfg.toggle_visible, "F8");
        assert_eq!(cfg.cycle_preset, "F7");
        assert_eq!(cfg.aim, "F10");
        assert_eq!(cfg.nudge_step, 1.0);
    }
}
