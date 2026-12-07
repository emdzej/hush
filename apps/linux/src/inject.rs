//! Synthetic keyboard input: Ctrl+V to paste, and typing text (passwords) as key events so
//! they never touch the clipboard.
//!
//! * X11 (and XWayland-only sessions): the XTest extension.
//! * Wayland: the RemoteDesktop portal (libei underneath; GNOME and KDE implement it). The first
//!   use shows the compositor's "allow keyboard control" dialog; the restore token is kept so it
//!   is asked once.

use std::sync::mpsc;
use x11rb::wrapper::ConnectionExt as _;

pub const KEYSYM_RETURN: u32 = 0xff0d;
pub const KEYSYM_TAB: u32 = 0xff09;
pub const KEYSYM_CONTROL_L: u32 = 0xffe3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Press and release one keysym (Shift is added when the layout needs it).
    Tap(u32),
    /// Hold `modifier`, tap `key`, release.
    Combo(u32, u32),
    Pause(u64),
    /// Press and keep down until the matching `Release`.
    Hold(u32),
    Release(u32),
}

pub fn keysym_for_char(c: char) -> u32 {
    match c {
        '\n' | '\r' => KEYSYM_RETURN,
        '\t' => KEYSYM_TAB,
        c if (c as u32) < 0x20 => 0,
        c if (0x20..=0x7e).contains(&(c as u32)) || (0xa0..=0xff).contains(&(c as u32)) => c as u32,
        c => 0x0100_0000 | c as u32,
    }
}

pub fn steps_for_text(text: &str) -> Vec<Step> {
    text.chars().map(keysym_for_char).filter(|&k| k != 0).map(Step::Tap).collect()
}

/// Hold every modifier, tap `key`, release them (e.g. Ctrl+Alt+P).
pub fn steps_for_chord(mods: &[u32], key: u32) -> Vec<Step> {
    let mut v: Vec<Step> = mods.iter().map(|&m| Step::Hold(m)).collect();
    v.push(Step::Tap(key));
    v.extend(mods.iter().rev().map(|&m| Step::Release(m)));
    v
}

pub fn steps_for_paste() -> Vec<Step> {
    vec![Step::Combo(KEYSYM_CONTROL_L, 'v' as u32)]
}

/// username, Tab, password. (The app plays these in three parts, checking the window in between.)
#[cfg(test)]
pub fn steps_for_login(user: &str, password: &str) -> Vec<Step> {
    let mut s = steps_for_text(user);
    s.push(Step::Tap(KEYSYM_TAB));
    s.extend(steps_for_text(password));
    s
}

pub trait Injector: Send + Sync {
    fn play(&self, steps: &[Step]) -> Result<(), String>;
    fn name(&self) -> &'static str;
}

pub fn for_display(is_x11: bool, token_path: std::path::PathBuf) -> Box<dyn Injector> {
    if is_x11 {
        match X11::connect() {
            Ok(x) => return Box::new(x),
            Err(e) => eprintln!("hush: XTest unavailable ({e}); trying the portal"),
        }
    }
    Box::new(Portal::new(token_path))
}

// ---------------------------------------------------------------- X11 / XTest

pub struct X11 {
    conn: x11rb::rust_connection::RustConnection,
    root: u32,
    min: u8,
    max: u8,
    per: u8,
    map: Vec<u32>,
    lock: std::sync::Mutex<()>,
}

