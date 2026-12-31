use std::{
    fs,
    path::{Path, PathBuf},
};

use resonate_apple_music::{
    AppleClient, ClientConfig, Outcome, SessionStore, begin_password_sign_in, default_session_path,
    finish_password_sign_in, sign_in_with_cookie,
};
use resonate_core::Switch;

use crate::{
    Error, Result,
    cli::AppleMusicArgs,
    config::{self, Config},
    error::ConfigKey,
    words,
};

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

    let session = if let Some(file) = &args.cookie_file {
        let text = fs::read_to_string(file).map_err(|source| Error::AppleMusicFile {
            path: file.clone(),
            source,
        })?;
        sign_in_with_cookie(&store, &text)?
    } else if let Some(cookie) = &args.cookie {
        sign_in_with_cookie(&store, cookie)?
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
        let client = AppleClient::new(ClientConfig::default())?;
        finish_password_sign_in(&store, &client, signed)?
    };

    config::store(
        settings,
        ConfigKey::AppleMusicSession,
        store_path.display().to_string(),
    )?;

    let _ = session;

    said!("{}", words::apple_music::signed_in());
    Ok(())
}
