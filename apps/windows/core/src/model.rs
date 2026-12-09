//! The popup's state, independent of how it is drawn. Mirrors `PopupModel` in the macOS app.

use crate::display::{self, context, ClipState, Kind};
use crate::keys::{Action, Context, Key, Mods, Mode};
use hush_client::models::{ClipSummary, EntrySummary};
use std::collections::HashMap;

/// Rows the popup shows at once; the list scrolls to keep the selection visible.
pub const VISIBLE_ROWS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Text,
    Image,
    File,
    Key,
}

/// One row, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    pub subtitle: String,
    pub icon: Icon,
    /// Dimmed: the clip cannot be fetched because its device is offline.
    pub dim: bool,
    /// Right-hand text: masked or revealed password for logins, empty for clips.
    pub trailing: String,
    /// The content is fetched when chosen.
    pub on_demand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Clip(ClipSummary),
    Entry(EntrySummary),
    /// One row of a login's field list.
    Field(EntrySummary, Pick),
}

/// One row of a login's field list: its username, its password, or its n-th extra field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Username,
    Password,
    Field(usize),
}

/// What a login's field list offers, by label: the username and password when it has them, then its fields.
pub fn field_choices(e: &EntrySummary) -> Vec<(Pick, String)> {
    let mut out = Vec::new();
    if !e.username.is_empty() {
        out.push((Pick::Username, crate::i18n::tr("Username").to_string()));
    }
    if e.has_password {
        out.push((Pick::Password, crate::i18n::tr("Password").to_string()));
    }
    out.extend(e.fields.iter().enumerate().map(|(i, l)| (Pick::Field(i), l.clone())));
    out
}

pub struct PopupModel {
    pub mode: Mode,
    pub query: String,
    pub selected: usize,
    /// Index of the first visible row.
    pub first: usize,
    pub clips: Vec<ClipSummary>,
    /// All logins; `entries` is these narrowed by `chip` when one is active.
    all_entries: Vec<EntrySummary>,
    pub entries: Vec<EntrySummary>,
    pub chip: Option<String>,
    /// Set by the first Enter on a list narrowed by the window title: the title is the page's word, not a verified
    /// site, so a login it picked is typed only on a second press (M25).
    chip_confirmed: bool,
    /// Passwords revealed with Ctrl+R, by entry id.
    pub revealed: HashMap<String, String>,
    pub message: Option<String>,
    pub loading: bool,
    pub now_ms: u64,
    /// Set while the rows are one login's fields, with the selection to return to.
    pub fields_of: Option<(EntrySummary, usize, usize)>,
}

/// Revealed passwords are counted, never printed.
impl std::fmt::Debug for PopupModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PopupModel")
            .field("mode", &self.mode)
            .field("query", &self.query)
            .field("selected", &self.selected)
            .field("entries", &self.entries.len())
            .field("clips", &self.clips.len())
            .field("revealed", &self.revealed.len())
            .finish_non_exhaustive()
    }
}

impl Default for PopupModel {
    fn default() -> Self {
        Self::new()
    }
}

impl PopupModel {
    pub fn new() -> Self {
        Self {
            mode: Mode::Clips,
            query: String::new(),
            selected: 0,
            first: 0,
            clips: vec![],
            all_entries: vec![],
            entries: vec![],
            chip: None,
            chip_confirmed: false,
            revealed: HashMap::new(),
            message: None,
            loading: false,
            now_ms: 0,
            fields_of: None,
        }
    }

    pub fn reset(&mut self, mode: Mode, now_ms: u64) {
        *self = Self::new();
        self.mode = mode;
        self.now_ms = now_ms;
        self.loading = true;
    }

    pub fn visible_clips(&self) -> Vec<ClipSummary> {
        display::filter_clips(&self.clips, &self.query)
    }

    pub fn visible_entries(&self) -> Vec<EntrySummary> {
        display::filter_entries(&self.entries, &self.query)
    }

    pub fn count(&self) -> usize {
        if let Some((e, ..)) = &self.fields_of {
            return field_choices(e).len();
        }
        match self.mode {
            Mode::Clips => self.visible_clips().len(),
            Mode::Passwords => self.visible_entries().len(),
        }
    }