impl X11 {
    pub fn connect() -> Result<Self, String> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::ConnectionExt;
        use x11rb::protocol::xtest::ConnectionExt as _;
        let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
        conn.xtest_get_version(2, 2).map_err(|e| e.to_string())?.reply().map_err(|e| format!("no XTEST: {e}"))?;
        let setup = conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let root = setup.roots[screen].root;
        let m = conn.get_keyboard_mapping(min, max - min + 1).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        Ok(Self { conn, root, min, max, per: m.keysyms_per_keycode, map: m.keysyms, lock: Default::default() })
    }

    /// (keycode, needs_shift) for a keysym in the current layout (levels 0 and 1 only).
    fn lookup(&self, sym: u32) -> Option<(u8, bool)> {
        let per = self.per as usize;
        for kc in self.min..=self.max {
            let base = (kc - self.min) as usize * per;
            for level in 0..per.min(2) {
                if self.map[base + level] == sym {
                    return Some((kc, level == 1));
                }
            }
        }
        None
    }

    fn spare_keycode(&self) -> Option<u8> {
        let per = self.per as usize;
        (self.min..=self.max).rev().find(|&kc| self.map[(kc - self.min) as usize * per..][..per].iter().all(|&s| s == 0))
    }

    fn fake(&self, press: bool, kc: u8) -> Result<(), String> {
        use x11rb::protocol::xtest::ConnectionExt;
        self.conn.xtest_fake_input(if press { 2 } else { 3 }, kc, 0, self.root, 0, 0, 0).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn tap(&self, sym: u32, held: Option<u8>) -> Result<(), String> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::ConnectionExt;
        let shift_kc = self.lookup(0xffe1).map(|(k, _)| k);
        let (kc, shift, remapped) = match self.lookup(sym) {
            Some((k, s)) => (k, s, false),
            None => {
                // Not on the layout (other script, symbol): borrow an unused keycode for a moment.
                let k = self.spare_keycode().ok_or("no spare keycode to type this character")?;
                let mut syms = vec![sym; self.per as usize];
                syms.iter_mut().skip(1).for_each(|s| *s = 0);
                self.conn.change_keyboard_mapping(1, k, self.per, &syms).map_err(|e| e.to_string())?;
                self.conn.sync().map_err(|e| e.to_string())?;
                std::thread::sleep(std::time::Duration::from_millis(12));
                (k, false, true)
            }
        };
        let _ = held;
        if shift {
            if let Some(s) = shift_kc {
                self.fake(true, s)?;
            }
        }
        self.fake(true, kc)?;
        self.fake(false, kc)?;
        if shift {
            if let Some(s) = shift_kc {
                self.fake(false, s)?;
            }
        }
        self.conn.sync().map_err(|e| e.to_string())?;
        if remapped {
            std::thread::sleep(std::time::Duration::from_millis(12));
            let blank = vec![0u32; self.per as usize];
            self.conn.change_keyboard_mapping(1, kc, self.per, &blank).map_err(|e| e.to_string())?;
            self.conn.sync().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

impl Injector for X11 {
    fn name(&self) -> &'static str {
        "XTest"
    }
    fn play(&self, steps: &[Step]) -> Result<(), String> {
        let _g = self.lock.lock().unwrap();
        for s in steps {
            match s {
                Step::Tap(sym) => {
                    self.tap(*sym, None)?;
                    std::thread::sleep(std::time::Duration::from_millis(4));
                }
                Step::Combo(m, k) => {
                    let (mk, _) = self.lookup(*m).ok_or("modifier key not found")?;
                    self.fake(true, mk)?;
                    self.tap(*k, Some(mk))?;
                    self.fake(false, mk)?;
                    use x11rb::connection::Connection;
                    self.conn.sync().map_err(|e| e.to_string())?;
                }
                Step::Hold(m) => {
                    let (mk, _) = self.lookup(*m).ok_or("modifier key not found")?;
                    self.fake(true, mk)?;
                }
                Step::Release(m) => {
                    let (mk, _) = self.lookup(*m).ok_or("modifier key not found")?;
                    self.fake(false, mk)?;
                }
                Step::Pause(ms) => std::thread::sleep(std::time::Duration::from_millis(*ms)),
            }
        }
        use x11rb::connection::Connection as _;
        let _ = self.conn.flush();
        Ok(())
    }
}

// ---------------------------------------------------------------- Wayland / portal

type Job = (Vec<Step>, mpsc::Sender<Result<(), String>>);

pub struct Portal {
    tx: mpsc::Sender<Job>,
}

impl Portal {
    pub fn new(token_path: std::path::PathBuf) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("hush-portal-input".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
                rt.block_on(async move {
                    let mut session: Option<PortalSession> = None;
                    while let Ok((steps, reply)) = rx.recv() {
                        let r = async {
                            if session.is_none() {
                                session = Some(PortalSession::open(&token_path).await?);
                            }
                            session.as_ref().unwrap().play(&steps).await
                        }
                        .await;
                        if r.is_err() {
                            session = None; // reconnect next time
                        }
                        let _ = reply.send(r);
                    }
                });
            })
            .expect("spawn portal thread");
        Self { tx }
    }
}

