// Embeds the application icon and version metadata in the Windows exe. This
// crate only ships for Windows; any other target has nothing to embed.

fn main() {
    // 16 MiB main-thread stack (Windows default is 1 MiB): a debug build of a
    // GPUI page (dozens of controls in nested flex rows) overflows 1 MiB.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:16777216");
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=assets/mic_white.ico");

    // Reuses the same source art as the Tauri build's bundler. The icon is
    // embedded as resource id 1, winres' default for `set_icon`.
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/mic_white.ico");
    res.set("FileDescription", "MicMuteRs");
    if let Err(error) = res.compile() {
        println!("cargo:warning=could not embed the app icon: {error}");
    }
}
