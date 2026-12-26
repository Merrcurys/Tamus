//! Windows resources are needed for the double-clickable desktop build only.
//! The default CLI binary also supports launching the editor from a terminal.
fn main() -> std::io::Result<()> {
    for file in ["packaging/tamus.ico", "packaging/windows.manifest"] {
        println!("cargo:rerun-if-changed={file}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    // Reserve virtual address space for the main thread as on macOS and Linux.
    // The OS still commits stack pages on demand.
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bin=tamus=/STACK:8388608"),
        Ok("gnu") => println!("cargo:rustc-link-arg-bin=tamus=-Wl,--stack,8388608"),
        _ => {}
    }
    if std::env::var_os("CARGO_FEATURE_WINDOWED").is_some() {
        winresource::WindowsResource::new()
            .set("ProductName", "Tamus")
            .set("FileDescription", "Tamus — IDEF0 и DFD")
            .set("OriginalFilename", "Tamus.exe")
            .set_icon("packaging/tamus.ico")
            .set_manifest_file("packaging/windows.manifest")
            .compile_for("tamus")?;
    }
    Ok(())
}
