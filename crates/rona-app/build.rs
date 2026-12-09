use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/rona.ico");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir.join("assets").join("rona.ico");
    if !ico_path.exists() {
        println!("cargo:warning=assets/rona.ico tidak ditemukan; ikon .exe dilewati.");
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("rona.rc");
    let res_path = out_dir.join("rona.res");

    let ico_escaped = ico_path.to_string_lossy().replace('\\', "\\\\");
    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
    let parts: Vec<u16> = pkg_ver
        .split('.')
        .take(3)
        .map(|s| s.parse::<u16>().unwrap_or(0))
        .collect();
    let (v0, v1, v2) = (
        parts.first().copied().unwrap_or(0),
        parts.get(1).copied().unwrap_or(1),
        parts.get(2).copied().unwrap_or(0),
    );

    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"

1 VERSIONINFO
FILEVERSION {v0},{v1},{v2},0
PRODUCTVERSION {v0},{v1},{v2},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "Evetry"
            VALUE "FileDescription", "Evetry Rona — Creative & Video Studio"
            VALUE "FileVersion", "{pkg_ver}.0"
            VALUE "InternalName", "Rona"
            VALUE "OriginalFilename", "Rona.exe"
            VALUE "ProductName", "Evetry Rona"
            VALUE "ProductVersion", "{pkg_ver}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    if let Err(e) = fs::write(&rc_path, rc_content) {
        println!("cargo:warning=Gagal menulis rona.rc: {e}");
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let compiled = if target_env == "gnu" {
        compile_with_windres(&rc_path, &res_path)
    } else {
        compile_with_msvc_rc(&rc_path, &res_path)
            .or_else(|_| compile_with_llvm_rc(&rc_path, &res_path))
    };

    match compiled {
        Ok(()) => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Err(msg) => {
            println!("cargo:warning=Gagal mengompilasi ikon Windows (rona.res): {msg}");
        }
    }
}

fn compile_with_msvc_rc(rc_path: &Path, res_path: &Path) -> Result<(), String> {
    let rc_exe = find_windows_rc_exe().ok_or_else(|| "rc.exe tidak ditemukan".to_string())?;
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(res_path)
        .arg(rc_path)
        .status()
        .map_err(|e| format!("gagal menjalankan {}: {e}", rc_exe.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("rc.exe keluar dengan status {status}"))
    }
}

fn compile_with_llvm_rc(rc_path: &Path, res_path: &Path) -> Result<(), String> {
    let status = Command::new("llvm-rc")
        .arg("/FO")
        .arg(res_path)
        .arg(rc_path)
        .status()
        .map_err(|e| format!("llvm-rc tidak tersedia: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("llvm-rc keluar dengan status {status}"))
    }
}

fn compile_with_windres(rc_path: &Path, res_path: &Path) -> Result<(), String> {
    let status = Command::new("windres")
        .arg(rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(res_path)
        .status()
        .map_err(|e| format!("windres tidak tersedia: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("windres keluar dengan status {status}"))
    }
}

fn find_windows_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join(arch).join("rc.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}
