//! Puts EVA01's icons inside the Windows executable: the first is the app's
//! own, all three are the tray's (`icons.rs`).

fn main() {
    #[cfg(windows)]
    {
        let art = "../eva-windows/Assets";
        println!("cargo:rerun-if-changed={art}");
        winresource::WindowsResource::new()
            .set_icon_with_id(&format!("{art}/EVA01.ico"), "1")
            .set_icon_with_id(&format!("{art}/Recording.ico"), "2")
            .set_icon_with_id(&format!("{art}/Busy.ico"), "3")
            .set("FileDescription", "EVA01")
            .set("ProductName", "EVA01")
            .compile()
            .expect("los íconos de EVA01 se compilan");
    }
}
