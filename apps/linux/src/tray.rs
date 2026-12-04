//! StatusNotifierItem tray icon (KDE, most DE; GNOME needs the AppIndicator extension).

use crate::i18n::tr;
use crate::Cmd;
use async_channel::Sender;

pub struct HushTray {
    pub tx: Sender<Cmd>,
    pub status: String,
    pub paused: bool,
    pub warning: Option<String>,
    /// (clip id, label) of the newest few clips.
    pub recent: Vec<(String, String)>,
}

impl ksni::Tray for HushTray {
    fn id(&self) -> String {
        "app.hush.linux".into()
    }
    fn title(&self) -> String {
        "Hush".into()
    }
    fn icon_name(&self) -> String {
        if self.paused { "media-playback-pause" } else { "app.hush.linux-symbolic" }.into()
    }
    /// The mark as a neutral grey pixmap, for when the symbolic icon is not installed (the theme then
    /// falls back to this). A pixmap cannot follow light/dark, so it is a mid grey that reads on both.
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        if self.paused {
            return vec![];
        }
        vec![
            ksni::Icon { width: 22, height: 22, data: include_bytes!("../data/tray-22.argb").to_vec() },
            ksni::Icon { width: 32, height: 32, data: include_bytes!("../data/tray-32.argb").to_vec() },
        ]
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let send = |c: Cmd| -> Box<dyn Fn(&mut Self) + Send + Sync> {
            Box::new(move |t: &mut Self| {
                let _ = t.tx.try_send(c.clone());
            })
        };
        let mut m: Vec<ksni::MenuItem<Self>> = vec![StandardItem { label: self.status.clone(), enabled: false, ..Default::default() }.into()];
        if let Some(w) = &self.warning {
            m.push(StandardItem { label: format!("⚠ {w}"), enabled: false, ..Default::default() }.into());
        }
        m.push(StandardItem { label: tr("Open Hush…").into(), activate: send(Cmd::Manage), ..Default::default() }.into());
        m.push(MenuItem::Separator);
        m.push(StandardItem { label: tr("Paste newest remote clip").into(), activate: send(Cmd::PasteLatest), ..Default::default() }.into());
        m.push(StandardItem { label: tr("Clips…").into(), activate: send(Cmd::Picker(crate::ui::Kind::Clips)), ..Default::default() }.into());
        m.push(StandardItem { label: tr("Passwords…").into(), activate: send(Cmd::Picker(crate::ui::Kind::Passwords)), ..Default::default() }.into());
        if !self.recent.is_empty() {
            m.push(MenuItem::Separator);
            for (id, label) in &self.recent {
                let id = id.clone();
                m.push(StandardItem { label: label.clone(), activate: send(Cmd::CopyClip(id)), ..Default::default() }.into());
            }
        }
        m.push(MenuItem::Separator);
        m.push(CheckmarkItem { label: tr("Pause recording copies").into(), checked: self.paused, activate: send(Cmd::TogglePause), ..Default::default() }.into());
        m.push(StandardItem { label: tr("Quit").into(), icon_name: "application-exit".into(), activate: send(Cmd::Quit), ..Default::default() }.into());
        m
    }
}
