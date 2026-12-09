//! The picker popup (clips and credentials), a GTK4 window.
//!
//! Placement: on Wayland with wlr-layer-shell the popup is a layer surface anchored top-left with
//! margins equal to the wanted position (the only way a Wayland client can say "put me here").
//! Without layer-shell (GNOME, or X11) it is a plain undecorated window and the compositor or
//! the X11 backend decides, see `place_x11`.

use crate::i18n::{fmt, tr};
use crate::ipc::{Clip, EntrySummary};
use crate::model;
use gtk4 as gtk;
use gtk::{gdk, glib, prelude::*};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Clips,
    Passwords,
}

/// What the user chose. The app performs it after the picker has closed.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    PasteClip(String),
    TypePassword(String),
    /// username, Tab, password
    TypeUserTabPassword(String),
    TypeUsername(String),
    CopyPassword(String),
    /// Type the current one-time code of the login.
    TypeCode(String),
    /// Type, or copy, one thing from the entry's field list.
    TypeField(String, Pick),
    CopyField(String, Pick),
}

/// One row of an entry's field list: its username, its password, or its n-th extra field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Username,
    Password,
    Field(usize),
}

/// What an entry's field list offers, by label: the username and password when it has them, then its fields.
pub fn field_choices(e: &EntrySummary) -> Vec<(Pick, String)> {
    let mut out = Vec::new();
    if !e.username.is_empty() {
        out.push((Pick::Username, tr("Username").to_string()));
    }
    if e.has_password {
        out.push((Pick::Password, tr("Password").to_string()));
    }
    out.extend(e.fields.iter().enumerate().map(|(i, l)| (Pick::Field(i), l.clone())));
    out
}

pub trait Backend: 'static {
    fn clips(&self) -> Result<Vec<Clip>, String>;
    fn entries(&self) -> Result<Vec<EntrySummary>, String>;
    fn pin(&self, id: &str, pinned: bool) -> Result<(), String>;
    fn reveal(&self, id: &str) -> Result<String, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Anchor {
    /// Top-left of the popup in monitor-local logical pixels, and the height of the caret line
    /// so the popup can flip above it near the bottom edge.
    pub x: i32,
    pub y: i32,
    pub line_h: i32,
}

const ROWS: i32 = 6;
const ROW_H: i32 = 46;
pub const WIDTH: i32 = 460;
pub const HEIGHT: i32 = ROWS * ROW_H + 96;

pub fn layer_shell_available() -> bool {
    #[cfg(feature = "layer-shell")]
    {
        // is_supported() asserts on non-Wayland displays, so check the backend first.
        let wayland = gdk::Display::default().map(|d| d.type_().name().contains("Wayland")).unwrap_or(false);
        return wayland && gtk4_layer_shell::is_supported();
    }
    #[allow(unreachable_code)]
    false
}

struct State {
    kind: Kind,
    clips: Vec<Clip>,
    entries: Vec<EntrySummary>,
    /// Context chip (app or site) narrowing the credentials list.
    context: Option<String>,
    shown_clips: Vec<usize>,
    shown_entries: Vec<usize>,
    revealed: Option<(String, glib::SourceId)>,
    /// Set while the rows are one entry's fields (→ on an entry): the entry's index in `entries`.
    fields_of: Option<usize>,
    /// Set by the first choice on a list the window title narrowed: the title is the page's word, not a verified
    /// site, so a login it picked is typed only on a second press (M25).
    context_confirmed: bool,
}

impl State {
    /// Whether the window title (context) narrowed the logins shown.
    fn narrowed(&self) -> bool {
        self.kind == Kind::Passwords && self.context.as_deref().is_some_and(|c| self.entries.iter().any(|e| model::entry_matches_context(e, c)))
    }
}

pub struct Picker {
    pub window: gtk::Window,
}

