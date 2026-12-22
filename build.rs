fn main() {
    let config = slint_build::CompilerConfiguration::new().with_edition((1, 19));
    slint_build::compile_with_config("ui/main.slint", config)
        .expect("failed to compile ui/main.slint");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        tauri_winres::WindowsResource::new()
            .set_icon("resources/assets/logo.ico")
            .compile()
            .expect("failed to embed the ShortcutBuddy icon");
    }
}
