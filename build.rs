fn main() {
    #[cfg(target_os = "windows")]
    {
        if std::path::Path::new("assets/brand/glyph.ico").exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/brand/glyph.ico");
            res.set("ProductName", "GLYPH");
            res.set("FileDescription", "GLYPH — Your clipboard, refined.");
            res.set("OriginalFilename", "glyph.exe");
            res.set("InternalName", "glyph");
            res.set("LegalCopyright", "Copyright (c) GLYPH");
            if let Err(e) = res.compile() {
                println!("cargo:warning=winres skipped: {e}");
            }
        }
    }
}
