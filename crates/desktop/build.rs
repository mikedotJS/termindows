// Embeds the app icon and version info into termindows.exe (no-op on other targets).
// The icon files are exported by assets/icons/export.js; the version is the crate's.
fn main() {
    println!("cargo:rerun-if-changed=icons/termindows.rc");
    println!("cargo:rerun-if-changed=icons/termindows.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = dir.join("icons").join("termindows.ico").to_string_lossy().replace('\\', "\\\\");
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let vc = v.split('.').map(|p| p.parse::<u32>().unwrap_or(0).to_string()).collect::<Vec<_>>().join(",");
    let rc = std::fs::read_to_string(dir.join("icons").join("termindows.rc"))
        .unwrap()
        .replace("@ICON@", &ico)
        .replace("@VC@", &vc)
        .replace("@V@", &v);
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("termindows.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_optional()
        .expect("cannot compile the Windows resources");
}
