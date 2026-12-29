//! See `mac.rs`. On Windows the island is drawn by the app's own window
//! process, which has its own demo (`eva-island.exe --demo`).

#[cfg(target_os = "macos")]
mod mac;

fn main() {
    #[cfg(target_os = "macos")]
    mac::main();
    #[cfg(not(target_os = "macos"))]
    println!("esta demo es de macOS; en Windows: eva-island.exe --demo");
}
