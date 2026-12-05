//! CI-only driver for the management window. It calls the real widgets' handlers in-process (set text,
//! emit clicks) against a real hushd and checks what the UI and the daemon then show. It does not
//! inject any input events, and refuses to run outside CI.
//!
//! Modes: `create` (first device), `join` (joins the hushd at $HUSHUI_JOIN_ADDR, then approves a
//! third device that asks to join it). The orchestration and the other hushd instances are in
//! tests/ci-ui.sh.

use crate::{manage::Manager, App};
use gtk4 as gtk;
use gtk::{glib, prelude::*};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

fn find(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if root.widget_name() == name {
        return Some(root.clone());
    }
    let mut c = root.first_child();
    while let Some(w) = c {
        if let Some(f) = find(&w, name) {
            return Some(f);
        }
        c = w.next_sibling();
    }
    None
}

fn find_all(root: &gtk::Widget, name: &str, out: &mut Vec<gtk::Widget>) {
    if root.widget_name() == name {
        out.push(root.clone());
    }
    let mut c = root.first_child();
    while let Some(w) = c {
        find_all(&w, name, out);
        c = w.next_sibling();
    }
}

fn labels(root: &gtk::Widget, out: &mut Vec<String>) {
    if let Some(l) = root.downcast_ref::<gtk::Label>() {
        out.push(l.text().to_string());
    }
    let mut c = root.first_child();
    while let Some(w) = c {
        labels(&w, out);
        c = w.next_sibling();
    }
}

fn all_toplevels() -> Vec<gtk::Widget> {
    gtk::Window::list_toplevels().into_iter().filter(|w| w.is_visible()).collect()
}

/// Search every open window (the main one and dialogs).
fn find_any(name: &str) -> Option<gtk::Widget> {
    all_toplevels().iter().find_map(|w| find(w, name))
}

fn any_label_contains(text: &str) -> bool {
    all_toplevels().iter().any(|w| {
        let mut v = vec![];
        labels(w, &mut v);
        v.iter().any(|l| l.contains(text))
    })
}

struct Run {
    m: Rc<Manager>,
    dir: PathBuf,
    checks: std::cell::Cell<u32>,
}

impl Run {
    fn ok(&self, what: &str) {
        self.checks.set(self.checks.get() + 1);
        println!("ok   {what}");
    }

    fn fail(&self, what: &str) -> ! {
        println!("FAIL {what}");
        let _ = std::fs::write(self.dir.join("uitest-failed"), what);
        crate::snapshot(self.m.window.upcast_ref(), &self.dir.join("failure.png").to_string_lossy());
        std::process::exit(1);
    }

    async fn until(&self, what: &str, secs: u64, f: impl Fn() -> bool) {
        for _ in 0..secs * 10 {
            if f() {
                self.ok(what);
                return;
            }
            glib::timeout_future(Duration::from_millis(100)).await;
        }
        self.fail(&format!("timed out waiting for: {what}"));
    }

    async fn shot(&self, name: &str) {
        glib::timeout_future(Duration::from_millis(600)).await;
        crate::snapshot(self.m.window.upcast_ref(), &self.dir.join(format!("{name}.png")).to_string_lossy());
    }

    async fn shot_dialog(&self, name: &str, widget: &gtk::Widget) {
        glib::timeout_future(Duration::from_millis(600)).await;
        if let Some(w) = widget.root().and_then(|r| r.downcast::<gtk::Window>().ok()) {
            crate::snapshot(&w, &self.dir.join(format!("{name}.png")).to_string_lossy());
        }
    }

    fn click(&self, name: &str) {
        let Some(w) = find_any(name) else { self.fail(&format!("no widget named {name}")) };
        let Some(b) = w.downcast_ref::<gtk::Button>() else { self.fail(&format!("{name} is not a button")) };
        if !b.is_sensitive() {
            self.fail(&format!("{name} is disabled"));
        }
        b.emit_clicked();
    }

    fn set_text(&self, name: &str, text: &str) {
        match find_any(name) {
            Some(w) if w.is::<gtk::Entry>() => w.downcast_ref::<gtk::Entry>().unwrap().set_text(text),
            Some(w) if w.is::<gtk::PasswordEntry>() => w.downcast_ref::<gtk::PasswordEntry>().unwrap().set_text(text),
            _ => self.fail(&format!("no text field named {name}")),
        }
    }

