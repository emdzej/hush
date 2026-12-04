//! The first-run flow as a state machine: create an identity, join an existing one, or restore after losing
//! everything. All decisions live here, as plain data in and out, so the order of screens and the rules between
//! them (for instance: the recovery words cannot be dismissed until the user says they wrote them down) are unit
//! tested on any OS. The Slint window and the daemon calls are driven from these states.

use hush_client::models::Status;

/// How long a join request waits for approval before we stop watching (the daemon itself waits 10 minutes).
pub const JOIN_TIMEOUT_MS: u64 = 10 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    /// The device already belongs to an identity: no onboarding.
    Done,
    Welcome,
    /// Explains the recovery words before they are generated.
    CreateIntro,
    /// The 24 words, shown once.
    Phrase { words: Vec<String>, confirmed: bool },
    /// Pick a discovered device or type an address.
    JoinChoose,
    /// Asked to join; waiting for a person to approve on the other device.
    JoinWaiting { code: String, since_ms: u64 },
    JoinFailed { reason: String },
    Restore,
    /// Identity restored; the next step is importing a backup.
    RestoreDone,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Onboarding {
    pub screen: Screen,
}

/// What watching a pending join found out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinProgress {
    Waiting,
    Joined,
    Failed(String),
}

impl Onboarding {
    pub fn new(initialized: bool) -> Self {
        Onboarding { screen: if initialized { Screen::Done } else { Screen::Welcome } }
    }

    pub fn is_done(&self) -> bool {
        self.screen == Screen::Done
    }

    /// While this is true the window must be kept out of screen capture and recordings.
    pub fn is_secret_on_screen(&self) -> bool {
        matches!(self.screen, Screen::Phrase { .. })
    }

    /// Can the user go back from here? Never from the recovery words (the identity already exists) or while
    /// a join is in flight.
    pub fn can_go_back(&self) -> bool {
        matches!(self.screen, Screen::CreateIntro | Screen::JoinChoose | Screen::JoinFailed { .. } | Screen::Restore)
    }

    pub fn back(&mut self) {
        if self.can_go_back() {
            self.screen = Screen::Welcome;
        }
    }

    // ---- create ---------------------------------------------------------------------------------

    pub fn choose_create(&mut self) {
        if self.screen == Screen::Welcome {
            self.screen = Screen::CreateIntro;
        }
    }