    pub fn set_clips(&mut self, clips: Vec<ClipSummary>) {
        self.clips = clips;
        self.loading = false;
        self.clamp();
    }

    pub fn set_entries(&mut self, all: Vec<EntrySummary>, terms: &[String]) {
        match context::narrow(&all, terms) {
            Some((narrowed, chip)) => {
                self.entries = narrowed;
                self.chip = Some(chip);
            }
            None => {
                self.entries = all.clone();
                self.chip = None;
            }
        }
        self.chip_confirmed = false;
        self.all_entries = all;
        self.loading = false;
        self.clamp();
    }

    pub fn drop_chip(&mut self) {
        self.chip = None;
        self.entries = self.all_entries.clone();
        self.selected = 0;
        self.first = 0;
    }

    pub fn move_by(&mut self, delta: i32) {
        let n = self.count();
        if n == 0 {
            return;
        }
        self.selected = (self.selected as i64 + delta as i64).clamp(0, n as i64 - 1) as usize;
        self.scroll_to_selection();
    }

    fn clamp(&mut self) {
        let n = self.count();
        self.selected = if n == 0 { 0 } else { self.selected.min(n - 1) };
        self.scroll_to_selection();
    }

    fn scroll_to_selection(&mut self) {
        if self.selected < self.first {
            self.first = self.selected;
        } else if self.selected >= self.first + VISIBLE_ROWS {
            self.first = self.selected + 1 - VISIBLE_ROWS;
        }
        let n = self.count();
        self.first = self.first.min(n.saturating_sub(VISIBLE_ROWS));
    }

    pub fn type_char(&mut self, c: char) {
        self.query.push(c);
        self.selected = 0;
        self.first = 0;
        self.clamp();
    }

    pub fn backspace(&mut self) {
        self.query.pop();
        self.selected = 0;
        self.first = 0;
        self.clamp();
    }

    pub fn key_context(&self) -> Context {
        let sel = if self.mode == Mode::Passwords && self.fields_of.is_none() { self.visible_entries().get(self.selected).cloned() } else { None };
        Context {
            mode: self.mode,
            query_empty: self.query.is_empty(),
            has_chip: self.chip.is_some(),
            in_fields: self.fields_of.is_some(),
            has_fields: sel.as_ref().is_some_and(|e| !e.fields.is_empty()),
            has_password: sel.as_ref().is_none_or(|e| e.has_password),
        }
    }

    pub fn open_fields(&mut self) {
        if let Some(e) = self.visible_entries().get(self.selected).cloned() {
            if !e.fields.is_empty() {
                self.fields_of = Some((e, self.selected, self.first));
                self.selected = 0;
                self.first = 0;
                self.message = None;
            }
        }
    }

    pub fn close_fields(&mut self) {
        if let Some((_, sel, first)) = self.fields_of.take() {
            self.selected = sel;
            self.first = first;
            self.message = None;
        }
    }

    pub fn decide(&self, key: Key, mods: Mods) -> Action {
        crate::keys::decide(key, mods, &self.key_context())
    }

    /// Apply the model-only part of an action. Actions that do something in the world (choose, close, pin,
    /// reveal) are returned for the caller to carry out.
    pub fn apply(&mut self, a: Action) -> Option<Action> {
        match a {
            Action::Move(d) => self.move_by(d),
            Action::Type(c) => self.type_char(c),
            Action::Backspace => self.backspace(),
            Action::DropChip => self.drop_chip(),
            Action::OpenFields => self.open_fields(),
            Action::CloseFields => self.close_fields(),
            Action::Quick(i) => {
                if i < self.count() {
                    self.selected = i;
                    self.scroll_to_selection();
                    return self.gate(crate::keys::Choose::Primary);
                }
            }
            Action::Choose(k) => return self.gate(k),
            Action::Ignore => {}
            other => return Some(other),
        }
        None
    }

    /// Typing a login the window title picked takes a second press, after a note saying where the match came from.
    fn gate(&mut self, k: crate::keys::Choose) -> Option<Action> {
        let typed = !matches!(k, crate::keys::Choose::Copy);
        if self.mode == Mode::Passwords && typed && self.chip.is_some() && !self.chip_confirmed {
            self.chip_confirmed = true;
            self.message = Some(crate::i18n::tr("Matched by the window title, which a web page can choose. Check the site, then press again to type.").into());
            return None;
        }
        Some(Action::Choose(k))
    }