    fn text_of(&self, name: &str) -> String {
        match find_any(name) {
            Some(w) if w.is::<gtk::Entry>() => w.downcast_ref::<gtk::Entry>().unwrap().text().to_string(),
            Some(w) if w.is::<gtk::PasswordEntry>() => w.downcast_ref::<gtk::PasswordEntry>().unwrap().text().to_string(),
            Some(w) if w.is::<gtk::Label>() => w.downcast_ref::<gtk::Label>().unwrap().text().to_string(),
            _ => String::new(),
        }
    }
}

pub fn run(app: Rc<App>, mode: String, dir: String) {
    if std::env::var_os("CI").is_none() {
        eprintln!("refusing to run the UI test outside CI");
        std::process::exit(2);
    }
    let dir = PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    app.open_manager_for_test();
    let m = app.manager_for_test().expect("manager");
    let r = Run { m, dir, checks: Default::default() };
    glib::spawn_future_local(async move {
        match mode.as_str() {
            "create" => create(&r).await,
            "join" => join(&r).await,
            other => r.fail(&format!("unknown mode {other}")),
        }
        println!("UITEST PASS ({} checks)", r.checks.get());
        std::process::exit(0);
    });
}

async fn create(r: &Run) {
    let tag = if std::env::var("GTK_THEME").map(|t| t.contains("dark")).unwrap_or(false) { "dark-" } else { "" };
    r.until("welcome page on a fresh device", 30, || r.m.page() == "welcome").await;
    r.shot(&format!("{tag}01-welcome")).await;

    r.set_text("identity-name", "");
    if find_any("create-identity").map(|w| w.is_sensitive()).unwrap_or(true) {
        r.fail("Create identity is enabled with an empty name");
    }
    r.ok("Create identity is disabled until an identity name is entered");
    r.set_text("identity-name", "CI Home Create");
    r.click("create-identity");
    r.until("recovery phrase page", 30, || r.m.page() == "phrase").await;
    let grid = find_any("recovery-words").expect("grid");
    let mut words = vec![];
    labels(&grid, &mut words);
    if words.len() != 24 {
        r.fail(&format!("expected 24 words, found {}", words.len()));
    }
    r.ok("24 numbered words are shown");
    for (i, w) in words.iter().enumerate() {
        let n = (i / 6) + (i % 6) * 4; // grid reads down columns of 6: index in reading order
        let _ = n;
        if !w.contains(". ") {
            r.fail(&format!("word label '{w}' is not numbered"));
        }
    }
    r.ok("every word is numbered");
    let cont = find_any("phrase-continue").unwrap();
    if cont.is_sensitive() {
        r.fail("Continue is enabled before the box is ticked");
    }
    r.ok("Continue is disabled until \"I wrote it down\" is ticked");
    r.shot(&format!("{tag}02-phrase")).await;

    // "Save to file…": the file dialog itself is not driven, but the code behind it is.
    let file = r.dir.join("Hush recovery phrase.txt");
    if let Err(e) = r.m.write_phrase_file(&file) {
        r.fail(&format!("saving the phrase failed: {e}"));
    }
    let text = std::fs::read_to_string(&file).unwrap();
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    if mode != 0o600 {
        r.fail(&format!("phrase file mode is {mode:o}, expected 600"));
    }
    let head = format!("{}\n{}\n\n1. ", crate::i18n::tr("Hush recovery phrase"), crate::i18n::tr("Anyone with these words can rebuild your identity. Keep this file offline."));
    if !text.starts_with(&head) || text.lines().count() != 3 + 24 {
        r.fail("phrase file content is not in the agreed format");
    }
    r.ok("phrase file has the agreed format and mode 0600");

    find_any("wrote-it-down").unwrap().downcast::<gtk::CheckButton>().unwrap().set_active(true);
    r.until("Continue enabled after ticking", 5, || find_any("phrase-continue").map(|w| w.is_sensitive()).unwrap_or(false)).await;
    r.click("phrase-continue");
    r.until("main window after Continue", 30, || r.m.page() == "main").await;
    if find_any("recovery-words").and_then(|g| g.first_child()).is_some() {
        r.fail("the words are still in the widget tree after Continue");
    }
    r.ok("the words are gone from the widget tree after Continue");
    let named = crate::ipc::Client::new().status().ok().and_then(|s| s.identity_name);
    if named.as_deref() != Some("CI Home Create") {
        r.fail(&format!("the daemon reports identity name {named:?}"));
    }
    r.ok("the identity name reached the daemon");
    r.shot(&format!("{tag}03-clips-empty")).await;
    r.m.show_tab("passwords");
    r.shot(&format!("{tag}04-passwords-empty")).await;
    r.m.show_tab("devices");
    r.shot(&format!("{tag}05-devices")).await;
    r.m.show_tab("settings");
    r.shot(&format!("{tag}06-settings")).await;
}