fn css() {
    let p = gtk::CssProvider::new();
    p.load_from_string(
        "window.hush { border-radius: 12px; border: 1px solid alpha(@theme_fg_color, 0.18); }
         .hush entry { margin: 10px 10px 6px 10px; }
         .hush .chip { margin: 0 10px 4px 10px; padding: 2px 8px; border-radius: 10px; background: alpha(@theme_selected_bg_color, 0.2); }
         .hush list { background: transparent; }
         .hush row { padding: 4px 10px; min-height: 38px; }
         .hush .num { opacity: .55; font-feature-settings: 'tnum'; min-width: 1.4em; }
         .hush .sub { opacity: .65; font-size: 0.85em; }
         .hush .hint { opacity: .55; font-size: 0.8em; margin: 4px 12px 8px 12px; }
         .hush .dim { opacity: .45; }",
    );
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

impl Picker {
    /// Build and present the picker. `on_action` runs after the window has closed, so focus has
    /// already returned to the application the user was typing in.
    pub fn open(
        app: &gtk::Application,
        kind: Kind,
        backend: Rc<dyn Backend>,
        anchor: Option<Anchor>,
        context: Option<String>,
        on_action: impl Fn(Action) + 'static,
    ) -> Picker {
        css();
        let window = gtk::Window::builder().application(app).decorated(false).resizable(false).default_width(WIDTH).default_height(HEIGHT).build();
        window.add_css_class("hush");
        window.set_title(Some("Hush"));
        configure_placement(&window, anchor);

        let state = Rc::new(RefCell::new(State { kind, clips: vec![], entries: vec![], context: context.clone(), shown_clips: vec![], shown_entries: vec![], revealed: None, fields_of: None, context_confirmed: false }));

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let search = gtk::Entry::builder().placeholder_text(if kind == Kind::Clips { tr("Search clips") } else { tr("Search passwords") }).build();
        root.append(&search);

        let chip_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        chip_box.add_css_class("chip");
        chip_box.set_halign(gtk::Align::Start);
        let chip_label = gtk::Label::new(None);
        chip_box.append(&chip_label);
        chip_box.set_visible(false);
        root.append(&chip_box);

        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        list.set_activate_on_single_click(true);
        let scroll = gtk::ScrolledWindow::builder().child(&list).min_content_height(ROWS * ROW_H).max_content_height(ROWS * ROW_H).hscrollbar_policy(gtk::PolicyType::Never).build();
        root.append(&scroll);

        let hint = gtk::Label::builder().xalign(0.0).wrap(true).build();
        hint.add_css_class("hint");
        let default_hint = match kind {
            Kind::Clips => tr("↵ paste   ⌃1–9 pick   ⌃P pin   esc close"),
            Kind::Passwords => tr("↵ type password   ⇥ user, tab, password   ⌃U user only   ⌃O code   ⌃R reveal   ⌃C copy   → fields   esc close"),
        };
        hint.set_label(default_hint);
        root.append(&hint);
        window.set_child(Some(&root));

        // Rebuild the visible rows from the current state and search text.
        let rebuild: Rc<dyn Fn()> = {
            let (state, list, search, chip_box, chip_label, hint_w) = (state.clone(), list.clone(), search.clone(), chip_box.clone(), chip_label.clone(), hint.clone());
            Rc::new(move || {
                while let Some(c) = list.first_child() {
                    list.remove(&c);
                }
                let q = search.text().to_string();
                let mut st = state.borrow_mut();
                let now = glib::real_time() as u64 / 1000;
                match st.kind {
                    Kind::Clips => {
                        st.shown_clips = st.clips.iter().enumerate().filter(|(_, c)| model::clip_matches(c, &q)).map(|(i, _)| i).collect();
                        for (n, &i) in st.shown_clips.iter().enumerate() {
                            let c = &st.clips[i];
                            let dim = !c.cached && !c.online;
                            let sub = format!("{} · {}{}{}", c.origin_name, model::relative_time(now, c.created_ms), if c.pinned { format!(" · {}", tr("pinned")) } else { String::new() }, if dim { format!(" · {}", tr("offline, not cached")) } else { String::new() });
                            list.append(&row(n, &model::clip_title(c), &sub, dim));
                        }
                    }
                    Kind::Passwords if st.fields_of.is_some() => {
                        let e = &st.entries[st.fields_of.unwrap()];
                        hint_w.set_label(&fmt(tr("%@:   ↵ type   ⌃C copy   ← back"), &[&e.title]));
                        for (n, (_, label)) in field_choices(e).iter().enumerate() {
                            list.append(&row(n, label, "", false));
                        }
                    }
                    Kind::Passwords => {
                        hint_w.set_label(default_hint);
                        let hits = model::filter_entries(&st.entries, &q, st.context.as_deref());
                        let ids: Vec<String> = hits.iter().map(|e| e.id.clone()).collect();
                        let rows: Vec<(String, String)> = hits
                            .iter()
                            .map(|e| {
                                let who = if e.username.is_empty() { e.fields.first().cloned().unwrap_or_default() } else { e.username.clone() };
                                (e.title.clone(), format!("{} · {}{}{}", who, model::host_of(&e.url), if e.has_otp { " · ◷" } else { "" }, if e.fields.is_empty() { "" } else { " · ☰" }))
                            })
                            .collect();
                        st.shown_entries = ids.iter().filter_map(|id| st.entries.iter().position(|e| &e.id == id)).collect();
                        for (n, (t, s)) in rows.iter().enumerate() {
                            list.append(&row(n, t, s, false));
                        }
                    }
                }
                match &st.context {
                    Some(c) if st.kind == Kind::Passwords => {
                        chip_label.set_label(&fmt(tr("%@  ⌫ to clear"), &[&c]));
                        chip_box.set_visible(true);
                    }
                    _ => chip_box.set_visible(false),
                }
                if st.fields_of.is_none() && st.shown_clips.is_empty() && st.shown_entries.is_empty() {
                    hint_w.set_label(if q.is_empty() { tr("Nothing here yet") } else { tr("No matches") });
                }
                if let Some(r) = list.row_at_index(0) {
                    list.select_row(Some(&r));
                }
            })
        };

        // Load the data off the main thread; show errors in place.
        {
            let (state, rebuild, hint) = (state.clone(), rebuild.clone(), hint.clone());
            let backend = backend.clone();
            glib::spawn_future_local(async move {
                // The backend is not Send (it may hold GTK state in tests), so load inline;
                // it is a local socket round trip.
                let r = match kind {
                    Kind::Clips => backend.clips().map(|c| state.borrow_mut().clips = c),
                    Kind::Passwords => backend.entries().map(|e| state.borrow_mut().entries = e),
                };
                match r {
                    Ok(()) => rebuild(),
                    Err(e) => hint.set_label(&fmt(tr("Hush is not available: %@"), &[&e])),
                }
            });
        }

        search.connect_changed({
            let rebuild = rebuild.clone();
            move |_| rebuild()
        });

        // Activation by click.
        let finish: Rc<dyn Fn(Action)> = {
            let (window, state, hint) = (window.clone(), state.clone(), hint.clone());
            let on_action = Rc::new(on_action);
            Rc::new(move |a: Action| {
                let types = !matches!(a, Action::PasteClip(_) | Action::CopyPassword(_) | Action::CopyField(..));
                {
                    let mut st = state.borrow_mut();
                    if types && st.narrowed() && !st.context_confirmed {
                        st.context_confirmed = true;
                        hint.set_label(tr("Matched by the window title, which a web page can choose. Check the site, then press again to type."));
                        return;
                    }
                }
                window.close();
                let on_action = on_action.clone();
                // Let the compositor hand focus back to the previous window first.
                glib::timeout_add_local_once(std::time::Duration::from_millis(120), move || on_action(a.clone()));
            })
        };

        let action_for = {
            let state = state.clone();
            move |row_idx: usize, how: &'static str| -> Option<Action> {
                let st = state.borrow();
                if let (Kind::Passwords, Some(i)) = (st.kind, st.fields_of) {
                    let e = &st.entries[i];
                    return field_choices(e).get(row_idx).map(|(p, _)| if how == "copy" { Action::CopyField(e.id.clone(), p.clone()) } else { Action::TypeField(e.id.clone(), p.clone()) });
                }
                match st.kind {
                    Kind::Clips => st.shown_clips.get(row_idx).map(|&i| Action::PasteClip(st.clips[i].id.clone())),
                    Kind::Passwords => st.shown_entries.get(row_idx).map(|&i| {
                        let id = st.entries[i].id.clone();
                        match how {
                            "tab" => Action::TypeUserTabPassword(id),
                            "user" => Action::TypeUsername(id),
                            "copy" => Action::CopyPassword(id),
                            "code" => Action::TypeCode(id),
                            _ => Action::TypePassword(id),
                        }
                    }),
                }
            }
        };

        list.connect_row_activated({
            let (finish, action_for) = (finish.clone(), action_for.clone());
            move |_, r| {
                if let Some(a) = action_for(r.index() as usize, "enter") {
                    finish(a)
                }
            }
        });

        // Keyboard.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed({
            let (window, list, search, state, rebuild, finish, action_for, backend, hint) =
                (window.clone(), list.clone(), search.clone(), state.clone(), rebuild.clone(), finish.clone(), action_for.clone(), backend.clone(), hint.clone());
            move |_, key, _, mods| {
                let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
                let sel = list.selected_row().map(|r| r.index() as usize).unwrap_or(0);
                let n_rows = {
                    let st = state.borrow();
                    match st.fields_of { Some(i) => field_choices(&st.entries[i]).len(), None => st.shown_clips.len().max(st.shown_entries.len()) }
                };
                let in_fields = state.borrow().fields_of.is_some();
                // The selected entry, when it has fields to list.
                let with_fields = {
                    let st = state.borrow();
                    if st.kind == Kind::Passwords && st.fields_of.is_none() { st.shown_entries.get(sel).copied().filter(|&i| !st.entries[i].fields.is_empty()) } else { None }
                };
                let open_fields = |i: usize| {
                    state.borrow_mut().fields_of = Some(i);
                    rebuild();
                };
                let mv = |to: usize| {
                    if let Some(r) = list.row_at_index(to as i32) {
                        list.select_row(Some(&r));
                        r.grab_focus();
                        search.grab_focus_without_selecting();
                    }
                };
                if in_fields {
                    // The field list: everything is ours, so typing cannot edit the search behind it.
                    match key {
                        gdk::Key::Escape | gdk::Key::Left => { state.borrow_mut().fields_of = None; rebuild(); }
                        gdk::Key::Down => if sel + 1 < n_rows { mv(sel + 1) },
                        gdk::Key::Up => if sel > 0 { mv(sel - 1) },
                        gdk::Key::Return | gdk::Key::KP_Enter => if let Some(a) = action_for(sel, "enter") { finish(a) },
                        k if ctrl && (k == gdk::Key::c || k == gdk::Key::C) => if let Some(a) = action_for(sel, "copy") { finish(a) },
                        _ => {}
                    }
                    return glib::Propagation::Stop;
                }
                match key {
                    gdk::Key::Right if with_fields.is_some() => { open_fields(with_fields.unwrap()); glib::Propagation::Stop }
                    gdk::Key::Return | gdk::Key::KP_Enter if with_fields.is_some_and(|i| !state.borrow().entries[i].has_password) => {
                        // A key or other credential without a password: Enter lists what it has.
                        open_fields(with_fields.unwrap());
                        glib::Propagation::Stop
                    }
                    gdk::Key::Escape => { window.close(); glib::Propagation::Stop }
                    gdk::Key::Down => { if sel + 1 < n_rows { mv(sel + 1) } glib::Propagation::Stop }
                    gdk::Key::Up => { if sel > 0 { mv(sel - 1) } glib::Propagation::Stop }
                    gdk::Key::Return | gdk::Key::KP_Enter => { if let Some(a) = action_for(sel, "enter") { finish(a) } glib::Propagation::Stop }
                    gdk::Key::Tab | gdk::Key::ISO_Left_Tab if state.borrow().kind == Kind::Passwords => {
                        if let Some(a) = action_for(sel, "tab") { finish(a) }
                        glib::Propagation::Stop
                    }
                    gdk::Key::BackSpace if search.text().is_empty() && state.borrow().context.is_some() => {
                        state.borrow_mut().context = None;
                        rebuild();
                        glib::Propagation::Stop
                    }
                    k if ctrl && (k == gdk::Key::u || k == gdk::Key::U) && state.borrow().kind == Kind::Passwords => {
                        if let Some(a) = action_for(sel, "user") { finish(a) }
                        glib::Propagation::Stop
                    }
                    k if ctrl && (k == gdk::Key::c || k == gdk::Key::C) && state.borrow().kind == Kind::Passwords => {
                        if let Some(a) = action_for(sel, "copy") { finish(a) }
                        glib::Propagation::Stop
                    }
                    k if ctrl && (k == gdk::Key::o || k == gdk::Key::O) && state.borrow().kind == Kind::Passwords => {
                        let has = { let st = state.borrow(); st.shown_entries.get(sel).map(|&i| st.entries[i].has_otp).unwrap_or(false) };
                        if has { if let Some(a) = action_for(sel, "code") { finish(a) } } else { hint.set_label(tr("This login has no one-time code")); }
                        glib::Propagation::Stop
                    }
                    k if ctrl && (k == gdk::Key::r || k == gdk::Key::R) && state.borrow().kind == Kind::Passwords => {
                        reveal(&state, &list, sel, &*backend, &hint);
                        glib::Propagation::Stop
                    }
                    k if ctrl && (k == gdk::Key::p || k == gdk::Key::P) && state.borrow().kind == Kind::Clips => {
                        let target = { let st = state.borrow(); st.shown_clips.get(sel).map(|&i| (st.clips[i].id.clone(), !st.clips[i].pinned, i)) };
                        if let Some((id, pin, i)) = target {
                            if backend.pin(&id, pin).is_ok() {
                                state.borrow_mut().clips[i].pinned = pin;
                                rebuild();
                            }
                        }
                        glib::Propagation::Stop
                    }
                    k => {
                        // Digits pick a row: Ctrl+1..9 always, bare 1..9 while the search is empty, and for clips only: one
                        // stray key never types a password (M25).
                        let digit = (k.to_unicode().and_then(|c| c.to_digit(10))).filter(|d| (1..=9).contains(d));
                        if let Some(d) = digit {
                            if ctrl || (search.text().is_empty() && state.borrow().kind == Kind::Clips) {
                                if let Some(a) = action_for(d as usize - 1, "enter") { finish(a) }
                                return glib::Propagation::Stop;
                            }
                        }
                        glib::Propagation::Proceed
                    }
                }
            }
        });
        window.add_controller(keys);

        // Closing when focus is lost keeps the popup from lingering behind other windows.
        window.connect_is_active_notify({
            let seen_active = Rc::new(std::cell::Cell::new(false));
            move |w| {
                if w.is_active() {
                    seen_active.set(true);
                } else if seen_active.get() {
                    w.close();
                }
            }
        });

        window.present();
        search.grab_focus();
        Picker { window }
    }
}

