//! Hush for Windows. See README.md. The program is Windows-only; elsewhere this is an empty shell so the
//! workspace still builds and the `hush-win-core` tests run.

#[cfg(not(windows))]
fn main() {
    eprintln!("hush-win only runs on Windows");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {}
