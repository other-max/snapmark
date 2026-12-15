//! Windows only: embeds the app icon in snapmark.exe, for Explorer and the tray icon
//! (`Icon::from_resource(1, ...)` in src/platform/windows/agent.rs).

fn main() {
    println!("cargo:rerun-if-changed=windows/snapmark.ico");
    // The target, not the host this script runs on.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        #[cfg(windows)]
        winresource::WindowsResource::new().set_icon("windows/snapmark.ico").compile().expect("embedding the icon");
    }
}