fn row(n: usize, title: &str, sub: &str, dim: bool) -> gtk::ListBoxRow {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let num = gtk::Label::new(Some(&if n < 9 { (n + 1).to_string() } else { String::new() }));
    num.add_css_class("num");
    b.append(&num);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 0);
    col.set_hexpand(true);
    let t = gtk::Label::builder().label(title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).single_line_mode(true).build();
    let s = gtk::Label::builder().label(sub).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    s.add_css_class("sub");
    col.append(&t);
    col.append(&s);
    b.append(&col);
    let r = gtk::ListBoxRow::new();
    r.set_child(Some(&b));
    if dim {
        r.add_css_class("dim");
    }
    r
}

/// Show the highlighted password in its row for ten seconds. It is fetched now, not when listing.
fn reveal(state: &Rc<RefCell<State>>, list: &gtk::ListBox, sel: usize, backend: &dyn Backend, hint: &gtk::Label) {
    let id = { let st = state.borrow(); st.shown_entries.get(sel).map(|&i| st.entries[i].id.clone()) };
    let Some(id) = id else { return };
    match backend.reveal(&id) {
        Ok(pw) => {
            hint.set_label(&fmt(tr("Password: %@   (hides in 10 s)"), &[&pw]));
            if let Some((_, old)) = state.borrow_mut().revealed.take() {
                old.remove();
            }
            let hint2 = hint.clone();
            let src = glib::timeout_add_local_once(std::time::Duration::from_secs(10), move || hint2.set_label(tr("Password hidden")));
            state.borrow_mut().revealed = Some((id, src));
            let _ = list;
        }
        Err(e) => hint.set_label(&fmt(tr("Cannot reveal: %@"), &[&e])),
    }
}