    pub fn selected_target(&self) -> Option<Target> {
        if let Some((e, ..)) = &self.fields_of {
            return field_choices(e).get(self.selected).map(|(p, _)| Target::Field(e.clone(), p.clone()));
        }
        match self.mode {
            Mode::Clips => self.visible_clips().get(self.selected).cloned().map(Target::Clip),
            Mode::Passwords => self.visible_entries().get(self.selected).cloned().map(Target::Entry),
        }
    }

    /// The rows to draw: the window of `VISIBLE_ROWS` starting at `first`.
    pub fn rows(&self) -> Vec<Row> {
        if let Some((e, ..)) = &self.fields_of {
            // Labels only: a value is fetched when it is chosen, never shown here.
            return field_choices(e)
                .into_iter()
                .map(|(_, label)| Row { title: label, subtitle: e.title.clone(), icon: Icon::Key, dim: false, trailing: String::new(), on_demand: false })
                .skip(self.first)
                .take(VISIBLE_ROWS)
                .collect();
        }
        let all: Vec<Row> = match self.mode {
            Mode::Clips => self
                .visible_clips()
                .iter()
                .map(|c| {
                    let st = display::state(c);
                    Row {
                        title: display::title(c),
                        subtitle: display::subtitle(c, self.now_ms),
                        icon: match display::kind(&c.mime) {
                            Kind::Text => Icon::Text,
                            Kind::Image => Icon::Image,
                            Kind::File => Icon::File,
                        },
                        dim: st == ClipState::DeviceOffline,
                        trailing: String::new(),
                        on_demand: st == ClipState::OnDemand,
                    }
                })
                .collect(),
            Mode::Passwords => self
                .visible_entries()
                .iter()
                .map(|e| Row {
                    title: e.title.clone(),
                    subtitle: if e.username.is_empty() { e.fields.first().cloned().unwrap_or_default() } else { e.username.clone() },
                    icon: Icon::Key,
                    dim: false,
                    trailing: if !e.has_password {
                        String::new()
                    } else {
                        self.revealed.get(&e.id).cloned().unwrap_or_else(|| display::mask(10))
                    } + if e.fields.is_empty() { "" } else { "  ☰" },
                    on_demand: false,
                })
                .collect(),
        };
        all.into_iter().skip(self.first).take(VISIBLE_ROWS).collect()
    }

    /// Index of the selection inside `rows()`.
    pub fn selected_in_window(&self) -> usize {
        self.selected.saturating_sub(self.first)
    }

