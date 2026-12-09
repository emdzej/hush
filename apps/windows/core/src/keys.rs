//! Keyboard handling while a popup is showing. The popup never takes focus, so a low-level keyboard hook
//! feeds it every key; this module decides what each key means. It mirrors `PopupController.handle` in
//! the macOS app, with Ctrl in place of Command.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Clips,
    Passwords,
}

/// The keys the popup cares about. Anything that produces text arrives as `Char`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Escape,
    Enter,
    Tab,
    Backspace,
    Char(char),
    /// A key that is not ours (function keys, arrows we do not use, ...).
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choose {
    /// Clip: paste it. Login: type the password.
    Primary,
    /// Login: username, Tab, password.
    UserThenPass,
    UserOnly,
    /// Login: copy the password for 30 s.
    Copy,
    /// Login: type its current one-time code.
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Move(i32),
    Close,
    Choose(Choose),
    /// Pick row `n` (0-based) directly and choose it.
    Quick(usize),
    Reveal,
    Pin,
    /// Backspace on an empty search removes the context chip.
    DropChip,
    /// List the selected login's fields (Right); go back to the logins (Left or Esc in that list).
    OpenFields,
    CloseFields,
    Type(char),
    Backspace,
    /// Handled (swallowed) but means nothing.
    Ignore,
}

/// Whether the hook should swallow the key rather than let the app behind the popup see it. Everything is
/// swallowed while the popup is up, except what must keep working: bare modifiers, and shortcuts that
/// involve Alt (Alt+Tab, Alt+F4) or the Windows key, which are the user leaving the popup.
pub fn swallow(key: Key, mods: Mods, is_modifier_key: bool) -> bool {
    if is_modifier_key {
        return false;
    }
    if mods.win || (mods.alt && !mods.ctrl) {
        return false;
    }
    let _ = key;
    true
}

pub struct Context {
    pub mode: Mode,
    pub query_empty: bool,
    pub has_chip: bool,
    /// The rows are one login's fields.
    pub in_fields: bool,
    /// The selected login has extra fields, and whether it has a password.
    pub has_fields: bool,
    pub has_password: bool,
}

