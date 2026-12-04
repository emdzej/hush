mod ipc;
mod model;
mod ui;

use gtk4 as gtk;
use gtk::{gio, glib, prelude::*};
use std::rc::Rc;

struct IpcBackend(ipc::Client);

impl ui::Backend for IpcBackend {
    fn clips(&self) -> Result<Vec<ipc::Clip>, String> {
        self.0.clips(200)
    }
    fn entries(&self) -> Result<Vec<ipc::EntrySummary>, String> {
        self.0.vault_list()
    }
    fn pin(&self, id: &str, pinned: bool) -> Result<(), String> {
        self.0.pin(id, pinned)
    }
    fn reveal(&self, id: &str) -> Result<String, String> {
        self.0.vault_get(id).map(|e| e.password)
    }
}

fn flag(args: &[String], f: &str) -> Option<String> {
    args.iter().position(|a| a == f).and_then(|i| args.get(i + 1).cloned())
}

fn snapshot(window: &gtk::Window, path: &str) {
    let (w, h) = (window.width(), window.height());
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, w as f64, h as f64);
    if let (Some(node), Some(native)) = (snap.to_node(), window.native()) {
        if let Some(r) = native.renderer() {
            let tex = r.render_texture(node, None);
            match tex.save_to_png(path) {
                Ok(()) => eprintln!("snapshot saved to {path}"),
                Err(e) => eprintln!("snapshot failed: {e}"),
            }
        }
    }
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let app = gtk::Application::builder().application_id("app.hush.linux").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    let show = flag(&args, "--show");
    app.connect_activate(move |app| {
        let client = ipc::Client::new();
        let backend: Rc<dyn ui::Backend> = Rc::new(IpcBackend(client));
        if let Some(kind) = show.as_deref() {
            let kind = if kind == "passwords" { ui::Kind::Passwords } else { ui::Kind::Clips };
            let anchor = flag(&args, "--anchor").and_then(|s| {
                let v: Vec<i32> = s.split(',').filter_map(|p| p.parse().ok()).collect();
                (v.len() == 2).then(|| ui::Anchor { x: v[0], y: v[1], line_h: 18 })
            });
            let p = ui::Picker::open(app, kind, backend, anchor, flag(&args, "--context"), |a| eprintln!("action: {a:?}"));
            if let Some(path) = flag(&args, "--snapshot") {
                let w = p.window.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || snapshot(&w, &path));
            }
            if let Some(h) = flag(&args, "--hold").and_then(|s| s.parse::<u64>().ok()) {
                let a = app.clone();
                glib::timeout_add_local_once(std::time::Duration::from_secs(h), move || a.quit());
            }
        }
    });
    app.run_with_args::<&str>(&[])
}
