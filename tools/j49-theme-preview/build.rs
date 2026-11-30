fn main() {
    // the pages of the thermostat's screen program, unchanged
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("../j49-screen-slint/ui/screen.slint", config).unwrap();
}