#[cfg(feature = "layer-shell")]
fn configure_placement(window: &gtk::Window, anchor: Option<Anchor>) {
    use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
    if !layer_shell_available() {
        place_x11_later(window, anchor);
        return;
    }
    window.init_layer_shell();
    window.set_namespace(Some("hush-picker"));
    window.set_layer(Layer::Overlay);
    // Exclusive: the popup must get keystrokes without a click first. Focus goes back to the
    // previous window when it closes.
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    let a = anchor.unwrap_or_else(|| {
        // Centre-ish on the first monitor.
        let (w, h) = monitor_size();
        Anchor { x: (w - WIDTH) / 2, y: h / 5, line_h: 0 }
    });
    let (mw, mh) = monitor_size();
    let x = a.x.clamp(0, (mw - WIDTH).max(0));
    // Flip above the caret line when there is no room below.
    let y = if a.y + HEIGHT > mh { (a.y - a.line_h - HEIGHT).max(0) } else { a.y };
    window.set_margin(Edge::Left, x);
    window.set_margin(Edge::Top, y);
}

#[cfg(not(feature = "layer-shell"))]
fn configure_placement(window: &gtk::Window, anchor: Option<Anchor>) {
    place_x11_later(window, anchor);
}

pub fn monitor_size() -> (i32, i32) {
    gdk::Display::default()
        .and_then(|d| d.monitors().item(0))
        .and_then(|m| m.downcast::<gdk::Monitor>().ok())
        .map(|m| (m.geometry().width(), m.geometry().height()))
        .unwrap_or((1920, 1080))
}


