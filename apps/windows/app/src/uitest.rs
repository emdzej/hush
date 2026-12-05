//! End-to-end test of the management window, run with `hush-win --uitest --out DIR` by `ci/uitest.ps1`
//! against five throwaway `hushd` instances (fresh identities, loopback, file key store).
//!
//! It drives the window the way the buttons do (the same controller methods the callbacks call), and for a few
//! controls through *real pointer events* sent into Slint's hit-testing, then reads back what the window shows
//! and what the daemons say. It cannot move the OS mouse or type into Slint text fields the way a person does;
//! the report says which interactions went through which path. Every check is pass, fail or skip with a reason.

use crate::manage::{ui_call, UiState};
use crate::{app, autostart, capture, clipboard, typing, util};
use hush_client::Client;
use hush_win_core::phrase;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT};

// ---- report -------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum St {
    Pass,
    Fail,
    Skip,
    Info,
}

struct Report {
    out: PathBuf,
    rows: Vec<(St, String, String)>,
}

impl Report {
    fn push(&mut self, s: St, name: &str, detail: String) {
        let tag = match s {
            St::Pass => "PASS",
            St::Fail => "FAIL",
            St::Skip => "SKIP",
            St::Info => "INFO",
        };
        println!("[uitest] {tag} {name}: {detail}");
        self.rows.push((s, name.to_owned(), detail));
        self.write();
    }
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) -> bool {
        self.push(if ok { St::Pass } else { St::Fail }, name, detail.into());
        ok
    }
    fn skip(&mut self, name: &str, why: impl Into<String>) {
        self.push(St::Skip, name, why.into());
    }
    fn info(&mut self, name: &str, detail: impl Into<String>) {
        self.push(St::Info, name, detail.into());
    }
    fn failed(&self) -> usize {
        self.rows.iter().filter(|r| r.0 == St::Fail).count()
    }
    fn write(&self) {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "");
        let mut j = String::from("{\n  \"checks\": [\n");
        for (i, (s, n, d)) in self.rows.iter().enumerate() {
            let tag = match s {
                St::Pass => "pass",
                St::Fail => "fail",
                St::Skip => "skip",
                St::Info => "info",
            };
            j += &format!("    {{\"status\": \"{tag}\", \"name\": \"{}\", \"detail\": \"{}\"}}{}\n", esc(n), esc(d), if i + 1 < self.rows.len() { "," } else { "" });
        }
        let count = |t: St| self.rows.iter().filter(|r| r.0 == t).count();
        j += &format!("  ],\n  \"passed\": {},\n  \"failed\": {},\n  \"skipped\": {}\n}}\n", count(St::Pass), count(St::Fail), count(St::Skip));
        let _ = std::fs::write(self.out.join("uitest-report.json"), j);
    }
}

// ---- environment ----------------------------------------------------------------------------------

struct Env {
    root: PathBuf,
    bin: PathBuf,
    rt: tokio::runtime::Runtime,
}

/// The throwaway daemons and where they listen (set up by ci/uitest.ps1).
const C: (&str, &str) = ("c", "127.0.0.1:44361"); // the app's own daemon
const D: (&str, &str) = ("d", "127.0.0.1:44362"); // joins C; C's app approves it
const F: (&str, &str) = ("f", "127.0.0.1:44363"); // the app joins C by pointing at F
const G: (&str, &str) = ("g", "127.0.0.1:44364"); // restored from the recovery words
const H: (&str, &str) = ("h", "127.0.0.1:44365"); // denied by the app

impl Env {
    fn client(&self, d: (&str, &str)) -> Client {
        Client::new(hush_client::paths::socket_path(&self.root.join(d.0)))
    }

    fn hush(&self, d: (&str, &str), args: &[&str]) -> Result<String, String> {
        let o = std::process::Command::new(self.bin.join("hush.exe"))
            .arg("--data-dir")
            .arg(self.root.join(d.0))
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&o.stderr).into_owned())
        }
    }

    fn status(&self, d: (&str, &str)) -> Option<hush_client::models::Status> {
        self.rt.block_on(self.client(d).status()).ok()
    }
}

fn find_code(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|l| l.len() == 7 && l.as_bytes()[3] == b' ' && l.chars().filter(|c| c.is_ascii_digit()).count() == 6).map(str::to_owned)
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn wait_until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if f() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

fn state() -> Option<UiState> {
    ui_call(|m| m.t_state())
}

/// Poll the window (and ask it to refresh from its daemon) until `pred` holds.
fn wait_ui(ms: u64, mut pred: impl FnMut(&UiState) -> bool) -> Option<UiState> {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut last_refresh = Instant::now() - Duration::from_secs(5);
    loop {
        if let Some(s) = state() {
            if pred(&s) {
                return Some(s);
            }
        }
        if Instant::now() >= end {
            return None;
        }
        if last_refresh.elapsed() > Duration::from_millis(700) {
            let _ = ui_call(|m| m.t_poll());
            last_refresh = Instant::now();
        }
        pause(80);
    }
}

fn hwnd_of_window() -> Option<HWND> {
    ui_call(|m| m.hwnd().map(|h| h as usize)).flatten().map(|h| h as HWND)
}