    /// The daemon created the identity; these are the words to show. Only valid from the intro screen.
    pub fn phrase_ready(&mut self, words: Vec<String>) -> Result<(), &'static str> {
        if self.screen != Screen::CreateIntro {
            return Err("not creating an identity");
        }
        if words.len() != crate::phrase::WORDS {
            return Err("the daemon returned an unexpected recovery phrase");
        }
        self.screen = Screen::Phrase { words, confirmed: false };
        Ok(())
    }

    pub fn set_confirmed(&mut self, yes: bool) {
        if let Screen::Phrase { confirmed, .. } = &mut self.screen {
            *confirmed = yes;
        }
    }

    pub fn can_finish_create(&self) -> bool {
        matches!(self.screen, Screen::Phrase { confirmed: true, .. })
    }

    /// Leave the recovery words. Refused (and the words stay) until the user confirmed writing them down.
    /// The words are dropped here: nothing keeps them after this.
    pub fn finish_create(&mut self) -> Result<(), &'static str> {
        if !self.can_finish_create() {
            return Err("confirm that you wrote the words down first");
        }
        self.screen = Screen::Done;
        Ok(())
    }

    // ---- join -----------------------------------------------------------------------------------

    pub fn choose_join(&mut self) {
        if self.screen == Screen::Welcome {
            self.screen = Screen::JoinChoose;
        }
    }

    pub fn join_started(&mut self, code: String, now_ms: u64) {
        if self.screen == Screen::JoinChoose || matches!(self.screen, Screen::JoinFailed { .. }) {
            self.screen = Screen::JoinWaiting { code, since_ms: now_ms };
        }
    }

    pub fn join_request_failed(&mut self, reason: impl Into<String>) {
        if matches!(self.screen, Screen::JoinChoose | Screen::JoinWaiting { .. }) {
            self.screen = Screen::JoinFailed { reason: reason.into() };
        }
    }

    pub fn try_join_again(&mut self) {
        if matches!(self.screen, Screen::JoinFailed { .. }) {
            self.screen = Screen::JoinChoose;
        }
    }

    /// Stop watching a pending join (the request stays open on the other device until someone answers it).
    pub fn cancel_join(&mut self) {
        if matches!(self.screen, Screen::JoinWaiting { .. }) {
            self.screen = Screen::JoinChoose;
        }
    }

    /// Fold in a status poll while waiting for approval.
    ///
    /// The daemon sets `joining_code` before it answers `join`, and clears it when the request ends: by
    /// success (then `initialized` is true) or by the other side denying or the connection failing.
    pub fn join_poll(&mut self, status: &Status, now_ms: u64) -> JoinProgress {
        let since = match &self.screen {
            Screen::JoinWaiting { since_ms, .. } => *since_ms,
            _ => return JoinProgress::Waiting,
        };
        if status.initialized {
            self.screen = Screen::Done;
            return JoinProgress::Joined;
        }
        if status.joining_code.is_none() {
            let reason = crate::i18n::tr("The other device did not approve this request (it was denied, or the connection was lost).").to_owned();
            self.screen = Screen::JoinFailed { reason: reason.clone() };
            return JoinProgress::Failed(reason);
        }
        if now_ms.saturating_sub(since) > JOIN_TIMEOUT_MS {
            let reason = crate::i18n::tr("Nobody approved this request in 10 minutes.").to_owned();
            self.screen = Screen::JoinFailed { reason: reason.clone() };
            return JoinProgress::Failed(reason);
        }
        JoinProgress::Waiting
    }

    // ---- restore --------------------------------------------------------------------------------

    pub fn choose_restore(&mut self) {
        if self.screen == Screen::Welcome {
            self.screen = Screen::Restore;
        }
    }

    pub fn restore_done(&mut self) {
        if self.screen == Screen::Restore {
            self.screen = Screen::RestoreDone;
        }
    }

    pub fn finish_restore(&mut self) {
        if self.screen == Screen::RestoreDone {
            self.screen = Screen::Done;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(initialized: bool, joining: Option<&str>) -> Status {
        Status { initialized, joining_code: joining.map(str::to_owned), ..Default::default() }
    }

    fn words() -> Vec<String> {
        (1..=24).map(|i| format!("w{i}")).collect()
    }

    #[test]
    fn a_device_with_an_identity_skips_onboarding() {
        assert!(Onboarding::new(true).is_done());
        assert_eq!(Onboarding::new(false).screen, Screen::Welcome);
    }

    #[test]
    fn the_recovery_words_cannot_be_dismissed_until_confirmed() {
        let mut o = Onboarding::new(false);
        o.choose_create();
        o.phrase_ready(words()).unwrap();
        assert!(o.is_secret_on_screen(), "the window must be kept out of screen capture now");
        assert!(!o.can_finish_create());
        assert!(o.finish_create().is_err(), "continue is refused without the confirmation");
        assert!(matches!(o.screen, Screen::Phrase { .. }), "and the words stay");
        o.set_confirmed(true);
        assert!(o.can_finish_create());
        o.set_confirmed(false); // changing their mind removes the permission again
        assert!(o.finish_create().is_err());
        o.set_confirmed(true);
        assert!(o.finish_create().is_ok());
        assert!(o.is_done());
        assert!(!o.is_secret_on_screen());
    }

    #[test]
    fn there_is_no_way_back_from_the_recovery_words() {
        let mut o = Onboarding::new(false);
        o.choose_create();
        o.phrase_ready(words()).unwrap();
        assert!(!o.can_go_back());
        o.back();
        assert!(matches!(o.screen, Screen::Phrase { .. }), "going back would lose words that were never written down");
    }

    #[test]
    fn a_wrong_number_of_words_is_not_shown() {
        let mut o = Onboarding::new(false);
        o.choose_create();
        assert!(o.phrase_ready(vec!["a".into(); 12]).is_err());
        assert_eq!(o.screen, Screen::CreateIntro);
        let mut other = Onboarding::new(false);
        assert!(other.phrase_ready(words()).is_err(), "words can only appear after the intro");
    }

    #[test]
    fn joining_succeeds_when_the_daemon_becomes_a_member() {
        let mut o = Onboarding::new(false);
        o.choose_join();
        o.join_started("847 045".into(), 1_000);
        assert_eq!(o.join_poll(&status(false, Some("847 045")), 2_000), JoinProgress::Waiting);
        assert_eq!(o.join_poll(&status(true, None), 3_000), JoinProgress::Joined);
        assert!(o.is_done());
    }

    #[test]
    fn a_denied_request_is_reported_and_can_be_retried() {
        let mut o = Onboarding::new(false);
        o.choose_join();
        o.join_started("111 222".into(), 0);
        let p = o.join_poll(&status(false, None), 5_000);
        assert!(matches!(p, JoinProgress::Failed(_)));
        assert!(matches!(o.screen, Screen::JoinFailed { .. }));
        assert!(o.can_go_back());
        o.try_join_again();
        assert_eq!(o.screen, Screen::JoinChoose);
        o.join_started("333 444".into(), 6_000);
        assert!(matches!(o.screen, Screen::JoinWaiting { .. }));
    }

    #[test]
    fn a_request_nobody_answers_times_out() {
        let mut o = Onboarding::new(false);
        o.choose_join();
        o.join_started("111 222".into(), 0);
        assert_eq!(o.join_poll(&status(false, Some("111 222")), JOIN_TIMEOUT_MS - 1), JoinProgress::Waiting);
        assert!(matches!(o.join_poll(&status(false, Some("111 222")), JOIN_TIMEOUT_MS + 1), JoinProgress::Failed(_)));
    }

    #[test]
    fn cancelling_a_wait_returns_to_choosing_and_polls_are_then_ignored() {
        let mut o = Onboarding::new(false);
        o.choose_join();
        o.join_started("111 222".into(), 0);
        o.cancel_join();
        assert_eq!(o.screen, Screen::JoinChoose);
        assert_eq!(o.join_poll(&status(true, None), 1), JoinProgress::Waiting, "not watching any more");
        assert_eq!(o.screen, Screen::JoinChoose);
    }

    #[test]
    fn a_failed_request_to_start_is_reported() {
        let mut o = Onboarding::new(false);
        o.choose_join();
        o.join_request_failed("cannot connect");
        assert_eq!(o.screen, Screen::JoinFailed { reason: "cannot connect".into() });
    }

    #[test]
    fn restore_leads_to_a_backup_import_step() {
        let mut o = Onboarding::new(false);
        o.choose_restore();
        assert!(o.can_go_back());
        o.restore_done();
        assert_eq!(o.screen, Screen::RestoreDone);
        assert!(!o.can_go_back());
        o.finish_restore();
        assert!(o.is_done());
    }

    #[test]
    fn screens_only_follow_from_the_right_place() {
        let mut o = Onboarding::new(false);
        o.restore_done(); // nothing to finish yet
        o.finish_create().unwrap_err();
        o.choose_join();
        o.choose_create(); // already left the welcome screen
        assert_eq!(o.screen, Screen::JoinChoose);
    }
}