fn is_x11_display() -> bool {
    gdk::Display::default().map(|d| d.type_().name().contains("X11")).unwrap_or(false)
}

/// Where to put a popup on X11: the anchor if given (flipped above the line near the bottom
/// edge, clamped to the screen), otherwise just below the pointer, otherwise nothing (the window
/// manager decides). Pure so it can be tested.
pub fn x11_position(anchor: Option<Anchor>, pointer: Option<(i32, i32)>, screen: (i32, i32)) -> Option<(i32, i32)> {
    let a = anchor.or_else(|| pointer.map(|(x, y)| Anchor { x, y: y + 12, line_h: 12 }))?;
    let x = a.x.clamp(0, (screen.0 - WIDTH).max(0));
    let y = if a.y + HEIGHT > screen.1 { (a.y - a.line_h - HEIGHT).max(0) } else { a.y };
    Some((x, y))
}

/// X11 gives clients control over their own position only through explicit requests, so move the
/// window once it is mapped.
fn place_x11_later(window: &gtk::Window, anchor: Option<Anchor>) {
    if !is_x11_display() {
        return;
    }
    window.connect_map(move |w| {
        // The window manager places a new window after it maps; move it after that, and once more
        // shortly after in case the first request raced with the manager.
        for delay in [60u64, 250] {
            let w = w.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || move_x11(&w, anchor));
        }
    });
}

