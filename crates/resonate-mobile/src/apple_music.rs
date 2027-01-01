use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use resonate_apple_music::{
    AppleClient, ClientConfig, Error as Refused, Outcome, PasswordSignIn, PendingTwoFactor,
    Result as AppleResult, Session, SessionStore, SignedIn, begin_password_sign_in,
    default_session_path, signed_session,
};
use resonate_library::ServiceKind;

use crate::{Error, MobilePlayer, Result, words};

const FOLDER: &str = "apple-music";

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AppleMusicRefusal {
    WrongPassword,
    WrongCode,
    Locked,
    Busy,
    Unreached,
    NotKept,
    Failed,
}

impl AppleMusicRefusal {
    fn of(error: &Refused) -> Self {
        match error {
            Refused::BadCredentials => Self::WrongPassword,
            Refused::BadTwoFactorCode => Self::WrongCode,
            Refused::AccountLocked(_) => Self::Locked,

            Refused::BusyAuth(_)
            | Refused::Unavailable(_)
            | Refused::Throttled { .. }
            | Refused::Busy { .. } => Self::Busy,

            Refused::Transport(_) => Self::Unreached,
            Refused::Io(_) => Self::NotKept,
            _ => Self::Failed,
        }
    }

    const fn leaves_the_code_standing(self) -> bool {
        matches!(self, Self::WrongCode | Self::Unreached | Self::Busy)
    }

