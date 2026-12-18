// Build script to embed the Windows icon into the executable.
//
// `embed_resource::compile` checks the compilation target itself and returns
// `NotWindows` for other targets, so it runs unconditionally. A host-side
// `#[cfg(target_os = "windows")]` would describe the build machine instead of
// the target and skip the icon when cross-compiling for Windows.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/file_icon.ico");
    println!("cargo:rerun-if-changed=resources/windows/app.rc");
    // `rust_i18n::i18n!` embeds `locales/` at compile time without tracking it, so an
    // edited translation would otherwise keep the stale text until an unrelated rebuild.
    println!("cargo:rerun-if-changed=locales");
    if let Err(error) = embed_resource::compile("resources/windows/app.rc", embed_resource::NONE)
        .manifest_required()
    {
        panic!("failed to embed the Windows icon resource: {error}");
    }

    // The vendored OpenSSL that libssh2 links on Windows ships no PDB, so MSVC emits one
    // harmless LNK4099 ("PDB was not found") per object. Silence that warning only.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/IGNORE:4099");
    }
}
