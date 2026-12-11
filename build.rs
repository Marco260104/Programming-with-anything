fn main() -> std::io::Result<()> {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Programming with anything")
            .set("FileDescription", "Programming with anything")
            .set("LegalCopyright", "Copyright 2026 Programming with anything contributors. Apache-2.0")
            .compile()?;
    }
    Ok(())
}
