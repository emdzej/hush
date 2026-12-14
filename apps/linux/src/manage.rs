//! The management window: first run (create / join / restore), then Clips, Passwords, Devices and
//! Settings. It only uses stock GTK widgets and the system theme, and talks to hushd over its socket.
//!
//! Every hushd call blocks, so each one runs in `gio::spawn_blocking` and the result is applied back
//! on the main thread. The window polls every 2 s; lists are rebuilt only when their data changed.

use crate::i18n::{fmt, plural, tr};
use crate::ipc::{self, Client};
use crate::model;
use gtk4 as gtk;
use gtk::{gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Everything one poll fetches, so a screen never mixes two moments in time.
#[derive(Clone, Default, PartialEq)]
struct Snapshot {
    status: Option<ipc::Status>,
    error: Option<String>,
    discovered: Vec<ipc::Discovered>,
    pending: Vec<ipc::Pending>,
    devices: Vec<ipc::Device>,
    peers: Vec<ipc::Peer>,
    clips: Vec<ipc::Clip>,
    entries: Vec<ipc::EntrySummary>,
}

fn fetch(c: &Client) -> Snapshot {
    let mut s = Snapshot::default();
    match c.status() {
        Err(e) => s.error = Some(e),
        Ok(st) => {
            s.discovered = c.discovered().unwrap_or_default();
            if st.initialized {
                s.pending = c.pending().unwrap_or_default();
                s.devices = c.devices().unwrap_or_default();
                s.peers = c.peers().unwrap_or_default();
                s.clips = c.clips(100).unwrap_or_default();
                s.entries = c.vault_list().unwrap_or_default();
            }
            s.status = Some(st);
        }
    }
    s
}

pub struct Manager {
    pub window: gtk::ApplicationWindow,
    client: Client,
    root: gtk::Stack,
    tabs: gtk::Stack,
    last: RefCell<Snapshot>,
    busy: Cell<bool>,
    /// The recovery phrase, held only while its screen is up.
    phrase: RefCell<Option<String>>,
    was_joining: Cell<bool>,
    welcome_note: gtk::Label,
    unavailable: gtk::Label,
    discovered_box: gtk::Box,
    code_label: gtk::Label,
    /// The question on the joining page: does the other device show the same code?
    join_ask: gtk::Box,
    join_note: gtk::Label,
    phrase_grid: gtk::Grid,
    clips_list: gtk::ListBox,
    clips_search: gtk::SearchEntry,
    entries_list: gtk::ListBox,
    entries_search: gtk::SearchEntry,
    pending_box: gtk::Box,
    devices_box: gtk::Box,
    toast: gtk::Label,
    pause_switch: gtk::Switch,
    previews_switch: gtk::Switch,
    keep_for: gtk::DropDown,
    keep_count: gtk::DropDown,
    identity_label: gtk::Label,
    /// Settings > Backups: the folder and the last backup (H3).
    backup_label: gtk::Label,
    /// Devices: shown while two devices have removed each other (H1).
    conflict_label: gtk::Label,
    removal_conflict: Cell<bool>,
    syncing_switch: Cell<bool>,
}

/// The choices offered for how long, and how many, clips are kept (in the order of the drop-downs).
const KEEP_FOR_MS: [u64; 4] = [10 * 60_000, 3_600_000, 8 * 3_600_000, 24 * 3_600_000];
const KEEP_COUNT: [u32; 5] = [10, 25, 50, 100, 0];

fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l
}

fn dim(text: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class("dim-label");
    l
}

fn heading(text: &str, class: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class(class);
    l
}

fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

fn hbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

fn framed(title: &str, inner: &gtk::Box) -> gtk::Frame {
    inner.set_margin_top(10);
    inner.set_margin_bottom(10);
    inner.set_margin_start(12);
    inner.set_margin_end(12);
    let f = gtk::Frame::new(if title.is_empty() { None } else { Some(title) });
    f.set_child(Some(inner));
    f
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let s = gtk::ScrolledWindow::new();
    s.set_hscrollbar_policy(gtk::PolicyType::Never);
    s.set_vexpand(true);
    s.set_child(Some(child));
    s
}

fn page(spacing: i32) -> gtk::Box {
    let b = vbox(spacing);
    b.set_margin_top(18);
    b.set_margin_bottom(18);
    b.set_margin_start(18);
    b.set_margin_end(18);
    b
}

fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

fn clear_list(l: &gtk::ListBox) {
    while let Some(c) = l.first_child() {
        l.remove(&c);
    }
}

/// Write a file that only its owner can read (recovery phrase, encrypted export).
fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    // OpenOptions' mode only applies on creation; tighten an existing file too.
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(data)?;
    f.sync_all()
}

fn autostart_path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| ".".into());
    base.join("autostart/app.hush.linux.desktop")
}