impl Injector for Portal {
    fn name(&self) -> &'static str {
        "RemoteDesktop portal"
    }
    fn play(&self, steps: &[Step]) -> Result<(), String> {
        let (reply, rx) = mpsc::channel();
        self.tx.send((steps.to_vec(), reply)).map_err(|_| "portal thread stopped".to_string())?;
        // The first call may wait for the user to answer the permission dialog.
        rx.recv_timeout(std::time::Duration::from_secs(90)).map_err(|_| "no answer from the portal".to_string())?
    }
}

struct PortalSession {
    rd: ashpd::desktop::remote_desktop::RemoteDesktop,
    session: ashpd::desktop::Session<ashpd::desktop::remote_desktop::RemoteDesktop>,
}

impl PortalSession {
    async fn open(token_path: &std::path::Path) -> Result<Self, String> {
        use ashpd::desktop::remote_desktop::*;
        use ashpd::desktop::PersistMode;
        let e = |e: ashpd::Error| format!("portal: {e}");
        let rd = RemoteDesktop::new().await.map_err(e)?;
        let session = rd.create_session(Default::default()).await.map_err(e)?;
        let token = std::fs::read_to_string(token_path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let opts = SelectDevicesOptions::default().set_devices(DeviceType::KEYBOARD).set_persist_mode(PersistMode::ExplicitlyRevoked).set_restore_token(token.as_deref());
        rd.select_devices(&session, opts).await.map_err(e)?.response().map_err(e)?;
        let started = rd.start(&session, None, Default::default()).await.map_err(e)?.response().map_err(e)?;
        if let Some(t) = started.restore_token() {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(token_path) {
                let _ = f.write_all(t.as_bytes());
            }
        }
        if !started.devices().contains(DeviceType::KEYBOARD) {
            return Err("keyboard control was not granted".into());
        }
        Ok(Self { rd, session })
    }

    async fn key(&self, sym: u32, down: bool) -> Result<(), String> {
        use ashpd::desktop::remote_desktop::KeyState;
        self.rd
            .notify_keyboard_keysym(&self.session, sym as i32, if down { KeyState::Pressed } else { KeyState::Released }, Default::default())
            .await
            .map_err(|e| format!("portal: {e}"))
    }

    async fn play(&self, steps: &[Step]) -> Result<(), String> {
        let gap = || tokio::time::sleep(std::time::Duration::from_millis(6));
        for s in steps {
            match s {
                Step::Tap(k) => {
                    self.key(*k, true).await?;
                    self.key(*k, false).await?;
                    gap().await;
                }
                Step::Combo(m, k) => {
                    self.key(*m, true).await?;
                    self.key(*k, true).await?;
                    self.key(*k, false).await?;
                    self.key(*m, false).await?;
                    gap().await;
                }
                Step::Hold(k) => self.key(*k, true).await?,
                Step::Release(k) => self.key(*k, false).await?,
                Step::Pause(ms) => tokio::time::sleep(std::time::Duration::from_millis(*ms)).await,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysyms() {
        assert_eq!(keysym_for_char('a'), 0x61);
        assert_eq!(keysym_for_char('é'), 0xe9);
        assert_eq!(keysym_for_char('ł'), 0x0100_0000 | 'ł' as u32);
        assert_eq!(keysym_for_char('€'), 0x0100_20ac);
        assert_eq!(keysym_for_char('\t'), KEYSYM_TAB);
        assert_eq!(keysym_for_char('\u{7}'), 0);
    }

    #[test]
    fn login_is_user_tab_password() {
        let s = steps_for_login("jo", "p@");
        assert_eq!(s, vec![Step::Tap('j' as u32), Step::Tap('o' as u32), Step::Tap(KEYSYM_TAB), Step::Tap('p' as u32), Step::Tap('@' as u32)]);
    }

    #[test]
    fn paste_is_ctrl_v() {
        assert_eq!(steps_for_paste(), vec![Step::Combo(KEYSYM_CONTROL_L, 'v' as u32)]);
    }
}
