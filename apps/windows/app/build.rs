fn main() {
    // The UI is only compiled when targeting Windows, the only place the app runs. Build scripts run on the
    // host, so this checks the *target*; that also lets `cargo check --target x86_64-pc-windows-msvc` work from
    // macOS or Linux.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // app.slint holds the management window and re-exports the picker (picker.slint). The Fluent widget
        // style looks like Windows 11 and follows its light/dark setting.
        let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
        slint_build::compile_with_config("ui/app.slint", config).expect("compile the Slint UI");
    }
    println!("cargo:rerun-if-changed=ui/app.slint");
    println!("cargo:rerun-if-changed=ui/picker.slint");
    println!("cargo:rerun-if-changed=assets/icon.png");
    println!("cargo:rerun-if-changed=build.rs");
}