pub fn decide(key: Key, mods: Mods, cx: &Context) -> Action {
    let pw = cx.mode == Mode::Passwords;
    if pw && cx.in_fields {
        // A login's field list: Enter types the chosen one, Ctrl+C copies it; nothing edits the search behind it.
        return match key {
            Key::Up => Action::Move(-1),
            Key::Down => Action::Move(1),
            Key::Escape | Key::Left => Action::CloseFields,
            Key::Enter => Action::Choose(Choose::Primary),
            Key::Char(c) if mods.ctrl && !mods.alt && c.eq_ignore_ascii_case(&'c') => Action::Choose(Choose::Copy),
            _ => Action::Ignore,
        };
    }
    match key {
        Key::Up => return Action::Move(-1),
        Key::Down => return Action::Move(1),
        Key::Right => return if pw && cx.has_fields { Action::OpenFields } else { Action::Ignore },
        Key::Left => return Action::Ignore,
        Key::Escape => return Action::Close,
        // A key or other credential without a password: Enter lists what it has.
        Key::Enter if pw && cx.has_fields && !cx.has_password => return Action::OpenFields,
        Key::Enter => return Action::Choose(Choose::Primary),
        Key::Tab => return if pw { Action::Choose(Choose::UserThenPass) } else { Action::Ignore },
        Key::Backspace => {
            return if cx.query_empty && cx.has_chip && pw {
                Action::DropChip
            } else {
                Action::Backspace
            }
        }
        Key::Other => return Action::Ignore,
        Key::Char(_) => {}
    }
    let Key::Char(ch) = key else { unreachable!() };
    let lower = ch.to_ascii_lowercase();
    // Ctrl+Alt is how AltGr reports on many layouts: that is text ('ą', '@'), not a shortcut.
    if mods.ctrl && !mods.alt {
        return match lower {
            'r' if pw => Action::Reveal,
            'c' if pw => Action::Choose(Choose::Copy),
            'u' if pw => Action::Choose(Choose::UserOnly),
            'o' if pw => Action::Choose(Choose::Code),
            'p' if !pw => Action::Pin,
            '1'..='9' => Action::Quick(lower as usize - '1' as usize),
            _ => Action::Ignore,
        };
    }
    // Plain digits pick a clip, but only while the search is empty (so "4821" can still be searched for). A password
    // is never typed on a bare digit: one stray key would type it into the window in front (M25).
    if cx.query_empty && !mods.alt && !pw {
        if let '1'..='9' = ch {
            return Action::Quick(ch as usize - '1' as usize);
        }
    }
    if ch.is_control() {
        return Action::Ignore;
    }
    Action::Type(ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { ctrl: false, alt: false, shift: false, win: false };
    const CTRL: Mods = Mods { ctrl: true, alt: false, shift: false, win: false };

    fn cx(mode: Mode, query_empty: bool, has_chip: bool) -> Context {
        Context { mode, query_empty, has_chip, in_fields: false, has_fields: false, has_password: true }
    }

    #[test]
    fn the_field_list_opens_types_copies_and_goes_back() {
        let mut c = cx(Mode::Passwords, true, false);
        assert_eq!(decide(Key::Right, NONE, &c), Action::Ignore, "nothing to list");
        c.has_fields = true;
        assert_eq!(decide(Key::Right, NONE, &c), Action::OpenFields);
        assert_eq!(decide(Key::Enter, NONE, &c), Action::Choose(Choose::Primary), "a login with a password types it");
        c.has_password = false;
        assert_eq!(decide(Key::Enter, NONE, &c), Action::OpenFields, "a key without a password lists its fields");
        c.in_fields = true;
        assert_eq!(decide(Key::Enter, NONE, &c), Action::Choose(Choose::Primary));
        assert_eq!(decide(Key::Char('c'), CTRL, &c), Action::Choose(Choose::Copy));
        assert_eq!(decide(Key::Left, NONE, &c), Action::CloseFields);
        assert_eq!(decide(Key::Escape, NONE, &c), Action::CloseFields);
        assert_eq!(decide(Key::Char('a'), NONE, &c), Action::Ignore, "typing does not edit the search behind the list");
        assert_eq!(decide(Key::Tab, NONE, &c), Action::Ignore);
    }

    #[test]
    fn navigation_keys_work_in_both_modes() {
        for mode in [Mode::Clips, Mode::Passwords] {
            let c = cx(mode, true, false);
            assert_eq!(decide(Key::Up, NONE, &c), Action::Move(-1));
            assert_eq!(decide(Key::Down, NONE, &c), Action::Move(1));
            assert_eq!(decide(Key::Escape, NONE, &c), Action::Close);
            assert_eq!(decide(Key::Enter, NONE, &c), Action::Choose(Choose::Primary));
        }
    }

    #[test]
    fn tab_means_user_then_password_only_for_logins() {
        assert_eq!(decide(Key::Tab, NONE, &cx(Mode::Passwords, true, false)), Action::Choose(Choose::UserThenPass));
        assert_eq!(decide(Key::Tab, NONE, &cx(Mode::Clips, true, false)), Action::Ignore);
    }

    #[test]
    fn ctrl_shortcuts_are_mode_specific() {
        let pw = cx(Mode::Passwords, true, false);
        let cl = cx(Mode::Clips, true, false);
        assert_eq!(decide(Key::Char('r'), CTRL, &pw), Action::Reveal);
        assert_eq!(decide(Key::Char('C'), CTRL, &pw), Action::Choose(Choose::Copy));
        assert_eq!(decide(Key::Char('u'), CTRL, &pw), Action::Choose(Choose::UserOnly));
        assert_eq!(decide(Key::Char('o'), CTRL, &pw), Action::Choose(Choose::Code));
        assert_eq!(decide(Key::Char('o'), CTRL, &cl), Action::Ignore);
        assert_eq!(decide(Key::Char('p'), CTRL, &cl), Action::Pin);
        // Not in the other mode: Ctrl+R in the clips picker does nothing, rather than typing an 'r'.
        assert_eq!(decide(Key::Char('r'), CTRL, &cl), Action::Ignore);
        assert_eq!(decide(Key::Char('p'), CTRL, &pw), Action::Ignore);
        // Ctrl+digit always picks, even with a query typed.
        let typed = cx(Mode::Clips, false, false);
        assert_eq!(decide(Key::Char('3'), CTRL, &typed), Action::Quick(2));
    }

    #[test]
    fn plain_digits_pick_a_row_only_while_the_search_is_empty() {
        assert_eq!(decide(Key::Char('1'), NONE, &cx(Mode::Clips, true, false)), Action::Quick(0));
        assert_eq!(decide(Key::Char('9'), NONE, &cx(Mode::Passwords, true, false)), Action::Type('9'), "never a bare digit for a password");
        assert_eq!(decide(Key::Char('4'), NONE, &cx(Mode::Passwords, false, false)), Action::Type('4'));
        assert_eq!(decide(Key::Char('0'), NONE, &cx(Mode::Clips, true, false)), Action::Type('0'), "0 is not a row");
    }

    #[test]
    fn backspace_drops_the_chip_only_when_it_has_nothing_else_to_delete() {
        assert_eq!(decide(Key::Backspace, NONE, &cx(Mode::Passwords, true, true)), Action::DropChip);
        assert_eq!(decide(Key::Backspace, NONE, &cx(Mode::Passwords, false, true)), Action::Backspace);
        assert_eq!(decide(Key::Backspace, NONE, &cx(Mode::Passwords, true, false)), Action::Backspace);
        assert_eq!(decide(Key::Backspace, NONE, &cx(Mode::Clips, true, true)), Action::Backspace, "chips are a logins thing");
    }

    #[test]
    fn text_is_typed_into_the_search() {
        let c = cx(Mode::Clips, false, false);
        assert_eq!(decide(Key::Char('é'), NONE, &c), Action::Type('é'));
        assert_eq!(decide(Key::Char('A'), Mods { shift: true, ..NONE }, &c), Action::Type('A'));
        assert_eq!(decide(Key::Char('\u{7}'), NONE, &c), Action::Ignore, "control characters are not text");
        let altgr = Mods { ctrl: true, alt: true, ..NONE };
        assert_eq!(decide(Key::Char('ą'), altgr, &c), Action::Type('ą'), "AltGr text is typed, not treated as Ctrl");
        assert_eq!(decide(Key::Other, NONE, &c), Action::Ignore);
    }

    #[test]
    fn leaving_shortcuts_and_bare_modifiers_are_not_swallowed() {
        let alt = Mods { alt: true, ..NONE };
        let win = Mods { win: true, ..NONE };
        assert!(!swallow(Key::Tab, alt, false), "Alt+Tab switches away");
        assert!(!swallow(Key::Other, alt, false), "Alt+F4");
        assert!(!swallow(Key::Char('d'), win, false), "Win+D");
        assert!(!swallow(Key::Other, NONE, true), "pressing Ctrl alone");
        assert!(swallow(Key::Down, NONE, false));
        assert!(swallow(Key::Char('a'), NONE, false), "typing must not leak into the app behind");
        assert!(swallow(Key::Char('v'), CTRL, false), "nor Ctrl+V");
        assert!(swallow(Key::Char('v'), Mods { ctrl: true, alt: true, ..NONE }, false), "Ctrl+Alt (AltGr) is text, not leaving");
    }
}