fn set_autostart(on: bool) -> std::io::Result<()> {
    let p = autostart_path();
    if !on {
        return match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe()?;
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(
        &p,
        format!("[Desktop Entry]\nType=Application\nName=Hush\nComment=Clipboard and passwords between your own devices\nExec={} --background\nTerminal=false\nX-GNOME-Autostart-enabled=true\n", model::desktop_exec_arg(&exe.to_string_lossy())),
    )
}

impl Manager {
    pub fn open(app: &gtk::Application, client: Client) -> Rc<Self> {
        let window = gtk::ApplicationWindow::builder().application(app).title("Hush").default_width(760).default_height(640).build();
        let m = Rc::new(Self {
            window,
            client,
            root: gtk::Stack::new(),
            tabs: gtk::Stack::new(),
            last: RefCell::default(),
            busy: Cell::new(false),
            phrase: RefCell::new(None),
            was_joining: Cell::new(false),
            welcome_note: label(""),
            unavailable: label(""),
            discovered_box: vbox(6),
            code_label: heading("", "title-1"),
            join_ask: vbox(8),
            join_note: label(""),
            phrase_grid: gtk::Grid::new(),
            clips_list: gtk::ListBox::new(),
            clips_search: gtk::SearchEntry::new(),
            entries_list: gtk::ListBox::new(),
            entries_search: gtk::SearchEntry::new(),
            pending_box: vbox(8),
            devices_box: vbox(8),
            toast: dim(""),
            pause_switch: gtk::Switch::new(),
            previews_switch: gtk::Switch::new(),
            keep_for: gtk::DropDown::from_strings(&[tr("10 minutes"), tr("1 hour"), tr("8 hours"), tr("24 hours")]),
            keep_count: gtk::DropDown::from_strings(&["10", "25", "50", "100", tr("No limit")]),
            identity_label: label(""),
            backup_label: dim(""),
            conflict_label: label(tr("Two of your devices removed each other, so both are out of the network. Settle it with your recovery words: remove the one you no longer trust.")),
            removal_conflict: Cell::new(false),
            syncing_switch: Cell::new(false),
        });
        m.build();
        m.window.present();
        m.poll_now();
        let weak = Rc::downgrade(&m);
        glib::timeout_add_local(std::time::Duration::from_secs(2), move || match weak.upgrade() {
            Some(m) if m.window.is_visible() || m.window.is_active() || m.window.is_mapped() => {
                m.poll_now();
                glib::ControlFlow::Continue
            }
            Some(_) => glib::ControlFlow::Continue,
            None => glib::ControlFlow::Break,
        });
        m
    }

    fn say(&self, text: &str) {
        self.toast.set_text(text);
    }

    fn build(self: &Rc<Self>) {
        self.root.set_transition_type(gtk::StackTransitionType::Crossfade);
        let outer = vbox(0);
        outer.append(&self.root);
        self.toast.set_margin_start(18);
        self.toast.set_margin_bottom(8);
        self.toast.set_margin_top(4);
        self.toast.set_widget_name("toast");
        outer.append(&self.toast);
        // The mark, faint and bleeding off the bottom-right corner, behind everything.
        let mark = gtk::DrawingArea::new();
        mark.set_content_width(10);
        mark.set_content_height(10);
        mark.set_draw_func(|area, cr, w, h| draw_watermark(area, cr, w as f64, h as f64));
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&mark));
        overlay.add_overlay(&outer);
        self.window.set_child(Some(&overlay));
        self.window.set_icon_name(Some("app.hush.linux"));
        self.root.set_vexpand(true);

        self.root.add_named(&self.build_unavailable(), Some("unavailable"));
        self.root.add_named(&self.build_welcome(), Some("welcome"));
        self.root.add_named(&self.build_phrase(), Some("phrase"));
        self.root.add_named(&self.build_joining(), Some("joining"));
        self.root.add_named(&self.build_main(), Some("main"));
        self.root.set_visible_child_name("unavailable");
    }

    // ------------------------------------------------------------------------------------------
    // polling

    pub fn poll_now(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        let (this, c) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            let snap = gio::spawn_blocking(move || fetch(&c)).await;
            this.busy.set(false);
            if let Ok(s) = snap {
                this.apply(s);
            }
        });
    }

    fn apply(self: &Rc<Self>, s: Snapshot) {
        let changed = *self.last.borrow() != s;
        if let Some(e) = &s.error {
            self.unavailable.set_text(&fmt(tr("Hush is not running.\n\n%@\n\nStart it with `hushd`."), &[&e]));
            self.root.set_visible_child_name("unavailable");
            *self.last.borrow_mut() = s;
            return;
        }
        let st = s.status.clone().expect("status when no error");
        if self.phrase.borrow().is_some() {
            // The recovery phrase screen stays up until the user confirms; nothing else may replace it.
        } else if !st.initialized {
            if let Some(code) = &st.joining_code {
                self.was_joining.set(true);
                self.code_label.set_text(code);
                self.join_ask.set_visible(!st.join_confirmed);
                self.join_note.set_text(if st.join_confirmed {
                    tr("Confirmed. Waiting for approval on the other device.")
                } else if st.join_granted {
                    tr("The other device approved. Confirm the code here to finish.")
                } else {
                    ""
                });
                self.root.set_visible_child_name("joining");
            } else {
                if self.was_joining.replace(false) {
                    self.welcome_note.set_text(tr("The other device did not approve (it was denied or timed out). You can try again."));
                }
                self.root.set_visible_child_name("welcome");
            }
        } else {
            if self.was_joining.replace(false) {
                self.say(tr("Joined. This device is now part of your identity."));
            }
            self.root.set_visible_child_name("main");
        }
        if !changed {
            return;
        }
        self.rebuild_discovered(&s);
        self.rebuild_clips(&s);
        self.rebuild_entries(&s);
        self.rebuild_devices(&s);
        self.identity_label.set_text(st.identity_name.as_deref().filter(|n| !n.is_empty()).unwrap_or(tr("Unnamed identity")));
        self.removal_conflict.set(st.removal_conflict);
        self.conflict_label.set_visible(st.removal_conflict);
        let last = st.last_backup_ms.map(|ms| glib::DateTime::from_unix_local((ms / 1000) as i64).ok().and_then(|d| d.format("%x %X").ok()).map(|s| s.to_string()).unwrap_or_default());
        self.backup_label.set_text(&fmt(tr("Folder: %@\nLast backup: %@"), &[&st.backup_dir.as_deref().unwrap_or(tr("Off")), &last.as_deref().unwrap_or(tr("None yet"))]));
        if self.pause_switch.is_active() != st.paused {
            self.syncing_switch.set(true);
            self.pause_switch.set_active(st.paused);
            self.syncing_switch.set(false);
        }
        if self.previews_switch.is_active() != st.previews {
            self.syncing_switch.set(true);
            self.previews_switch.set_active(st.previews);
            self.syncing_switch.set(false);
        }
        // A value set elsewhere (the command line takes any) shows as no selection.
        let keep_ms = if st.clip_keep_ms == 0 { KEEP_FOR_MS[3] } else { st.clip_keep_ms };
        let for_at = KEEP_FOR_MS.iter().position(|&v| v == keep_ms).map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        let count_at = KEEP_COUNT.iter().position(|&v| v == st.clip_keep_count).map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        if self.keep_for.selected() != for_at || self.keep_count.selected() != count_at {
            self.syncing_switch.set(true);
            self.keep_for.set_selected(for_at);
            self.keep_count.set_selected(count_at);
            self.syncing_switch.set(false);
        }
        *self.last.borrow_mut() = s;
    }

    /// Run `work` off the main thread, then `done` on it.
    fn run<T: Send + 'static>(self: &Rc<Self>, work: impl FnOnce(Client) -> T + Send + 'static, done: impl FnOnce(&Rc<Self>, T) + 'static) {
        let (this, c) = (self.clone(), self.client.clone());
        glib::spawn_future_local(async move {
            if let Ok(r) = gio::spawn_blocking(move || work(c)).await {
                done(&this, r);
            }
            this.poll_now();
        });
    }

    fn fail(self: &Rc<Self>, e: &str) {
        let d = gtk::AlertDialog::builder().message(tr("Something went wrong")).detail(e).buttons(["OK"]).build();
        d.show(Some(&self.window));
    }

    // ------------------------------------------------------------------------------------------
    // first run

    fn build_unavailable(self: &Rc<Self>) -> gtk::Widget {
        let b = page(12);
        b.set_valign(gtk::Align::Center);
        b.append(&heading("Hush", "title-1"));
        b.append(&self.unavailable);
        b.upcast()
    }

    fn build_welcome(self: &Rc<Self>) -> gtk::Widget {
        let b = page(14);
        b.append(&heading(tr("Copy here. Paste there. Tell no one."), "title-1"));
        b.append(&dim(tr("Your clipboard and passwords, shared between your own devices. No server, no account.")));
        self.welcome_note.add_css_class("error");
        b.append(&self.welcome_note);

        let first = vbox(8);
        first.append(&heading(tr("This is my first device"), "heading"));
        first.append(&dim(tr("Create a new identity. You will get a 24-word recovery phrase.")));
        let name = gtk::Entry::new();
        name.set_placeholder_text(Some(tr("Identity name")));
        name.set_widget_name("identity-name");
        let real = glib::real_name().to_string_lossy().into_owned();
        if !real.is_empty() && real != "Unknown" {
            name.set_text(&real);
        }
        first.append(&name);
        first.append(&dim(tr("Your other devices see this name when they join.")));
        let create = gtk::Button::with_label(tr("Create identity"));
        create.set_sensitive(!name.text().trim().is_empty());
        let cr = create.clone();
        name.connect_changed(move |e| cr.set_sensitive(!e.text().trim().is_empty()));
        create.add_css_class("suggested-action");
        create.set_halign(gtk::Align::Start);
        create.set_widget_name("create-identity");
        let this = self.clone();
        let name2 = name.clone();
        create.connect_clicked(move |_| {
            let n = name2.text().trim().to_string();
            this.run(move |c| c.init(&n), |this, r| match r {
                Ok(p) => {
                    this.show_phrase(p);
                }
                Err(e) => this.fail(&e),
            });
        });
        first.append(&create);
        b.append(&framed("", &first));

        let join = vbox(8);
        join.append(&heading(tr("Join my other devices"), "heading"));
        join.append(&self.discovered_box);
        join.append(&dim(tr("Or enter an address")));
        let row = hbox(8);
        let addr = gtk::Entry::new();
        addr.set_placeholder_text(Some("100.64.0.7:4433"));
        addr.set_hexpand(true);
        addr.set_widget_name("join-address");
        let go = gtk::Button::with_label(tr("Join"));
        go.set_widget_name("join-go");
        row.append(&addr);
        row.append(&go);
        join.append(&row);
        let this = self.clone();
        let a2 = addr.clone();
        let start = move || {
            let t = a2.text().trim().to_string();
            if !t.is_empty() {
                this.start_join(t);
            }
        };
        let s2 = start.clone();
        go.connect_clicked(move |_| s2());
        addr.connect_activate(move |_| start());
        b.append(&framed("", &join));

        let restore = vbox(8);
        let tv = gtk::TextView::new();
        tv.set_wrap_mode(gtk::WrapMode::Word);
        tv.set_height_request(90);
        tv.set_widget_name("restore-words");
        let tvf = gtk::Frame::new(None);
        tvf.set_child(Some(&tv));
        let restore_name = gtk::Entry::new();
        restore_name.set_placeholder_text(Some(tr("Identity name (optional)")));
        restore_name.set_widget_name("restore-name");
        let restore_btn = gtk::Button::with_label(tr("Restore identity"));
        restore_btn.set_halign(gtk::Align::Start);
        restore_btn.set_sensitive(false);
        let hint = dim(tr("Enter all 24 words. Then import an encrypted backup (Passwords) to bring your passwords back."));
        restore.append(&label(tr("Enter your 24-word recovery phrase")));
        restore.append(&tvf);
        restore.append(&restore_name);
        restore.append(&restore_btn);
        restore.append(&hint);
        let rb = restore_btn.clone();
        tv.buffer().connect_changed(move |buf| {
            let t = buf.text(&buf.start_iter(), &buf.end_iter(), false);
            rb.set_sensitive(model::phrase_looks_complete(&t));
        });
        let this = self.clone();
        let tv2 = tv.clone();
        let rn = restore_name.clone();
        restore_btn.connect_clicked(move |_| {
            let nm = rn.text().trim().to_string();
            let buf = tv2.buffer();
            let mut words = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
            let w2 = words.clone();
            crate::wipe(&mut words);
            buf.set_text("");
            this.run(move |c| c.restore(&w2, if nm.is_empty() { None } else { Some(&nm) }), |this, r| match r {
                Ok(()) => this.say(tr("Identity restored. Import an encrypted backup from Passwords to bring your passwords back.")),
                Err(e) => this.fail(&format!("{e}\n\nCheck the words and their order.")),
            });
        });
        let expander = gtk::Expander::new(Some(tr("I lost all my devices")));
        expander.set_child(Some(&restore));
        b.append(&expander);
        scrolled(&b).upcast()
    }

    fn start_join(self: &Rc<Self>, target: String) {
        self.welcome_note.set_text("");
        self.run(move |c| c.join(&target), |this, r| match r {
            Ok(code) => {
                this.was_joining.set(true);
                this.code_label.set_text(&code);
                this.root.set_visible_child_name("joining");
            }
            Err(e) => this.fail(&e),
        });
    }

    fn rebuild_discovered(self: &Rc<Self>, s: &Snapshot) {
        clear(&self.discovered_box);
        let found: Vec<&ipc::Discovered> = s.discovered.iter().filter(|d| !d.net.is_empty()).collect();
        if found.is_empty() {
            self.discovered_box.append(&dim(tr("Looking on your network…")));
        }
        for d in found {
            let btn = gtk::Button::new();
            let col = vbox(2);
            let idn = if d.identity_name.is_empty() { tr("Unnamed identity") } else { &d.identity_name };
            let bold = label(idn);
            bold.add_css_class("heading");
            col.append(&bold);
            col.append(&dim(&fmt(tr("via %@"), &[&d.name])));
            btn.set_child(Some(&col));
            btn.set_halign(gtk::Align::Start);
            let (this, addr) = (self.clone(), d.addrs.first().cloned().unwrap_or_else(|| d.name.clone()));
            btn.connect_clicked(move |_| this.start_join(addr.clone()));
            self.discovered_box.append(&btn);
        }
    }

    fn build_joining(self: &Rc<Self>) -> gtk::Widget {
        let b = page(14);
        b.append(&heading(tr("Waiting for approval"), "title-1"));
        b.append(&dim(tr("On one of your other devices, open Hush and approve this device.")));
        self.code_label.add_css_class("monospace");
        self.code_label.set_widget_name("join-code");
        b.append(&framed("", &{
            let c = vbox(0);
            c.append(&self.code_label);
            c
        }));
        let warn = label(tr("Approve only if that device shows exactly this code. If it does not match, deny it there: someone else may be trying to join."));
        b.append(&warn);
        // The same check from this side: a device posing as yours would show a different code, or none.
        self.join_ask.append(&heading(tr("Does your other device show this code?"), "heading"));
        let row = hbox(8);
        let same = gtk::Button::with_label(tr("Yes, the same code"));
        same.add_css_class("suggested-action");
        same.set_widget_name("join-same");
        let differ = gtk::Button::with_label(tr("No, a different code"));
        differ.set_widget_name("join-different");
        row.append(&same);
        row.append(&differ);
        self.join_ask.append(&row);
        b.append(&self.join_ask);
        b.append(&self.join_note);
        for (btn, yes) in [(same, true), (differ, false)] {
            let this = self.clone();
            btn.connect_clicked(move |_| {
                this.run(move |c| c.join_confirm(yes), move |this, r| match r {
                    Ok(()) if !yes => this.welcome_note.set_text(tr("Join cancelled. If a code appeared that you did not expect, another device may be posing as yours.")),
                    Ok(()) => this.join_note.set_text(tr("Confirmed. Waiting for approval on the other device.")),
                    Err(e) => this.fail(&e),
                });
            });
        }
        let spin = gtk::Spinner::new();
        spin.start();
        spin.set_halign(gtk::Align::Start);
        b.append(&spin);
        b.upcast()
    }

    // ------------------------------------------------------------------------------------------
    // recovery phrase (shown once)

    fn show_phrase(self: &Rc<Self>, phrase: String) {
        while let Some(c) = self.phrase_grid.first_child() {
            self.phrase_grid.remove(&c);
        }
        for (n, w) in model::numbered_words(&phrase) {
            let i = (n - 1) as i32;
            let l = gtk::Label::new(Some(&format!("{n}.  {w}")));
            l.add_css_class("monospace");
            l.set_xalign(0.0);
            l.set_selectable(false);
            // 4 columns of 6, reading down: 1..6 in the first column.
            self.phrase_grid.attach(&l, i / 6, i % 6, 1, 1);
        }
        *self.phrase.borrow_mut() = Some(phrase);
        self.root.set_visible_child_name("phrase");
    }

    fn build_phrase(self: &Rc<Self>) -> gtk::Widget {
        let b = page(14);
        b.append(&heading(tr("Recovery phrase"), "title-1"));
        b.append(&label(tr("Write these 24 words down, in order, and keep them somewhere safe. They are the only way back if you lose every device. They are shown once.")));
        self.phrase_grid.set_column_spacing(28);
        self.phrase_grid.set_row_spacing(8);
        self.phrase_grid.set_widget_name("recovery-words");
        b.append(&framed("", &{
            let c = vbox(0);
            c.append(&self.phrase_grid);
            c
        }));
        b.append(&label(tr("Write them on paper. Hush does not save them to a file: a file can be copied or synced without you noticing.")));
        let check = gtk::CheckButton::with_label(tr("I wrote it down"));
        check.set_widget_name("wrote-it-down");
        b.append(&check);
        let cont = gtk::Button::with_label(tr("Continue"));
        cont.add_css_class("suggested-action");
        cont.set_halign(gtk::Align::Start);
        cont.set_sensitive(false);
        cont.set_widget_name("phrase-continue");
        let c2 = cont.clone();
        check.connect_toggled(move |c| c2.set_sensitive(c.is_active()));
        let this = self.clone();
        let chk = check.clone();
        cont.connect_clicked(move |_| {
            if let Some(mut p) = this.phrase.borrow_mut().take() {
                crate::wipe(&mut p);
            }
            while let Some(c) = this.phrase_grid.first_child() {
                this.phrase_grid.remove(&c);
            }
            chk.set_active(false);
            this.poll_now();
        });
        b.append(&cont);
        scrolled(&b).upcast()
    }

    pub fn page(&self) -> String {
        self.root.visible_child_name().map(|s| s.to_string()).unwrap_or_default()
    }

    pub fn show_tab(&self, name: &str) {
        self.tabs.set_visible_child_name(name);
    }

    // ------------------------------------------------------------------------------------------
    // main window

    fn build_main(self: &Rc<Self>) -> gtk::Widget {
        let stack = self.tabs.clone();
        stack.add_titled(&self.build_clips(), Some("clips"), tr("Clips"));
        stack.add_titled(&self.build_passwords(), Some("passwords"), tr("Passwords"));
        stack.add_titled(&self.build_devices(), Some("devices"), tr("Devices"));
        stack.add_titled(&self.build_settings(), Some("settings"), tr("Settings"));
        let sw = gtk::StackSwitcher::new();
        sw.set_stack(Some(&stack));
        sw.set_halign(gtk::Align::Center);
        sw.set_margin_top(8);
        let b = vbox(0);
        b.append(&sw);
        stack.set_vexpand(true);
        b.append(&stack);
        b.upcast()
    }

    // clips ----------------------------------------------------------------------------------

    fn build_clips(self: &Rc<Self>) -> gtk::Widget {
        let b = page(8);
        let bar = hbox(8);
        self.clips_search.set_hexpand(true);
        self.clips_search.set_placeholder_text(Some(tr("Search clips")));
        let send_text = gtk::Button::with_label(tr("Send text…"));
        let send_file = gtk::Button::with_label(tr("Send file…"));
        bar.append(&self.clips_search);
        bar.append(&send_text);
        bar.append(&send_file);
        b.append(&bar);
        self.clips_list.set_selection_mode(gtk::SelectionMode::None);
        self.clips_list.set_widget_name("clip-list");
        b.append(&scrolled(&self.clips_list));
        b.append(&dim(tr("Clips are kept for 24 hours. Content moves only when you copy a clip. Pause recording in Settings.")));

        let this = self.clone();
        self.clips_search.connect_search_changed(move |_| {
            let s = this.last.borrow().clone();
            this.rebuild_clips(&s);
        });
        let this = self.clone();
        send_text.connect_clicked(move |_| this.send_text_dialog());
        let this = self.clone();
        send_file.connect_clicked(move |_| {
            let this = this.clone();
            glib::spawn_future_local(async move {
                let dlg = gtk::FileDialog::builder().title(tr("Send a file to your other devices")).build();
                if let Ok(f) = dlg.open_future(Some(&this.window)).await {
                    if let Some(p) = f.path() {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
                        let mime = mime_for(&p);
                        this.run(
                            move |c| std::fs::read(&p).map_err(|e| e.to_string()).and_then(|d| c.clip_send(&d, &mime, name.as_deref())),
                            |this, r| match r {
                                Ok(()) => this.say(tr("Sent to your other devices")),
                                Err(e) => this.fail(&e),
                            },
                        );
                    }
                }
            });
        });
        b.upcast()
    }

    fn send_text_dialog(self: &Rc<Self>) {
        let win = gtk::Window::builder().title(tr("Send text")).transient_for(&self.window).modal(true).default_width(420).default_height(260).build();
        let b = page(10);
        let tv = gtk::TextView::new();
        tv.set_wrap_mode(gtk::WrapMode::Word);
        let f = gtk::Frame::new(None);
        f.set_child(Some(&tv));
        f.set_vexpand(true);
        b.append(&f);
        let row = hbox(8);
        row.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label(tr("Cancel"));
        let send = gtk::Button::with_label(tr("Send"));
        send.add_css_class("suggested-action");
        row.append(&cancel);
        row.append(&send);
        b.append(&row);
        win.set_child(Some(&b));
        let w = win.clone();
        cancel.connect_clicked(move |_| w.close());
        let (w, this) = (win.clone(), self.clone());
        send.connect_clicked(move |_| {
            let buf = tv.buffer();
            let text = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
            if text.is_empty() {
                return;
            }
            w.close();
            this.run(move |c| c.clip_send(text.as_bytes(), "text/plain", None), |this, r| match r {
                Ok(()) => this.say(tr("Sent to your other devices")),
                Err(e) => this.fail(&e),
            });
        });
        win.present();
    }

    fn rebuild_clips(self: &Rc<Self>, s: &Snapshot) {
        clear_list(&self.clips_list);
        let q = self.clips_search.text().to_string();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let shown: Vec<&ipc::Clip> = s.clips.iter().filter(|c| model::clip_matches(c, &q)).collect();
        if shown.is_empty() {
            let l = dim(if s.clips.is_empty() { tr("No clips yet. Copy something on another device, or send text or a file with the buttons above.") } else { tr("No clips match.") });
            l.set_margin_top(12);
            l.set_margin_start(12);
            self.clips_list.append(&l);
        }
        for c in shown {
            let row = hbox(10);
            row.set_margin_top(6);
            row.set_margin_bottom(6);
            row.set_margin_start(8);
            row.set_margin_end(8);
            let text = vbox(2);
            text.set_hexpand(true);
            let title = label(&model::clip_title(c));
            title.set_lines(2);
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            text.append(&title);
            let who = if c.origin_name.is_empty() { tr("unknown") } else { &c.origin_name };
            text.append(&dim(&format!("{who} · {}{}", model::relative_time(now, c.created_ms), if c.snippet.is_none() && c.size > 0 { format!(" · {}", model::human_size(c.size)) } else { String::new() })));
            row.append(&text);
            if c.pinned {
                row.append(&dim(tr("pinned")));
            }
            if !c.cached {
                let b = dim(if c.online { tr("on demand") } else { tr("offline") });
                row.append(&b);
            }
            let copy = gtk::Button::with_label(tr("Copy"));
            copy.set_sensitive(c.cached || c.online);
            let id = c.id.clone();
            let this = self.clone();
            copy.connect_clicked(move |btn| {
                btn.set_sensitive(false);
                let (id, btn) = (id.clone(), btn.clone());
                this.run(move |cl| cl.clip_content(&id), move |this, r| {
                    btn.set_sensitive(true);
                    match r {
                        Ok(content) => {
                            crate::App::set_clipboard(&content, false);
                            this.say(tr("Copied"));
                        }
                        Err(e) => this.fail(&e),
                    }
                });
            });
            row.append(&copy);
            let pin = gtk::Button::with_label(if c.pinned { tr("Unpin") } else { tr("Pin") });
            let (id, pinned, this) = (c.id.clone(), c.pinned, self.clone());
            pin.connect_clicked(move |_| {
                let id = id.clone();
                this.run(move |cl| cl.pin(&id, !pinned), |this, r| {
                    if let Err(e) = r {
                        this.fail(&e)
                    }
                });
            });
            row.append(&pin);
            self.clips_list.append(&row);
        }
    }

    // passwords ------------------------------------------------------------------------------

    fn build_passwords(self: &Rc<Self>) -> gtk::Widget {
        let b = page(8);
        let bar = hbox(8);
        self.entries_search.set_hexpand(true);
        self.entries_search.set_placeholder_text(Some(tr("Search passwords")));
        let add = gtk::Button::with_label(tr("Add"));
        add.set_widget_name("add-password");
        let add_wifi = gtk::Button::with_label(tr("Wi-Fi network"));
        add_wifi.set_widget_name("add-wifi");
        let menu = gtk::MenuButton::new();
        menu.set_label(tr("More"));
        let pop = gtk::Popover::new();
        let items = vbox(2);
        let mut buttons = vec![];
        for (name, text) in [("import-wifi", tr("Import saved networks")), ("import-csv", tr("Import Apple Passwords CSV…")), ("import-enc", tr("Import encrypted backup…")), ("export-enc", tr("Export encrypted backup…"))] {
            let btn = gtk::Button::with_label(text);
            btn.add_css_class("flat");
            btn.set_widget_name(name);
            items.append(&btn);
            buttons.push(btn);
        }
        pop.set_child(Some(&items));
        menu.set_popover(Some(&pop));
        bar.append(&self.entries_search);
        bar.append(&add);
        bar.append(&add_wifi);
        bar.append(&menu);
        b.append(&bar);
        self.entries_list.set_selection_mode(gtk::SelectionMode::None);
        self.entries_list.set_widget_name("entry-list");
        b.append(&scrolled(&self.entries_list));

        let this = self.clone();
        self.entries_search.connect_search_changed(move |_| {
            let s = this.last.borrow().clone();
            this.rebuild_entries(&s);
        });
        let this = self.clone();
        add.connect_clicked(move |_| this.entry_dialog(None));
        let this = self.clone();
        add_wifi.connect_clicked(move |_| this.wifi_dialog(None));
        let (this, p) = (self.clone(), pop.clone());
        buttons[0].connect_clicked(move |_| {
            p.popdown();
            this.import_wifi();
        });
        let (this, p) = (self.clone(), pop.clone());
        buttons[1].connect_clicked(move |_| {
            p.popdown();
            this.import_csv();
        });
        let (this, p) = (self.clone(), pop.clone());
        buttons[2].connect_clicked(move |_| {
            p.popdown();
            this.import_encrypted();
        });
        let (this, p) = (self.clone(), pop);
        buttons[3].connect_clicked(move |_| {
            p.popdown();
            this.export_encrypted();
        });
        b.upcast()
    }

    fn rebuild_entries(self: &Rc<Self>, s: &Snapshot) {
        clear_list(&self.entries_list);
        let q = self.entries_search.text().to_string();
        let shown: Vec<&ipc::EntrySummary> = s.entries.iter().filter(|e| model::entry_matches(e, &q)).collect();
        if shown.is_empty() {
            let l = dim(if s.entries.is_empty() { tr("No passwords yet. Add one, or import an Apple Passwords export.") } else { tr("No passwords match.") });
            l.set_margin_top(12);
            l.set_margin_start(12);
            self.entries_list.append(&l);
        }
        for e in shown {
            let row = hbox(10);
            row.set_margin_top(6);
            row.set_margin_bottom(6);
            row.set_margin_start(8);
            row.set_margin_end(8);
            let text = vbox(2);
            text.set_hexpand(true);
            let t = if e.title.is_empty() { model::host_of(&e.url) } else { e.title.clone() };
            if e.wifi {
                let icon = gtk::Image::from_icon_name("network-wireless-symbolic");
                icon.set_widget_name("wifi-icon");
                row.append(&icon);
            }
            text.append(&label(&t));
            let sub = if e.wifi { tr("Wi-Fi network") } else if e.username.is_empty() { e.fields.first().map(String::as_str).unwrap_or("") } else { &e.username };
            text.append(&dim(sub));
            row.append(&text);
            let open = gtk::Button::with_label(tr("Open"));
            open.set_widget_name("open-entry");
            let (id, this, is_wifi) = (e.id.clone(), self.clone(), e.wifi);
            open.connect_clicked(move |_| if is_wifi { this.wifi_dialog(Some(id.clone())) } else { this.entry_dialog(Some(id.clone())) });
            row.append(&open);
            self.entries_list.append(&row);
        }
    }

    /// Add (`id` None) or view/edit an entry. The password is fetched only now and wiped on close.
    fn entry_dialog(self: &Rc<Self>, id: Option<String>) {
        let win = gtk::Window::builder().title(if id.is_some() { tr("Password") } else { tr("New password") }).transient_for(&self.window).modal(true).default_width(460).build();
        let b = page(10);
        let mk = |name: &str, ph: &str| {
            let e = gtk::Entry::new();
            e.set_placeholder_text(Some(ph));
            e.set_widget_name(name);
            e
        };
        let title = mk("entry-title", tr("Title"));
        let url = mk("entry-url", tr("Website"));
        let user = mk("entry-user", tr("Username"));
        let pw = gtk::PasswordEntry::new();
        pw.set_show_peek_icon(true);
        pw.set_widget_name("entry-password");
        let otp = gtk::PasswordEntry::new();
        otp.set_show_peek_icon(true);
        otp.set_widget_name("entry-otp");
        otp.set_placeholder_text(Some(tr("otpauth:// link or setup key")));
        let otp_remove = gtk::Button::with_label(tr("Remove one-time code"));
        otp_remove.set_widget_name("entry-otp-remove");
        otp_remove.set_halign(gtk::Align::Start);
        otp_remove.set_visible(false);
        // The live code of a saved login: "123 456", seconds left, and a copy button.
        let code_row = hbox(10);
        code_row.set_widget_name("entry-code-row");
        code_row.set_visible(false);
        let code_label = heading("", "title-2");
        code_label.set_widget_name("entry-code");
        code_label.set_selectable(false);
        code_label.set_wrap(false);
        code_label.set_width_chars(8);
        code_label.set_xalign(0.0);
        let left_label = dim("");
        left_label.set_hexpand(true);
        let ring = gtk::ProgressBar::new();
        ring.set_valign(gtk::Align::Center);
        ring.set_width_request(70);
        let copy_code = gtk::Button::with_label(tr("Copy code"));
        copy_code.set_widget_name("entry-code-copy");
        for w in [code_label.clone().upcast::<gtk::Widget>(), ring.clone().upcast(), left_label.clone().upcast(), copy_code.clone().upcast()] {
            code_row.append(&w);
        }
        let notes = gtk::TextView::new();
        notes.set_wrap_mode(gtk::WrapMode::Word);
        notes.set_height_request(70);
        let nf = gtk::Frame::new(None);
        nf.set_child(Some(&notes));
        // A new entry starts as a login, an API key (two fields ready to fill) or anything else.
        let kinds = hbox(0);
        kinds.add_css_class("linked");
        kinds.set_visible(id.is_none());
        let kind_login = gtk::ToggleButton::with_label(tr("Login"));
        kind_login.set_active(true);
        let kind_key = gtk::ToggleButton::with_label(tr("API key"));
        kind_key.set_widget_name("entry-kind-key");
        let kind_other = gtk::ToggleButton::with_label(tr("Other"));
        for k in [&kind_key, &kind_other] {
            k.set_group(Some(&kind_login));
        }
        for k in [&kind_login, &kind_key, &kind_other] {
            kinds.append(k);
        }
        b.append(&kinds);
        for (cap, w) in [(tr("Title"), title.clone().upcast::<gtk::Widget>()), (tr("Website"), url.clone().upcast())] {
            b.append(&dim(cap));
            b.append(&w);
        }
        // Username, password and one-time code: hidden for a key or other credential that has none.
        let login_box = vbox(10);
        for (cap, w) in [(tr("Username"), user.clone().upcast::<gtk::Widget>()), (tr("Password"), pw.clone().upcast())] {
            login_box.append(&dim(cap));
            login_box.append(&w);
        }
        login_box.append(&dim(tr("One-time code")));
        login_box.append(&code_row);
        login_box.append(&otp);
        login_box.append(&otp_remove);
        login_box.append(&dim(tr("From the site's two-factor setup page. Hush then shows the code next to this login.")));
        b.append(&login_box);
        let fields = FieldRows::new(self.clone());
        b.append(&fields.list);
        let add_field = gtk::Button::with_label(tr("Add field"));
        add_field.set_widget_name("entry-field-add");
        add_field.set_halign(gtk::Align::Start);
        b.append(&add_field);
        {
            let f = fields.clone();
            add_field.connect_clicked(move |_| f.add(ipc::Field { secret: true, ..Default::default() }));
        }
        {
            let (f, lb, us, p, o) = (fields.clone(), login_box.clone(), user.clone(), pw.clone(), otp.clone());
            let set = move |kind: u8| {
                // Swap the suggested fields only while nothing has been typed into them.
                if f.all_values_empty() {
                    f.clear();
                    match kind {
                        1 => {
                            f.add(ipc::Field { label: tr("Access key ID").into(), value: String::new(), secret: false });
                            f.add(ipc::Field { label: tr("Secret access key").into(), value: String::new(), secret: true });
                        }
                        2 => f.add(ipc::Field { secret: true, ..Default::default() }),
                        _ => {}
                    }
                }
                lb.set_visible(kind == 0);
                if kind != 0 {
                    us.set_text("");
                    p.set_text("");
                    o.set_text("");
                }
            };
            let set = Rc::new(set);
            for (k, n) in [(&kind_login, 0u8), (&kind_key, 1), (&kind_other, 2)] {
                let set = set.clone();
                k.connect_toggled(move |b| if b.is_active() { set(n) });
            }
        }
        b.append(&dim(tr("Notes")));
        b.append(&nf);
        b.append(&dim(tr("Copied passwords are hidden from clipboard managers that honour it and clear after 30 seconds. They are never sent to your other devices.")));
        let row = hbox(8);
        let del = gtk::Button::with_label(tr("Delete"));
        del.add_css_class("destructive-action");
        del.set_visible(id.is_some());
        let copy = gtk::Button::with_label(tr("Copy password"));
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let cancel = gtk::Button::with_label(tr("Cancel"));
        let save = gtk::Button::with_label(tr("Save"));
        save.add_css_class("suggested-action");
        save.set_widget_name("entry-save");
        for w in [del.clone().upcast::<gtk::Widget>(), copy.clone().upcast(), spacer.upcast(), cancel.clone().upcast(), save.clone().upcast()] {
            row.append(&w);
        }
        b.append(&row);
        win.set_child(Some(&b));

        if let Some(id) = id.clone() {
            let (t, u, us, p, n, o) = (title.clone(), url.clone(), user.clone(), pw.clone(), notes.clone(), otp.clone());
            let (lb, fl) = (login_box.clone(), fields.clone());
            self.run(move |c| c.vault_get(&id), move |this, r| match r {
                Ok(mut e) => {
                    o.set_text(&e.otp);
                    t.set_text(&e.title);
                    u.set_text(&e.url);
                    us.set_text(&e.username);
                    p.set_text(&e.password);
                    n.buffer().set_text(&e.notes);
                    // A key or other credential with only fields has no login rows.
                    lb.set_visible(!(e.username.is_empty() && e.password.is_empty() && e.otp.is_empty() && !e.fields.is_empty()));
                    for f in std::mem::take(&mut e.fields) {
                        fl.add(f);
                    }
                    crate::wipe(&mut e.password);
                }
                Err(err) => this.fail(&err),
            });
        }
        let w = win.clone();
        let (p2, n2, o2, f2) = (pw.clone(), notes.clone(), otp.clone(), fields.clone());
        cancel.connect_clicked(move |_| w.close());
        // Clear the secret fields whenever the dialog goes away.
        win.connect_close_request(move |_| {
            p2.set_text("");
            o2.set_text("");
            f2.clear();
            n2.buffer().set_text("");
            glib::Propagation::Proceed
        });

        // Remove button and code display follow the field.
        {
            let (rm, o) = (otp_remove.clone(), otp.clone());
            let upd = move |o: &gtk::PasswordEntry| rm.set_visible(!o.text().is_empty());
            upd(&o);
            o.connect_changed(upd);
            let (o, cr) = (otp.clone(), code_row.clone());
            otp_remove.connect_clicked(move |_| { o.set_text(""); cr.set_visible(false); });
        }
        if let Some(id) = id.clone() {
            // Refresh once a second while the dialog is open; it stops when the window is gone.
            // The request runs on a worker, never on the GTK main thread, and one at a time (L18).
            let (this, o, cr, cl, ll, rg, wk) = (self.clone(), otp.clone(), code_row.clone(), code_label.clone(), left_label.clone(), ring.clone(), win.downgrade());
            let busy = Rc::new(std::cell::Cell::new(false));
            let tick = move || -> glib::ControlFlow {
                let Some(_w) = wk.upgrade() else { return glib::ControlFlow::Break };
                if o.text().is_empty() { cr.set_visible(false); return glib::ControlFlow::Continue }
                if busy.replace(true) { return glib::ControlFlow::Continue }
                let (client, id, busy, cr, cl, ll, rg) = (this.client.clone(), id.clone(), busy.clone(), cr.clone(), cl.clone(), ll.clone(), rg.clone());
                glib::spawn_future_local(async move {
                    let r = gio::spawn_blocking(move || client.vault_code_quiet(&id)).await;
                    busy.set(false);
                    match r {
                        Ok(Ok(c)) => {
                            cl.set_label(&model::group_code(&c.code));
                            ll.set_label(&plural("%lld seconds left", c.remaining));
                            rg.set_fraction(c.remaining as f64 / c.period.max(1) as f64);
                            cr.set_visible(true);
                        }
                        _ => cr.set_visible(false),
                    }
                });
                glib::ControlFlow::Continue
            };
            tick();
            glib::timeout_add_seconds_local(1, tick);
        }
        {
            let (this, id) = (self.clone(), id.clone());
            copy_code.connect_clicked(move |_| {
                let Some(id) = id.clone() else { return };
                match this.client.vault_code(&id) {
                    Ok(mut c) => {
                        crate::App::copy_secret(&this.client, std::mem::take(&mut c.code));
                        this.say(tr("Copied. Clears in 30 seconds."));
                    }
                    Err(e) => this.fail(&e),
                }
            });
        }

        let (this, p) = (self.clone(), pw.clone());
        copy.connect_clicked(move |_| {
            crate::App::copy_secret(&this.client, p.text().to_string());
            this.say(tr("Copied. Clears in 30 seconds."));
        });

        let (this, w, idc) = (self.clone(), win.clone(), id.clone());
        let (t, u, us, p, n, o, fl) = (title.clone(), url.clone(), user.clone(), pw.clone(), notes.clone(), otp.clone(), fields.clone());
        save.connect_clicked(move |_| {
            let nb = n.buffer();
            let extra = fl.collect();
            if let Some(problem) = model::field_problem(&extra) {
                this.fail(problem);
                return;
            }
            let has_value = extra.iter().any(|f| !f.value.is_empty());
            let mut entry = ipc::NewEntry {
                title: t.text().to_string(),
                url: u.text().to_string(),
                username: us.text().to_string(),
                password: p.text().to_string(),
                notes: nb.text(&nb.start_iter(), &nb.end_iter(), false).to_string(),
                otp: o.text().trim().to_string(),
                wifi: None,
                fields: Some(extra),
            };
            if (entry.password.is_empty() && !has_value) || (entry.title.is_empty() && entry.url.is_empty()) {
                this.fail(tr("An entry needs a title or website, and a password or a field with a value."));
                return;
            }
            let idc = idc.clone();
            let w = w.clone();
            this.run(
                move |c| {
                    let r = match &idc {
                        Some(id) => c.vault_update(id, &entry),
                        None => c.vault_add(&entry),
                    };
                    crate::wipe(&mut entry.password);
                    r
                },
                // The dialog stays open if hushd refuses the entry (e.g. an unreadable one-time-code setup).
                move |this, r| match r {
                    Ok(()) => { w.close(); this.say(tr("Saved")) }
                    Err(e) => this.fail(&e),
                },
            );
        });

        if let Some(id) = id {
            let (this, w) = (self.clone(), win.clone());
            del.connect_clicked(move |_| {
                let (this, w, id) = (this.clone(), w.clone(), id.clone());
                glib::spawn_future_local(async move {
                    let d = gtk::AlertDialog::builder().message(tr("Delete this password?")).detail(tr("It is removed from all your devices.")).buttons([tr("Cancel"), tr("Delete")]).cancel_button(0).default_button(0).build();
                    if d.choose_future(Some(&w)).await == Ok(1) {
                        w.close();
                        this.run(move |c| c.vault_rm(&id), |this, r| match r {
                            Ok(()) => this.say(tr("Deleted")),
                            Err(e) => this.fail(&e),
                        });
                    }
                });
            });
        }
        win.present();
    }

    /// Add (`id` None) or view/edit a Wi-Fi network: name, password, security, QR code and Join.
    pub(crate) fn wifi_dialog(self: &Rc<Self>, id: Option<String>) {
        let win = gtk::Window::builder().title(if id.is_some() { tr("Wi-Fi network") } else { tr("New Wi-Fi network") }).transient_for(&self.window).modal(true).default_width(460).build();
        let b = page(10);
        let ssid = gtk::Entry::new();
        ssid.set_placeholder_text(Some(tr("Network name")));
        ssid.set_widget_name("wifi-ssid");
        let pw = gtk::PasswordEntry::new();
        pw.set_show_peek_icon(true);
        pw.set_widget_name("wifi-password");
        let security = gtk::DropDown::from_strings(&[tr("WPA"), tr("WEP"), tr("Open (no password)")]);
        security.set_widget_name("wifi-security");
        let hidden = gtk::CheckButton::with_label(tr("Hidden network"));
        hidden.set_widget_name("wifi-hidden");
        let notes = gtk::TextView::new();
        notes.set_wrap_mode(gtk::WrapMode::Word);
        notes.set_height_request(60);
        let nf = gtk::Frame::new(None);
        nf.set_child(Some(&notes));
        for (cap, w) in [(tr("Network name"), ssid.clone().upcast::<gtk::Widget>()), (tr("Password"), pw.clone().upcast()), (tr("Security"), security.clone().upcast()), ("", hidden.clone().upcast()), (tr("Notes"), nf.upcast())] {
            if !cap.is_empty() {
                b.append(&dim(cap));
            }
            b.append(&w);
        }

        // The QR code: dark on white, with a quiet zone of 4 modules, in any theme. Only drawn on request,
        // since it shows the password.
        let modules: Rc<RefCell<(usize, Vec<bool>)>> = Rc::new(RefCell::new((0, vec![])));
        let qr_box = vbox(6);
        qr_box.set_visible(false);
        let area = gtk::DrawingArea::new();
        area.set_widget_name("wifi-qr");
        area.set_content_width(220);
        area.set_content_height(220);
        area.set_halign(gtk::Align::Center);
        {
            let m = modules.clone();
            area.set_draw_func(move |_, cr, w, h| {
                let (n, bits) = &*m.borrow();
                if *n == 0 {
                    return;
                }
                let side = f64::from(w.min(h));
                let cell = (side / (*n as f64 + 8.0)).floor().max(1.0);
                let total = cell * (*n as f64 + 8.0);
                let (ox, oy) = ((f64::from(w) - total) / 2.0, (f64::from(h) - total) / 2.0);
                cr.set_source_rgb(1.0, 1.0, 1.0);
                cr.rectangle(ox, oy, total, total);
                let _ = cr.fill();
                cr.set_source_rgb(0.0, 0.0, 0.0);
                for (i, dark) in bits.iter().enumerate() {
                    if *dark {
                        cr.rectangle(ox + cell * (4.0 + (i % n) as f64), oy + cell * (4.0 + (i / n) as f64), cell, cell);
                    }
                }
                let _ = cr.fill();
            });
        }
        qr_box.append(&area);
        let qr_note = dim(tr("Point a phone's camera at this code to join."));
        qr_note.set_halign(gtk::Align::Center);
        qr_box.append(&qr_note);
        let show_qr = gtk::Button::with_label(tr("Show QR code"));
        show_qr.set_widget_name("wifi-show-qr");
        show_qr.set_halign(gtk::Align::Start);
        show_qr.set_visible(id.is_some());
        b.append(&show_qr);
        b.append(&qr_box);

        let status = dim("");
        status.set_widget_name("wifi-status");
        status.set_wrap(true);
        status.set_xalign(0.0);
        b.append(&status);

        let row = hbox(8);
        let del = gtk::Button::with_label(tr("Delete"));
        del.add_css_class("destructive-action");
        del.set_visible(id.is_some());
        let join = gtk::Button::with_label(tr("Join"));
        join.set_widget_name("wifi-join");
        let copy = gtk::Button::with_label(tr("Copy password"));
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let cancel = gtk::Button::with_label(tr("Cancel"));
        let save = gtk::Button::with_label(tr("Save"));
        save.add_css_class("suggested-action");
        save.set_widget_name("wifi-save");
        for w in [del.clone().upcast::<gtk::Widget>(), join.clone().upcast(), copy.clone().upcast(), spacer.upcast(), cancel.clone().upcast(), save.clone().upcast()] {
            row.append(&w);
        }
        b.append(&row);
        win.set_child(Some(&b));

        const SEC: [&str; 3] = ["wpa", "wep", "none"];
        let current = {
            let (ssid, security, hidden) = (ssid.clone(), security.clone(), hidden.clone());
            move || ipc::Wifi { ssid: ssid.text().trim().to_string(), security: SEC[(security.selected() as usize).min(2)].to_string(), hidden: hidden.is_active() }
        };
        // An open network has no password.
        {
            let p = pw.clone();
            let upd = move |d: &gtk::DropDown| {
                let open = d.selected() == 2;
                p.set_sensitive(!open);
                if open {
                    p.set_text("");
                }
            };
            upd(&security);
            security.connect_selected_notify(upd);
        }

        if let Some(id) = id.clone() {
            let (s, p, d, h, n) = (ssid.clone(), pw.clone(), security.clone(), hidden.clone(), notes.clone());
            self.run(move |c| c.vault_get(&id), move |this, r| match r {
                Ok(mut e) => {
                    if let Some(w) = &e.wifi {
                        s.set_text(&w.ssid);
                        d.set_selected(SEC.iter().position(|x| *x == w.security.to_ascii_lowercase()).unwrap_or(0) as u32);
                        h.set_active(w.hidden);
                    }
                    p.set_text(&e.password);
                    n.buffer().set_text(&e.notes);
                    crate::wipe(&mut e.password);
                }
                Err(err) => this.fail(&err),
            });
        }

        let w = win.clone();
        cancel.connect_clicked(move |_| w.close());
        {
            let (p2, n2, m2) = (pw.clone(), notes.clone(), modules.clone());
            win.connect_close_request(move |_| {
                p2.set_text("");
                n2.buffer().set_text("");
                *m2.borrow_mut() = (0, vec![]);
                glib::Propagation::Proceed
            });
        }

        {
            let (id, m, a, qb, btn) = (id.clone(), modules.clone(), area.clone(), qr_box.clone(), show_qr.clone());
            show_qr.connect_clicked(move |_| {
                let Some(id) = id.clone() else { return };
                let (m, a, qb, btn) = (m.clone(), a.clone(), qb.clone(), btn.clone());
                // A one-off worker: the code is computed by hushd from what is saved.
                let (tx, rx) = async_channel::bounded(1);
                let c = ipc::Client::new();
                std::thread::spawn(move || { let _ = tx.send_blocking(c.vault_wifi(&id)); });
                glib::spawn_future_local(async move {
                    if let Ok(Ok(w)) = rx.recv().await {
                        *m.borrow_mut() = (w.qr_size, w.qr_modules);
                        qb.set_visible(true);
                        btn.set_visible(false);
                        a.queue_draw();
                    }
                });
            });
        }

        let (this, p) = (self.clone(), pw.clone());
        copy.connect_clicked(move |_| {
            crate::App::copy_secret(&this.client, p.text().to_string());
            this.say(tr("Copied. Clears in 30 seconds."));
        });

        // Join: NetworkManager does it; whatever it says, good or bad, shows here.
        {
            let (cur, p, st, btn) = (current.clone(), pw.clone(), status.clone(), join.clone());
            join.connect_clicked(move |_| {
                let w = cur();
                if w.ssid.is_empty() {
                    st.set_label(tr("Enter the network name first."));
                    return;
                }
                let mut password = p.text().to_string();
                st.set_label(&fmt(tr("Joining %@…"), &[&w.ssid]));
                btn.set_sensitive(false);
                let (tx, rx) = async_channel::bounded(1);
                std::thread::spawn(move || {
                    let r = crate::wifi::join(&w, &password);
                    crate::wipe(&mut password);
                    let _ = tx.send_blocking((w.ssid, r));
                });
                let (st, btn) = (st.clone(), btn.clone());
                glib::spawn_future_local(async move {
                    if let Ok((name, r)) = rx.recv().await {
                        st.set_label(&match r {
                            Ok(()) => fmt(tr("Joined %@."), &[&name]),
                            Err(e) => fmt(tr("Could not join: %@"), &[&e]),
                        });
                        btn.set_sensitive(true);
                    }
                });
            });
        }

        let (this, w, idc) = (self.clone(), win.clone(), id.clone());
        let (cur, p, n, st) = (current.clone(), pw.clone(), notes.clone(), status.clone());
        save.connect_clicked(move |_| {
            let wifi = cur();
            if wifi.ssid.is_empty() {
                st.set_label(tr("Enter the network name first."));
                return;
            }
            let nb = n.buffer();
            let mut entry = ipc::NewEntry {
                title: wifi.ssid.clone(),
                url: String::new(),
                username: String::new(),
                password: p.text().to_string(),
                notes: nb.text(&nb.start_iter(), &nb.end_iter(), false).to_string(),
                otp: String::new(),
                wifi: Some(wifi),
                fields: None,
            };
            let (idc, w, st) = (idc.clone(), w.clone(), st.clone());
            this.run(
                move |c| {
                    let r = match &idc {
                        Some(id) => c.vault_update(id, &entry),
                        None => c.vault_add(&entry),
                    };
                    crate::wipe(&mut entry.password);
                    r
                },
                // The dialog stays open if hushd refuses it (a WPA password must be 8 to 63 characters).
                move |this, r| match r {
                    Ok(()) => { w.close(); this.say(tr("Saved")) }
                    Err(e) => st.set_label(&e),
                },
            );
        });

        if let Some(id) = id {
            let (this, w) = (self.clone(), win.clone());
            del.connect_clicked(move |_| {
                let (this, w, id) = (this.clone(), w.clone(), id.clone());
                glib::spawn_future_local(async move {
                    let d = gtk::AlertDialog::builder().message(tr("Delete this network?")).detail(tr("It is removed from all your devices.")).buttons([tr("Cancel"), tr("Delete")]).cancel_button(0).default_button(0).build();
                    if d.choose_future(Some(&w)).await == Ok(1) {
                        w.close();
                        this.run(move |c| c.vault_rm(&id), |this, r| match r {
                            Ok(()) => this.say(tr("Deleted")),
                            Err(e) => this.fail(&e),
                        });
                    }
                });
            });
        }
        win.present();
    }

    /// Copy the networks NetworkManager has saved into the vault, skipping the ones already there (by name).
    fn import_wifi(self: &Rc<Self>) {
        self.run(
            |c| -> Result<(usize, usize), String> {
                let known = crate::wifi::saved()?;
                let mut have = std::collections::HashSet::new();
                for e in c.vault_list()?.into_iter().filter(|e| e.wifi) {
                    if let Ok(w) = c.vault_wifi(&e.id) {
                        have.insert(w.ssid);
                    }
                }
                let (mut added, mut skipped) = (0, 0);
                for mut s in known {
                    if have.contains(&s.wifi.ssid) {
                        skipped += 1;
                        continue;
                    }
                    let mut entry = ipc::NewEntry { title: s.wifi.ssid.clone(), url: String::new(), username: String::new(), password: std::mem::take(&mut s.password), notes: String::new(), otp: String::new(), wifi: Some(s.wifi.clone()), fields: None };
                    let r = c.vault_add(&entry);
                    crate::wipe(&mut entry.password);
                    // One network the vault refuses (say, a password of the wrong length) must not stop the rest.
                    if r.is_ok() { added += 1 } else { skipped += 1 }
                }
                Ok((added, skipped))
            },
            |this, r| match r {
                Ok((a, k)) => this.say(&fmt(tr("Wi-Fi networks imported: %lld, skipped: %lld"), &[&a, &k])),
                Err(e) => this.fail(&e),
            },
        );
    }

    fn import_csv(self: &Rc<Self>) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let dlg = gtk::FileDialog::builder().title(tr("Import Apple Passwords CSV")).build();
            let Ok(f) = dlg.open_future(Some(&this.window)).await else { return };
            let Some(path) = f.path() else { return };
            let shown = path.display().to_string();
            this.run(move |c| std::fs::read(&path).map_err(|e| e.to_string()).and_then(|d| c.import_csv(&d)), move |this, r| match r {
                Ok(n) => {
                    this.say(&plural("Imported %lld logins", n as u64));
                    let d = gtk::AlertDialog::builder().message(tr("Delete the CSV file now")).detail(fmt(tr("%@\n\nIt holds your passwords in plain text."), &[&shown])).buttons(["OK"]).build();
                    d.show(Some(&this.window));
                }
                Err(e) => this.fail(&e),
            });
        });
    }

    /// A daily backup (opened with the recovery words) or an encrypted export (with its passphrase), told apart by
    /// how the file starts (H3).
    fn restore_from_backup(self: &Rc<Self>) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let dlg = gtk::FileDialog::builder().title(tr("Restore from a backup")).build();
            let Ok(f) = dlg.open_future(Some(&this.window)).await else { return };
            let Some(path) = f.path() else { return };
            let Ok(data) = std::fs::read(&path) else { return this.fail(tr("Could not read the file.")) };
            if !data.starts_with(b"HUSHBK01") {
                let Some(pass) = this.ask_passphrase(tr("Passphrase of the backup"), false).await else { return };
                return this.run(move |c| c.import_encrypted(&data, &pass), |this, r| match r {
                    Ok(n) => this.say(&plural("Imported %lld logins", n)),
                    Err(e) => this.fail(&fmt(tr("%@\n\nCheck the passphrase."), &[&e])),
                });
            }
            let Some(words) = this.ask_words(tr("A daily backup: your 24 recovery words open it. Passwords that are missing come back; those you still have, or deleted since, are left as they are.")).await else { return };
            this.run(move |c| c.restore_backup(&words, &data), |this, r| match r {
                Ok(n) => this.say(&plural("Restored %lld logins", n)),
                Err(e) => this.fail(&e),
            });
        });
    }

    /// A small modal asking for the 24 recovery words (shown, so they can be checked; no spell check, no learning).
    async fn ask_words(self: &Rc<Self>, detail: &str) -> Option<String> {
        let win = gtk::Window::builder().title(tr("Recovery words")).transient_for(&self.window).modal(true).default_width(460).build();
        let b = page(10);
        b.append(&label(detail));
        let e = gtk::Entry::new();
        e.set_input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::NO_EMOJI | gtk::InputHints::PRIVATE);
        e.set_placeholder_text(Some(tr("Your 24 recovery words")));
        e.set_widget_name("words-entry");
        b.append(&e);
        let row = hbox(8);
        row.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label(tr("Cancel"));
        let ok = gtk::Button::with_label("OK");
        ok.add_css_class("suggested-action");
        ok.set_sensitive(false);
        ok.set_widget_name("words-ok");
        row.append(&cancel);
        row.append(&ok);
        b.append(&row);
        win.set_child(Some(&b));
        let o = ok.clone();
        e.connect_changed(move |e| o.set_sensitive(e.text().split_whitespace().count() == 24));
        let (tx, rx) = async_channel::bounded::<Option<String>>(1);
        let t = tx.clone();
        cancel.connect_clicked(move |_| {
            let _ = t.try_send(None);
        });
        let (t, w) = (tx.clone(), e.clone());
        ok.connect_clicked(move |_| {
            let words = w.text().split_whitespace().collect::<Vec<_>>().join(" ");
            w.set_text("");
            let _ = t.try_send(Some(words));
        });
        let t = tx.clone();
        win.connect_close_request(move |_| {
            let _ = t.try_send(None);
            glib::Propagation::Proceed
        });
        win.present();
        let r = rx.recv().await.ok().flatten();
        win.close();
        r
    }

    fn import_encrypted(self: &Rc<Self>) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let dlg = gtk::FileDialog::builder().title(tr("Import encrypted backup")).build();
            let Ok(f) = dlg.open_future(Some(&this.window)).await else { return };
            let Some(path) = f.path() else { return };
            let Some(pass) = this.ask_passphrase(tr("Passphrase of the backup"), false).await else { return };
            this.run(move |c| std::fs::read(&path).map_err(|e| e.to_string()).and_then(|d| c.import_encrypted(&d, &pass)), |this, r| match r {
                Ok(n) => this.say(&plural("Imported %lld logins", n as u64)),
                Err(e) => this.fail(&fmt(tr("%@\n\nCheck the passphrase."), &[&e])),
            });
        });
    }

    fn export_encrypted(self: &Rc<Self>) {
        let this = self.clone();
        glib::spawn_future_local(async move {
            let Some(pass) = this.ask_passphrase(tr("Passphrase for the backup"), true).await else { return };
            let dlg = gtk::FileDialog::builder().title(tr("Save encrypted backup")).initial_name("hush-backup.hushbak").build();
            let Ok(f) = dlg.save_future(Some(&this.window)).await else { return };
            let Some(path) = f.path() else { return };
            this.run(
                move |c| c.export_encrypted(&pass).and_then(|d| write_private(&path, &d).map_err(|e| e.to_string())),
                |this, r| match r {
                    Ok(()) => this.say(tr("Backup saved. You need the passphrase to import it; it cannot be recovered.")),
                    Err(e) => this.fail(&e),
                },
            );
        });
    }

    /// Approve asks first in its own window, repeating the name and the code, and acts on that code: the list
    /// behind it is rebuilt every few seconds and rows can move (M14, M19).
    fn confirm_approve(self: &Rc<Self>, name: String, code: String) {
        let win = gtk::Window::builder().title(tr("Approve")).transient_for(&self.window).modal(true).default_width(420).build();
        let b = page(10);
        b.append(&heading(&fmt(tr("Approve “%@”?"), &[&name]), "title-3"));
        let c = heading(&code, "title-1");
        c.add_css_class("monospace");
        c.set_widget_name("approve-confirm-code");
        b.append(&c);
        b.append(&label(tr("Approve only if that device shows exactly this code. Approving gives it every password and clip.")));
        let row = hbox(8);
        row.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label(tr("Cancel"));
        let ok = gtk::Button::with_label(tr("Approve"));
        ok.add_css_class("suggested-action");
        ok.set_widget_name("approve-confirm");
        row.append(&cancel);
        row.append(&ok);
        b.append(&row);
        win.set_child(Some(&b));
        let w = win.clone();
        cancel.connect_clicked(move |_| w.close());
        let (w, this) = (win.clone(), self.clone());
        ok.connect_clicked(move |_| {
            w.close();
            let code = code.clone();
            this.run(move |c| c.approve(&code), |this, r| match r {
                Ok(()) => this.say(tr("Approved")),
                Err(e) => this.fail(&e),
            });
        });
        win.present();
    }

    /// A small modal asking for a passphrase (twice when `confirm`). None if cancelled.
    async fn ask_passphrase(self: &Rc<Self>, title: &str, confirm: bool) -> Option<String> {
        let win = gtk::Window::builder().title(title).transient_for(&self.window).modal(true).default_width(380).build();
        let b = page(10);
        b.append(&label(title));
        let p1 = gtk::PasswordEntry::new();
        p1.set_show_peek_icon(true);
        b.append(&p1);
        let p2 = gtk::PasswordEntry::new();
        if confirm {
            p2.set_show_peek_icon(true);
            b.append(&dim(tr("Repeat it")));
            b.append(&p2);
            b.append(&dim(tr("At least 8 characters. You will need it to import the backup. It cannot be recovered.")));
        }
        let err = label("");
        err.add_css_class("error");
        b.append(&err);
        let row = hbox(8);
        row.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label(tr("Cancel"));
        let ok = gtk::Button::with_label("OK");
        ok.add_css_class("suggested-action");
        row.append(&cancel);
        row.append(&ok);
        b.append(&row);
        win.set_child(Some(&b));
        let (tx, rx) = async_channel::bounded::<Option<String>>(1);
        let t = tx.clone();
        cancel.connect_clicked(move |_| {
            let _ = t.try_send(None);
        });
        let (t, w) = (tx.clone(), p1.clone());
        let (w2, e2) = (p2.clone(), err.clone());
        ok.connect_clicked(move |_| {
            let a = w.text().to_string();
            if confirm && a.chars().count() < 8 {
                e2.set_text(tr("Use at least 8 characters."));
            } else if confirm && a != w2.text().as_str() {
                e2.set_text(tr("The two entries differ."));
            } else if a.is_empty() {
                e2.set_text(tr("Enter the passphrase."));
            } else {
                let _ = t.try_send(Some(a));
            }
        });
        let t = tx;
        win.connect_close_request(move |_| {
            let _ = t.try_send(None);
            glib::Propagation::Proceed
        });
        win.present();
        let r = rx.recv().await.ok().flatten();
        win.close();
        r
    }

    // devices --------------------------------------------------------------------------------

    fn build_devices(self: &Rc<Self>) -> gtk::Widget {
        let b = page(12);
        self.conflict_label.add_css_class("error");
        self.conflict_label.set_visible(false);
        self.conflict_label.set_widget_name("removal-conflict");
        b.append(&self.conflict_label);
        b.append(&self.pending_box);
        b.append(&heading(tr("Your devices"), "heading"));
        b.append(&self.devices_box);
        b.append(&dim(tr("Other devices on this network find this one automatically. Over a VPN, give them this device's port and your VPN address.")));
        scrolled(&b).upcast()
    }

    fn rebuild_devices(self: &Rc<Self>, s: &Snapshot) {
        clear(&self.pending_box);
        if !s.pending.is_empty() {
            self.pending_box.append(&heading(tr("Waiting for your approval"), "heading"));
        }
        for p in &s.pending {
            let c = vbox(6);
            c.append(&heading(&p.name, "heading"));
            let code = heading(&p.code, "title-1");
            code.add_css_class("monospace");
            code.set_widget_name("pending-code");
            c.append(&code);
            c.append(&dim(tr("Approve only if this exact code is shown on that device.")));
            let row = hbox(8);
            let ok = gtk::Button::with_label(tr("Approve"));
            ok.add_css_class("suggested-action");
            ok.set_widget_name("approve");
            let no = gtk::Button::with_label(tr("Deny"));
            no.add_css_class("destructive-action");
            let (code, name, this) = (p.code.clone(), p.name.clone(), self.clone());
            ok.connect_clicked(move |_| this.confirm_approve(name.clone(), code.clone()));
            let (code, this) = (p.code.clone(), self.clone());
            no.connect_clicked(move |_| {
                let code = code.clone();
                this.run(move |c| c.deny(&code), |this, r| match r {
                    Ok(()) => this.say(tr("Denied")),
                    Err(e) => this.fail(&e),
                });
            });
            row.append(&ok);
            row.append(&no);
            c.append(&row);
            self.pending_box.append(&framed("", &c));
        }

        clear(&self.devices_box);
        for d in &s.devices {
            let row = hbox(10);
            let text = vbox(2);
            text.set_hexpand(true);
            text.append(&heading(&d.name, "heading"));
            let connected = s.peers.iter().any(|p| p.key == d.key && p.connected);
            text.append(&dim(if d.is_this { tr("This device") } else if connected { tr("Connected") } else { tr("Offline") }));
            text.append(&dim(&d.key.chars().take(8).collect::<String>()));
            row.append(&text);
            if !d.is_this {
                let rm = gtk::Button::with_label(tr("Remove"));
                rm.add_css_class("destructive-action");
                rm.set_valign(gtk::Align::Center);
                let (this, d) = (self.clone(), d.clone());
                rm.connect_clicked(move |_| {
                    let (this, d) = (this.clone(), d.clone());
                    glib::spawn_future_local(async move {
                        let dlg = gtk::AlertDialog::builder()
                            .message(fmt(tr("Remove %@?"), &[&d.name]))
                            .detail(tr("New passwords will use a key it never gets, and it erases its passwords and clips when it next comes online. If it was lost or stolen, also change the passwords that mattered."))
                            .buttons([tr("Cancel"), tr("Remove")])
                            .cancel_button(0)
                            .default_button(0)
                            .build();
                        if dlg.choose_future(Some(&this.window)).await == Ok(1) {
                            let key = d.key.clone();
                            // Two devices removed each other: only a removal the recovery words sign settles it (H1).
                            let phrase = if this.removal_conflict.get() {
                                let Some(p) = this.ask_words(tr("Two of your devices removed each other. Type your 24 recovery words to settle it: this removal is then signed with them, and the device you keep is back in your network.")).await else { return };
                                Some(p)
                            } else {
                                None
                            };
                            this.run(
                                move |c| match &phrase { Some(p) => c.device_remove_with_phrase(&key, p), None => c.device_remove(&key) },
                                move |this, r| match r {
                                    Ok(()) => this.say(&fmt(tr("%@ removed"), &[&d.name])),
                                    Err(e) => this.fail(&e),
                                },
                            );
                        }
                    });
                });
                row.append(&rm);
            }
            self.devices_box.append(&framed("", &row));
        }
    }

    // settings -------------------------------------------------------------------------------

    fn build_settings(self: &Rc<Self>) -> gtk::Widget {
        let b = page(14);
        let ident = vbox(8);
        ident.append(&heading(tr("Identity"), "heading"));
        self.identity_label.set_widget_name("identity-shown");
        ident.append(&self.identity_label);
        let rename_row = hbox(8);
        let rename = gtk::Entry::new();
        rename.set_placeholder_text(Some(tr("New name")));
        rename.set_hexpand(true);
        rename.set_widget_name("rename-entry");
        let go = gtk::Button::with_label(tr("Rename"));
        go.set_sensitive(false);
        go.set_widget_name("rename-go");
        rename_row.append(&rename);
        rename_row.append(&go);
        ident.append(&rename_row);
        ident.append(&dim(tr("Your other devices see this name when they join.")));
        b.append(&framed("", &ident));
        let g2 = go.clone();
        rename.connect_changed(move |e| g2.set_sensitive(!e.text().trim().is_empty()));
        let (this, r2) = (self.clone(), rename.clone());
        go.connect_clicked(move |_| {
            let n = r2.text().trim().to_string();
            r2.set_text("");
            this.run(move |c| c.set_identity_name(&n), |this, r| match r {
                Ok(()) => this.say(tr("Renamed")),
                Err(e) => this.fail(&e),
            });
        });

        let pause = hbox(10);
        let t = vbox(2);
        t.set_hexpand(true);
        t.append(&label(tr("Pause recording")));
        t.append(&dim(tr("Stop recording and announcing copies while you handle something sensitive.")));
        pause.append(&t);
        self.pause_switch.set_valign(gtk::Align::Center);
        self.pause_switch.set_widget_name("pause-switch");
        pause.append(&self.pause_switch);
        b.append(&framed("", &pause));
        let this = self.clone();
        self.pause_switch.connect_active_notify(move |sw| {
            if this.syncing_switch.get() {
                return;
            }
            let on = sw.is_active();
            this.run(move |c| c.pause(on), |this, r| {
                if let Err(e) = r {
                    this.fail(&e)
                }
            });
        });

        let previews = hbox(10);
        let t = vbox(2);
        t.set_hexpand(true);
        t.append(&label(tr("Show previews on my other devices")));
        t.append(&dim(tr("When on, your other devices see the first 80 characters of text you copy here as soon as you copy it. When off, they see only that it is text and its size until you paste it there.")));
        previews.append(&t);
        self.previews_switch.set_valign(gtk::Align::Center);
        self.previews_switch.set_widget_name("previews-switch");
        previews.append(&self.previews_switch);
        b.append(&framed("", &previews));
        let this = self.clone();
        self.previews_switch.connect_active_notify(move |sw| {
            if this.syncing_switch.get() {
                return;
            }
            let on = sw.is_active();
            this.run(move |c| c.set_previews(on), |this, r| {
                if let Err(e) = r {
                    this.fail(&e)
                }
            });
        });

        let keep = vbox(8);
        for (text, dd, name) in [(tr("Keep clips for"), &self.keep_for, "keep-for"), (tr("Keep at most"), &self.keep_count, "keep-count")] {
            let row = hbox(10);
            let l = label(text);
            l.set_hexpand(true);
            row.append(&l);
            dd.set_valign(gtk::Align::Center);
            dd.set_widget_name(name);
            row.append(dd);
            keep.append(&row);
        }
        keep.append(&dim(tr("Pinned clips are always kept. The time also sets how long what you copy here stays on your other devices.")));
        b.append(&framed(tr("Clip history"), &keep));
        for dd in [&self.keep_for, &self.keep_count] {
            let this = self.clone();
            dd.connect_selected_notify(move |_| {
                if this.syncing_switch.get() {
                    return;
                }
                let (f, c) = (this.keep_for.selected(), this.keep_count.selected());
                let Some(&ms) = KEEP_FOR_MS.get(f as usize) else { return };
                let Some(&count) = KEEP_COUNT.get(c as usize) else { return };
                this.run(move |c| c.set_clip_keep(ms, count), |this, r| {
                    if let Err(e) = r {
                        this.fail(&e)
                    }
                });
            });
        }

        let login = hbox(10);
        let t = vbox(2);
        t.set_hexpand(true);
        t.append(&label(tr("Start at login")));
        t.append(&dim(tr("Adds an autostart entry so Hush runs in the tray when you sign in.")));
        login.append(&t);
        let sw = gtk::Switch::new();
        sw.set_valign(gtk::Align::Center);
        sw.set_active(autostart_path().exists());
        sw.set_widget_name("autostart");
        let this = self.clone();
        sw.connect_active_notify(move |sw| {
            if let Err(e) = set_autostart(sw.is_active()) {
                this.fail(&fmt(tr("Could not change the autostart entry: %@"), &[&e]));
            }
        });
        login.append(&sw);
        b.append(&framed("", &login));

        // Backups: hushd writes one a day that only the recovery words open (H3).
        let bk = vbox(6);
        bk.append(&heading(tr("Backups"), "heading"));
        self.backup_label.set_widget_name("backup-shown");
        bk.append(&self.backup_label);
        let bk_row = hbox(8);
        let now = gtk::Button::with_label(tr("Back up now"));
        now.set_widget_name("backup-now");
        let restore = gtk::Button::with_label(tr("Restore from a backup…"));
        restore.set_widget_name("backup-restore");
        bk_row.append(&now);
        bk_row.append(&restore);
        bk.append(&bk_row);
        bk.append(&dim(tr("Every day Hush writes a backup of your passwords and keeps the last seven. Only your 24 recovery words open it.")));
        b.append(&framed("", &bk));
        let this = self.clone();
        now.connect_clicked(move |_| {
            this.run(|c| c.backup_now(), |this, r| match r {
                Ok(p) => this.say(&fmt(tr("Backed up to %@"), &[&p])),
                Err(e) => this.fail(&e),
            });
        });
        let this = self.clone();
        restore.connect_clicked(move |_| this.restore_from_backup());

        let sc = vbox(4);
        sc.append(&heading(tr("Shortcuts"), "heading"));
        sc.append(&label(tr("Ctrl+Alt+V   paste the newest clip from another device\nCtrl+Alt+Shift+V   clips picker\nCtrl+Alt+P   passwords picker")));
        sc.append(&dim(tr("On Wayland your desktop asks you to confirm these the first time; you can change them in its keyboard settings. Without shortcuts, bind `hush-gtk --cmd clips` and `--cmd passwords`.")));
        b.append(&framed("", &sc));

        let about = vbox(4);
        about.append(&heading(tr("About"), "heading"));
        about.append(&label(tr("Hush for Linux. Nothing leaves your devices. No telemetry.")));
        b.append(&framed("", &about));
        scrolled(&b).upcast()
    }
}

