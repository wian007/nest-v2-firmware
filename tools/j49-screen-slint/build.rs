fn main() {
    // No glyphs in the binary: the fonts of the theme are loaded at run time.
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/screen.slint", config).unwrap();
}
