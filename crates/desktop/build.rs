// Embeds the app icon and version info into termindows.exe (no-op on other targets).
// The icon files are exported by assets/icons/export.js.
fn main() {
    println!("cargo:rerun-if-changed=icons/termindows.rc");
    println!("cargo:rerun-if-changed=icons/termindows.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("icons/termindows.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("cannot compile the Windows resources");
    }
}