    pub fn placeholder(&self) -> &'static str {
        match self.mode {
            Mode::Clips => crate::i18n::tr("Search clips"),
            Mode::Passwords => crate::i18n::tr("Search logins"),
        }
    }

    pub fn hints(&self) -> &'static str {
        if self.fields_of.is_some() {
            return crate::i18n::tr("Enter type    Ctrl+C copy    Left back");
        }
        match self.mode {
            Mode::Clips => crate::i18n::tr("Enter paste    Ctrl+P pin    1-9 quick pick    Esc close"),
            Mode::Passwords if self.key_context().has_fields => {
                if self.key_context().has_password {
                    crate::i18n::tr("Enter password    Tab user, then pass    Right fields    Ctrl+O code    Ctrl+R reveal    Ctrl+C copy")
                } else {
                    crate::i18n::tr("Enter fields    Esc close")
                }
            }
            Mode::Passwords => crate::i18n::tr("Enter password    Tab user, then pass    Ctrl+U user    Ctrl+O code    Ctrl+R reveal    Ctrl+C copy"),
        }
    }

    pub fn empty_text(&self) -> Option<String> {
        if self.loading {
            return Some(crate::i18n::tr("Loading…").into());
        }
        if self.count() > 0 {
            return None;
        }
        Some(match (self.mode, self.query.is_empty()) {
            (Mode::Clips, true) => crate::i18n::tr("No clips in the last 24 hours").into(),
            (Mode::Passwords, true) => crate::i18n::tr("The vault is empty").into(),
            (_, false) => crate::trf!("Nothing matches “{query}”", query = self.query),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Choose;

    const NONE: Mods = Mods { ctrl: false, alt: false, shift: false, win: false };

    fn clip(i: usize, cached: bool, online: bool) -> ClipSummary {
        ClipSummary {
            id: format!("c{i}"),
            origin: "o".into(),
            origin_name: "iPad".into(),
            created_ms: 0,
            mime: "text/plain".into(),
            size: 10,
            name: None,
            secret: false,
            snippet: Some(format!("clip number {i}")),
            cached,
            pinned: false,
            online,
        }
    }

    fn entry(t: &str, url: &str) -> EntrySummary {
        EntrySummary { id: format!("id-{t}"), title: t.into(), url: url.into(), username: "alex".into(), has_otp: false, wifi: false, fields: vec![], has_password: true }
    }

    fn model_with(n: usize) -> PopupModel {
        let mut m = PopupModel::new();
        m.reset(Mode::Clips, 60_000);
        m.set_clips((0..n).map(|i| clip(i, true, true)).collect());
        m
    }

    #[test]
    fn selection_is_clamped_and_the_window_follows_it() {
        let mut m = model_with(20);
        assert_eq!((m.selected, m.first), (0, 0));
        m.move_by(-1);
        assert_eq!(m.selected, 0, "cannot move above the first row");
        for _ in 0..VISIBLE_ROWS {
            m.move_by(1);
        }
        assert_eq!(m.selected, VISIBLE_ROWS);
        assert_eq!(m.first, 1, "scrolled by one to keep the selection visible");
        assert_eq!(m.rows().len(), VISIBLE_ROWS);
        assert_eq!(m.selected_in_window(), VISIBLE_ROWS - 1);
        m.move_by(100);
        assert_eq!(m.selected, 19);
        assert_eq!(m.first, 20 - VISIBLE_ROWS);
        m.move_by(-100);
        assert_eq!((m.selected, m.first), (0, 0));
    }

    #[test]
    fn typing_filters_and_resets_the_selection() {
        let mut m = model_with(12);
        m.move_by(8);
        for c in "number 7".chars() {
            m.apply(Action::Type(c));
        }
        assert_eq!(m.count(), 1);
        assert_eq!((m.selected, m.first), (0, 0));
        assert_eq!(m.selected_target(), Some(Target::Clip(clip(7, true, true))));
        for _ in 0..8 {
            m.apply(Action::Backspace);
        }
        assert_eq!(m.count(), 12);
        assert!(m.empty_text().is_none());
        m.apply(Action::Type('z'));
        assert_eq!(m.empty_text().as_deref(), Some("Nothing matches “z”"));
    }

    #[test]
    fn quick_pick_chooses_that_row_or_nothing() {
        let mut m = model_with(3);
        assert_eq!(m.apply(Action::Quick(1)), Some(Action::Choose(Choose::Primary)));
        assert_eq!(m.selected, 1);
        assert_eq!(m.apply(Action::Quick(5)), None, "no such row");
        assert_eq!(m.selected, 1);
    }

    #[test]
    fn world_actions_are_handed_back() {
        let mut m = model_with(2);
        assert_eq!(m.apply(Action::Close), Some(Action::Close));
        assert_eq!(m.apply(Action::Pin), Some(Action::Pin));
        assert_eq!(m.apply(Action::Ignore), None);
    }

    #[test]
    fn offline_and_on_demand_clips_are_marked() {
        let mut m = PopupModel::new();
        m.reset(Mode::Clips, 60_000);
        m.set_clips(vec![clip(1, true, true), clip(2, false, true), clip(3, false, false)]);
        let rows = m.rows();
        assert!(!rows[0].dim && !rows[0].on_demand);
        assert!(rows[1].on_demand && !rows[1].dim);
        assert!(rows[2].dim && rows[2].subtitle.contains("device offline"));
    }

    #[test]
    fn logins_are_narrowed_by_context_and_the_chip_can_be_dropped() {
        let mut m = PopupModel::new();
        m.reset(Mode::Passwords, 0);
        let all = vec![entry("Bank", "https://bank.example.com"), entry("GitHub", "https://github.com"), entry("GitHub (work)", "https://github.com")];
        m.set_entries(all.clone(), &["github".into()]);
        assert_eq!(m.chip.as_deref(), Some("github"));
        assert_eq!(m.count(), 2);
        assert_eq!(m.decide(Key::Backspace, NONE), Action::DropChip);
        m.apply(Action::DropChip);
        assert_eq!((m.chip.clone(), m.count()), (None, 3));
        m.set_entries(all, &["notepad".into()]);
        assert_eq!((m.chip.clone(), m.count()), (None, 3), "no match shows everything");
    }

    #[test]
    fn a_login_the_window_title_picked_takes_a_second_press() {
        let mut m = PopupModel::new();
        m.reset(Mode::Passwords, 0);
        let all = vec![entry("Bank", "https://bank.example.com"), entry("GitHub", "https://github.com")];
        m.set_entries(all.clone(), &["github".into()]);
        assert_eq!(m.apply(Action::Choose(Choose::Primary)), None, "the first Enter only explains");
        assert!(m.message.as_deref().unwrap_or("").contains("window title"));
        assert_eq!(m.apply(Action::Choose(Choose::Primary)), Some(Action::Choose(Choose::Primary)));
        // Copying is not typing: it goes through at once. Without a chip, Enter types at once.
        m.set_entries(all.clone(), &["github".into()]);
        assert_eq!(m.apply(Action::Choose(Choose::Copy)), Some(Action::Choose(Choose::Copy)));
        m.set_entries(all, &[]);
        assert_eq!(m.apply(Action::Choose(Choose::Primary)), Some(Action::Choose(Choose::Primary)));
    }

    #[test]
    fn passwords_are_masked_until_revealed_and_never_in_debug() {
        let mut m = PopupModel::new();
        m.reset(Mode::Passwords, 0);
        m.set_entries(vec![entry("Bank", "https://bank.example.com")], &[]);
        assert_eq!(m.rows()[0].trailing, "••••••••••");
        m.revealed.insert("id-Bank".into(), "Bk-demo-5".into());
        assert_eq!(m.rows()[0].trailing, "Bk-demo-5");
        m.reset(Mode::Passwords, 0);
        assert!(m.revealed.is_empty(), "reopening forgets revealed passwords");
    }

    #[test]
    fn empty_states_read_sensibly() {
        let mut m = PopupModel::new();
        m.reset(Mode::Clips, 0);
        assert_eq!(m.empty_text().as_deref(), Some("Loading…"));
        m.set_clips(vec![]);
        assert_eq!(m.empty_text().as_deref(), Some("No clips in the last 24 hours"));
        m.reset(Mode::Passwords, 0);
        m.set_entries(vec![], &[]);
        assert_eq!(m.empty_text().as_deref(), Some("The vault is empty"));
        assert_eq!(m.hints().contains("Ctrl+R reveal"), true);
        assert_eq!(m.selected_target(), None);
    }

    #[test]
    fn a_login_s_fields_are_listed_by_label_and_chosen_one_by_one() {
        let mut m = PopupModel::new();
        m.reset(Mode::Passwords, 0);
        let mut key = entry("AWS", "aws.amazon.com");
        key.username = String::new();
        key.has_password = false;
        key.fields = vec!["Access key ID".into(), "Secret access key".into()];
        m.set_entries(vec![entry("Example", "example.com"), key.clone()], &[]);
        m.selected = 1;
        assert_eq!(m.rows()[1].subtitle, "Access key ID", "a key with no username shows its first field");
        assert_eq!(m.apply(m.decide(Key::Enter, NONE)), None, "Enter on a key without a password opens its fields");
        assert_eq!(m.rows().iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["Access key ID", "Secret access key"]);
        assert!(m.rows().iter().all(|r| r.trailing.is_empty()), "no value is shown in the list");
        m.apply(m.decide(Key::Down, NONE));
        assert_eq!(m.selected_target(), Some(Target::Field(key.clone(), Pick::Field(1))));
        assert_eq!(m.apply(m.decide(Key::Enter, NONE)), Some(Action::Choose(Choose::Primary)));
        m.apply(m.decide(Key::Left, NONE));
        assert!(m.fields_of.is_none());
        assert_eq!(m.selected, 1, "back on the login it came from");
    }

}