async fn join(r: &Run) {
    let addr = std::env::var("HUSHUI_JOIN_ADDR").expect("HUSHUI_JOIN_ADDR");
    r.until("welcome page on a fresh device", 30, || r.m.page() == "welcome").await;
    r.set_text("join-address", &addr);
    r.click("join-go");
    r.until("joining page with a code", 30, || r.m.page() == "joining").await;
    let code = r.text_of("join-code");
    std::fs::write(r.dir.join("join-code.txt"), &code).unwrap();
    r.ok(&format!("the joining code is shown ({} chars)", code.len()));
    r.shot("10-joining").await;
    // The person checks the code here as well; the join finishes only then.
    r.click("join-same");

    // The script compares the code with the other device and approves.
    r.until("approved by the other device: main window", 120, || r.m.page() == "main").await;
    r.until("synced clip is listed", 60, || any_label_contains("hello from A")).await;
    r.until("synced clip is badged on demand", 10, || any_label_contains("on demand")).await;
    r.shot("11-clips").await;

    r.m.show_tab("passwords");
    r.until("synced password is listed", 60, || any_label_contains("Example Mail")).await;
    r.shot("12-passwords").await;
    r.click("open-entry");
    r.until("entry dialog shows the decrypted password", 30, || r.text_of("entry-password") == "demo-pass-1").await;
    if r.text_of("entry-title") != "Example Mail" || r.text_of("entry-user") != "demo@example.org" {
        r.fail("entry fields are wrong");
    }
    r.ok("entry fields are filled from the vault");
    // The seeded login has a one-time-code setup: the dialog shows the live code, grouped as "123 456".
    r.until("one-time code is shown", 15, || find_any("entry-code").and_then(|w| w.downcast_ref::<gtk::Label>().map(|l| l.text().to_string())).map(|t| { let d: Vec<char> = t.chars().collect(); d.len() == 7 && d[3] == ' ' && d.iter().filter(|c| c.is_ascii_digit()).count() == 6 }).unwrap_or(false)).await;
    if !r.text_of("entry-otp").is_empty() { r.ok("the one-time-code field is filled (masked)"); } else { r.fail("the one-time-code field is empty"); }
    let pwd = find_any("entry-password").unwrap();
    r.shot_dialog("13-entry", &pwd).await;
    if let Some(w) = pwd.root().and_then(|x| x.downcast::<gtk::Window>().ok()) {
        w.close();
    }
    r.until("entry dialog closed and its password field cleared", 10, || find_any("entry-password").is_none()).await;

    r.click("add-password");
    r.until("new entry dialog", 10, || find_any("entry-save").is_some()).await;
    r.set_text("entry-title", "Added in GTK");
    r.set_text("entry-url", "https://gtk.example.org");
    r.set_text("entry-user", "demo-user");
    r.set_text("entry-password", "demo-pass-2");
    r.set_text("entry-otp", "JBSWY3DPEHPK3PXP");
    r.click("entry-save");
    r.until("added entry is listed", 30, || any_label_contains("Added in GTK")).await;
    std::fs::write(r.dir.join("added-entry"), "Added in GTK").unwrap();

    // A Wi-Fi network: hushd refuses a WPA password that is too short and the dialog says why; a good one is
    // saved and listed with its icon; its QR code is drawn on request; Join reports what NetworkManager says.
    r.click("add-wifi");
    r.until("new Wi-Fi dialog", 10, || find_any("wifi-save").is_some()).await;
    r.set_text("wifi-ssid", "Demo Net");
    r.set_text("wifi-password", "short");
    r.click("wifi-save");
    r.until("a short WPA password is refused inline", 15, || !r.text_of("wifi-status").is_empty()).await;
    r.set_text("wifi-password", "demo-wifi-pass");
    r.click("wifi-save");
    r.until("the Wi-Fi network is listed", 30, || any_label_contains("Demo Net")).await;
    r.until("the Wi-Fi list row has its icon", 10, || find_any("wifi-icon").is_some()).await;
    r.shot("13b-passwords-wifi").await;
    let client = crate::ipc::Client::new();
    let wid = client.vault_list().ok().and_then(|v| v.into_iter().find(|e| e.wifi).map(|e| e.id));
    let Some(wid) = wid else { r.fail("the vault lists no Wi-Fi entry") };
    r.m.wifi_dialog(Some(wid.clone()));
    r.until("the Wi-Fi dialog shows the saved network", 15, || r.text_of("wifi-ssid") == "Demo Net" && !r.text_of("wifi-password").is_empty()).await;
    r.click("wifi-show-qr");
    r.until("the QR code is shown", 15, || find_any("wifi-qr").map(|w| w.is_visible()).unwrap_or(false)).await;
    match client.vault_wifi(&wid) {
        Ok(w) if w.qr_size >= 21 && w.qr_modules.len() == w.qr_size * w.qr_size && w.qr.starts_with("WIFI:") => r.ok("hushd returns a QR code for the network"),
        other => r.fail(&format!("bad QR from hushd: {other:?}")),
    }
    r.click("wifi-join");
    r.until("Join reports a result inline", 30, || { let t = r.text_of("wifi-status"); t.starts_with("Joined") || t.starts_with("Could not join") }).await;
    println!("     join said: {}", r.text_of("wifi-status"));
    r.shot_dialog("13c-wifi", &find_any("wifi-ssid").unwrap()).await;
    if let Some(w) = find_any("wifi-ssid").and_then(|x| x.root()).and_then(|x| x.downcast::<gtk::Window>().ok()) {
        w.close();
    }
    r.until("the Wi-Fi dialog closed and its password field cleared", 10, || find_any("wifi-password").is_none()).await;
    std::fs::write(r.dir.join("added-wifi"), "Demo Net").unwrap();

    // Another device asks to join this one; the request shows up under Devices and is approved there.
    std::fs::write(r.dir.join("ready-for-c"), "1").unwrap();
    r.m.show_tab("devices");
    r.until("pending join request is shown", 120, || find_any("pending-code").is_some()).await;
    let shown = r.text_of("pending-code");
    r.until("the other device's code is known", 30, || r.dir.join("c-code.txt").exists()).await;
    let theirs = std::fs::read_to_string(r.dir.join("c-code.txt")).unwrap();
    if crate::model::digits(&shown) != crate::model::digits(&theirs) {
        r.fail(&format!("pending code '{shown}' differs from the joining device's '{theirs}'"));
    }
    r.ok("the pending code matches the joining device's code");
    r.shot("14-devices-pending").await;
    r.click("approve");
    // Approve asks first, repeating the code (M14).
    r.until("approve asks first", 10, || find_any("approve-confirm").is_some()).await;
    if crate::model::digits(&r.text_of("approve-confirm-code")) != crate::model::digits(&theirs) {
        r.fail("the approval question does not repeat the joining device's code");
    }
    r.ok("the approval question repeats the code");
    r.click("approve-confirm");
    r.until("approval removes the request and lists the new device", 60, || find_any("pending-code").is_none() && any_label_contains("Device C")).await;
    r.shot("15-devices").await;

    // Settings: the identity name came with the join; rename it; pause and start-at-login.
    r.m.show_tab("settings");
    let client = crate::ipc::Client::new();
    r.until("settings show the identity name from the other device", 30, || r.text_of("identity-shown") == "CI Home").await;
    r.set_text("rename-entry", "CI Renamed");
    r.click("rename-go");
    r.until("rename reaches the daemon and the window", 30, || client.status().ok().and_then(|s| s.identity_name).as_deref() == Some("CI Renamed") && r.text_of("identity-shown") == "CI Renamed").await;
    let pause = find_any("pause-switch").unwrap().downcast::<gtk::Switch>().unwrap();
    pause.set_active(true);
    r.until("pause reaches the daemon", 10, || client.status().map(|s| s.paused).unwrap_or(false)).await;
    pause.set_active(false);
    r.until("resume reaches the daemon", 10, || client.status().map(|s| !s.paused).unwrap_or(false)).await;
    let auto = find_any("autostart").unwrap().downcast::<gtk::Switch>().unwrap();
    auto.set_active(true);
    let entry = std::path::Path::new(&std::env::var("XDG_CONFIG_HOME").unwrap()).join("autostart/app.hush.linux.desktop");
    r.until("autostart entry is written", 5, || entry.exists()).await;
    let desk = std::fs::read_to_string(&entry).unwrap();
    if !desk.contains("--background") || !desk.contains("Exec=") {
        r.fail("autostart entry is wrong");
    }
    auto.set_active(false);
    r.until("autostart entry is removed", 5, || !Path::new(&entry).exists()).await;
    r.shot("16-settings").await;
}
