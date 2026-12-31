use std::{
    fs,
    path::{Path, PathBuf},
};

use resonate_apple_music::{
    AppleClient, ClientConfig, Outcome, SessionStore, SignedIn, begin_password_sign_in,
    default_session_path, finish_password_sign_in, sign_in_with_cookie,
};
use resonate_core::Switch;

use crate::{
    Error, Result,
    cli::AppleMusicArgs,
    config::{self, Config},
    error::ConfigKey,
    words,
};

fn finished(store: &SessionStore, signed: SignedIn) -> resonate_apple_music::Result<()> {
    let client = AppleClient::new(ClientConfig::default())?;

    finish_password_sign_in(store, &client, signed)?;
    Ok(())
}

pub fn run(config: &Config, settings: &Path, args: &AppleMusicArgs) -> Result<()> {
    let data_dir = config::private_data_dir()?;
    let store_path = config
        .apple_music_session
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default_session_path(&data_dir));
    let store = SessionStore::new(&store_path);

    if args.forget {
        store.clear().map_err(|error| match error {
            resonate_apple_music::Error::Io(source) => Error::AppleMusicFile {
                path: store_path.clone(),
                source,
            },

            other => Error::from(other),
        })?;
        config::clear(settings, ConfigKey::AppleMusicSession)?;
        said!("{}", words::apple_music::signed_out());
        return Ok(());
    }

    if !config.is_on(Switch::Online) {
        return Err(Error::OnlineOff);
    }

    if let Some(file) = &args.cookie_file {
        let text = fs::read_to_string(file).map_err(|source| Error::AppleMusicFile {
            path: file.clone(),
            source,
        })?;

        sign_in_with_cookie(&store, &text)?;
    } else if let Some(cookie) = &args.cookie {
        sign_in_with_cookie(&store, cookie)?;
    } else {
        let email = args
            .email
            .as_deref()
            .map(str::trim)
            .filter(|email| !email.is_empty())
            .ok_or(Error::NoAppleMusicSession)?;
        let password = std::env::var("RESONATE_APPLE_MUSIC_PASSWORD")
            .ok()
            .filter(|password| !password.is_empty())
            .ok_or(Error::NoAppleMusicPassword)?;

        let started = begin_password_sign_in(&data_dir, email, &password)?;
        let signed = match started.outcome() {
            Outcome::Done(signed) => signed.clone(),

            Outcome::TwoFactor(pending) => {
                let code = args.code.as_deref().ok_or(Error::AppleMusicCodeNeeded)?;
                started.verify(pending.clone(), code.trim())?
            }

            Outcome::NeedsSetup(_) => return Err(Error::AppleMusicNeedsSetup),
        };

        finished(&store, signed)?;
    }

    config::store(
        settings,
        ConfigKey::AppleMusicSession,
        store_path.display().to_string(),
    )?;

    said!("{}", words::apple_music::signed_in());
    Ok(())
}

#[cfg(feature = "ui")]
pub use windowed::FromTheWindow;

#[cfg(feature = "ui")]
mod windowed {
    use parking_lot::Mutex;
    use resonate_apple_music::{Error as Refused, PasswordSignIn, PendingTwoFactor};
    use resonate_ui::{AppleMusicAnswer, AppleMusicCode, AppleMusicRefusal, SignsInToAppleMusic};

    use super::*;

    struct Waiting {
        started: PasswordSignIn,
        pending: PendingTwoFactor,
        store: SessionStore,
    }

    #[derive(Default)]
    pub struct FromTheWindow {
        waiting: Mutex<Option<Waiting>>,
    }

    fn refusal(error: &Refused) -> AppleMusicRefusal {
        match error {
            Refused::BadCredentials => AppleMusicRefusal::WrongPassword,
            Refused::BadTwoFactorCode => AppleMusicRefusal::WrongCode,
            Refused::AccountLocked(_) => AppleMusicRefusal::Locked,

            Refused::BusyAuth(_)
            | Refused::Unavailable(_)
            | Refused::Throttled { .. }
            | Refused::Busy { .. } => AppleMusicRefusal::Busy,

            Refused::Transport(_) => AppleMusicRefusal::Unreached,
            Refused::Io(_) => AppleMusicRefusal::NotKept,
            _ => AppleMusicRefusal::Failed,
        }
    }

    fn refused(error: &Refused) -> AppleMusicAnswer {
        tracing::warn!(%error, "the Apple Music sign-in was refused");
        AppleMusicAnswer::Refused(refusal(error))
    }

