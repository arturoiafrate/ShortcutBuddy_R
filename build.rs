fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        tauri_winres::WindowsResource::new()
            .set_icon("resources/assets/logo.ico")
            .compile()
            .expect("failed to embed the ShortcutBuddy icon");
    }
}
