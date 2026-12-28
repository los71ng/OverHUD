//! OverHUD interface localization: English (default) and Russian.
//!
//! The approach is simple: the UI code uses an English string, and [`t`]
//! returns its Russian translation if Russian is selected. If there is no
//! translation — the English original is returned, so the interface never
//! has "holes".

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

/// Interface language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Russian,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::Russian];

    /// The name of the language in that language (not translated).
    pub fn native_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Russian => "Русский",
        }
    }

    #[allow(dead_code)]
    pub fn code(self) -> &'static str {
        match self {
            Language::English => "EN",
            Language::Russian => "RU",
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Sets the current interface language.
pub fn set_language(language: Language) {
    CURRENT.store(
        match language {
            Language::English => 0,
            Language::Russian => 1,
        },
        Ordering::Relaxed,
    );
}

/// Current interface language.
pub fn language() -> Language {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Language::Russian
    } else {
        Language::English
    }
}

/// Translates the English string `en` into the current interface language.
pub fn t(en: &'static str) -> &'static str {
    match language() {
        Language::English => en,
        Language::Russian => ru(en),
    }
}

/// Translates a string with substitutions: `tf("... {}", &[&value])`.
///
/// `{}` placeholders are replaced in order; extra arguments are ignored,
/// missing ones remain empty. Needed so formatting works for both the
/// English original and a Russian translation with a different word order.
pub fn tf(en: &'static str, args: &[&str]) -> String {
    let template = t(en);
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    let mut index = 0;
    while let Some(pos) = rest.find("{}") {
        out.push_str(&rest[..pos]);
        if let Some(arg) = args.get(index) {
            out.push_str(arg);
        }
        index += 1;
        rest = &rest[pos + 2..];
    }
    out.push_str(rest);
    out
}

/// Translates a string (for strings without parameters) into the current language.
pub fn ru(en: &str) -> &str {
    match en {
        // --- Navigation and top bar -----------------------------------------
        "My Library" => "Моя библиотека",
        "Designer" => "Редактор",
        "Settings" => "Настройки",
        "Overlay" => "Оверлей",
        "Hide overlay" => "Скрыть оверлей",
        "Show overlay" => "Показать оверлей",
        "Open OverHUD" => "Открыть OverHUD",
        "Open hotkey settings" => "Настроить горячие клавиши",
        "Restart" => "Перезапустить",
        "Exit" => "Выход",
        // --- Tray: active crosshair name ------------------------------------
        "Current crosshair: {}" => "Текущий прицел: {}",
        "Custom crosshair" => "Пользовательский прицел",
        "Default crosshair" => "Стандартный прицел",
        "Copy" => "Копировать",
        "Import" => "Импорт",
        "Show / hide overlay" => "Показать / скрыть оверлей",
        "EN" => "EN",
        "RU" => "RU",

        // --- Library --------------------------------------------------------
        "{} saved" => "{} сохранено",
        "Saved crosshairs: preview, date, Use / Edit / Export / Delete."
            => "Сохранённые прицелы: превью, дата, Use / Edit / Export / Delete.",
        "Library is empty" => "Библиотека пуста",
        "Open Designer, tune your crosshair and press Save to Library."
            => "Открой Designer, настрой прицел и нажми Save to Library.",
        "Open Designer" => "Открыть редактор",
        "ACTIVE" => "АКТИВЕН",
        "Preset" => "Пресет",
        "Saved crosshair" => "Сохранённый прицел",
        "Created {}" => "Создан {}",
        "cross" => "крест",
        "T-cross" => "Т-крест",
        "dot" => "точка",
        "ring" => "кольцо",
        "art" => "рисунок",
        "empty" => "пусто",
        "{} · {}% · bright {}%" => "{} · {}% · ярк. {}%",
        "Use" => "Использовать",
        "Edit" => "Изменить",
        "Export" => "Экспорт",
        "Delete" => "Удалить",
        "Export «{}»" => "Экспорт «{}»",
        "crosshair parameters copied to clipboard as JSON"
            => "параметры прицела скопированы в буфер обмена (JSON)",
        "crosshair parameters, name and dates copied to clipboard as JSON"
            => "параметры прицела, название и даты скопированы в буфер обмена (JSON)",
        "Created {} · Modified {}" => "Создан {} · Изменён {}",
        "No parameters yet — open Designer and save a crosshair."
            => "Пока нет параметров — откройте редактор и сохраните прицел.",

        // --- Editor ---------------------------------------------------------
        "Changes are applied to the overlay live. Save the crosshair to the library so you don't lose it."
            => "Изменения сразу видны на оверлее. Сохраните прицел в библиотеку, чтобы не потерять.",
        "Crosshair" => "Прицел",
        "Simple" => "Простой",
        "Advanced" => "Расширенный",
        "Extended" => "Расширенный",
        "Simple mode: shape, size and color in a few clicks"
            => "Простой режим: форма, размер и цвет в несколько движений",
        "Advanced mode: all layers, rays, offset, rotation and drawing"
            => "Расширенный режим: все слои, лучи, смещение, поворот и рисование",
        "Shape" => "Форма",
        "Cross" => "Крест",
        "T-Cross" => "Т-крест",
        "Dot" => "Точка",
        "Ring" => "Кольцо",
        "Art" => "Рисунок",
        "Ray length" => "Длина лучей",
        "Thickness" => "Толщина",
        "Gap from center" => "Зазор от центра",
        "Radius" => "Радиус",
        "Pixel size" => "Размер пикселя",
        "Layers" => "Слои",
        "Vector" => "Вектор",
        "Raster" => "Растр",
        "Cross layer" => "Слой креста",
        "Ring layer" => "Слой кольца",
        "Center dot" => "Точка в центре",
        "Pixel art" => "Пиксель-арт",
        "Select a layer above to edit its properties."
            => "Выберите слой выше, чтобы редактировать его свойства.",
        "Rays: checkbox shows the ray, slider sets its length"
            => "Лучи: галочка — показывать, ползунок — длина",
        "Shape of the cross" => "Форма креста",
        "Top" => "Верх",
        "Bottom" => "Низ",
        "Left" => "Лево",
        "Right" => "Право",
        "Round caps" => "Скруглённые концы",
        "Cross color" => "Цвет креста",
        "Dot color" => "Цвет точки",
        "Ring color" => "Цвет кольца",
        "Art color" => "Цвет рисунка",
        "Position" => "Положение",
        "Offset X" => "Смещение по X",
        "Offset Y" => "Смещение по Y",
        "Rotation" => "Поворот",
        "In Borderless Windowed mode the offset is not applied — the crosshair always stays in the center of the screen."
            => "В режиме Borderless Windowed смещение не применяется — прицел всегда в центре экрана.",
        "Color & look" => "Цвет и вид",
        "Color" => "Цвет",
        "Opacity" => "Прозрачность",
        "Brightness" => "Яркость",
        "Brightness 100 % — the picked color as is; lower — darker, higher — lighter."
            => "Яркость 100 % — выбранный цвет без изменений; ниже — темнее, выше — светлее.",
        "Bloom" => "Bloom",
        "Bloom adds a soft glow around the crosshair; 0 % turns it off."
            => "Bloom добавляет мягкое свечение вокруг прицела; 0 % — выключено.",
        "Outline" => "Обводка",
        "Outline color" => "Цвет обводки",
        "Outline thickness" => "Толщина обводки",
        "Save to Library" => "В библиотеку",
        "Reset" => "Сброс",
        "Crosshair reset to defaults" => "Прицел сброшен к значениям по умолчанию",
        "Changes are applied to the overlay immediately; press Save to Library to keep the preset."
            => "Изменения сразу применяются к оверлею; в библиотеку пресет попадает по кнопке «В библиотеку».",
        "Changes are applied to the overlay immediately; press Save to update the preset or Save to Library to create a new one."
            => "Изменения сразу применяются к оверлею; нажмите «Сохранить», чтобы обновить пресет, или «В библиотеку», чтобы создать новый.",
        "Preview · ×{} · 1 unit = 1 px at 1080p"
            => "Превью · ×{} · 1 у.е. = 1 px при 1080p",
        "Brush" => "Кисть",
        "Eraser" => "Ластик",
        "Symmetry" => "Симметрия",
        "Mirror" => "Отразить",
        "Clear" => "Очистить",
        "LMB — draw, RMB — erase. Symmetry mirrors the stroke on both axes."
            => "ЛКМ — рисовать, ПКМ — стирать. Симметрия отражает штрих по обеим осям.",

        // --- Animation ------------------------------------------------------
        "Animation" => "Анимация",
        "Gap" => "Разлёт",
        "Duration" => "Длительность",
        "ms" => "мс",
        "Animation is stored with the crosshair and works on the overlay. Click the preview to test it."
            => "Анимация хранится вместе с прицелом и работает на оверлее. Нажмите на превью, чтобы проверить её.",
        "%" => "%",
        " u" => " у.е.",

        // --- Settings -------------------------------------------------------
        "Overlay options, scaling, hotkeys, updates and reset."
            => "Параметры оверлея, масштабирование, горячие клавиши, обновления и сброс.",
        "Game mode" => "Режим игры",
        "Borderless Windowed (recommended)" => "Borderless Windowed (рекомендуется)",
        "For the overlay to display correctly, run the game in Borderless Windowed mode. In this mode the crosshair always stays exactly in the center of the screen and the offset from Designer is not applied."
            => "Для корректного отображения оверлея запустите игру в режиме 'Оконный без рамки' (Borderless Windowed). В этом режиме прицел всегда находится точно в центре экрана, а смещение из Designer не применяется.",
        "Borderless Windowed mode enabled" => "Режим Borderless Windowed включён",
        "Borderless Windowed mode disabled" => "Режим Borderless Windowed выключен",
        "Scaling & resolution" => "Масштабирование и разрешение",
        "Main monitor: {} × {}" => "Основной монитор: {} × {}",
        "1 unit = {} px on this screen · 1 px at 1080p"
            => "1 у.е. = {} px на этом экране · при 1080p 1 у.е. = 1 px",
        "Could not read monitor information" => "Не удалось определить параметры монитора",
        "The crosshair scales with the screen height and is centered on the physical center of the monitor. Standard, non-standard and custom resolutions are supported; when the resolution changes, the overlay recalculates automatically."
            => "Прицел масштабируется пропорционально высоте экрана и центрируется по физическому центру монитора. Поддерживаются стандартные, нестандартные и кастомные разрешения; при смене разрешения оверлей пересчитывается автоматически.",
        "The overlay is drawn through GDI (CPU) and does not depend on the graphics card; the settings window uses the selected renderer (DX12, Vulkan or OpenGL) with an automatic fallback to OpenGL."
            => "Оверлей рисуется через GDI (CPU) и не зависит от видеокарты; окно настроек использует выбранный рендерер (DX12, Vulkan или OpenGL) с автоматическим откатом на OpenGL.",
        "Renderer" => "Рендерер",
        "Graphics backend" => "Графический бэкенд",
        "The renderer is used by the settings window. DX12 works on most Windows 10/11 systems; Vulkan can help on some drivers; OpenGL is the most compatible fallback. Restart OverHUD to apply. If the selected renderer is unavailable, OverHUD automatically falls back to OpenGL."
            => "Рендерер используется окном настроек. DX12 работает в большинстве систем Windows 10/11; Vulkan может помочь на некоторых драйверах; OpenGL — самый совместимый запасной вариант. Перезапустите OverHUD, чтобы применить выбор. Если выбранный рендерер недоступен, OverHUD автоматически переключится на OpenGL.",
        "Renderer changed. Restart OverHUD to apply."
            => "Рендерер изменён. Перезапустите OverHUD, чтобы применить.",
        "Restart OverHUD to apply the selected renderer."
            => "Перезапустите OverHUD, чтобы применить выбранный рендерер.",
        // --- Crosshair position mode ----------------------------------------
        "Crosshair position" => "Положение прицела",
        "Place the crosshair anywhere on the screen. Position mode shrinks this window into a small bar at the top: move the mouse to move the crosshair, or type exact X and Y coordinates in screen pixels, then press Save. Reset returns the crosshair to the screen centre."
            => "Поставьте прицел в любое место экрана. В режиме положения окно сворачивается в небольшую панель сверху: двигайте мышь — прицел следует за курсором, либо введите точные координаты X и Y в пикселях экрана и нажмите «Сохранить». «Сброс» возвращает прицел в центр экрана.",
        "Borderless Windowed mode keeps the crosshair in the centre. Saving a position turns Borderless Windowed mode off."
            => "Режим Borderless Windowed удерживает прицел в центре. Сохранение положения выключает Borderless Windowed.",
        "Change position" => "Изменить положение",
        "Screen: {} × {} px" => "Экран: {} × {} px",
        "Move the mouse to place the crosshair. Over this bar the crosshair stays still; you can also type exact X and Y coordinates in screen pixels."
            => "Двигайте мышью, чтобы поставить прицел. Когда курсор на этой панели, прицел стоит на месте; также можно ввести точные координаты X и Y в пикселях экрана.",
        "Position saved: X {}, Y {} px" => "Положение сохранено: X {}, Y {} px",
        "Hotkeys" => "Горячие клавиши",
        "Hide / show overlay" => "Показать / скрыть оверлей",
        "Next preset" => "Следующий пресет",
        "Arrows nudge the crosshair by the step in abstract units. Nudging works only outside Borderless Windowed mode."
            => "Стрелки сдвигают прицел на шаг в условных единицах. Сдвиг работает только вне режима Borderless Windowed.",
        "None" => "Нет",
        "Press a key…" => "Нажмите клавишу…",
        "Click a key button and press the new key. Esc cancels."
            => "Нажмите на кнопку с клавишей и введите новую. Esc — отмена.",
        "Hotkey «{}» registered" => "Горячая клавиша «{}» назначена",
        "Hotkey «{}» is busy or invalid — another key is used or the key is skipped"
            => "Клавиша «{}» занята или недопустима — используется другая или клавиша пропущена",
        "Hotkeys are applied to the overlay immediately." => "Горячие клавиши применяются к оверлею сразу.",
        "Appearance" => "Оформление",
        "Theme" => "Тема",
        "Light" => "Светлая",
        "Dark" => "Тёмная",
        "Language" => "Язык",
        "Updates" => "Обновления",
        "Current version: v{}" => "Текущая версия: v{}",
        "Check for updates" => "Проверить обновления",
        "Checking for updates…" => "Проверка обновлений…",
        "You are up to date (v{})." => "У вас последняя версия (v{}).",
        "Update available: v{} — open the release page." => "Доступно обновление: v{} — откройте страницу релиза.",
        "Update check failed: {}" => "Не удалось проверить обновления: {}",
        "Check automatically on startup" => "Проверять автоматически при запуске",
        "Last checked: {}" => "Последняя проверка: {}",
        "Never" => "Никогда",
        "Auto-update check is disabled." => "Автопроверка обновлений отключена.",
        "Update available: v{} — download and install it right here."
            => "Доступно обновление: v{} — его можно скачать и установить прямо здесь.",
        "open Settings to download and install it"
            => "откройте «Настройки», чтобы скачать и установить его",
        "Download v{}" => "Скачать v{}",
        "Downloads the setup installer and installs the update automatically"
            => "Скачивает установщик и автоматически устанавливает обновление",
        "Downloading update v{}…" => "Загрузка обновления v{}…",
        "{} of {} MB" => "{} из {} МБ",
        "{} MB received" => "получено {} МБ",
        "Installing update v{}… OverHUD will restart automatically."
            => "Установка обновления v{}… OverHUD автоматически перезапустится.",
        "Update download failed: {}" => "Не удалось скачать обновление: {}",
        "This release has no setup installer to download"
            => "В этом релизе нет установщика для скачивания",
        "Could not download the update" => "Не удалось скачать обновление",
        "the update download thread stopped"
            => "поток загрузки обновления остановился",
        "Could not start the update installer"
            => "Не удалось запустить установщик обновления",
        "Danger zone" => "Опасная зона",
        "Reset all settings" => "Сбросить все настройки",
        "Resets the crosshair and overlay options to defaults; saved presets in My Library are kept."
            => "Сбрасывает прицел и параметры оверлея к значениям по умолчанию; сохранённые пресеты в My Library остаются.",
        "Settings reset" => "Настройки сброшены",
        "crosshair and overlay options are back to defaults"
            => "прицел и параметры оверлея возвращены к значениям по умолчанию",

        // --- Dialogs --------------------------------------------------------
        "Preset name" => "Название пресета",
        "e.g. Neon Cross" => "Например, Neon Cross",
        "All crosshair parameters are saved: layers, rays, color, brightness, outline, offset, rotation, animation and pixel art."
            => "Сохраняются все параметры прицела: слои, лучи, цвет, яркость, обводка, смещение, поворот, анимация и рисунок.",
        "Save" => "Сохранить",
        "Cancel" => "Отмена",
        "Close" => "Закрыть",
        "Apply" => "Применить",
        "Export crosshair" => "Экспорт прицела",
        "Clipboard is unavailable" => "Буфер обмена недоступен",
        "Copy the parameters manually (Ctrl+C):" => "Скопируйте параметры вручную (Ctrl+C):",
        "Copy again" => "Копировать ещё раз",
        "Import crosshair parameters" => "Импорт параметров прицела",
        "Paste the parameters copied with the Export button (JSON). Old presets and Share links (?d=…) are supported too. The imported crosshair is added to My Library and applied to the overlay."
            => "Вставьте параметры, скопированные кнопкой «Экспорт» (JSON). Старые пресеты и ссылки Share (?d=…) тоже поддерживаются. Импортированный прицел добавляется в «Мою библиотеку» и применяется к оверлею.",
        "Paste from clipboard" => "Вставить из буфера",
        "Ctrl+Enter — apply" => "Ctrl+Enter — применить",
        "Could not paste: {}" => "Не удалось вставить: {}",
        "Paste crosshair parameters" => "Вставьте параметры прицела",
        "Insert crosshair parameters" => "Вставьте параметры прицела",
        "Could not recognize crosshair parameters" => "Не удалось распознать параметры прицела",
        "Imported crosshair" => "Импортированный прицел",
        "Untitled" => "Без названия",

        // --- Notifications --------------------------------------------------
        "Overlay enabled" => "Оверлей включён",
        "Overlay hidden" => "Оверлей скрыт",
        "Could not save settings" => "Не удалось сохранить настройки",
        "Crosshair parameters copied" => "Параметры прицела скопированы",
        "only the crosshair settings are in the clipboard — paste them into Import"
            => "в буфере только настройки прицела — их можно вставить в Import",
        "crosshair settings, name and dates are in the clipboard — paste them into Import"
            => "в буфере настройки прицела, его название и даты — их можно вставить в Import",
        "Could not copy: {}" => "Не удалось скопировать: {}",
        "Could not save the library: {}" => "Не удалось сохранить библиотеку: {}",
        "changes saved to the preset" => "изменения сохранены в пресет",
        "Could not restart OverHUD" => "Не удалось перезапустить OverHUD",
        "Edit «{}»" => "Редактирование «{}»",
        "preset loaded into Designer and applied to the overlay"
            => "пресет загружен в редактор и применён к оверлею",
        "Using «{}»" => "Активен «{}»",
        "crosshair applied to the overlay" => "прицел применён к оверлею",
        "{} deleted from My Library" => "«{}» удалён из My Library",
        "Saved «{}»" => "Сохранён «{}»",
        "preset added to My Library" => "пресет добавлен в библиотеку",
        "Imported «{}»" => "Импортирован «{}»",
        "added to My Library and applied to the overlay"
            => "добавлен в библиотеку и применён к оверлею",
        "parameters applied and shown on the overlay"
            => "параметры применены и сразу показаны на оверлее",
        "Preset «{}» selected by hotkey" => "Пресет «{}» выбран горячей клавишей",
        "Update available: v{}" => "Доступно обновление: v{}",
        "open the release page: {}" => "откройте страницу релиза: {}",
        "You are up to date" => "У вас последняя версия",
        "Update check failed" => "Не удалось проверить обновления",

        // --- Errors/service -------------------------------------------------
        "unknown type «{}»" => "неизвестный тип «{}»",
        "color must have four RGBA channels" => "цвет должен содержать четыре канала RGBA",
        "could not parse the crosshair" => "не удалось разобрать прицел",
        "could not parse the old preset" => "не удалось разобрать старый пресет",
        "the APPDATA environment variable is not set (Windows expected)"
            => "переменная окружения APPDATA не задана (ожидается Windows)",
        "could not create the directory {}" => "не удалось создать каталог {}",
        "could not write {}" => "не удалось записать {}",
        "could not read {}" => "не удалось прочитать {}",
        "could not replace {}" => "не удалось заменить {}",
        "could not write the starting library" => "не удалось записать стартовую библиотеку",
        "invalid file {}" => "некорректный файл {}",
        "a JSON array of crosshairs was expected" => "ожидался JSON-массив прицелов",
        "crosshair #{}" => "прицел №{}",
        "could not serialize the library" => "не удалось сериализовать библиотеку",
        "could not serialize the crosshair parameters" => "не удалось сериализовать параметры прицела",
        "could not parse the crosshair parameters" => "не удалось разобрать параметры прицела",
        "JSON does not look like crosshair parameters" => "JSON не похож на параметры прицела",
        "JSON does not look like the old crosshair parameters" => "JSON не похож на старые параметры прицела",
        "invalid base64 character «{}»" => "недопустимый символ base64 «{}»",
        "base64 code length is invalid" => "длина кода base64 некорректна",
        "the code is damaged: the content is not JSON text" => "код повреждён: внутри не текст JSON",
        "the code is empty" => "код пуст",
        "could not open the clipboard" => "не удалось открыть буфер обмена",
        "could not write to the clipboard" => "не удалось записать в буфер обмена",
        "there is no text in the clipboard" => "в буфере обмена нет текста",
        "could not send settings to the overlay: {}" => "не удалось отправить настройки в оверлей: {}",
        "could not save config.json: {}" => "не удалось сохранить config.json: {}",
        "could not save config.json on exit: {}" => "не удалось сохранить config.json при выходе: {}",
        // --- Additional interface strings ------------------------------------
        "Insert" => "Вставить",
        "Dot radius" => "Радиус точки",
        "Game mode: Borderless Windowed (recommended)"
            => "Режим игры: Borderless Windowed (рекомендуется)",
        "The clipboard is still unavailable: {}" => "Буфер всё ещё недоступен: {}",
        "starting set" => "стартовый набор",
        "settings" => "настройки",
        "overlay" => "оверлей",
        "config" => "конфигурация",
        "The screenshot was copied to the clipboard as JSON" => "Параметры прицела скопированы в буфер обмена (JSON)",
        "Export button copies the crosshair parameters to the clipboard as JSON; Import pastes them back."
            => "Кнопка Export копирует параметры прицела в буфер обмена как JSON; Import вставляет их обратно.",
        "Profile" => "Профиль",
        "PREVIEW" => "ПРЕВЬЮ",
        "REAL-TIME PREVIEW" => "ЖИВОЕ ПРЕВЬЮ",
        "Import image" => "Импорт картинки",
        "Auto-scale" => "Автомасштабирование",
        "Remove background" => "Убрать фон",
        "Import a picture and it becomes a 32×32 pixel-art crosshair. Remove background makes a plain background transparent; Auto-scale fits it to a comfortable size."
            => "Импортируйте картинку — она превратится в пиксель-арт прицел 32×32. «Убрать фон» делает однотонный фон прозрачным, «Автомасштабирование» подбирает удобный размер.",
        "Image imported" => "Картинка импортирована",
        "Could not import the image: {}" => "Не удалось импортировать картинку: {}",
        "Choose an image" => "Выберите картинку",
        "file dialog error: {}" => "ошибка диалога выбора файла: {}",
        "could not read the image file: {}" => "не удалось прочитать файл картинки: {}",
        "could not decode the image" => "не удалось декодировать картинку",
        "the image has no visible pixels" => "на картинке нет видимых пикселей",
        "Vector layers" => "Векторные слои",
        "Raster layers" => "Растровые слои",
        "No raster layers yet. Enable Pixel art to draw a 32×32 sprite."
            => "Растровых слоёв пока нет. Включите «Пиксель-арт», чтобы нарисовать спрайт 32×32.",
        "Pixel art (raster)" => "Пиксель-арт (растр)",
        "Cross / T-Cross, dot and ring are vector primitives. Pixel art is a 32×32 raster layer drawn on top of vectors (the center dot stays above everything)."
            => "Крест / Т-крест, точка и кольцо — векторные примитивы. Пиксель-арт — растровый слой 32×32, который рисуется поверх вектора (точка в центре остаётся выше всех).",
        "Shape of the cross: Cross has four rays, T-Cross is a solid bar through the center with the stem pointing down."
            => "Форма креста: «Крест» — четыре луча, «Т-крест» — сплошная перекладина через центр и ножка, направленная вниз.",
        "Press a key" => "Нажмите клавишу",
        "Click a key button, then press the new key. Esc cancels."
            => "Нажмите на кнопку с клавишей, затем введите новую. Esc — отмена.",
        "Press a key… (Esc to cancel)" => "Нажмите клавишу… (Esc — отмена)",
        "Hide / show overlay hotkey" => "Горячая клавиша показать / скрыть оверлей",
        "Next preset hotkey" => "Горячая клавиша следующего пресета",
        "Arrows" => "Стрелки",
        "Arrow keys" => "Стрелки",
        "Nudge step (units)" => "Шаг сдвига (у.е.)",
        "Hotkeys are applied to the overlay immediately. Arrow keys nudge the crosshair by the step when Borderless Windowed is off."
            => "Горячие клавиши применяются к оверлею сразу. Стрелки сдвигают прицел на шаг, когда Borderless Windowed выключен.",
        "Theme and language" => "Тема и язык",
        "Switch theme" => "Сменить тему",
        "Switch language" => "Сменить язык",
        "Open release page" => "Открыть страницу релиза",
        "The update check uses GitHub Releases over HTTPS (WinHTTP). If the network is unavailable, OverHUD keeps working and shows the error here."
            => "Проверка обновлений использует GitHub Releases по HTTPS (WinHTTP). Если сети нет, OverHUD продолжает работать и показывает ошибку здесь.",

        "Could not open the browser: {}" => "Не удалось открыть браузер: {}",
        "Language changed" => "Язык изменён",
        " ms" => " мс",
        "On" => "Вкл",
        "Off" => "Выкл",
        "Char" => "Символ",
        "Pattern" => "Узор",
        "the update thread stopped" => "поток проверки обновлений остановлен",
        "Delete preset" => "Удалить пресет",
        _ => en,
    }
}
