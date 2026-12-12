//! Вшивает в exe значок (assets/icon.ico) и сведения о программе — их показывают
//! Проводник, ярлыки и панель задач.

fn main() {
    // Tauri context/capabilities and embedded frontend resources. Agent launch
    // never creates a WebView2 environment; this only prepares build metadata.
    tauri_build::build();
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=frontend/dist");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-changed=vendor/pdfium/pdfium.dll");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
            panic!("Встроенная PDFium 7881 предназначена для Windows x64; другая архитектура не поддерживается этой сборкой");
        }
        if !std::path::Path::new("vendor/pdfium/pdfium.dll").is_file() {
            panic!("Встроенный PDFium не найден: запустите scripts\\build_release.ps1, чтобы автоматически загрузить PDFium 7881 и собрать один presentator.exe");
        }
        // Windows icon/version resources are generated once by tauri-build from
        // tauri.conf.json. A second winresource pass produced a duplicate
        // VERSION resource and failed the linker.
    }
}
