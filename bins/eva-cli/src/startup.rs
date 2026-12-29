//! `eva startup`: opening EVA01 when you log in.

#[cfg(not(windows))]
mod mac;
#[cfg(not(windows))]
pub use mac::{disable, enable, is_enabled};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{disable, enable, is_enabled};

/// `eva startup status`.
pub fn status() -> i32 {
    println!(
        "{}",
        if is_enabled() {
            "EVA01 se abre al iniciar sesión."
        } else {
            "EVA01 no se abre al iniciar sesión (`eva startup enable`)."
        }
    );
    0
}
