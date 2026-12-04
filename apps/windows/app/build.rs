fn main() {
    // The UI is only compiled when targeting Windows, the only place the app runs. Build scripts run on the
    // host, so this checks the *target*; that also lets `cargo check --target x86_64-pc-windows-msvc` work from
    // macOS or Linux.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // app.slint holds the management window and re-exports the picker (picker.slint). The Fluent widget
        // style looks like Windows 11 and follows its light/dark setting.
        // Translations: i18n/<lang>/LC_MESSAGES/hush-win.po, made from ../i18n/<lang>.json by i18n/po.py.
        let config = slint_build::CompilerConfiguration::new()
            .with_style("fluent".into())
            .with_bundled_translations("i18n")
            .with_default_translation_context(slint_build::DefaultTranslationContext::None);
        slint_build::compile_with_config("ui/app.slint", config).expect("compile the Slint UI");
    }
    println!("cargo:rerun-if-changed=ui/app.slint");
    println!("cargo:rerun-if-changed=ui/picker.slint");
    println!("cargo:rerun-if-changed=i18n");
    println!("cargo:rerun-if-changed=assets/icon.png");
    println!("cargo:rerun-if-changed=build.rs");
}
