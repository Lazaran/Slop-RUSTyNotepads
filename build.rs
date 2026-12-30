fn main() {
    // Embed the application icon and version info into the Windows executable.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/notepads.ico");
        res.set("ProductName", "Notepads");
        res.set("FileDescription", "Notepads - a modern, lightweight text editor");
        res.set("LegalCopyright", "Copyright (c) 2019-2024 Jackie (Jiaqi) Liu. MIT License.");
        if let Err(e) = res.compile() {
            // Never fail the build over cosmetics (icon / version resources).
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/notepads.ico");
    println!("cargo:rerun-if-changed=build.rs");
}