fn move_x11(w: &gtk::Window, anchor: Option<Anchor>) {
    use gdk4_x11::X11Surface;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt};
    let Some(surface) = w.surface().and_then(|s| s.downcast::<X11Surface>().ok()) else { return };
    let Ok((conn, screen_num)) = x11rb::connect(None) else { return };
    let root = conn.setup().roots[screen_num].root;
    let size = (conn.setup().roots[screen_num].width_in_pixels as i32, conn.setup().roots[screen_num].height_in_pixels as i32);
    let pointer = conn.query_pointer(root).ok().and_then(|c| c.reply().ok()).map(|p| (p.root_x as i32, p.root_y as i32));
    if let Some((x, y)) = x11_position(anchor, pointer, size) {
        let xid = surface.xid() as u32;
        // Plain request first, then the EWMH one: window managers treat the latter as authoritative.
        let _ = conn.configure_window(xid, &ConfigureWindowAux::new().x(x).y(y));
        if let Ok(atom) = conn.intern_atom(false, b"_NET_MOVERESIZE_WINDOW").ok().and_then(|c| c.reply().ok()).map(|r| r.atom).ok_or(()) {
            use x11rb::protocol::xproto::{ClientMessageEvent, EventMask};
            // flags: gravity=NorthWest(1) | x/y valid (bits 8,9) | source indication = pager (2<<12)
            let flags: u32 = 1 | (1 << 8) | (1 << 9) | (2 << 12);
            let ev = ClientMessageEvent::new(32, xid, atom, [flags, x as u32, y as u32, 0, 0]);
            let _ = conn.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, ev);
        }
        let _ = conn.flush();
        eprintln!("hush-gtk: moved popup xid {xid:#x} to ({x}, {y})");
    } else {
        eprintln!("hush-gtk: no position known for the popup; the window manager decides");
    }
}

