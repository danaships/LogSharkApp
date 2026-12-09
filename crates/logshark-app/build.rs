//! Windows: embed the app icon and version info into logshark.exe.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/logshark.ico");
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        // `set_icon` registers the icon with resource ID 1, which GPUI's
        // window class loads via LoadImageW(module, 1).
        res.set_icon("../../assets/icon/logshark.ico")
            .set("ProductName", "LogShark")
            .set("FileDescription", "LogShark ECU log viewer")
            .set("InternalName", "logshark")
            .set("OriginalFilename", "logshark.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=failed to embed Windows icon: {e}");
            std::process::exit(1);
        }
    }
}