fn shot(r: &mut Report, name: &str) {
    let _ = ui_call(|m| m.set_capturable(true));
    pause(450);
    match hwnd_of_window() {
        Some(h) => match capture::window_rgba(h) {
            Ok((w, ht, px)) => {
                let content = capture::has_content(&px);
                let saved = capture::save_png(h, &r.out.join(format!("{name}.png"))).is_ok();
                r.check(&format!("screenshot {name}"), content && saved, format!("{w}x{ht}, non-blank: {content}"));
                // The same rectangle as it is on the screen, to tell rendering from a PrintWindow artefact.
                if let Ok((sw, sh, spx)) = capture::screen_rgba(h) {
                    let _ = capture::write_png(&r.out.join(format!("{name}-screen.png")), sw, sh, &spx);
                }
                if let Some((ok, d)) = ui_call(|m| m.t_on_screen()) {
                    r.check(&format!("{name}: the whole window is on the screen"), ok, d);
                }
                if let Some(((sw, sh), scale, (cw, ch))) = ui_call(|m| m.t_sizes()) {
                    r.check(
                        &format!("{name}: Slint's window size matches the client area"),
                        sw as i32 == cw && sh as i32 == ch,
                        format!("slint {sw}x{sh} @ {scale}, client {cw}x{ch}"),
                    );
                }
            }
            Err(e) => {
                r.check(&format!("screenshot {name}"), false, e);
            }
        },
        None => {
            r.check(&format!("screenshot {name}"), false, "no window handle");
        }
    }
    let _ = ui_call(|m| m.set_capturable(false));
    pause(150);
}

/// A real pointer click into the window at a control's reported position, through Slint's hit-testing.
fn click(pos: (f32, f32)) -> bool {
    if pos.0 <= 0.0 || pos.1 <= 0.0 {
        return false;
    }
    ui_call(move |m| m.t_click(pos.0, pos.1));
    true
}

