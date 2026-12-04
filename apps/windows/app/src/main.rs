//! Hush for Windows. See README.md. The program is Windows-only; elsewhere this is an empty shell so the
//! workspace still builds and the `hush-win-core` tests run.

#[cfg(not(windows))]
fn main() {
    eprintln!("hush-win only runs on Windows");
    std::process::exit(2);
}

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod dialogs;
#[cfg(windows)]
mod input;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod manage;
#[cfg(windows)]
mod selftest;
#[cfg(windows)]
mod uitest;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod typing;
#[cfg(windows)]
mod util;

#[cfg(windows)]
slint::include_modules!();

#[cfg(windows)]
mod run;

#[cfg(windows)]
fn main() {
    run::main();
}
