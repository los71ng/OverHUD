// Build script: embeds the OverHUD icon into the application executable.
//
// Windows Explorer takes the icon of shortcuts, the taskbar and "Apps &
// features" from the executable's RT_GROUP_ICON resource. `eframe` only sets
// the runtime window icon, so the resources are compiled with `windres` from
// MinGW and linked into the binary.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/logo.rc");
    println!("cargo:rerun-if-changed=assets/logo.ico");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env != "gnu" {
        println!(
            "cargo:warning=icon resource embedding is only implemented for the GNU toolchain; \
             the executable will use the default icon"
        );
        return;
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let object = out_dir.join("overhud_icon.o");

    let Some(windres) = find_windres() else {
        println!(
            "cargo:warning=windres.exe was not found; the application icon will not be embedded"
        );
        return;
    };

    let status = Command::new(&windres)
        .arg("-I")
        .arg(manifest_dir.join("assets"))
        .arg("-i")
        .arg(manifest_dir.join("assets").join("logo.rc"))
        .arg("-o")
        .arg(&object)
        .arg("--output-format=coff")
        .status();
    match status {
        Ok(status) if status.success() => {
            // Pass the compiled resource object to the linker of every binary
            // built from this package (the application executable).
            println!("cargo:rustc-link-arg={}", object.display());
        }
        Ok(status) => println!(
            "cargo:warning=windres failed with {status}; the application icon will not be embedded"
        ),
        Err(error) => println!(
            "cargo:warning=could not run windres ({error}); the application icon will not be embedded"
        ),
    }
}

fn find_windres() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("WINDRES") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }

    // If Cargo knows the target linker (configured in .cargo/config.toml), the
    // matching windres normally lives in the same MinGW bin directory.
    let target = std::env::var("TARGET").unwrap_or_default();
    let linker_env = format!(
        "CARGO_TARGET_{}_LINKER",
        target.replace('-', "_").to_uppercase()
    );
    if let Some(linker) = std::env::var_os(linker_env) {
        let linker = PathBuf::from(linker);
        if let Some(dir) = linker.parent() {
            for name in ["windres.exe", "x86_64-w64-mingw32-windres.exe", "windres"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    // windres available on PATH.
    for name in ["windres.exe", "windres"] {
        if Command::new(name)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        {
            return Some(PathBuf::from(name));
        }
    }

    // Common MinGW-w64 installation locations.
    let common = [
        r"C:\Users\Public\mingw\mingw64\bin\windres.exe",
        r"C:\msys64\mingw64\bin\windres.exe",
        r"C:\msys64\ucrt64\bin\windres.exe",
        r"C:\mingw64\bin\windres.exe",
        r"C:\ProgramData\chocolatey\lib\mingw\tools\install\mingw64\bin\windres.exe",
    ];
    common
        .iter()
        .map(Path::new)
        .find(|path| path.is_file())
        .map(Path::to_path_buf)
}