fn app_call<R: Send + 'static>(f: impl FnOnce(&mut app::Controller) -> R + Send + 'static) -> Option<R> {
    let (tx, rx) = std::sync::mpsc::channel();
    slint::invoke_from_event_loop(move || {
        let _ = tx.send(app::with(f));
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(20)).ok().flatten()
}

fn contains_any(list: &[String], needle: &str) -> bool {
    list.iter().any(|x| x.contains(needle))
}

// ---- the test ------------------------------------------------------------------------------------

pub fn run(out: PathBuf) -> i32 {
    let _ = std::fs::create_dir_all(&out);
    let mut r = Report { out: out.clone(), rows: vec![] };
    {
        let out = out.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(400));
            let _ = std::fs::write(out.join("WATCHDOG.txt"), "the UI test did not finish within 400 s; see uitest-report.json for how far it got\n");
            println!("[uitest] WATCHDOG: did not finish within 400 s");
            std::process::exit(4);
        });
    }
    let (root, bin) = match (std::env::var("HUSH_UITEST_ROOT"), std::env::var("HUSH_UITEST_BIN")) {
        (Ok(a), Ok(b)) => (PathBuf::from(a), PathBuf::from(b)),
        _ => {
            r.check("environment", false, "HUSH_UITEST_ROOT and HUSH_UITEST_BIN must be set (see ci/uitest.ps1)");
            return 1;
        }
    };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let env = Env { root, bin, rt };
    r.info("windows", std::process::Command::new("cmd").args(["/c", "ver"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default());

    let mut recovery_words: Vec<String> = Vec::new();
    let mut net_c: Option<String> = None;

    first_run_create(&mut r, &env, &mut recovery_words, &mut net_c);
    passwords(&mut r, &env, &out);
    join_approved_in_the_app(&mut r, &env);
    clips_and_devices(&mut r, &env);
    app_joins_another_network(&mut r, &env);
    restore_from_words(&mut r, &env, &recovery_words, &net_c, &out);
    settings(&mut r, &env, &out);
    pickers_with_the_window_open(&mut r, &env);

    r.write();
    let failed = r.failed();
    println!("[uitest] done: {} checks, {} failed", r.rows.len(), failed);
    if failed == 0 {
        0
    } else {
        1
    }
}

// ---- 1. first run: create an identity ------------------------------------------------------------

fn first_run_create(r: &mut Report, env: &Env, words_out: &mut Vec<String>, net_c: &mut Option<String>) {
    let _ = ui_call(|m| m.open());
    let s = wait_ui(8_000, |s| s.screen == 1);
    r.check("a device without an identity opens on the welcome screen", s.is_some(), format!("{:?}", s.as_ref().map(|s| s.screen)));
    r.check("the daemon has no identity yet", env.status(C).map(|s| !s.initialized).unwrap_or(false), "");
    pause(500);
    shot(r, "01-welcome");

    // A real pointer click on "Create identity".
    pause(300);
    let t = ui_call(|m| m.t_targets()).unwrap();
    if click(t.create) {
        let s = wait_ui(4_000, |s| s.screen == 2);
        r.check("a real click on Create identity opens the intro (through Slint's hit-testing)", s.is_some(), format!("target {:?}", t.create));
    } else {
        r.skip("a real click on Create identity", "the button did not report its position");
        let _ = ui_call(|m| m.t_start_create());
        wait_ui(4_000, |s| s.screen == 2);
    }
    pause(300);
    shot(r, "02-create-intro");

    let _ = ui_call(|m| m.t_show_phrase());
    let s = wait_ui(10_000, |s| s.screen == 3);
    let Some(s) = s else {
        r.check("the recovery words appear", false, "the screen never changed to the words");
        return;
    };
    r.check("the 24 recovery words are shown", s.words.len() == 24, format!("{} words", s.words.len()));
    r.check("they are a valid recovery phrase", phrase::check(&s.words.join(" ")).is_valid(), "word list and checksum verified");
    r.check("the daemon now has an identity", env.status(C).map(|s| s.initialized).unwrap_or(false), "");
    r.check("the window is excluded from screen capture while the words are shown", s.display_affinity == Some(0x11), format!("display affinity {:?}", s.display_affinity));
    *words_out = s.words.clone();
    pause(300);
    shot(r, "03-recovery-words");
    let s2 = state().unwrap();
    r.check("exclusion is back on after the screenshot", s2.display_affinity == Some(0x11), format!("{:?}", s2.display_affinity));

    // "Save to file…": a plain text file with a title, a warning and the 24 numbered words.
    let saved = env.root.join(phrase::FILE_NAME);
    let _ = std::fs::remove_file(&saved);
    let s3 = saved.clone();
    let _ = ui_call(move |m| m.t_save_phrase_to(s3));
    let written = wait_until(4_000, || saved.exists());
    r.check("Save to file writes the recovery phrase file", written, format!("{}", saved.display()));
    let text = std::fs::read_to_string(&saved).unwrap_or_default();
    let mut lines = text.lines();
    r.check("...starting with a title and the warning", lines.next() == Some("Hush recovery phrase") && lines.next() == Some("Anyone with these words can rebuild your identity. Keep this file offline."), format!("{:?}", text.lines().take(2).collect::<Vec<_>>()));
    r.check("...then the same 24 numbered words as the screen", phrase::from_file_text(&text) == s.words && text.contains(" 1. ") && text.contains("24. "), format!("{} words read back", phrase::from_file_text(&text).len()));
    r.check("...and the default name offered is \"Hush recovery phrase.txt\"", phrase::FILE_NAME == "Hush recovery phrase.txt", "");
    r.check("a notice tells the user to keep it offline", state().map(|s| s.banner.contains("keep it offline")).unwrap_or(false), "");
    let _ = std::fs::remove_file(&saved); // holds a throwaway CI identity's words; not left behind
    let _ = ui_call(|m| m.t_clear_banner());

    // Gating: nothing lets the user past the words until they say they wrote them down.
    let _ = ui_call(|m| m.t_finish_create());
    pause(300);
    let s = state().unwrap();
    r.check("Continue is refused before the confirmation (callback path)", s.screen == 3 && s.banner_error, format!("screen {}, banner {:?}", s.screen, s.banner));
    let t = ui_call(|m| m.t_targets()).unwrap();
    if click(t.cont) {
        pause(400);
        r.check("a real click on the disabled Continue does nothing", state().map(|s| s.screen == 3).unwrap_or(false), format!("target {:?}", t.cont));
    } else {
        r.skip("a real click on the disabled Continue", "the button did not report its position");
    }
    if click(t.wrote) {
        let ok = wait_ui(3_000, |s| s.wrote_down).is_some();
        r.check("a real click on \"I wrote all 24 words down\" ticks it", ok, format!("target {:?}", t.wrote));
    } else {
        r.skip("a real click on the confirmation box", "the control did not report its position");
        let _ = ui_call(|m| m.t_set_wrote_down(true));
    }
    pause(300);
    let t = ui_call(|m| m.t_targets()).unwrap();
    if click(t.cont) {
        let s = wait_ui(5_000, |s| s.screen == 0);
        r.check("a real click on Continue then leaves the words", s.is_some(), format!("target {:?}", t.cont));
    } else {
        r.skip("a real click on Continue", "the button did not report its position");
        let _ = ui_call(|m| m.t_finish_create());
        wait_ui(5_000, |s| s.screen == 0);
    }
    let s = state().unwrap();
    r.check("the words are gone from the window", s.words.is_empty(), format!("{} words left", s.words.len()));
    r.check("the window is capturable again once the words are gone", s.display_affinity == Some(0), format!("{:?}", s.display_affinity));
    *net_c = env.status(C).and_then(|s| s.net_id);
    r.check("the network id is known", net_c.is_some(), format!("{:?}", net_c));
    pause(500);
    shot(r, "04-clips-empty");
}

// ---- 2. passwords -------------------------------------------------------------------------------

fn passwords(r: &mut Report, env: &Env, out: &Path) {
    let _ = ui_call(|m| m.t_goto(1));
    wait_ui(5_000, |s| s.page == 1);

    // Add through the form; an empty form is refused with a reason.
    let _ = ui_call(|m| m.t_login_add());
    wait_ui(3_000, |s| s.sheet == 1);
    let _ = ui_call(|m| m.t_form_save());
    pause(300);
    let s = state().unwrap();
    r.check("saving an empty form is refused with a reason", s.sheet == 1 && !s.sheet_error.is_empty(), format!("{:?}", s.sheet_error));
    let _ = ui_call(|m| m.t_form("Example Cloud", "https://cloud.example.com", "alex@example.com", "Cl-demo-0", "A note"));
    let _ = ui_call(|m| m.t_form_save());
    let s = wait_ui(8_000, |s| s.sheet == 0 && contains_any(&s.logins, "Example Cloud"));
    r.check("a login added in the form appears in the list", s.is_some(), "");

    // CSV import.
    let csv = env.root.join("demo.csv");
    let _ = std::fs::write(
        &csv,
        "Title,URL,Username,Password,Notes,OTPAuth\nGitHub,https://github.com,alex@example.com,Gh-demo-1,,\nGitHub (work),https://github.com,alex.work,Gh-demo-2,,\nGitea,https://git.example.org,alex,Gt-demo-3,,\nFastmail,https://app.fastmail.com,alex@example.com,Fm-demo-4,,\nBank,https://bank.example.com,alex-4821,Bk-demo-5,,\nNetflix,https://netflix.com,alex@example.com,Nf-demo-6,,\n",
    );
    let csv2 = csv.clone();
    let _ = ui_call(move |m| m.t_import_csv(csv2));
    let s = wait_ui(10_000, |s| s.logins.len() >= 7);
    r.check("a CSV import adds its logins", s.is_some(), format!("{:?}", s.as_ref().map(|s| s.logins.len())));
    let s = state().unwrap();
    r.check("...and reminds the user to delete the plain-text file", s.banner.contains("delete it now"), format!("{:?}", s.banner));
    let _ = std::fs::remove_file(&csv);

    // Detail, masked, reveal.
    let found = ui_call(|m| m.t_select_login_titled("GitHub")).unwrap_or(false);
    r.check("a login can be selected", found, "");
    let s = wait_ui(5_000, |s| s.detail_user == "alex@example.com").unwrap_or_else(|| state().unwrap());
    r.check("its details show, and the password is masked", s.detail_user == "alex@example.com" && !s.detail_pass_revealed && !s.detail_pass.contains("Gh-demo-1"), format!("shows {:?}", s.detail_pass));
    shot(r, "05-passwords");
    let _ = ui_call(|m| m.t_reveal());
    let s = wait_ui(5_000, |s| s.detail_pass_revealed);
    r.check("Reveal shows the password", s.as_ref().map(|s| s.detail_pass == "Gh-demo-1").unwrap_or(false), "");
    r.check("...with the window kept out of screen capture (M18)", s.as_ref().map(|s| s.display_affinity == Some(0x11)).unwrap_or(false), format!("{:?}", s.as_ref().map(|s| s.display_affinity)));
    let _ = ui_call(|m| m.t_reveal());
    let s = wait_ui(3_000, |s| !s.detail_pass_revealed);
    r.check("Hide masks it again", s.map(|s| !s.detail_pass.contains("Gh-demo-1")).unwrap_or(false), "");

    // Copy: on the clipboard marked for exclusion from history, then cleared.
    let _ = clipboard::set_text("before");
    let _ = ui_call(|m| m.t_copy_pass());
    let copied = wait_until(6_000, || clipboard::read_text().as_deref() == Some("Gh-demo-1"));
    r.check("Copy puts the password on the clipboard", copied, "");
    let f = clipboard::formats().unwrap_or_default();
    r.check("...marked so clipboard history and cloud sync skip it", f.iter().any(|n| n == "ExcludeClipboardContentFromMonitorProcessing") && f.iter().any(|n| n == "CanIncludeInClipboardHistory"), format!("{f:?}"));
    let cleared = wait_until(9_000, || clipboard::read_text().as_deref() != Some("Gh-demo-1"));
    r.check("...and it is cleared after the timeout (shortened to 3 s here)", cleared, "");

    // Edit.
    let _ = ui_call(|m| m.t_detail_edit());
    let s = wait_ui(6_000, |s| s.sheet == 1);
    r.check("Edit opens the form", s.is_some(), "");
    let _ = ui_call(|m| m.t_form("GitHub (edited)", "https://github.com", "alex@example.com", "Gh-new-2", "edited"));
    let _ = ui_call(|m| m.t_form_save());
    let s = wait_ui(8_000, |s| s.sheet == 0 && contains_any(&s.logins, "GitHub (edited)"));
    r.check("an edit replaces the login (renamed, no duplicate)", s.as_ref().map(|s| !s.logins.iter().any(|t| t == "GitHub") && s.logins.len() == 7).unwrap_or(false), format!("{:?}", s.map(|s| s.logins)));
    let cl = env.client(C);
    let pw = env.rt.block_on(async {
        let e = cl.entries().await.ok()?.into_iter().find(|e| e.title == "GitHub (edited)")?;
        cl.credential(&e.id).await.ok().map(|c| c.password)
    });
    r.check("the daemon holds the new password", pw.as_deref() == Some("Gh-new-2"), "");

    // Delete, with confirmation.
    let _ = ui_call(|m| m.t_select_login_titled("Gitea"));
    pause(400);
    let _ = ui_call(|m| m.t_detail_delete());
    let s = wait_ui(3_000, |s| s.sheet == 2);
    r.check("Delete asks first", s.map(|s| s.confirm_text.contains("cannot be undone")).unwrap_or(false), "");
    let _ = ui_call(|m| m.t_cancel_sheet());
    pause(500);
    r.check("cancelling keeps the login", state().map(|s| contains_any(&s.logins, "Gitea")).unwrap_or(false), "");
    let _ = ui_call(|m| m.t_detail_delete());
    wait_ui(3_000, |s| s.sheet == 2);
    let _ = ui_call(|m| m.t_confirm());
    let s = wait_ui(8_000, |s| s.sheet == 0 && !contains_any(&s.logins, "Gitea"));
    r.check("confirming deletes it", s.is_some(), "");

    // Search.
    let _ = ui_call(|m| m.t_search_logins("fast"));
    pause(300);
    r.check("search narrows the list", state().map(|s| s.logins == vec!["Fastmail".to_owned()]).unwrap_or(false), "");
    let _ = ui_call(|m| m.t_search_logins(""));

    // Encrypted export.
    let _ = ui_call(|m| m.t_export_open());
    wait_ui(3_000, |s| s.sheet == 3);
    let _ = ui_call(|m| m.t_export_passphrases("correct horse battery", "correct horse batterz"));
    let bad = ui_call(|m| m.t_export_validate()).unwrap();
    r.check("an export passphrase typed twice must match", bad.is_err(), format!("{bad:?}"));
    let _ = ui_call(|m| m.t_export_passphrases("correct horse battery", "correct horse battery"));
    r.check("a matching, long enough passphrase is accepted", ui_call(|m| m.t_export_validate()).unwrap().is_ok(), "");
    let backup = env.root.join("hush-backup.hush");
    let b2 = backup.clone();
    let _ = ui_call(move |m| m.t_export_to(b2, "correct horse battery"));
    let written = wait_until(10_000, || std::fs::metadata(&backup).map(|m| m.len() > 64).unwrap_or(false));
    r.check("the backup file is written", written, "");
    let bytes = std::fs::read(&backup).unwrap_or_default();
    r.check("...and holds no plain text", !bytes.windows(8).any(|w| w == b"Gh-new-2") && !bytes.windows(7).any(|w| w == b"Fastmail" || w == b"Netflix"), format!("{} bytes", bytes.len()));
    let _ = ui_call(|m| m.t_cancel_sheet());
    let _ = std::fs::copy(&backup, out.join("backup-for-test.hush")); // not uploaded as an artifact by the workflow
    let _ = std::fs::remove_file(out.join("backup-for-test.hush"));

    // A Wi-Fi network (demo values): the form checks it, the detail shows its name and a QR code.
    let _ = ui_call(|m| m.t_login_add_wifi());
    wait_ui(3_000, |s| s.sheet == 5);
    let _ = ui_call(|m| m.t_wifi_form("Demo Wi-Fi", 0, "short", false));
    let _ = ui_call(|m| m.t_wifi_form_save());
    let s = wait_ui(5_000, |s| !s.sheet_error.is_empty()).unwrap_or_else(|| state().unwrap());
    r.check("a WPA password under 8 characters is refused with a reason", s.sheet == 5 && !s.sheet_error.is_empty(), format!("{:?}", s.sheet_error));
    let _ = ui_call(|m| m.t_wifi_form("Demo Wi-Fi", 0, "demo-wifi-pass", true));
    let _ = ui_call(|m| m.t_wifi_form_save());
    let s = wait_ui(8_000, |s| s.sheet == 0 && contains_any(&s.logins, "Demo Wi-Fi"));
    r.check("a Wi-Fi network added in its form appears in the list", s.is_some(), "");
    let _ = ui_call(|m| m.t_select_login_titled("Demo Wi-Fi"));
    let s = wait_ui(6_000, |s| s.detail_ssid == "Demo Wi-Fi").unwrap_or_else(|| state().unwrap());
    r.check("the QR (which holds the password) is not drawn until asked for", s.detail_qr_px == 0, format!("qr {}px", s.detail_qr_px));
    let _ = ui_call(|m| m.t_show_qr());
    let s = wait_ui(6_000, |s| s.detail_qr_px > 0).unwrap_or_else(|| state().unwrap());
    r.check("its detail shows the network and a QR code", s.detail_wifi && s.detail_ssid == "Demo Wi-Fi" && s.detail_qr_px > 0, format!("wifi {} ssid {:?} qr {}px", s.detail_wifi, s.detail_ssid, s.detail_qr_px));
    shot(r, "05b-wifi");
    let share = env.rt.block_on(env.client(C).vault_wifi("Demo Wi-Fi"));
    r.check("the daemon holds it as a hidden WPA network", share.as_ref().map(|w| w.qr == "WIFI:T:WPA;S:Demo Wi-Fi;P:demo-wifi-pass;H:true;;").unwrap_or(false), format!("{:?}", share.map(|w| w.qr)));
}

// ---- 3. a device joins; the app approves it --------------------------------------------------------------

fn join_approved_in_the_app(r: &mut Report, env: &Env) {
    // H first: a request the app denies.
    match env.hush(H, &["join", C.1]) {
        Ok(text) => {
            let code = find_code(&text).unwrap_or_default();
            let _ = ui_call(|m| m.t_goto(1)); // stay on Passwords to see the in-window notice
            let s = wait_ui(10_000, |s| contains_any(&s.pending, &code) || s.banner.contains("wants to join"));
            r.check("a join request shows up in the window while the user is elsewhere", s.is_some(), format!("code {code}"));
            let _ = ui_call(|m| m.t_goto(2));
            let s = wait_ui(8_000, |s| s.page == 2 && contains_any(&s.pending, &code));
            r.check("the Devices page lists it with the same code the other device shows", s.is_some(), format!("code {code}"));
            let _ = ui_call(|m| m.t_deny_first());
            let gone = wait_ui(8_000, |s| s.pending.is_empty());
            r.check("Deny removes the request", gone.is_some(), "");
            let denied = wait_until(10_000, || env.status(H).map(|s| !s.initialized && s.joining_code.is_none()).unwrap_or(false));
            r.check("the denied device is not added and stops waiting", denied, "");
        }
        Err(e) => {
            r.check("a second device can ask to join", false, e);
        }
    }

    // D: approved through the app's own Approve button (a real click).
    let code = match env.hush(D, &["join", C.1]) {
        Ok(text) => find_code(&text),
        Err(e) => {
            r.check("a device asks to join", false, e);
            return;
        }
    };
    let code = code.unwrap_or_default();
    r.check("the joining device prints a code", code.len() == 7, code.clone());
    // The person checks the code on the joining device as well; the grant is taken only then.
    let _ = env.hush(D, &["confirm", "yes"]);
    let s = wait_ui(10_000, |s| s.pending.iter().any(|p| p.contains(&code)));
    r.check("the app shows the request with the identical code", s.is_some(), format!("pending {:?}", s.map(|s| s.pending)));
    pause(600);
    shot(r, "06-join-request");
    let t = ui_call(|m| m.t_targets()).unwrap();
    if click(t.approve) {
        r.check("a real click on Approve was delivered", true, format!("target {:?}", t.approve));
    } else {
        r.skip("a real click on Approve", "the button did not report its position");
        let _ = ui_call(|m| m.t_approve_first());
    }
    // Approve asks first, naming the code (M14).
    let c2 = code.clone();
    let s = wait_ui(5_000, move |s| s.sheet == 2 && s.confirm_text.contains(&c2));
    r.check("Approve asks first, repeating the code", s.is_some(), format!("{:?}", state().map(|s| s.confirm_text)));
    pause(400);
    shot(r, "06b-approve-confirm");
    let _ = ui_call(|m| m.t_confirm());
    let joined = wait_until(15_000, || env.status(D).map(|s| s.initialized).unwrap_or(false));
    r.check("approving in the app makes the second daemon a member", joined, "");
    let same = env.status(C).and_then(|c| c.net_id) == env.status(D).and_then(|d| d.net_id);
    r.check("...of the same network", same, "");
    let s = wait_ui(8_000, |s| s.devices.len() >= 2 && contains_any(&s.devices, "iPad"));
    r.check("the Devices page lists both devices", s.is_some(), "");
    // Connect them for the clip checks.
    let _ = env.hush(C, &["peer", "add", D.1]);
    let _ = env.hush(D, &["peer", "add", C.1]);
    let up = wait_ui(25_000, |s| s.devices.iter().any(|d| d.contains("iPad") && d.contains("Connected")));
    r.check("the devices connect", up.is_some(), "");
    pause(400);
    shot(r, "07-devices");
}

// ---- 4. clips and removing a device -------------------------------------------------------------------------

fn clips_and_devices(r: &mut Report, env: &Env) {
    // Previews are off by default; this part reads clip text on the device that did not copy it.
    let _ = env.hush(C, &["previews", "on"]);
    let _ = env.hush(D, &["previews", "on"]);
    let _ = env.hush(D, &["send", "https://example.com/pricing"]);
    let _ = env.hush(D, &["send", "Meeting moved to Thursday, see the calendar invite"]);
    let file = env.root.join("invoice-2026-11.pdf");
    let _ = std::fs::write(&file, "Quarterly numbers");
    let _ = env.hush(D, &["send", "--file", file.to_str().unwrap()]);
    let _ = ui_call(|m| m.t_goto(0));
    let s = wait_ui(15_000, |s| contains_any(&s.clips, "example.com/pricing") && contains_any(&s.clips, "invoice-2026-11.pdf"));
    r.check("clips copied on another device appear in the window", s.is_some(), "");
    if let Some(s) = &s {
        r.check("...and say they are fetched on demand", s.clips.iter().any(|c| c.contains("pricing") && c.contains("On demand")), format!("{:?}", s.clips));
    }
    shot(r, "08-clips");
    let _ = clipboard::set_text("before");
    let _ = ui_call(|m| m.t_copy_clip_containing("calendar invite"));
    let ok = wait_until(10_000, || clipboard::read_text().as_deref() == Some("Meeting moved to Thursday, see the calendar invite"));
    r.check("Copy fetches the clip and puts it on the clipboard", ok, "");
    let f = clipboard::formats().unwrap_or_default();
    r.check("...marked for exclusion from Windows clipboard history", f.iter().any(|n| n == "CanIncludeInClipboardHistory"), format!("{f:?}"));

    let _ = clipboard::set_text("sent from the Windows app");
    let _ = ui_call(|m| m.t_send_clipboard());
    let seen = wait_until(15_000, || env.hush(D, &["clips"]).map(|t| t.contains("sent from the Windows app")).unwrap_or(false));
    r.check("Send clipboard reaches the other device", seen, "");
    let f2 = env.root.join("notes.txt");
    let _ = std::fs::write(&f2, "notes");
    let f3 = f2.clone();
    let _ = ui_call(move |m| m.t_send_file(f3));
    let seen = wait_until(15_000, || env.hush(D, &["clips"]).map(|t| t.contains("notes.txt")).unwrap_or(false));
    r.check("Send file reaches the other device, with its name", seen, "");
    let found = ui_call(|m| m.t_pin_clip_containing("pricing")).unwrap_or(false);
    // The pin goes to the daemon in the background: wait for it there, not just for the row.
    let pinned = wait_until(8_000, || env.rt.block_on(env.client(C).clips(50)).map(|v| v.iter().any(|c| c.pinned)).unwrap_or(false));
    r.check("a clip can be pinned", found && pinned, format!("row found: {found}"));

    // Pause / resume from the window.
    let _ = ui_call(|m| m.t_pause(true));
    r.check("Pause tells the daemon to stop recording", wait_until(8_000, || env.status(C).map(|s| s.paused).unwrap_or(false)), "");
    let _ = ui_call(|m| m.t_pause(false));
    r.check("Resume turns it back on", wait_until(8_000, || env.status(C).map(|s| !s.paused).unwrap_or(false)), "");

    // Remove the device.
    let _ = ui_call(|m| m.t_goto(2));
    wait_ui(5_000, |s| s.page == 2 && contains_any(&s.devices, "iPad"));
    let before_epoch = env.status(C).and_then(|s| s.key_epoch);
    let found = ui_call(|m| m.t_remove_device_named("iPad")).unwrap_or(false);
    r.check("Remove finds the device", found, "");
    let s = wait_ui(3_000, |s| s.sheet == 2);
    r.check("...and says what it does and does not do", s.map(|s| s.confirm_text.contains("stop trusting iPad") && s.confirm_text.contains("change the passwords that mattered")).unwrap_or(false), "");
    pause(300);
    shot(r, "09-remove-device");
    let _ = ui_call(|m| m.t_cancel_sheet());
    pause(300);
    r.check("cancelling keeps the device", state().map(|s| contains_any(&s.devices, "iPad")).unwrap_or(false), "");
    let _ = ui_call(|m| m.t_remove_device_named("iPad"));
    wait_ui(3_000, |s| s.sheet == 2);
    let _ = ui_call(|m| m.t_confirm());
    let s = wait_ui(12_000, |s| s.sheet == 0 && !contains_any(&s.devices, "iPad"));
    r.check("confirming removes it from the list", s.is_some(), "");
    let after_epoch = env.status(C).and_then(|s| s.key_epoch);
    r.check("the vault key was rotated", after_epoch > before_epoch, format!("epoch {before_epoch:?} -> {after_epoch:?}"));
    let revoked = wait_until(15_000, || env.status(D).map(|s| s.revoked).unwrap_or(false));
    if revoked {
        r.check("the removed device was told it was removed", true, "");
    } else {
        r.skip("the removed device was told", "best effort by design; it did not hear within 15 s");
    }
}

// ---- 5. the app joins a network (and a denied attempt) ------------------------------------------------------

fn app_joins_another_network(r: &mut Report, env: &Env) {
    let f = env.client(F);
    let _ = ui_call(move |m| {
        m.t_set_client(f);
        m.t_reset_onboarding(false);
    });
    let s = wait_ui(6_000, |s| s.screen == 1);
    r.check("pointing the window at a device with no identity shows the welcome screen", s.is_some(), "");
    let _ = ui_call(|m| m.t_start_join());
    wait_ui(4_000, |s| s.screen == 4);
    shot(r, "10-join-choose");
    let _ = ui_call(|m| m.t_join_address("my-laptop"));
    pause(300);
    let s = state().unwrap();
    r.check("an address that is not an address is explained, not sent", s.screen == 4 && !s.found.contains(&"x".to_owned()), format!("screen {}", s.screen));

    // First attempt: denied from the other side.
    let _ = ui_call(|m| m.t_join_address(C.1));
    let s = wait_ui(15_000, |s| s.screen == 5 && !s.join_code.is_empty());
    r.check("asking to join shows a code to compare", s.is_some(), format!("{:?}", s.as_ref().map(|s| s.join_code.clone())));
    let app_code = s.map(|s| s.join_code).unwrap_or_default();
    pause(500);
    shot(r, "11-join-waiting");
    let theirs = env.hush(C, &["pending"]).unwrap_or_default();
    r.check("the other device shows the same code", theirs.contains(&app_code) && !app_code.is_empty(), format!("app {app_code}"));
    let _ = env.hush(C, &["deny", &app_code]);
    let s = wait_ui(20_000, |s| s.screen == 5 && s.join_failed);
    r.check("a denied request is reported", s.is_some(), "");
    shot(r, "12-join-denied");
    let _ = ui_call(|m| {
        m.win.invoke_try_again();
    });
    wait_ui(4_000, |s| s.screen == 4);

    // Second attempt: approved.
    let _ = ui_call(|m| m.t_join_address(C.1));
    let s = wait_ui(15_000, |s| s.screen == 5 && !s.join_code.is_empty() && !s.join_failed);
    let app_code = s.map(|s| s.join_code).unwrap_or_default();
    let theirs = env.hush(C, &["pending"]).unwrap_or_default();
    r.check("trying again shows a new code, matching on the other device", !app_code.is_empty() && theirs.contains(&app_code), format!("app {app_code}"));
    // The window asks whether the other device shows the same code; answering yes lets the approval through.
    let _ = ui_call(|m| m.t_join_confirm(true));
    let s = wait_ui(5_000, |s| s.join_confirmed);
    r.check("answering the code question in the window confirms the join", s.is_some(), "");
    let _ = env.hush(C, &["approve", &app_code]);
    let s = wait_ui(25_000, |s| s.screen == 0);
    r.check("approval takes the window into the app", s.is_some(), "");
    r.check("the device is now a member of the same network", env.status(F).and_then(|s| s.net_id) == env.status(C).and_then(|s| s.net_id), "");
    r.check("the window says so", state().map(|s| s.banner.contains("joined")).unwrap_or(false), "");
}

// ---- 6. restore from the recovery words ----------------------------------------------------------------------

fn restore_from_words(r: &mut Report, env: &Env, words: &[String], net_c: &Option<String>, out: &Path) {
    if words.len() != 24 {
        r.skip("restore from the recovery words", "the words were not captured earlier");
        return;
    }
    let g = env.client(G);
    let _ = ui_call(move |m| {
        m.t_set_client(g);
        m.t_reset_onboarding(false);
    });
    wait_ui(6_000, |s| s.screen == 1);
    let _ = ui_call(|m| m.t_start_restore());
    wait_ui(4_000, |s| s.screen == 6);

    let _ = ui_call(|m| m.t_restore_type("abandon abanddon"));
    let s = state().unwrap();
    r.check("a misspelt word is pointed out by position", !s.restore_ok && s.restore_status.contains("position 2"), format!("{:?}", s.restore_status));
    let short = words[..23].join(" ");
    let _ = ui_call(move |m| m.t_restore_type(&short));
    let s = state().unwrap();
    r.check("a short phrase says how many words are missing", !s.restore_ok && s.restore_status.contains("1 to go"), format!("{:?}", s.restore_status));
    let mut wrong = words.to_vec();
    wrong.swap(0, 1);
    let wrong = wrong.join(" ");
    let _ = ui_call(move |m| m.t_restore_type(&wrong));
    let s = state().unwrap();
    r.check("24 real words in the wrong order are rejected", !s.restore_ok, format!("{:?}", s.restore_status));
    let _ = ui_call(|m| m.t_do_restore());
    pause(500);
    r.check("Restore does nothing until the phrase is right", env.status(G).map(|s| !s.initialized).unwrap_or(false) && state().map(|s| s.screen == 6).unwrap_or(false), "");

    let right = words.join("\n");
    let _ = ui_call(move |m| m.t_restore_type(&right));
    let s = state().unwrap();
    r.check("the right phrase is accepted", s.restore_ok, format!("{:?}", s.restore_status));
    pause(300);
    let _ = ui_call(|m| m.t_do_restore());
    let s = wait_ui(15_000, |s| s.screen == 7);
    r.check("restoring leads to the backup step", s.is_some(), "");
    r.check("the restored device has the same identity (same network id)", env.status(G).and_then(|s| s.net_id) == *net_c, format!("{:?} vs {:?}", env.status(G).and_then(|s| s.net_id), net_c));
    r.check("...and its vault is empty: the phrase restores identity, not data", env.rt.block_on(env.client(G).entries()).map(|v| v.is_empty()).unwrap_or(false), "");
    shot(r, "13-restore-done");

    // Import the backup made earlier: first with a wrong passphrase, then the right one.
    let _ = ui_call(|m| m.t_restore_finish());
    wait_ui(4_000, |s| s.screen == 0);
    let backup = env.root.join("hush-backup.hush");
    let b = backup.clone();
    let _ = ui_call(move |m| m.t_backup_open(b, "not the passphrase"));
    wait_ui(3_000, |s| s.sheet == 4);
    let _ = ui_call(|m| m.t_backup_run());
    let s = wait_ui(10_000, |s| !s.sheet_error.is_empty());
    r.check("a wrong backup passphrase is refused with a reason", s.is_some(), format!("{:?}", s.map(|s| s.sheet_error)));
    r.check("...and nothing was imported", env.rt.block_on(env.client(G).entries()).map(|v| v.is_empty()).unwrap_or(false), "");
    let b = backup.clone();
    let _ = ui_call(move |m| m.t_backup_open(b, "correct horse battery"));
    let _ = ui_call(|m| m.t_backup_run());
    let s = wait_ui(15_000, |s| s.sheet == 0 && s.banner.contains("Imported"));
    r.check("the right passphrase restores the logins", s.is_some(), format!("{:?}", state().map(|s| s.banner)));
    let _ = ui_call(|m| m.t_goto(1));
    let s = wait_ui(8_000, |s| s.logins.len() >= 6);
    r.check("they show up in the restored device's list", s.as_ref().map(|s| contains_any(&s.logins, "GitHub (edited)") && !contains_any(&s.logins, "Gitea")).unwrap_or(false), format!("{:?}", s.map(|s| s.logins)));
    shot(r, "14-restored-passwords");
    let _ = std::fs::remove_file(out.join("hush-backup.hush"));
}

// ---- 7. settings ---------------------------------------------------------------------------------------------

fn settings(r: &mut Report, env: &Env, _out: &Path) {
    let _ = ui_call(|m| m.t_goto(3));
    let s = wait_ui(4_000, |s| s.page == 3);
    r.check("Settings lists the shortcuts", s.as_ref().map(|s| s.hotkeys.contains("Ctrl+Alt+P") && s.hotkeys.contains("Ctrl+Alt+Shift+V")).unwrap_or(false), "");
    let _ = ui_call(|m| m.t_pause(true));
    r.check("the pause switch is applied by the daemon", wait_until(8_000, || env.status(G).map(|s| s.paused).unwrap_or(false)), "");
    let _ = ui_call(|m| m.t_pause(false));
    wait_until(8_000, || env.status(G).map(|s| !s.paused).unwrap_or(false));

    let was = autostart::is_enabled();
    let _ = ui_call(|m| m.t_autostart(true));
    pause(500);
    let cmd = autostart::registered_command();
    r.check("\"Start with Windows\" writes the per-user Run key", cmd.as_deref().map(|c| c.contains("hush-win") && c.contains("--background")).unwrap_or(false), format!("{cmd:?}"));
    shot(r, "15-settings");
    let _ = ui_call(|m| m.t_autostart(false));
    pause(500);
    r.check("...and turning it off removes it", !autostart::is_enabled(), "");
    if was {
        let _ = autostart::set(true); // put back what the machine had
    }
}

// ---- 8. the pickers still never take focus while this window is open ------------------------------------------

fn pickers_with_the_window_open(r: &mut Report, env: &Env) {
    // Back to the first daemon, which has data.
    let c = env.client(C);
    let _ = ui_call(move |m| {
        m.t_set_client(c);
        m.t_reset_onboarding(true);
    });
    let _ = ui_call(|m| m.t_goto(0));
    pause(800);
    let _ = ui_call(|m| m.open());
    let main = hwnd_of_window();
    let Some(main) = main else {
        r.skip("pickers with the window open", "no window handle");
        return;
    };
    // Make the management window the foreground window, as it is when the user works in it.
    let fg = wait_until(6_000, || {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(main) };
        util::foreground() == main
    });
    if !fg {
        r.skip("pickers with the window open", "Windows would not make the management window the foreground window on this runner");
        return;
    }
    // Read the picker's state straight from the shared Arc (as the self-test does), not through the event loop.
    let Some(sh) = app_call(|c| c.shared.clone()) else {
        r.check("pickers with the window open: picker state reachable", false, "app_call returned nothing");
        return;
    };
    let visible = || sh.visible.load(std::sync::atomic::Ordering::SeqCst);
    let fg_desc = || {
        let f = util::foreground();
        format!("foreground {:?} {:?}, window {:?}", f, util::window_title(f), main)
    };
    let mods = [VK_CONTROL, VK_MENU, VK_SHIFT];
    typing::chord_as_user(&mods, 0x56); // Ctrl+Alt+Shift+V
    let opened = wait_until(6_000, visible);
    r.check("the clips hotkey opens the picker while the management window is in front", opened, "");
    let hooked = wait_until(3_000, crate::input::hook_installed);
    r.check("...the keyboard hook is installed", hooked, "");
    pause(300);
    r.check("...and the picker did not take focus from it", util::foreground() == main, fg_desc());
    r.info("keys before Esc", crate::input::diag());
    let accepted = typing::tap_as_user(VK_ESCAPE);
    let closed = wait_until(4_000, || !visible());
    let detail = format!(
        "SendInput accepted {accepted}/2, visible {}, hook {}, query {:?}, {}; {}",
        visible(),
        crate::input::hook_installed(),
        sh.query.lock().unwrap(),
        fg_desc(),
        crate::input::diag()
    );
    r.check("Esc closes the picker", closed, detail);
    if !closed {
        // Diagnostic only: does a second Esc close it (a timing race), or is Esc not reaching the hook at all?
        let a2 = typing::tap_as_user(VK_ESCAPE);
        let second = wait_until(3_000, || !visible());
        r.info("a second Esc", format!("accepted {a2}/2, closed: {second}; {}", crate::input::diag()));
        if !second {
            // Did Windows drop the hook? Reinstall it and try once more.
            let _ = app_call(|c| c.t_reinstall_hook());
            pause(400);
            let a3 = typing::tap_as_user(VK_ESCAPE);
            let third = wait_until(3_000, || !visible());
            r.info("Esc after reinstalling the hook", format!("accepted {a3}/2, closed: {third}; {}", crate::input::diag()));
            if !third {
                let _ = app_call(|c| c.hide());
            }
        }
    }
    r.check("...and the management window kept focus", wait_until(1_500, || util::foreground() == main), fg_desc());
    let _ = ui_call(|m| m.t_clear_banner());
}