    fn said(self) -> &'static str {
        match self {
            Self::WrongPassword => words::apple_music::wrong_password(),
            Self::WrongCode => words::apple_music::wrong_code(),
            Self::Locked => words::apple_music::locked(),
            Self::Busy => words::apple_music::busy(),
            Self::Unreached => words::apple_music::unreached(),
            Self::NotKept => words::apple_music::not_kept(),
            Self::Failed => words::apple_music::failed(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AppleMusicSignIn {
    SignedIn,
    CodeOnYourDevices,
    CodeTexted {
        number: Option<String>,
    },
    Refused {
        refusal: AppleMusicRefusal,
        sentence: String,
        code_stands: bool,
    },
    Abandoned,
}

impl AppleMusicSignIn {
    fn refused(refusal: AppleMusicRefusal, code_stands: bool) -> Self {
        Self::Refused {
            refusal,
            sentence: refusal.said().to_owned(),
            code_stands,
        }
    }
}

type Signed = Box<dyn FnOnce(&SessionStore) -> AppleResult<Session> + Send>;

enum Begun {
    Signed(Signed),
    CodeSent(Box<dyn AwaitsACode>),
    NeedsAttention,
}

trait AwaitsACode: Send {
    fn sent(&self) -> AppleMusicSignIn;

    fn texted(&mut self) -> AppleResult<()>;

    fn verified(&mut self, code: &str) -> AppleResult<Signed>;
}

trait SignsIn: Send + Sync {
    fn begun(&self, folder: &Path, apple_id: &str, password: &str) -> AppleResult<Begun>;
}

struct WithApple;

struct AwaitingApple {
    started: PasswordSignIn,
    pending: PendingTwoFactor,
}

fn signed(signed: SignedIn) -> Signed {
    Box::new(move |store| {
        let client = AppleClient::new(ClientConfig::default())?;
        Ok(signed_session(store, &client, signed))
    })
}

impl SignsIn for WithApple {
    fn begun(&self, folder: &Path, apple_id: &str, password: &str) -> AppleResult<Begun> {
        let started = begin_password_sign_in(folder, apple_id, password)?;
        Ok(match started.outcome().clone() {
            Outcome::Done(answered) => Begun::Signed(signed(answered)),

            Outcome::TwoFactor(pending) => {
                Begun::CodeSent(Box::new(AwaitingApple { started, pending }))
            }

            Outcome::NeedsSetup(_) => Begun::NeedsAttention,
        })
    }
}

impl AwaitsACode for AwaitingApple {
    fn sent(&self) -> AppleMusicSignIn {
        match &self.pending.sms {
            Some(phone) => AppleMusicSignIn::CodeTexted {
                number: Some(phone.number.trim().to_owned()).filter(|number| !number.is_empty()),
            },
            None => AppleMusicSignIn::CodeOnYourDevices,
        }
    }

    fn texted(&mut self) -> AppleResult<()> {
        self.pending = self.started.text_a_code(self.pending.clone())?;
        Ok(())
    }

    fn verified(&mut self, code: &str) -> AppleResult<Signed> {
        self.started.verify(self.pending.clone(), code).map(signed)
    }
}

#[derive(Default)]
struct Attempts {
    current: u64,
    waiting: Option<Box<dyn AwaitsACode>>,
}

pub(crate) struct AppleMusicAccount {
    folder: Option<PathBuf>,
    signs_in: Box<dyn SignsIn>,
    attempts: Mutex<Attempts>,
}

impl Default for AppleMusicAccount {
    fn default() -> Self {
        Self {
            folder: None,
            signs_in: Box::new(WithApple),
            attempts: Mutex::default(),
        }
    }
}

impl AppleMusicAccount {
    pub(crate) fn under(folder: &Path) -> Self {
        Self {
            folder: Some(folder.join(FOLDER)),
            ..Self::default()
        }
    }

    #[cfg(test)]
    fn signing_in_by(folder: &Path, signs_in: impl SignsIn + 'static) -> Self {
        Self {
            signs_in: Box::new(signs_in),
            ..Self::under(folder)
        }
    }

    fn store(&self) -> Option<SessionStore> {
        self.folder
            .as_deref()
            .map(|folder| SessionStore::new(default_session_path(folder)))
    }

    pub(crate) fn session_held(&self) -> Option<PathBuf> {
        self.store()
            .filter(|store| store.load().is_some())
            .map(|store| store.path().to_path_buf())
    }

    fn superseding(&self) -> u64 {
        let mut attempts = self.attempts.lock();

        attempts.current += 1;
        attempts.waiting = None;
        attempts.current
    }

    fn waiting(&self) -> Option<(u64, Box<dyn AwaitsACode>)> {
        let mut attempts = self.attempts.lock();

        let waiting = attempts.waiting.take()?;
        Some((attempts.current, waiting))
    }

    fn standing(&self, attempt: u64, waiting: Box<dyn AwaitsACode>) -> bool {
        let mut attempts = self.attempts.lock();

        let is_current = attempts.current == attempt;

        if is_current {
            attempts.waiting = Some(waiting);
        }
        is_current
    }

    fn is_current(&self, attempt: u64) -> bool {
        self.attempts.lock().current == attempt
    }

    fn refused(&self, attempt: u64, error: &Refused) -> AppleMusicSignIn {
        if !self.is_current(attempt) {
            return AppleMusicSignIn::Abandoned;
        }

        tracing::warn!(%error, "the Apple Music sign-in was refused");
        AppleMusicSignIn::refused(AppleMusicRefusal::of(error), false)
    }

    fn refused_while_waiting(
        &self,
        attempt: u64,
        waiting: Box<dyn AwaitsACode>,
        error: &Refused,
    ) -> AppleMusicSignIn {
        let refusal = AppleMusicRefusal::of(error);

        if !refusal.leaves_the_code_standing() {
            return self.refused(attempt, error);
        }

        if !self.standing(attempt, waiting) {
            return AppleMusicSignIn::Abandoned;
        }

        tracing::warn!(%error, "the Apple Music code was not taken and still stands");
        AppleMusicSignIn::refused(refusal, true)
    }

    fn code_sent(&self, attempt: u64, waiting: Box<dyn AwaitsACode>) -> AppleMusicSignIn {
        let sent = waiting.sent();

        if self.standing(attempt, waiting) {
            sent
        } else {
            AppleMusicSignIn::Abandoned
        }
    }

    fn landed(&self, attempt: u64, signed: Signed) -> AppleMusicSignIn {
        let Some(store) = self.store() else {
            return AppleMusicSignIn::refused(AppleMusicRefusal::NotKept, false);
        };

        let session = match signed(&store) {
            Ok(session) => session,
            Err(error) => return self.refused(attempt, &error),
        };
        let attempts = self.attempts.lock();

        if attempts.current != attempt {
            return AppleMusicSignIn::Abandoned;
        }

        match store.save(&session) {
            Ok(()) => AppleMusicSignIn::SignedIn,

            Err(error) => {
                tracing::warn!(%error, "the Apple Music session could not be saved");
                AppleMusicSignIn::refused(AppleMusicRefusal::NotKept, false)
            }
        }
    }

    fn begun(&self, apple_id: &str, password: &str) -> AppleMusicSignIn {
        let attempt = self.superseding();
        let Some(folder) = self.folder.as_deref() else {
            return AppleMusicSignIn::refused(AppleMusicRefusal::NotKept, false);
        };
        match self.signs_in.begun(folder, apple_id.trim(), password) {
            Ok(Begun::Signed(signed)) => self.landed(attempt, signed),
            Ok(Begun::CodeSent(waiting)) => self.code_sent(attempt, waiting),

            Ok(Begun::NeedsAttention) if self.is_current(attempt) => {
                AppleMusicSignIn::refused(AppleMusicRefusal::Locked, false)
            }

            Ok(Begun::NeedsAttention) => AppleMusicSignIn::Abandoned,
            Err(error) => self.refused(attempt, &error),
        }
    }

    fn texted(&self) -> AppleMusicSignIn {
        let Some((attempt, mut waiting)) = self.waiting() else {
            return AppleMusicSignIn::refused(AppleMusicRefusal::Failed, false);
        };
        match waiting.texted() {
            Ok(()) => self.code_sent(attempt, waiting),
            Err(error) => self.refused_while_waiting(attempt, waiting, &error),
        }
    }

    fn verified(&self, code: &str) -> AppleMusicSignIn {
        let Some((attempt, mut waiting)) = self.waiting() else {
            return AppleMusicSignIn::refused(AppleMusicRefusal::Failed, false);
        };
        match waiting.verified(code.trim()) {
            Ok(signed) => self.landed(attempt, signed),
            Err(error) => self.refused_while_waiting(attempt, waiting, &error),
        }
    }

    fn signed_out(&self) -> Result<()> {
        let mut attempts = self.attempts.lock();

        attempts.current += 1;
        attempts.waiting = None;

        self.store().map_or(Ok(()), |store| {
            store
                .clear()
                .map_err(|source| Error::AppleMusicNotForgotten {
                    source: Box::new(source),
                })
        })
    }
}

#[uniffi::export]
impl MobilePlayer {
    pub fn apple_music_signed_in(&self) -> bool {
        self.downloads.apple_music.session_held().is_some()
    }

    pub fn begin_apple_music_sign_in(
        &self,
        apple_id: String,
        password: String,
    ) -> Result<AppleMusicSignIn> {
        self.require_online()?;
        Ok(self.landing(self.downloads.apple_music.begun(&apple_id, &password)))
    }

    pub fn text_apple_music_code(&self) -> Result<AppleMusicSignIn> {
        self.require_online()?;
        Ok(self.downloads.apple_music.texted())
    }

    pub fn verify_apple_music_code(&self, code: String) -> Result<AppleMusicSignIn> {
        self.require_online()?;
        Ok(self.landing(self.downloads.apple_music.verified(&code)))
    }

    pub fn cancel_apple_music_sign_in(&self) {
        self.downloads.apple_music.superseding();
    }

    pub fn sign_out_of_apple_music(&self) -> Result<()> {
        let signed_out = self.downloads.apple_music.signed_out();

        self.served.forget_service(ServiceKind::AppleMusic);
        signed_out
    }
}

impl MobilePlayer {
    fn landing(&self, answered: AppleMusicSignIn) -> AppleMusicSignIn {
        if answered == AppleMusicSignIn::SignedIn {
            self.served.forget_service(ServiceKind::AppleMusic);
        }
        answered
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs, process,
        sync::{
            Arc, Barrier,
            atomic::{AtomicU64, Ordering},
        },
        thread,
    };

    use resonate_library::{Reachable, ServiceKind};

    use super::*;
    use crate::{
        downloads::{DownloadAccount, Downloads, MusicProvider},
        harness::Harness,
        lantern::Lantern,
    };

    const APPLE_ID: &str = "listener@example.com";
    const PASSWORD: &str = "sesame";
    const CODE: &str = "123456";
    const SLOW_CODE: &str = "654321";

    static FOLDERS: AtomicU64 = AtomicU64::new(0);

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = env::temp_dir().join(format!(
                "resonate-mobile-apple-music-{}-{}",
                process::id(),
                FOLDERS.fetch_add(1, Ordering::Relaxed)
            ));

            fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Clone)]
    struct Pretend {
        held: Arc<Barrier>,
        let_go: Arc<Barrier>,
    }

    struct PretendCode {
        pretend: Pretend,
        texted: bool,
    }

    impl Pretend {
        fn new() -> Self {
            Self {
                held: Arc::new(Barrier::new(2)),
                let_go: Arc::new(Barrier::new(2)),
            }
        }
    }

    fn a_session() -> Signed {
        Box::new(|_| Ok(Session::new("user", "developer")))
    }

    impl SignsIn for Pretend {
        fn begun(&self, _: &Path, apple_id: &str, password: &str) -> AppleResult<Begun> {
            match (apple_id, password) {
                (APPLE_ID, PASSWORD) => Ok(Begun::CodeSent(Box::new(PretendCode {
                    pretend: self.clone(),
                    texted: false,
                }))),
                (APPLE_ID, "trusted") => Ok(Begun::Signed(a_session())),
                (APPLE_ID, "attention") => Ok(Begun::NeedsAttention),
                _ => Err(Refused::BadCredentials),
            }
        }
    }

    impl AwaitsACode for PretendCode {
        fn sent(&self) -> AppleMusicSignIn {
            match self.texted {
                true => AppleMusicSignIn::CodeTexted {
                    number: Some("•• 42".to_owned()),
                },
                false => AppleMusicSignIn::CodeOnYourDevices,
            }
        }

        fn texted(&mut self) -> AppleResult<()> {
            self.texted = true;
            Ok(())
        }

        fn verified(&mut self, code: &str) -> AppleResult<Signed> {
            match code {
                CODE => Ok(a_session()),

                SLOW_CODE => {
                    self.pretend.held.wait();
                    self.pretend.let_go.wait();
                    Ok(a_session())
                }

                "away" => Err(Refused::Transport(String::new())),
                "locked" => Err(Refused::AccountLocked(String::new())),
                _ => Err(Refused::BadTwoFactorCode),
            }
        }
    }

    fn account(folder: &Folder) -> (AppleMusicAccount, Pretend) {
        let pretend = Pretend::new();
        (
            AppleMusicAccount::signing_in_by(&folder.0, pretend.clone()),
            pretend,
        )
    }

    fn refusal(answered: &AppleMusicSignIn) -> Option<(AppleMusicRefusal, bool)> {
        match answered {
            AppleMusicSignIn::Refused {
                refusal,
                code_stands,
                ..
            } => Some((*refusal, *code_stands)),
            _ => None,
        }
    }

    fn of_apple_music() -> DownloadAccount {
        DownloadAccount {
            provider: MusicProvider::AppleMusic,
            server: String::new(),
            user: String::new(),
            password: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            refresh_token: String::new(),
            token: String::new(),
            user_id: String::new(),
            device: String::new(),
        }
    }

    #[test]
    fn a_code_verified_lands_a_session_in_a_folder_of_its_own_and_signing_out_takes_it_away() {
        let folder = Folder::new();
        let (account, _) = account(&folder);

        let sent = account.begun(APPLE_ID, PASSWORD);
        let texted = account.texted();
        let before = account.session_held();
        let signed = account.verified(CODE);
        let held = account.session_held();

        account.signed_out().expect("signed out");
        account.signed_out().expect("quiet where nothing is held");

        assert_eq!(sent, AppleMusicSignIn::CodeOnYourDevices);
        assert_eq!(
            texted,
            AppleMusicSignIn::CodeTexted {
                number: Some("•• 42".to_owned())
            }
        );
        assert_eq!(before, None);
        assert_eq!(signed, AppleMusicSignIn::SignedIn);
        assert_eq!(
            held,
            Some(
                folder
                    .0
                    .join("apple-music")
                    .join("apple-music-session.json")
            )
        );
        assert_eq!(account.session_held(), None);
    }

    #[test]
    fn a_wrong_code_or_a_lost_network_leaves_the_code_standing_and_a_locked_account_does_not() {
        let folder = Folder::new();
        let (account, _) = account(&folder);

        account.begun(APPLE_ID, PASSWORD);

        let wrong = account.verified("000000");
        let away = account.verified("away");
        let locked = account.verified("locked");
        let late = account.verified(CODE);

        assert_eq!(refusal(&wrong), Some((AppleMusicRefusal::WrongCode, true)));
        assert_eq!(refusal(&away), Some((AppleMusicRefusal::Unreached, true)));
        assert_eq!(refusal(&locked), Some((AppleMusicRefusal::Locked, false)));
        assert_eq!(refusal(&late), Some((AppleMusicRefusal::Failed, false)));
        assert_eq!(account.session_held(), None);
    }

    #[test]
    fn a_password_refused_or_an_account_wanting_attention_says_so() {
        let folder = Folder::new();
        let (account, _) = account(&folder);

        let wrong = account.begun(APPLE_ID, "guess");
        let attention = account.begun(APPLE_ID, "attention");
        let trusted = account.begun(APPLE_ID, "trusted");

        assert_eq!(
            refusal(&wrong),
            Some((AppleMusicRefusal::WrongPassword, false))
        );
        assert!(matches!(
            wrong,
            AppleMusicSignIn::Refused { sentence, .. } if !sentence.is_empty()
        ));
        assert_eq!(
            refusal(&attention),
            Some((AppleMusicRefusal::Locked, false))
        );
        assert_eq!(trusted, AppleMusicSignIn::SignedIn);
    }

    #[test]
    fn an_attempt_cancelled_or_superseded_while_its_code_is_checked_lands_nothing() {
        let folder = Folder::new();
        let (account, pretend) = account(&folder);

        let checked_while = |meanwhile: &dyn Fn()| {
            account.begun(APPLE_ID, PASSWORD);
            thread::scope(|scope| {
                let checking = scope.spawn(|| account.verified(SLOW_CODE));

                pretend.held.wait();
                meanwhile();
                pretend.let_go.wait();
                checking.join().expect("an answer")
            })
        };

        let cancelled = checked_while(&|| {
            account.superseding();
        });
        let held_after_a_cancel = account.session_held();
        let superseded = checked_while(&|| {
            account.begun(APPLE_ID, PASSWORD);
        });
        let held_after_another = account.session_held();
        let signed_out = checked_while(&|| account.signed_out().expect("signed out"));

        assert_eq!(cancelled, AppleMusicSignIn::Abandoned);
        assert_eq!(held_after_a_cancel, None);
        assert_eq!(superseded, AppleMusicSignIn::Abandoned);
        assert_eq!(held_after_another, None);
        assert_eq!(signed_out, AppleMusicSignIn::Abandoned);
        assert_eq!(account.session_held(), None);
    }

    #[test]
    fn an_account_kept_by_the_phone_is_set_up_only_while_the_session_file_is_here() {
        let folder = Folder::new();
        let downloads = Downloads::under(&folder.0);
        let planned = || {
            downloads
                .planned(vec![of_apple_music()])
                .into_iter()
                .map(|planned| planned.reachable)
                .collect::<Vec<_>>()
        };

        let restored = planned();
        let store = downloads.apple_music.store().expect("a store");

        store
            .save(&Session::new("user", "developer"))
            .expect("a session");

        let signed_in = planned();
        let service = downloads.in_place_of(&signed_in[0]).expect("a service");

        assert!(restored.is_empty());
        assert!(matches!(&signed_in[..], [Reachable::AppleMusic(_)]));
        assert_eq!(service.scheme().as_str(), "apple-music");
        assert!(service.has_a_radio());
    }

    #[test]
    fn signing_out_drops_the_service_built_over_the_old_session() {
        let harness = Harness::new();

        Lantern::served_to(&harness, ServiceKind::AppleMusic);
        Lantern::served_to(&harness, ServiceKind::Tidal);

        harness
            .player
            .sign_out_of_apple_music()
            .expect("signed out");

        let left: Vec<String> = harness
            .player
            .served_services()
            .into_iter()
            .map(|service| service.scheme)
            .collect();

        assert_eq!(left, ["tidal"]);
        assert!(!harness.player.apple_music_signed_in());
    }

    #[test]
    fn a_sign_in_is_not_begun_while_online_is_off() {
        let harness = Harness::new();

        let begun = harness
            .player
            .begin_apple_music_sign_in(APPLE_ID.to_owned(), PASSWORD.to_owned());

        assert!(matches!(begun, Err(Error::OnlineOff)));
    }
}
