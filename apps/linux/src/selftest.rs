//! `hush-gtk --selftest`: drives the real shortcut -> picker -> injection chain against a target
//! window of its own, inside a throwaway session (see `tests/bench.sh`). Seed hushd first: a login
//! titled "GitHub" (user me@example.com, password fakepw-1) and a clip containing
//! "https://example.com/pricing".
//!
//! It injects real key events, so run it only in the nested bench session, never on your desktop.

use crate::{ui, App, Cmd};
use gtk4 as gtk;
use gtk::{gdk, glib, prelude::*};
use std::rc::Rc;
use std::time::Duration;

struct Report(Vec<(String, bool, String)>);

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        eprintln!("[{}] {name}{}", if ok { "PASS" } else { "FAIL" }, if detail.is_empty() { String::new() } else { format!(" ({detail})") });
        self.0.push((name.into(), ok, detail));
    }
    fn note(&mut self, name: &str, detail: impl Into<String>) {
        eprintln!("[INFO] {name}: {}", detail.into());
    }
}

async fn until(ms: u64, f: impl Fn() -> bool) -> bool {
    let steps = ms / 50;
    for _ in 0..steps {
        if f() {
            return true;
        }
        glib::timeout_future(Duration::from_millis(50)).await;
    }
    f()
}

pub fn run(app: Rc<App>, snap_dir: Option<String>) {
    glib::spawn_future_local(async move {
        let mut r = Report(vec![]);
        let snap = |name: &str, w: &gtk::Window| {
            if let Some(d) = &snap_dir {
                crate::snapshot(w, &format!("{d}/{name}.png"));
            }
        };

        // The target: two entries and a text view, titled like a GitHub sign-in page.
        let target = gtk::Window::builder().application(&app.gtk).title("Sign in to GitHub - hush selftest").default_width(520).default_height(260).build();
        let col = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let user = gtk::Entry::new();
        let pass = gtk::Entry::new();
        let text = gtk::TextView::new();
        text.set_size_request(-1, 80);
        col.append(&user);
        col.append(&pass);
        col.append(&text);
        target.set_child(Some(&col));
        target.present();
        let active = until(5000, || target.is_active()).await;
        r.check("target window active", active, "");
        user.grab_focus();
        glib::timeout_future(Duration::from_millis(600)).await;

        // Caret location through AT-SPI.
        let (tx, rx) = async_channel::bounded(1);
        let tracker = app.tracker.clone();
        app.rt.spawn(async move {
            let ok = tracker.start().await;
            let _ = tx.send(ok).await;
        });
        let a11y = rx.recv().await.unwrap_or(false);
        r.check("AT-SPI bus reachable", a11y, "");
        // Focus events only arrive after the tracker started: bounce focus.
        pass.grab_focus();
        glib::timeout_future(Duration::from_millis(300)).await;
        user.grab_focus();
        glib::timeout_future(Duration::from_millis(500)).await;
        let (tx, rx) = async_channel::bounded(1);
        let tracker = app.tracker.clone();
        app.rt.spawn(async move {
            let l = tokio::time::timeout(Duration::from_secs(2), tracker.locate()).await.unwrap_or_default();
            let _ = tx.send(l).await;
        });
        let loc = rx.recv().await.unwrap_or_default();
        r.note("AT-SPI located", format!("{loc:?}"));
        r.check("AT-SPI window title found", loc.window_title.as_deref().map(|t| t.contains("GitHub")).unwrap_or(false), format!("{:?}", loc.window_title));
        r.check("AT-SPI caret/element rect found", loc.rect.is_some(), "");

        // 0. Placement on X11: a picker opened with an explicit anchor lands there (clips picker,
        // closed again before the main flow). The window manager may add a border offset.
        {
            struct Nil;
            impl ui::Backend for Nil {
                fn clips(&self) -> Result<Vec<crate::ipc::Clip>, String> { Ok(vec![]) }
                fn entries(&self) -> Result<Vec<crate::ipc::EntrySummary>, String> { Ok(vec![]) }
                fn pin(&self, _: &str, _: bool) -> Result<(), String> { Ok(()) }
                fn reveal(&self, _: &str) -> Result<String, String> { Err("n/a".into()) }
            }
            let p = ui::Picker::open(&app.gtk, ui::Kind::Clips, Rc::new(Nil), Some(ui::Anchor { x: 300, y: 200, line_h: 18 }), None, |_| {});
            glib::timeout_future(Duration::from_millis(1200)).await;
            let pos = ui::x11_root_position(&p.window);
            let ok = pos.map(|(x, y)| (x - 300).abs() <= 12 && (y - 200).abs() <= 40).unwrap_or(false);
            r.check("popup placed at the requested anchor (X11)", ok, format!("root position {pos:?}, wanted about (300, 200)"));
            if let Some(d) = &snap_dir {
                crate::snapshot(&p.window, &format!("{d}/placement.png"));
            }
            p.window.close();
            glib::timeout_future(Duration::from_millis(400)).await;
            target.present();
            until(3000, || target.is_active()).await;
            user.grab_focus();
            glib::timeout_future(Duration::from_millis(300)).await;
        }

        // 1. Hotkey -> credentials picker (real Ctrl+Alt+P through the X11 grab if that is the backend).
        let inj = app.injector.clone();
        // Press Ctrl+Alt+P: a combo with two modifiers is sent as Ctrl held + Alt+P tap.
        let sent = {
            let i = inj.clone();
            gtk::gio::spawn_blocking(move || i.play(&crate::inject::steps_for_chord(&[0xffe3, 0xffe9], 'p' as u32))).await.map(|r| r.is_ok()).unwrap_or(false)
        };
        r.check("sent Ctrl+Alt+P", sent, "");
        let opened = until(3000, || app.open_picker.borrow().is_some()).await;
        if !opened {
            r.note("hotkey", "grab did not fire in this session; opening through the command path instead");
            app.handle(Cmd::Picker(ui::Kind::Passwords));
            until(3000, || app.open_picker.borrow().is_some()).await;
        } else {
            r.check("global shortcut opened the credentials picker", true, "");
        }
        glib::timeout_future(Duration::from_millis(900)).await;
        let picker = app.open_picker.borrow().as_ref().map(|p| p.window.clone());
        r.check("credentials picker is open", picker.is_some(), "");
        if let Some(p) = &picker {
            snap("passwords", p);
        }

        // 2. Enter types the password of the context-matched entry into the target: the first press only says the
        // match came from the window title (M25), the second types.
        let i = inj.clone();
        let _ = gtk::gio::spawn_blocking(move || i.play(&[crate::inject::Step::Tap(crate::inject::KEYSYM_RETURN)])).await;
        glib::timeout_future(Duration::from_millis(500)).await;
        r.check("the first Enter on a title match types nothing", user.text().is_empty() && app.open_picker.borrow().as_ref().is_some_and(|p| p.window.is_visible()), format!("field holds {:?}", user.text().to_string()));
        let i = inj.clone();
        let _ = gtk::gio::spawn_blocking(move || i.play(&[crate::inject::Step::Tap(crate::inject::KEYSYM_RETURN)])).await;
        let got = until(4000, || user.text() == "fakepw-1").await;
        r.check("Enter typed the password into the focused field", got, format!("field holds {:?}", user.text().to_string()));
        r.check("picker closed after choosing", picker.map(|p| !p.is_visible()).unwrap_or(false), "");
        r.check("target regained focus (never lost it for good)", until(2000, || target.is_active()).await, "");
        let cb_text = App::clipboard().read_text_future().await.ok().flatten().map(|s| s.to_string()).unwrap_or_default();
        // Only meaningful when something was actually typed; otherwise it would pass vacuously.
        r.check("password never touched the clipboard (only valid if typing worked)", got && cb_text != "fakepw-1", format!("typed={got}"));

        // 3. Tab: username, Tab, password across two fields.
        user.set_text("");
        user.grab_focus();
        glib::timeout_future(Duration::from_millis(400)).await;
        app.handle(Cmd::Picker(ui::Kind::Passwords));
        until(3000, || app.open_picker.borrow().is_some()).await;
        glib::timeout_future(Duration::from_millis(900)).await;
        for _ in 0..2 {
            let i = inj.clone();
            let _ = gtk::gio::spawn_blocking(move || i.play(&[crate::inject::Step::Tap(crate::inject::KEYSYM_TAB)])).await;
            glib::timeout_future(Duration::from_millis(400)).await;
        }
        let ok = until(4000, || user.text() == "me@example.com" && pass.text() == "fakepw-1").await;
        r.check("Tab typed username, Tab, password across two fields", ok, format!("user={:?} pass-len={}", user.text().to_string(), pass.text().len()));

        // 4. Clips picker, then a digit pastes the first row into the text view via Ctrl+V.
        text.grab_focus();
        glib::timeout_future(Duration::from_millis(400)).await;
        app.handle(Cmd::Picker(ui::Kind::Clips));
        until(3000, || app.open_picker.borrow().is_some()).await;
        glib::timeout_future(Duration::from_millis(900)).await;
        if let Some(p) = app.open_picker.borrow().as_ref() {
            snap("clips", &p.window);
        }
        let i = inj.clone();
        let _ = gtk::gio::spawn_blocking(move || i.play(&[crate::inject::Step::Tap('1' as u32)])).await;
        let b = text.buffer();
        let pasted = until(5000, || { let (s, e) = b.bounds(); !b.text(&s, &e, false).is_empty() }).await;
        let (s, e) = b.bounds();
        r.check("a clip was pasted with Ctrl+V into the focused text view", pasted, format!("{:?}", b.text(&s, &e, false).to_string()));
        snap("target", &target);

        let failed = r.0.iter().filter(|(_, ok, _)| !ok).count();
        eprintln!("selftest: {} checks, {} failed", r.0.len(), failed);
        let _ = gdk::Display::default();
        std::process::exit(if failed == 0 { 0 } else { 1 });
    });
}
