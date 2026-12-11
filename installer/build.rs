//! Embeds the release app binary. Build it first (scripts/build-installer.ps1 does both).
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
    let app = std::env::var_os("PWA_APP_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target").join("release").join("programming-with-anything.exe"));
    println!("cargo:rerun-if-env-changed=PWA_APP_EXE");
    println!("cargo:rerun-if-changed={}", app.display());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // Without a release build the installer still compiles, and refuses to run.
    match std::fs::read(&app) {
        Ok(bytes) => std::fs::write(out.join("app.exe"), bytes)?,
        Err(_) => {
            println!("cargo:warning=No release app at {}; the installer will be empty.", app.display());
            std::fs::write(out.join("app.exe"), [])?;
        }
    }
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../assets/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("../assets/icon.ico")
            .set("ProductName", "Programming with anything")
            .set("FileDescription", "Programming with anything Setup")
            .set("LegalCopyright", "Copyright 2026 Programming with anything contributors. Apache-2.0")
            .compile()?;
    }
    Ok(())
}
