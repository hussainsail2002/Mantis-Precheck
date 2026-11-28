// Embeds the app icon and version details in the Windows .exe.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/mantis.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") && cfg!(not(windows)) {
            // Cross-compiling from Linux with MinGW.
            res.set_toolkit_path("/usr/bin");
            res.set_windres_path("x86_64-w64-mingw32-windres");
            res.set_ar_path("x86_64-w64-mingw32-ar");
        }
        res.set_icon("../../assets/mantis.ico")
            .set("ProductName", "Mantis Pre-Check")
            .set("FileDescription", "Mantis Pre-Check")
            .set("CompanyName", "Vitruvian")
            .set("LegalCopyright", "Copyright (c) 2026 Vitruvian");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed Windows icon: {e}");
        }
    }
}