/// Root-window position of a mapped X11 window (for tests).
pub fn x11_root_position(window: &gtk::Window) -> Option<(i32, i32)> {
    use gdk4_x11::X11Surface;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;
    let surface = window.surface()?.downcast::<X11Surface>().ok()?;
    let (conn, n) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[n].root;
    let t = conn.translate_coordinates(surface.xid() as u32, root, 0, 0).ok()?.reply().ok()?;
    Some((t.dst_x as i32, t.dst_y as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_positions() {
        let a = Anchor { x: 300, y: 200, line_h: 18 };
        assert_eq!(x11_position(Some(a), None, (1920, 1080)), Some((300, 200)));
        // Too close to the right edge: clamp.
        assert_eq!(x11_position(Some(Anchor { x: 1900, ..a }), None, (1920, 1080)), Some((1920 - WIDTH, 200)));
        // No room below: flip above the caret line.
        assert_eq!(x11_position(Some(Anchor { y: 1000, ..a }), None, (1920, 1080)), Some((300, 1000 - 18 - HEIGHT)));
        // No anchor: just under the pointer; nothing at all if even that is unknown.
        assert_eq!(x11_position(None, Some((50, 60)), (1920, 1080)), Some((50, 72)));
        assert_eq!(x11_position(None, None, (1920, 1080)), None);
    }
}