    fn sent(pending: &PendingTwoFactor) -> AppleMusicCode {
        match &pending.sms {
            Some(phone) => AppleMusicCode::Texted(
                Some(phone.number.trim().to_owned()).filter(|number| !number.is_empty()),
            ),
            None => AppleMusicCode::ToTrustedDevices,
        }
    }

    fn kept(store: &SessionStore, signed: SignedIn) -> AppleMusicAnswer {
        match finished(store, signed) {
            Ok(()) => AppleMusicAnswer::SignedIn {
                session: store.path().display().to_string(),
            },

            Err(error) => refused(&error),
        }
    }

    impl FromTheWindow {
        fn refused_while_waiting(&self, waiting: Waiting, error: &Refused) -> AppleMusicAnswer {
            if refusal(error).leaves_the_code_standing() {
                *self.waiting.lock() = Some(waiting);
            }
            refused(error)
        }
    }

    impl SignsInToAppleMusic for FromTheWindow {
        fn begun(&self, apple_id: &str, password: &str) -> AppleMusicAnswer {
            let data_dir = match config::private_data_dir() {
                Ok(folder) => folder,

                Err(error) => {
                    tracing::warn!(%error, "there is no folder to keep an Apple Music session in");
                    return AppleMusicAnswer::Refused(AppleMusicRefusal::NotKept);
                }
            };
            let store = SessionStore::new(default_session_path(&data_dir));
            let started = match begin_password_sign_in(&data_dir, apple_id, password) {
                Ok(started) => started,
                Err(error) => return refused(&error),
            };

            match started.outcome().clone() {
                Outcome::Done(signed) => kept(&store, signed),

                Outcome::TwoFactor(pending) => {
                    let code = sent(&pending);

                    *self.waiting.lock() = Some(Waiting {
                        started,
                        pending,
                        store,
                    });
                    AppleMusicAnswer::CodeSent(code)
                }

                Outcome::NeedsSetup(_) => AppleMusicAnswer::Refused(AppleMusicRefusal::Locked),
            }
        }

        fn texted(&self) -> AppleMusicAnswer {
            let Some(waiting) = self.waiting.lock().take() else {
                return AppleMusicAnswer::Refused(AppleMusicRefusal::Failed);
            };

            match waiting.started.text_a_code(waiting.pending.clone()) {
                Ok(pending) => {
                    let code = sent(&pending);

                    *self.waiting.lock() = Some(Waiting { pending, ..waiting });
                    AppleMusicAnswer::CodeSent(code)
                }

                Err(error) => self.refused_while_waiting(waiting, &error),
            }
        }

        fn verified(&self, code: &str) -> AppleMusicAnswer {
            let Some(waiting) = self.waiting.lock().take() else {
                return AppleMusicAnswer::Refused(AppleMusicRefusal::Failed);
            };

            match waiting.started.verify(waiting.pending.clone(), code) {
                Ok(signed) => kept(&waiting.store, signed),
                Err(error) => self.refused_while_waiting(waiting, &error),
            }
        }

        fn gave_up(&self) {
            self.waiting.lock().take();
        }

        fn signed_out(&self, session: &str) -> bool {
            match SessionStore::new(session.trim()).clear() {
                Ok(()) => true,

                Err(error) => {
                    tracing::warn!(%error, "the Apple Music session could not be removed");
                    false
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_code_mistyped_or_a_network_lost_keeps_the_code_standing_and_a_locked_account_does_not()
        {
            let stands = |error: Refused| refusal(&error).leaves_the_code_standing();

            assert!(stands(Refused::BadTwoFactorCode));
            assert!(stands(Refused::Transport(String::new())));
            assert!(stands(Refused::Unavailable(503)));
            assert!(!stands(Refused::AccountLocked(String::new())));
            assert!(!stands(Refused::BadCredentials));
        }

        #[test]
        fn a_code_given_with_no_sign_in_waiting_is_refused() {
            let window = FromTheWindow::default();

            assert_eq!(
                window.verified("123456"),
                AppleMusicAnswer::Refused(AppleMusicRefusal::Failed)
            );
            assert_eq!(
                window.texted(),
                AppleMusicAnswer::Refused(AppleMusicRefusal::Failed)
            );
        }

        #[test]
        fn signing_out_removes_the_session_and_is_quiet_where_it_is_already_gone() {
            let session = std::env::temp_dir().join(format!(
                "resonate-apple-music-{}-session.json",
                std::process::id()
            ));
            let named = session.display().to_string();
            let window = FromTheWindow::default();

            fs::write(&session, "{}").expect("a session");

            assert!(window.signed_out(&named));
            assert!(!session.exists());
            assert!(window.signed_out(&named));
        }
    }
}
