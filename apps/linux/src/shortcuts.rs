//! Global shortcuts.
//!
//! 1. XDG GlobalShortcuts portal (Wayland and modern X11 desktops: KDE, GNOME 48+). The compositor
//!    shows its own binding UI the first time; users can rebind in system settings.
//! 2. Fallback on a real X11 session: XGrabKey on the root window.
//!
//! Defaults mirror the macOS app (⌥⌘V, ⌥⇧⌘V, ⌥⌘P) with Ctrl+Alt in place of ⌘⌥.

use crate::Cmd;
use async_channel::Sender;
use futures_lite::StreamExt;

pub const ID_PASTE: &str = "paste-latest";
pub const ID_CLIPS: &str = "clips-picker";
pub const ID_PASSWORDS: &str = "credentials-picker";

pub fn cmd_for(id: &str) -> Option<Cmd> {
    match id {
        ID_PASTE => Some(Cmd::PasteLatest),
        ID_CLIPS => Some(Cmd::Picker(crate::ui::Kind::Clips)),
        ID_PASSWORDS => Some(Cmd::Picker(crate::ui::Kind::Passwords)),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Backend {
    Portal,
    X11Grab,
    None,
}

/// Try the portal; if it is missing or refuses, try an X11 grab on an X11 session.
pub async fn start(tx: Sender<Cmd>, x11_session: bool) -> (Backend, String) {
    // HUSH_SHORTCUTS=x11grab skips the portal (used by the test bench).
    let skip_portal = std::env::var("HUSH_SHORTCUTS").map(|v| v == "x11grab").unwrap_or(false);
    let first = if skip_portal { Err("skipped by HUSH_SHORTCUTS".to_string()) } else { portal(tx.clone()).await };
    match first {
        Ok(desc) => (Backend::Portal, desc),
        Err(e) => {
            if x11_session {
                match x11_grab(tx) {
                    Ok(()) => (Backend::X11Grab, format!("portal unavailable ({e}); grabbed Ctrl+Alt+V, Ctrl+Alt+Shift+V, Ctrl+Alt+P on the X11 root window")),
                    Err(e2) => (Backend::None, format!("no global shortcuts: portal: {e}; X11: {e2}")),
                }
            } else {
                (Backend::None, format!("no global shortcuts: {e}. Bind `hush-gtk --cmd paste|clips|passwords` to keys in your desktop settings."))
            }
        }
    }
}

async fn portal(tx: Sender<Cmd>) -> Result<String, String> {
    use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
    let e = |e: ashpd::Error| e.to_string();
    let gs = GlobalShortcuts::new().await.map_err(e)?;
    let session = gs.create_session(Default::default()).await.map_err(e)?;
    let list = [
        NewShortcut::new(ID_PASTE, "Paste the newest clip from another device").preferred_trigger("CTRL+ALT+v"),
        NewShortcut::new(ID_CLIPS, "Open the clips picker").preferred_trigger("CTRL+ALT+SHIFT+v"),
        NewShortcut::new(ID_PASSWORDS, "Open the credentials picker").preferred_trigger("CTRL+ALT+p"),
    ];
    let bound = gs.bind_shortcuts(&session, &list, None, BindShortcutsOptions::default()).await.map_err(e)?.response().map_err(e)?;
    let desc = bound.shortcuts().iter().map(|s| format!("{} = {}", s.id(), s.trigger_description())).collect::<Vec<_>>().join(", ");
    let mut stream = gs.receive_activated().await.map_err(e)?;
    tokio::spawn(async move {
        // Keep the proxy and session alive for as long as we listen.
        let _keep = (&gs, &session);
        while let Some(a) = stream.next().await {
            if let Some(c) = cmd_for(a.shortcut_id()) {
                let _ = tx.send(c).await;
            }
        }
    });
    Ok(desc)
}

fn x11_grab(tx: Sender<Cmd>) -> Result<(), String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::*;
    use x11rb::protocol::Event;
    let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
    let per = map.keysyms_per_keycode as usize;
    let code_of = |sym: u32| (min..=max).find(|&k| map.keysyms[(k - min) as usize * per] == sym);
    let (kv, kp) = (code_of('v' as u32).ok_or("no key v")?, code_of('p' as u32).ok_or("no key p")?);
    let base = ModMask::CONTROL | ModMask::M1;
    // Grab with and without NumLock (M2) and CapsLock (LOCK), which otherwise defeat the grab.
    let mut table: Vec<(u8, u16, Cmd)> = vec![];
    for extra in [0u16, u16::from(ModMask::M2), u16::from(ModMask::LOCK), u16::from(ModMask::M2) | u16::from(ModMask::LOCK)] {
        for (kc, shift, cmd) in [(kv, false, Cmd::PasteLatest), (kv, true, Cmd::Picker(crate::ui::Kind::Clips)), (kp, false, Cmd::Picker(crate::ui::Kind::Passwords))] {
            let mods = u16::from(base) | extra | if shift { u16::from(ModMask::SHIFT) } else { 0 };
            conn.grab_key(true, root, ModMask::from(mods), kc, GrabMode::ASYNC, GrabMode::ASYNC).map_err(|e| e.to_string())?.check().map_err(|e| format!("another program holds the shortcut: {e}"))?;
            table.push((kc, mods, cmd));
        }
    }
    std::thread::Builder::new()
        .name("hush-x11-grab".into())
        .spawn(move || {
            while let Ok(ev) = conn.wait_for_event() {
                if let Event::KeyPress(k) = ev {
                    let state = u16::from(k.state) & !(u16::from(ModMask::from(0x80u16)));
                    if let Some((_, _, cmd)) = table.iter().find(|(kc, m, _)| *kc == k.detail && *m == state) {
                        let _ = tx.send_blocking(cmd.clone());
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}
