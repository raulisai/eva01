//! The user's own `Run` key: no admin rights, and listed in Windows' own
//! Settings → Apps → Startup, where it can be turned off too.

use std::path::PathBuf;
use std::process::Command;

const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Windows notes that the user turned an entry off in Settings.
const APPROVED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "EVA01";

/// The app this `eva` was installed with.
fn app() -> Option<PathBuf> {
    let app = std::env::current_exe().ok()?.with_file_name("EVA01.exe");
    app.is_file().then_some(app)
}

fn reg(args: &[&str]) -> Option<String> {
    let output = eva_process::hide_window(Command::new("reg").args(args)).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Whether what `reg query` printed for the `StartupApproved` entry says it
/// was turned off: the first byte is odd.
fn is_turned_off(query: &str) -> bool {
    let first = query.split("REG_BINARY").nth(1).and_then(|value| value.trim().get(..2));
    first.and_then(|byte| u8::from_str_radix(byte, 16).ok()).is_some_and(|byte| byte % 2 == 1)
}

/// Whether EVA01 opens at login.
pub fn is_enabled() -> bool {
    reg(&["query", RUN, "/v", NAME]).is_some()
        && !reg(&["query", APPROVED, "/v", NAME]).is_some_and(|query| is_turned_off(&query))
}

/// `eva startup enable`.
pub fn enable() -> i32 {
    let Some(app) = app() else {
        eprintln!("`eva` no está junto a EVA01.exe. Instala la app (packaging/build-windows.ps1) y usa el `eva` de su carpeta.");
        return 1;
    };
    let quoted = format!("\"{}\"", app.display());
    if reg(&["add", RUN, "/v", NAME, "/t", "REG_SZ", "/d", &quoted, "/f"]).is_none() {
        eprintln!("Windows no dejó guardar el inicio automático");
        return 1;
    }
    let _ = reg(&["delete", APPROVED, "/v", NAME, "/f"]);
    println!("EVA01 se abrirá al iniciar sesión.");
    0
}

/// `eva startup disable`.
pub fn disable() -> i32 {
    if !is_enabled() {
        println!("EVA01 no estaba configurado para abrirse al iniciar sesión.");
        return 0;
    }
    if reg(&["delete", RUN, "/v", NAME, "/f"]).is_none() {
        eprintln!("Windows no dejó quitar el inicio automático");
        return 1;
    }
    println!("EVA01 ya no se abre al iniciar sesión.");
    0
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // tests are exempt from the workspace error-handling rule, see docs/ENGINEERING.md #2
mod tests {
    use super::*;

    #[test]
    fn an_entry_turned_off_in_settings_is_told_from_one_left_on() {
        assert!(is_turned_off("    EVA01    REG_BINARY    0300000051A2C3D4E5F6DA01"));
        assert!(!is_turned_off("    EVA01    REG_BINARY    020000000000000000000000"));
        assert!(!is_turned_off(""));
    }
}