fn mime_for(p: &std::path::Path) -> String {
    match p.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("txt") | Some("md") => "text/plain",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// The Hush mark (geometry from scripts/icon.py), faint, oversized and bleeding off the bottom-right corner.
fn draw_watermark(area: &gtk::DrawingArea, cr: &gtk::cairo::Context, w: f64, h: f64) {
    const NODES: [(f64, f64, f64); 4] = [(344.0, 278.0, 66.0), (748.0, 382.0, 50.0), (288.0, 668.0, 54.0), (676.0, 702.0, 86.0)];
    const EDGES: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let (bx, by, bw, bh) = (222.0, 212.0, 612.0, 576.0);
    #[allow(deprecated)]
    let c = area.style_context().lookup_color("theme_selected_bg_color").unwrap_or_else(|| area.color());
    let k = w.max(h) * 0.75 / bw;
    let (cx, cy) = (w * 0.92, h * 0.86);
    let p = |x: f64, y: f64| (cx + (x - bx - bw / 2.0) * k, cy + (y - by - bh / 2.0) * k);
    cr.set_line_cap(gtk::cairo::LineCap::Round);
    cr.set_line_width(20.0 * k);
    cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, 0.06);
    for (a, b) in EDGES {
        let (x1, y1) = p(NODES[a].0, NODES[a].1);
        let (x2, y2) = p(NODES[b].0, NODES[b].1);
        cr.move_to(x1, y1);
        cr.line_to(x2, y2);
        let _ = cr.stroke();
    }
    for (i, (x, y, r)) in NODES.iter().enumerate() {
        let (px, py) = p(*x, *y);
        cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, if i == 3 { 0.10 } else { 0.06 });
        cr.arc(px, py, r * k, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
}

/// The extra fields of the entry dialog: one row per field with its label, its value (hidden while secret, with a
/// button to show it), a lock that marks it secret, copy and remove.
#[derive(Clone)]
struct FieldRows {
    list: gtk::Box,
    rows: Rc<RefCell<Vec<(gtk::Box, gtk::Entry, gtk::Entry, gtk::ToggleButton)>>>,
    app: Rc<Manager>,
}

impl FieldRows {
    fn new(app: Rc<Manager>) -> Self {
        let list = vbox(8);
        list.set_widget_name("entry-fields");
        FieldRows { list, rows: Rc::new(RefCell::new(Vec::new())), app }
    }

    fn add(&self, f: ipc::Field) {
        let row = hbox(6);
        let label = gtk::Entry::new();
        label.set_placeholder_text(Some(tr("Label")));
        label.set_width_chars(16);
        label.set_text(&f.label);
        label.set_widget_name("entry-field-label");
        let value = gtk::Entry::new();
        value.set_hexpand(true);
        value.set_placeholder_text(Some(tr("Value")));
        value.set_text(&f.value);
        value.set_visibility(!f.secret);
        value.set_widget_name("entry-field-value");
        let show = gtk::ToggleButton::new();
        show.set_icon_name("view-reveal-symbolic");
        show.set_tooltip_text(Some(tr("Show value")));
        show.set_sensitive(f.secret);
        let secret = gtk::ToggleButton::new();
        secret.set_icon_name(if f.secret { "changes-prevent-symbolic" } else { "changes-allow-symbolic" });
        secret.set_tooltip_text(Some(tr("Secret")));
        secret.set_active(f.secret);
        secret.set_widget_name("entry-field-secret");
        let copy = gtk::Button::from_icon_name("edit-copy-symbolic");
        copy.set_tooltip_text(Some(tr("Copy")));
        let remove = gtk::Button::from_icon_name("list-remove-symbolic");
        remove.set_tooltip_text(Some(tr("Remove field")));
        for w in [label.clone().upcast::<gtk::Widget>(), value.clone().upcast(), show.clone().upcast(), secret.clone().upcast(), copy.clone().upcast(), remove.clone().upcast()] {
            row.append(&w);
        }
        {
            let (v, sh) = (value.clone(), show.clone());
            secret.connect_toggled(move |b| {
                b.set_icon_name(if b.is_active() { "changes-prevent-symbolic" } else { "changes-allow-symbolic" });
                sh.set_active(false);
                sh.set_sensitive(b.is_active());
                v.set_visibility(!b.is_active());
            });
        }
        {
            let (v, sec) = (value.clone(), secret.clone());
            show.connect_toggled(move |b| v.set_visibility(b.is_active() || !sec.is_active()));
        }
        {
            let (v, sec, app) = (value.clone(), secret.clone(), self.app.clone());
            copy.connect_clicked(move |_| {
                if sec.is_active() {
                    crate::App::copy_secret(&app.client, v.text().to_string());
                    app.say(tr("Copied. Clears in 30 seconds."));
                } else {
                    crate::App::set_clipboard(&ipc::Content { mime: "text/plain".into(), name: None, data: v.text().to_string().into_bytes() }, false);
                    app.say(tr("Copied"));
                }
            });
        }
        {
            let (this, r) = (self.clone(), row.clone());
            remove.connect_clicked(move |_| {
                this.list.remove(&r);
                this.rows.borrow_mut().retain(|(b, ..)| b != &r);
            });
        }
        self.list.append(&row);
        self.rows.borrow_mut().push((row, label, value, secret));
    }

    fn collect(&self) -> Vec<ipc::Field> {
        self.rows
            .borrow()
            .iter()
            .map(|(_, l, v, s)| ipc::Field { label: l.text().trim().to_string(), value: v.text().to_string(), secret: s.is_active() })
            .filter(|f| !(f.label.is_empty() && f.value.is_empty()))
            .collect()
    }

    fn all_values_empty(&self) -> bool {
        self.rows.borrow().iter().all(|(_, _, v, _)| v.text().is_empty())
    }

    /// Removes every row and wipes the values from the widgets.
    fn clear(&self) {
        for (b, _, v, _) in self.rows.borrow_mut().drain(..) {
            v.set_text("");
            self.list.remove(&b);
        }
    }
}
