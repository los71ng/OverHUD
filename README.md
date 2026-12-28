<div align="center">

<img src="assets/logo.png" alt="OverHUD" width="104">

# OverHUD

**Customizable crosshair overlay for games on Windows 10/11 x64**

Rust · egui 0.29 (wgpu: DX12/Vulkan + OpenGL glow) · WinAPI layered window · tiny-skia

[![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-7c5cff?style=flat-square)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20x64-0a84ff?style=flat-square&logo=windows&logoColor=white)](#)
[![Rust](https://img.shields.io/badge/Rust-stable-000000?style=flat-square&logo=rust&logoColor=white)](#)
[![egui](https://img.shields.io/badge/egui-0.29-ff5c7a?style=flat-square)](#)
[![Version](https://img.shields.io/badge/version-1.2.0-00b894?style=flat-square)](#)

<a href="#features">Features</a> ·
<a href="#screenshots">Screenshots</a> ·
<a href="#install">Installation</a> ·
<a href="#build">Build</a> ·
<a href="#ui">Interface</a> ·
<a href="#license">License</a>

</div>

---

**OverHUD** draws a crosshair in a small transparent click-through window on top of all other windows. It does not inject into the game or read process memory — it is a regular topmost Windows window with per-pixel transparency and vector rendering.

> **In short:** exact center at any resolution · live WYSIWYG editor · T-cross and animation · 32×32 pixel art with image import · preset library · dark and light themes · English and Russian · tray and single instance · x64 build with no exotic CPU instructions.

---

<a id="features"></a>
## ✨ Features

### 🎯 Crosshair and rendering

* **Exact center at any resolution.** The overlay is a small transparent click-through window whose center matches the physical center of the primary monitor (including odd and custom resolutions such as 1365×769, 1366×768, 1600×900, 3440×1440). When the resolution or DPI changes (`WM_DISPLAYCHANGE`, `WM_DPICHANGED`), the layout is recalculated automatically.
* **Not pixels, but arbitrary units (u).** 1 u = 1 px on a screen 1080 px tall; at 1440p that is 1.33 px, at 4K — 2 px, at 720p — 0.67 px. The crosshair scales proportionally to screen height and looks the same at every resolution.
* **High-quality rendering.** Vector rendering with tiny-skia, anti-aliasing, and supersampling up to 3×3 samples per pixel — arms stay smooth even at fractional scales (1366×768 → 0.711 u/px) and at 720p.
* **Live WYSIWYG editor.** The preview in Designer and in My Library cards is drawn with the same code (`Crosshair::draw_at`) as the overlay: color, brightness, bloom, gap, arms, and opacity match the screen, and every change is applied to the overlay immediately. Both the Designer preview and the library card previews use the same physical scale as the overlay on the primary monitor (1 unit = the same number of screen pixels — e.g. 0.83 px at 1600×900, 1 px at 1080p), so the crosshair is exactly the same size in My Library, in the editor and on screen. The scale never depends on the crosshair values, so making any value larger never shrinks the preview (very large crosshairs are clipped by the preview canvas, while the overlay still shows them in full). In the wide layout the Designer preview is a sticky column: when you scroll the editor down, it follows the viewport and stays visible next to the controls.
* **T-cross.** A horizontal bar through the center with a stem going down — like the letter “T”, not an upside-down “⊥”; the stem is balanced (it reaches down as far as the bar reaches sideways), and it looks the same in the preview, the library and the overlay.
* **Crosshair animation.** Designer has a single **Animation** Off/On toggle: a smooth gap pulse on shot (global mouse hook); `on_shot`, `shot_gap`, and `shot_ms` are stored in the preset and work in both the preview and the overlay. A regular cross and a ring animate; the T-cross, dot and pixel art stay static. For crosshairs that cannot animate (T-cross, dot, pixel art) the whole Animation section is hidden. Clicking the preview tests the pulse.
* **Crosshair position mode.** Settings → **Crosshair position** → **Change position** shrinks the window into a small always-on-top bar at the top of the screen and lets you place the crosshair anywhere: it follows the mouse cursor over the desktop, and when the cursor is over the bar it stays put so you can type exact **X / Y** coordinates in screen pixels (the fields show the monitor resolution, e.g. 1600 × 900). **Save** stores the position with the current crosshair, **Reset** returns it to the screen centre, **Cancel** (or Esc) restores everything. Saving a position turns Borderless Windowed mode off, because that mode always keeps the crosshair centred.
* **Clean, non-selectable interface text.** Titles, captions, hints and values are labels, not text fields: they cannot be selected or copied by accident. Only real input fields (dialogs, coordinate fields) accept selection.
* **Crosshair drawing and image import.** Built-in 32×32 pixel-art editor: brush, eraser (RMB to erase), symmetry on both axes, “Mirror”, “Clear”. **Import image** opens a picture (PNG, JPEG, WebP, BMP, TIFF) and converts it into a 32×32 pixel-art crosshair; **Remove background** makes a plain background transparent, and **Auto-scale** fits the artwork to a comfortable size. The drawing is stored in the preset and is not lost when switching shapes.
* **Runs on any hardware.** The overlay is drawn through GDI (CPU) and does not depend on the graphics card. In Settings you can pick the settings-window renderer — **DX12** (default), **Vulkan**, or **OpenGL** — and apply it with a restart; if the chosen renderer is unavailable, OverHUD automatically falls back to OpenGL (glow). The build is plain x86-64 with no CPU-specific instructions.

### 🧩 Editor and library

* **Two editing modes:**
  * **Simple** — shape (Cross / T-Cross / Dot / Ring / Art), arm length, thickness, gap, color, opacity, brightness, bloom, outline, and center dot; slider step 0.5;
  * **Extended** — independent layers (cross or T-cross, dot, ring, pixel art) with their own colors, separate lengths and visibility of each arm, rounded caps, offset, rotation, outline, bloom; slider step 0.0001, values are shown with the needed precision and no trailing zeros.
* **Bloom.** **Color & look → Bloom** (0–100 %) adds a soft colored glow around the crosshair, rendered by the same blurred-layer pass in the editor preview, library cards and overlay; 0 % turns it off. The overlay window reserves extra room for the glow, so bloom is never clipped. Bloom is computed from the posed crosshair as well, so it works together with the shot animation (the glow follows the arms while they pulse); it is stored in the preset (`bloom` field of `Crosshair`) and travels with Copy / Export / Import.
* **Crosshair library.** Presets in `crosshairs.json` store the complete `Crosshair` (including art) plus the name, creation date and modification date. On first run the library is empty; the old flat format is read and converted. Cards show a preview, **created and modified dates** (e.g. “Created 24.12.2026 · Modified 28.12.2026”), layer summary, and **Use / Edit / Export / Delete** buttons; the active preset is outlined with the accent color and marked “ACTIVE”. Pressing **Edit** opens the preset in Designer: the **Save** button is shown in the top bar right away and writes the changes back to that same preset (no duplicate entries) while updating its modification date. A new crosshair has no **Save** button — use **Save to Library** to give it a name and add it to the library (creation and modification dates are set to today). Presets saved before the modification date existed fall back to their creation date.
* **Copy and import with name and dates.** The “Copy” button puts the crosshair parameters together with the preset **name, creation date and modification date** into the clipboard (JSON `{"format":"crosshair-overlay","version":1,"name":"…","created":"…","modified":"…","crosshair":{…}}`) — still no site links. The same JSON is produced by **Export** on a library card. “Insert” accepts this JSON, a bare `Crosshair`, old presets (`kind/thickness/...`), and old Share links (`?d=base64`). An imported crosshair is added to My Library as a new active preset and applied to the overlay immediately; its transferred name, creation date and modification date are kept (only a name collision adds “ (2)”; missing dates fall back to each other or to today's date). The library list updates in place without switching tabs.

### 🪟 Window, tray, and startup

* **Installer (setup).** `OverHUD-Setup-1.2.0.exe` installs `overhud.exe` into `%LOCALAPPDATA%\Programs\OverHUD` (no administrator rights needed), creates Start menu and desktop shortcuts, registers uninstall in Windows “Apps & features” (`uninstall.exe`), and can update over an older version. Silent install: `OverHUD-Setup-1.2.0.exe /S [/D=C:\path]`; silent uninstall: `uninstall.exe /S`.
* **The OverHUD logo is used everywhere.** The icon is embedded in `overhud.exe` and `uninstall.exe`, in the Start menu and desktop shortcuts, in the tray, on every application window (settings window and installer, including Alt+Tab and the taskbar), and in the executable itself. The installer also refreshes the Windows shell and Search icon caches, so an in-place upgrade replaces a previously cached generic icon.
* **Tray and single instance.** After installation the app lives in the system tray with its own icon. The first launch opens the settings window; subsequent launches start directly in the tray, and running the exe again does not create a second instance — it wakes the already running window. The tray menu shows the active crosshair name and quick actions: hide/show overlay, next preset, open settings/hotkeys, restart, exit.
* **Modern interface.** Dark (“aurora”) and light (“porcelain”) themes with automatic switching of all elements. Cards with 16 px rounding, soft shadows, and a top highlight; smooth radial glow without banding; accent pill headings; chip buttons with hover and press feedback (10 px rounding); smooth sliders, toggles, and switches. The theme changes on the fly without restarting and without renderer crashes. Modal dialogs dim the background and block clicks from reaching the window underneath.
* **Custom title bar and window controls.** The window is undecorated: the title bar with logo, name, and version is drawn in the active theme colors and looks the same in dark and light themes. The title bar can be dragged; double-click maximizes and restores the window; buttons minimize, maximize/restore, and hide the window to the tray; edges and corners resize the window (with a minimum size clamp), and dragging a maximized window cleanly restores it and keeps moving with the cursor.
* **Automatic scaling.** The base 1120×774 logical-point layout scales to fit the primary monitor work area (zoom 0.65×–1.5×, DPI-aware), so the window and all elements fit entirely on 1365×769, 1366×768, 1600×900, 1920×1080, 2560×1440, 3440×1440, 4K, and HiDPI screens.
* **Mouse wheel scrolling.** The wheel scrolls the active tab (My Library, Designer, Settings) from anywhere in the window — over the cards, the sidebar, the top bar, the preview, and even where the click-through overlay window overlaps the settings window (wheel input over the overlay is forwarded to the settings window); built-in egui scrolling and the fallback manual scroll offset work together.

### ⚙️ Settings and updates

* **Theme, language, and hotkeys.** Dark/light theme, English/Russian language, default global hotkeys: F8 (show/hide overlay), F9 (next preset). Rebind in Settings → Hotkeys; the same section sets the crosshair nudge step for arrow keys (arrow keys work outside Borderless Windowed mode).
* **Automatic update download and install** via GitHub Releases (WinHTTP/HTTPS): enabled in settings; network errors do not break the app. When a newer release has a setup installer, the app downloads it in the background with progress, verifies the file and runs `OverHUD-Setup-<version>.exe /S /R`, which installs the update and relaunches OverHUD.
* **Borderless Windowed mode** (enabled by default): the crosshair is always centered, and the custom offset from Designer is ignored.
* **Renderer choice.** Settings → Renderer selects DX12, Vulkan, or OpenGL for the settings window. When the selection differs from the renderer the app is running with, a **Restart** button appears right in the Renderer card; the same **Restart** item is available in the tray menu. The overlay itself never depends on the GPU. A launch-time override is also available via `--renderer=dx12|vulkan|opengl` or the `CROSSHAIR_RENDERER` environment variable.
* **Autosave.** Every Designer edit, preset use, library change, and visibility toggle is saved to `config.json` immediately, including which library preset was applied, so work and the active crosshair survive a crash or unexpected exit.

---

<a id="screenshots"></a>
## 📸 Screenshots

| My Library · dark theme | My Library · light theme |
|:---:|:---:|
| ![My Library — dark theme](docs/screenshots/library-dark.png) | ![My Library — light theme](docs/screenshots/library-light.png) |
| **Designer** · dark theme | **Designer** · light theme |
| ![Designer — dark theme](docs/screenshots/designer-dark.png) | ![Designer — light theme](docs/screenshots/designer-light.png) |

---

<a id="install"></a>
## 📦 Installation

Run `OverHUD-Setup-1.2.0.exe`:

* the default installation folder is `%LOCALAPPDATA%\Programs\OverHUD`;
* Start menu and desktop shortcuts are created;
* an entry is written to the registry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\OverHUD`) for uninstalling via “Apps & features”;
* `uninstall.exe` in the installation folder removes the app, shortcuts, and registry entry (settings in `%APPDATA%\crosshair-overlay` remain);
* when upgrading over a running version, the installer closes the old copy automatically; silent updates with `OverHUD-Setup-1.2.0.exe /S /R` relaunch OverHUD after installation.

On first launch the settings window opens; on later launches the app stays in the tray. You can open the window from the tray icon menu or by launching `overhud.exe` again.

### Building the installer

```powershell
powershell -ExecutionPolicy Bypass -File .\build-setup.ps1
```

The script runs `cargo build --release --offline`, copies `overhud.exe` into `installer\payload\`, compiles `installer\Setup.cs` with the C# compiler from .NET Framework 4.x (`csc.exe`, included in Windows 10/11), and embeds the exe as a resource. The result is the single deliverable `dist\OverHUD-Setup-1.2.0.exe` (no portable build is produced).

---

<a id="build"></a>
## 🛠 Building and running from source

Requires Windows 10/11, Rust (toolchain `stable-x86_64-pc-windows-gnu`, see `rust-toolchain.toml`), and MinGW-w64 at `C:\Users\Public\mingw\mingw64`.

```powershell
cargo run --offline
cargo test --offline
```

Release build:

```powershell
cargo build --release --offline
```

The resulting exe is `C:\Users\Public\crosshair-overlay-target\x86_64-pc-windows-gnu\release\overhud.exe` (the directory is set in `.cargo/config.toml`). Only x64 is built.

### Build environment notes

* `target-dir` is moved to the ASCII path `C:/Users/Public/crosshair-overlay-target`: the MinGW linker cannot write object files to a path containing Cyrillic characters.
* `.cargo/rustc-wrapper.exe` (source in `rustc-wrapper.c`) is a wrapper for rustc: it adds `C:\Users\Public\mingw\mingw64\bin` to the child process `PATH`. Without it, rustc cannot find `dlltool.exe` for raw-dylib dependencies (`windows-sys`, `libloading`, etc.) in a clean environment. It is written in C rather than `.cmd` because the rustc command line exceeds the `cmd.exe` limit (8191 characters).
* `vendor/pollster` is pollster 0.4.0 source wired through `[patch.crates-io]` as version 0.3.0: the offline cache did not have 0.3.0, while `eframe` with the `wgpu` feature requires exactly that version.
* `Cargo.toml`: `eframe` is built with both `glow` and `wgpu` features so the settings window can work over DX12/Vulkan (wgpu) and OpenGL (glow). `wgpu` 22.1 is a direct dependency with the `dx12` and `vulkan-portability` features so both backends are always present in the build. `image` 0.25 decodes PNG, JPEG, WebP, BMP, and TIFF for the **Import image** feature, and the `windows` crate enables `Win32_UI_Controls_Dialogs` for the native file picker.

---

<a id="ui"></a>
## 🖥 Interface

The settings window has a custom title bar and an adaptive interface: the base 1120×774 logical-point layout (including the title bar) automatically scales to fit the primary monitor work area within 0.65×–1.5×, DPI-aware, so it fits entirely on 1365×769, 1366×768, 1600×900, 1920×1080, and 3440×1440. The minimum window size is 360×480 logical points. The window is centered in the work area and consists of four zones:

| Zone | Contents |
|---|---|
| Title bar | OverHUD logo, name, and version on the left; drag by the background, double-click to maximize/restore; minimize, maximize/restore, and close-to-tray buttons on the right |
| Left rail | OverHUD logo, My Library / Designer / Settings tabs, version at the bottom |
| Top bar | OverHUD logo and caption on the left, “OVERLAY” pill with a toggle in the center, current tab actions on the right |
| Center | content of the selected tab with smooth scrolling |

In narrow windows the top bar rearranges into a compact form, and in very narrow ones only the logo icon remains. In the dark theme the background is deep blue-black with soft blue glows and cards are dark glass; in the light theme there is a light porcelain background, white cards with soft shadows, and a dark contrasting accent.

### My Library

A grid of cards (1–4 columns depending on width): preview (the same renderer as the overlay), name, date, layer summary, opacity and brightness, and **Use** / **Edit** / **Export** / **Delete** buttons. **Use** applies the preset to the overlay and enables it, **Edit** loads it into Designer and applies it immediately, **Export** opens a window with JSON to copy, and **Delete** removes it. The active preset is outlined with the accent color and marked “ACTIVE”. An empty library shows a card suggesting to open Designer.

### Designer

On the left is a live preview (the scale is chosen automatically, and the caption shows the current zoom); on the right is the parameters card with a **Simple / Extended** switch.

* Simple mode: shape chips (Cross / T-Cross / Dot / Ring / Art), length/thickness/gap sliders (in u), color (palette + picker), opacity 0–100 %, brightness 50–300 %, outline (color, thickness), center dot. When Art is selected, a 32×32 pixel-art editor appears next to it.
* Image import (Art): **Import image** opens a picture (PNG, JPEG, WebP, BMP, TIFF) and turns it into a 32×32 pixel-art crosshair. **Remove background** flood-fills the plain background from the edges and makes it transparent. **Auto-scale** fits the artwork to a comfortable pixel size. The image is supersampled 4×4, keeps its aspect ratio, and takes the dominant foreground color.
* Animation: a single **Animation** Off/On switch with two sliders — gap and duration. It is stored with the crosshair and works in the preview and on the overlay; clicking the preview tests the pulse. The overlay window is sized from the animated extent, so the pulse is never clipped (cross and ring animate). For crosshairs that cannot animate (T-cross, dot only, pixel art only) the whole Animation section is hidden — no heading and no “unavailable” note.
* Extended mode: “Cross” section (thickness, gap, 4 arms with checkboxes and lengths, rounded caps, color), “Dot”, “Ring”, “Pixel art (raster)” (pixel size, color, 32×32 editor), “Position” (X/Y offset, rotation), outline.
* Top bar: **Save to Library**, **Reset**, **Copy**.
* Every change is sent to the overlay immediately and autosaved to `config.json` (including the active library preset), so work survives a crash or an unexpected exit; if the modified crosshair no longer matches the active preset, the “ACTIVE” mark is removed.

### Settings

<img src="docs/screenshots/settings-light.png" alt="Settings — light theme" width="720">

* “Game mode” — Borderless Windowed switch (recommended): written to `config.json` and applied immediately.
* “Scaling & resolution” — primary monitor size and current `1 unit = N px` factor.
* “Crosshair position” — **Change position** opens position mode (a compact bar at the top): move the crosshair with the mouse cursor or type X / Y in screen pixels, then **Save**, **Reset** to the centre, or **Cancel**.
* “Theme and language” — Light / Dark and English / Russian. Control widths are computed from the wider of both languages, so switching the language does not move buttons or chips.
* “Renderer” — graphics backend for the settings window: **DX12** (default), **Vulkan**, or **OpenGL**. The choice is saved immediately and applied after a restart; if the selected backend is unavailable, OverHUD automatically restarts with OpenGL (glow). It can also be overridden at launch with `--renderer=dx12|vulkan|opengl` or the `CROSSHAIR_RENDERER` environment variable.
* “Hotkeys” — key assignment for Hide / show overlay and Next preset, plus the crosshair nudge step for arrow keys (outside Borderless Windowed).
* “Overlay” — renderer information, “Updates” — update check via GitHub Releases, “Reset all settings” — resets the crosshair and overlay options to defaults (the library is not affected).

**Import parameters** opens via the **Insert** button in My Library:

<img src="docs/screenshots/import-dialog-light.png" alt="Import parameters — light theme" width="720">

---

<a id="units"></a>
## 📐 Units of measurement

All sizes in `config.json`, `crosshairs.json`, the editor, and copied JSON are stored in **arbitrary units (u)**:

```
scale (px per u) = screen_height_px / 1080
```

| Resolution | Scale | Thickness 2 u |
|---|---|---|
| 1280×720 | 0.667 | 1.33 px |
| 1366×768 | 0.711 | 1.42 px |
| 1920×1080 | 1.0 | 2 px |
| 2560×1440 | 1.333 | 2.67 px |
| 3840×2160 | 2.0 | 4 px |
| 3440×1440 | 1.333 | 2.67 px |

Offset and rotation are also specified in u and degrees. In Borderless Windowed mode the offset is not applied (the crosshair is always at the center of the monitor).

---

<a id="files"></a>
## 📁 Settings files

```
%APPDATA%\crosshair-overlay\config.json      — crosshair profiles, theme, language, hotkeys, startup flags
%APPDATA%\crosshair-overlay\crosshairs.json  — preset library
```

`config.json` (missing fields get their default values):

```json
{
  "active_profile": "Default",
  "profiles": {
    "Default": {
      "visible": true,
      "offset": [0.0, 0.0],
      "rotation": 0.0,
      "opacity": 255,
      "brightness": 100.0,
      "outline": true,
      "outline_color": [0, 0, 0, 255],
      "outline_thickness": 0.5,
      "dot": null,
      "cross": {
        "shape": "cross",
        "thickness": 2.0,
        "gap": 3.0,
        "top": true, "bottom": true, "left": true, "right": true,
        "len_top": 8.0, "len_bottom": 8.0, "len_left": 8.0, "len_right": 8.0,
        "color": [255, 0, 0, 255],
        "round_caps": false
      },
      "ring": null,
      "art": null,
      "animation": { "on_shot": true, "shot_gap": 3.0, "shot_ms": 140.0 }
    }
  },
  "borderless_windowed": true,
  "language": "english",
  "theme": "dark",
  "hotkeys": { "toggle_visible": "F8", "cycle_preset": "F9", "nudge_step": 1.0 },
  "renderer": "dx12",
  "active_preset": null,
  "auto_update_check": true,
  "first_run_complete": false
}
```

* `opacity` — global opacity `0..255`;
* `brightness` — brightness in percent, `50..300`; 100 means the color is unchanged, lower is darker, higher is lighter; not applied to the outline;
* `cross.shape` — `"cross"` or `"t"` (T-cross); `dot` — `{ "radius", "color" }`; `ring` — `{ "radius", "thickness", "color" }`; `art` — `{ "rows": [32 × u32], "color": [r,g,b,a], "pixel_size": 1.0 }`; `color` — RGBA;
* `first_run_complete` — `false` only on the very first launch (the window opens immediately); after that, subsequent launches start in the tray;
* `theme` — `"dark"` / `"light"`, `language` — `"english"` / `"russian"`.

`crosshairs.json` — a JSON array:

```json
[
  {
    "name": "Neon Cross",
    "created": "2026-12-24",
    "modified": "2026-12-28",
    "crosshair": { "...": "complete Crosshair, same as in config.json" }
  }
]
```

On first run an empty array is created. Old entries without `crosshair` (the flat `kind/thickness/gap/length/...` format) are read and converted; broken or zero sizes are replaced with safe values. Starter samples from early versions (`Neon Cross`, `Neon Fang`, `Tiny Dot`, `Frost Ring`, `Tactical T`) are removed on load; user presets are not affected.

When the app exits, the current crosshair is saved to the active profile in `config.json` (including overlay visibility).

### Changing parameters without the UI

1. Close the app.
2. Open `%APPDATA%\crosshair-overlay\config.json` (or `crosshairs.json`).
3. Edit the required crosshair fields (sizes are in u, colors are RGBA).
4. Launch the app again.

---

<a id="copy-paste"></a>
## 📋 Copying and pasting parameters

* **Copy** (in the Designer header) — the crosshair parameters together with the preset metadata are placed into the clipboard as JSON (for a saved preset its name, creation date and modification date are used; for an unsaved crosshair the name is “Custom crosshair” and both dates are today):

  ```json
  {"format":"crosshair-overlay","version":1,"name":"Neon Cross","created":"24.12.2026","modified":"28.12.2026","crosshair":{…}}
  ```

  The **Export** button on a library card copies the same JSON for that preset. If the clipboard is unavailable, the “Export crosshair” window opens with text for manual copying.
* **Insert** (in the My Library header) — opens the import window. It accepts:
  * JSON from the clipboard (“Paste from clipboard” button or Ctrl+V in the field);
  * a bare `Crosshair` object;
  * an old flat preset (`kind`, `thickness`, `gap`, `length`, `color`…);
  * old Share links (`https://…/?d=<base64>`) and plain base64 code.
* The imported preset keeps the transferred **name**, **creation date** and **modification date** (old presets and links bring `created` and, when present, `modified`; a missing date is copied from the other one, and if both are absent today's date is used). After import, the crosshair is added to My Library as a new active preset (on a name collision a unique “Name (2)” is generated) and applied to the overlay immediately; the current tab (My Library) stays open — importing parameters does not throw you into Designer. The new card shows the dates and can be used, edited or deleted like any other preset.

---

<a id="project"></a>
## 🧩 Project layout

```
crosshair-overlay/
├── Cargo.toml, Cargo.lock, rust-toolchain.toml, .gitignore
├── .cargo/
│   ├── config.toml           # ASCII target-dir, gcc linker, rustc-wrapper
│   ├── rustc-wrapper.c       # rustc wrapper source (adds MinGW to PATH)
│   └── rustc-wrapper.exe     # compiled wrapper (gcc -O2 -municode)
├── vendor/pollster/          # pollster 0.4.0 as 0.3.0 for offline builds
├── assets/                   # logo (logo.png, logo.ico, logo.rgba, logo.rc)
├── build.rs                  # compiles assets/logo.rc with windres to embed the app icon
├── docs/screenshots/         # UI screenshots for README
├── src/
│   ├── main.rs               # overlay + settings window startup, DX12/Vulkan → OpenGL fallback, tray
│   ├── crosshair.rs          # model, units, sanitize, tiny-skia render + supersampling
│   ├── config.rs             # AppConfig: profiles, theme, language, renderer, hotkeys, active preset, migration
│   ├── overlay.rs            # WinAPI: small centered layered window, DIB, F8–F9, layout
│   ├── tray.rs               # tray icon, menu, single instance, window wake-up
│   ├── theme.rs              # dark and light theme palettes
│   ├── i18n.rs               # English and Russian strings
│   ├── update.rs             # update check, background setup download and launch (WinHTTP)
│   └── settings_ui.rs        # egui UI: library, Designer, Settings, themes
├── installer/
│   └── Setup.cs              # C# installer/uninstaller (WinForms, .NET Framework 4.x)
├── build-setup.ps1           # release build + setup build (payload and dist created by the script)
├── LICENSE                   # PolyForm Noncommercial License 1.0.0
└── README.md
```

### Threads and data flow

1. `main` enables per-monitor DPI awareness v2, enforces a single instance (and wakes the already running window), loads `config.json`, creates `Arc<Mutex<OverlaySettings>>` and `crossbeam_channel`, and starts the overlay thread, the tray thread, and the settings window.
2. The overlay thread creates the window class, a small layered window (its side depends on the crosshair size, is always even, minimum 64 px), a DIB section, registers hotkeys, and enters the `GetMessageW` loop.
3. The “pump” thread reads the channel, updates the shared state, and sends `WM_APP + 1`.
4. On signal, the overlay thread recalculates the layout for the current monitor (`GetMonitorInfoW`), recreates GDI resources and the pixmap if needed, draws the crosshair via `Crosshair::draw_at` (supersampling a bounded region), converts RGBA → BGRA, and calls `UpdateLayeredWindow`. Then the window is placed above all others (`HWND_TOPMOST`) without activation.
5. The egui window (DX12/Vulkan via wgpu, or OpenGL via glow; restarted with OpenGL on error) sends settings to the channel on every Designer change; the preview is drawn with the same `draw_at` into an egui texture (cached by state hash). Both theme background textures are preloaded, so switching themes does not recreate textures.
6. The tray thread owns the icon and menu, applies quick actions to the shared state, and can show/hide the main window.
7. The close button in the custom title bar hides the window to the tray (settings are still saved), while exiting is done through the tray menu; `on_exit` then saves the active profile to `config.json` and the app terminates.

### RAII

All WinAPI resources are wrapped in types implementing `Drop`: `WindowHandle` (`DestroyWindow` with `GWLP_USERDATA` cleared), `ClassRegistration` (`UnregisterClassW`), `HotkeyGuard` (`UnregisterHotKey`), `GdiResources` (restoring the old object, `DeleteObject`, `DeleteDC`, `ReleaseDC`).

---

<a id="tests"></a>
## 🧪 Tests

`cargo test --offline` - **83 tests**:

* rendering and centering: the center of mass of opaque pixels coincides with the center for 1920×1080, 1366×768, 1280×720, 2560×1440, 3840×2160, 1365×769, 1600×900, 3440×1440, 1024×768, 800×600, and for odd thickness 1 u;
* settings window auto-scaling: the layout fits entirely in the work area on 1365×769, 1366×768, 1600×900, 1920×1080, 2560×1440, 3440×1440, and 3840×2160, at 125–200 % DPI, and zoom is clamped to 0.65×–1.5× on tiny and huge screens;
* renderer: DX12/Vulkan/OpenGL/glow name parsing for `--renderer=` and `CROSSHAIR_RENDERER`, `config.json` round-trip of the `renderer` and `active_preset` fields, defaults for old configs and repair of a broken preset index;
* image import: conversion of a picture into 32×32 pixel art, background flood-fill becoming transparent, keeping the dominant foreground color, transparent PNGs, rejection of empty pictures, aspect ratio, and Auto-scale;
* T-cross: the bar through the center with the stem going down, a balanced stem that reaches as far down as the bar reaches sideways, the whole T (not just its stem) stays inside the extent used to size the overlay window, and the T-cross never animates while a ring layer still does;
* position mode layout: the placement window is compact and follows the requested screen point instead of growing, and positions outside the monitor are clamped to the screen bounds;
* sliders: number formatting without forced trailing zeros (Extended up to 4 decimal places, Simple up to 1);
* T-cross: bar and stem orientation, difference from upside-down “⊥”;
* overlay window layout: global crosshair center = monitor center at all resolutions, even window side, non-zero monitor origin, offset, size clamp;
* previews: a library card preview (wide short canvas) and the Designer preview (tall canvas) draw the same crosshair at exactly the same pixel size, using the overlay's unit scale;
* bloom: a soft symmetric halo appears outside the shape only when `bloom > 0`, fades with distance and strength, the core stays opaque, the reserved extent grows for the glow, `bloom` is clamped to 0..100, and the glow follows the animated (shot pulse) pose;
* brightness, gap, independent arm lengths, rounded caps, outline;
* pixel art: symmetry, serialization, old `art` without `pixel_size`;
* import/export: the clipboard JSON carries the crosshair plus its name, creation date and modification date; bare `Crosshair`, old flat presets, old Share links, and old presets are read; missing dates fall back to each other or today; imported presets get unique library names ("Name", "Name (2)", ...);
* library dates: `crosshairs.json` round-trips `modified`, presets without it fall back to `created`, and old flat presets keep `created`/`modified`;
* library: new format, reading the old flat format, broken colors/types, empty starter library;
* config: migration of the old single crosshair, defaults;
* tray: quick actions (visibility, next preset), active crosshair name, exit and restart requests;
* updates: version comparison, release JSON parsing, setup asset selection (HTTPS only), download path sanitizing, URL splitting.

---

<a id="limits"></a>
## ⚠️ Limitations and warnings

* **Exclusive fullscreen is not supported.** In exclusive fullscreen the game takes over output — use borderless / windowed fullscreen.
* **Anti-cheat risk.** The overlay does not inject into the game or touch its memory, but any third-party software may violate the game's rules. Use at your own risk.
* The overlay is centered on the **primary monitor**. In multi-monitor setups the crosshair will be at the center of the primary monitor, not where the game is.
* Some games/overlays (Discord, NVIDIA, MSI Afterburner) also use topmost and may cover the crosshair.
* The settings window is a regular window and may end up behind the game if the game itself uses topmost; switch via Alt+Tab, the tray menu, or press F8.
* In Borderless Windowed mode the offset from Designer is ignored — this is intentional so the crosshair is always exactly centered.

---

<a id="license"></a>
## 📄 License

The project is distributed under the **[PolyForm Noncommercial License 1.0.0](LICENSE)** (`Required Notice: Copyright (c) 2026 OverHUD contributors`).

| | |
|---|---|
| ✅ **Allowed** | free use in personal, educational, hobby, research, charitable, educational, medical, environmental, government, and other noncommercial purposes; modify and distribute copies and derivative works |
| ❌ **Not allowed** | commercial use (sale, embedding in commercial products, paid services) without separate permission from the copyright holder |
| 📎 **Conditions** | when sharing copies or changes, include the license text (or a link to it) and the `Required Notice` line |
| 🚫 **Warranty** | the software is provided “as is”, without any warranties or liability from the author |

The full terms are in the [`LICENSE`](LICENSE) file.
