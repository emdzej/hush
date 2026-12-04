fn main() {
    // The UI is only compiled when targeting Windows, the only place the app runs. Build scripts run on the
    // host, so this checks the *target*; that also lets `cargo check --target x86_64-pc-windows-msvc` work from
    // macOS or Linux.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        slint_build::compile("ui/picker.slint").expect("compile the Slint UI");
    }
    println!("cargo:rerun-if-changed=ui/picker.slint");
    println!("cargo:rerun-if-changed=build.rs");
}
