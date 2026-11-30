fn main() {
    // No glyphs in the binary: the fonts of the theme are loaded at run time.
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    // J49_SKIN=<folder>: a skin (docs/skins.md). Its files are laid over a copy of ui/: a
    // dial.slint there replaces ui/dial.slint, and so on; a new file is added.
    println!("cargo:rerun-if-env-changed=J49_SKIN");
    let ui = match std::env::var("J49_SKIN").ok().filter(|s| !s.is_empty()) {
        None => std::path::PathBuf::from("ui"),
        Some(skin) => {
            let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ui");
            let _ = std::fs::remove_dir_all(&out);
            std::fs::create_dir_all(&out).unwrap();
            for dir in [std::path::PathBuf::from("ui"), std::path::PathBuf::from(&skin)] {
                println!("cargo:rerun-if-changed={}", dir.display());
                for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("J49_SKIN: {}: {e}", dir.display())).flatten() {
                    if e.path().is_file() {
                        std::fs::copy(e.path(), out.join(e.file_name())).unwrap();
                    }
                }
            }
            println!("cargo:warning=building the skin {skin}");
            out
        }
    };
    slint_build::compile_with_config(ui.join("screen.slint"), config).unwrap();
}
