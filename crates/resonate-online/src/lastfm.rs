use std::{
    collections::BTreeMap,
    fmt::{self, Write as _},
    num::NonZeroUsize,
    sync::Arc,
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use md5::{Digest, Md5};
use resonate_fetch::escaped;
use resonate_library::{
    Billed, ListeningService, LookupOp, Love, Loved, LovedNames, Mbid, Scrobble, Scrobbler,
    TokenHeld,
};
use serde::Deserialize;

use crate::{
    Client, Host,
    client::{Encoded, Posted},
    query::Params,
    spotify_account::{A_SIGN_IN_LAPSES_AFTER, LOOKED_AT_EVERY},
};

const FORM: &str = "application/x-www-form-urlencoded";
const SCROBBLED_AT_ONCE: NonZeroUsize = NonZeroUsize::new(50).unwrap();
const ANSWERED_AS: &str = "json";
const SCROBBLE: &str = "track.scrobble";
const PLAYING_NOW: &str = "track.updateNowPlaying";
const WHO_IS_SIGNED_IN: &str = "user.getInfo";
const GET_TOKEN: &str = "auth.getToken";
const GET_SESSION: &str = "auth.getSession";
const ALLOWED_ON: &str = "https://www.last.fm/api/auth/";
const NOT_YET_AUTHORISED: u32 = 14;
const TOKEN_EXPIRED: u32 = 15;
const UNREACHED_POLLS_AT_MOST: usize = 5;
const ASKED_EVERY: Duration = Duration::from_secs(3);
const LOVE: &str = "track.love";
const UNLOVE: &str = "track.unlove";
const AUTHENTICATION_FAILED: u32 = 4;
const INVALID_API_KEY: u32 = 10;
const INVALID_SESSION: u32 = 9;
const SUSPENDED_API_KEY: u32 = 26;
const RATE_LIMITED: u32 = 29;
const OFFLINE_FOR_NOW: [u32; 2] = [11, 16];
const REFUSED_FOR_THE_SESSION: u16 = 401;
const REFUSED_FOR_NOW: u16 = 429;
const UNAVAILABLE: u16 = 503;

#[derive(Clone, PartialEq, Eq)]
pub struct Application {
    pub key: String,
    pub secret: String,
}

impl fmt::Debug for Application {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Application")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    pub name: String,
    pub key: String,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

pub struct LastFm {
    client: Arc<Client>,
    application: Application,
    session: String,
}

impl LastFm {
    pub fn new(client: Arc<Client>, application: Application, session: String) -> Self {
        Self {
            client,
            application,
            session,
        }
    }

    fn told(&self, method: &str, op: LookupOp, fields: Fields) -> resonate_library::Result<Answer> {
        let fields = fields
            .with("method", method)
            .with("api_key", &self.application.key)
            .with("sk", &self.session);
        asked(&self.client, op, &fields, &self.application.secret)
    }
}

pub struct LastfmApproving {
    client: Arc<Client>,
    application: Application,
    token: String,
    address: String,
    until: Instant,
}

impl fmt::Debug for LastfmApproving {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LastfmApproving").finish_non_exhaustive()
    }
}

pub fn approval_asked(
    client: Arc<Client>,
    application: Application,
) -> resonate_library::Result<LastfmApproving> {
    let fields = Fields::default()
        .with("method", GET_TOKEN)
        .with("api_key", &application.key);
    let op = LookupOp::Token;

    let answer = approval_answered(&client, op, &fields, &application.secret)?;

    if let Some(code) = answer.error {
        return Err(refused(op, code));
    }

    let token = answer
        .token
        .filter(|token| !token.trim().is_empty())
        .ok_or(resonate_library::Error::Unreadable {
            op: LookupOp::Token,
        })?;
    let address = format!(
        "{ALLOWED_ON}?api_key={}&token={}",
        escaped(&application.key),
        escaped(&token)
    );
    Ok(LastfmApproving {
        client,
        application,
        token,
        address,
        until: Instant::now() + A_SIGN_IN_LAPSES_AFTER,
    })
}

impl LastfmApproving {
    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn approved(
        &self,
        cancelled: &dyn Fn() -> bool,
    ) -> resonate_library::Result<Option<Session>> {
        let op = LookupOp::Token;
        let mut unreached = 0;
        loop {
            if cancelled() || Instant::now() >= self.until {
                return Ok(None);
            }

            let fields = Fields::default()
                .with("method", GET_SESSION)
                .with("api_key", &self.application.key)
                .with("token", &self.token);

            match approval_answered(&self.client, op, &fields, &self.application.secret) {
                Ok(answer) => {
                    unreached = 0;
                    match answer.error {
                        Some(NOT_YET_AUTHORISED) => {}
                        Some(TOKEN_EXPIRED) => return Ok(None),
                        Some(code) => return Err(refused(op, code)),
                        None if cancelled() => return Ok(None),
                        None => return session_of(answer).map(Some),
                    }
                }

                Err(
                    error @ (resonate_library::Error::Unreachable { .. }
                    | resonate_library::Error::Offline { .. }),
                ) => {
                    unreached += 1;

                    if unreached >= UNREACHED_POLLS_AT_MOST {
                        return Err(error);
                    }

                    tracing::debug!(%error, "Last.fm did not answer the poll; asking again");
                }

                Err(error) => return Err(error),
            }

            if !waited(ASKED_EVERY, self.until, cancelled) {
                return Ok(None);
            }
        }
    }
}

fn session_of(answer: Answer) -> resonate_library::Result<Session> {
    answer
        .session
        .filter(|session| !session.key.trim().is_empty())
        .map(|session| Session {
            name: session.name,
            key: session.key,
        })
        .ok_or(resonate_library::Error::Unreadable {
            op: LookupOp::Token,
        })
}

fn waited(every: Duration, until: Instant, cancelled: &dyn Fn() -> bool) -> bool {
    let end = (Instant::now() + every).min(until);
    loop {
        if cancelled() {
            return false;
        }

        let left = end.saturating_duration_since(Instant::now());

        if left.is_zero() {
            return true;
        }

        thread::sleep(LOOKED_AT_EVERY.min(left));
    }
}

impl Scrobbler for LastFm {
    fn service(&self) -> ListeningService {
        ListeningService::LastFm
    }

    fn submit(&self, listens: &[Scrobble]) -> resonate_library::Result<()> {
        self.told(SCROBBLE, LookupOp::Submit, scrobbled(listens))
            .map(drop)
    }

    fn at_once(&self) -> NonZeroUsize {
        SCROBBLED_AT_ONCE
    }

    fn playing_now(&self, playing: &Billed) -> resonate_library::Result<()> {
        self.told(
            PLAYING_NOW,
            LookupOp::Submit,
            billed(Fields::default(), playing, None),
        )
        .map(drop)
    }

    fn love(&self, loved: &Loved, love: Love) -> resonate_library::Result<()> {
        let Some(named) = &loved.named else {
            tracing::debug!(
                recording = %loved.recording,
                "no track names the recording, so Last.fm is told nothing of it"
            );
            return Ok(());
        };
        let method = match love {
            Love::Loved => LOVE,
            Love::TakenBack => UNLOVE,
        };
        self.told(method, LookupOp::Love, loved_as(named)).map(drop)
    }

    fn token_held(&self) -> resonate_library::Result<TokenHeld> {
        match self.told(WHO_IS_SIGNED_IN, LookupOp::Token, Fields::default()) {
            Ok(Answer {
                user: Some(user), ..
            }) => Ok(TokenHeld::By(user.name)),
            Ok(_) => Err(resonate_library::Error::Unreadable {
                op: LookupOp::Token,
            }),

            Err(resonate_library::Error::Refused { status, .. })
                if status == REFUSED_FOR_THE_SESSION =>
            {
                Ok(TokenHeld::Unknown)
            }

            Err(error) => Err(error),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Fields(BTreeMap<String, String>);

impl Fields {
    fn with(mut self, name: &str, value: &str) -> Self {
        self.0.insert(name.to_owned(), value.to_owned());
        self
    }

    fn maybe(self, name: &str, value: Option<&str>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    fn signature(&self, secret: &str) -> String {
        let mut signing = String::new();

        for (name, value) in &self.0 {
            signing.push_str(name);
            signing.push_str(value);
        }

        signing.push_str(secret);

        let mut written = String::with_capacity(32);

        for byte in Md5::digest(signing.as_bytes()) {
            let _ = write!(written, "{byte:02x}");
        }
        written
    }

    fn signed(&self, secret: &str) -> String {
        self.0
            .iter()
            .fold(Params::new(), |params, (name, value)| {
                params.with(name, value)
            })
            .with("api_sig", &self.signature(secret))
            .with("format", ANSWERED_AS)
            .finish_as_form()
    }
}

fn loved_as(named: &LovedNames) -> Fields {
    Fields::default()
        .with("artist", &named.artist)
        .with("track", &named.title)
}

fn scrobbled(batch: &[Scrobble]) -> Fields {
    batch
        .iter()
        .enumerate()
        .fold(Fields::default(), |fields, (at, told)| {
            let began = told
                .at
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            billed(fields, &told.billed, Some(at))
                .with(&format!("timestamp[{at}]"), &began.to_string())
        })
}

fn billed(fields: Fields, billed: &Billed, at: Option<usize>) -> Fields {
    let named = |name: &str| match at {
        Some(at) => format!("{name}[{at}]"),
        None => name.to_owned(),
    };
    fields
        .with(&named("artist"), &billed.artist)
        .with(&named("track"), &billed.title)
        .maybe(&named("album"), billed.album.as_deref())
        .maybe(&named("mbid"), billed.recording.as_ref().map(Mbid::as_str))
        .maybe(
            &named("trackNumber"),
            billed.number.map(|number| number.to_string()).as_deref(),
        )
        .maybe(
            &named("duration"),
            billed
                .length
                .map(|length| length.as_secs().to_string())
                .as_deref(),
        )
}

#[derive(Default, Deserialize)]
struct Answer {
    error: Option<u32>,
    session: Option<SessionDoc>,
    user: Option<UserDoc>,
    token: Option<String>,
}

#[derive(Deserialize)]
struct SessionDoc {
    name: String,
    key: String,
}

#[derive(Debug, Deserialize)]
struct UserDoc {
    name: String,
}

fn asked(
    client: &Client,
    op: LookupOp,
    fields: &Fields,
    secret: &str,
) -> resonate_library::Result<Answer> {
    let answer = answered(client, op, fields, secret)?;
    match answer.error {
        None => Ok(answer),
        Some(code) => Err(refused(op, code)),
    }
}

fn approval_answered(
    client: &Client,
    op: LookupOp,
    fields: &Fields,
    secret: &str,
) -> resonate_library::Result<Answer> {
    let answer: Option<Answer> = client.posted_saying_failures(
        Host::LastFm,
        op,
        Host::LastFm.base(),
        &Posted {
            content_type: FORM.to_owned(),
            encoded: Encoded::Plain,
            bytes: fields.signed(secret).into_bytes(),
            authorization: None,
        },
    )?;
    answer.ok_or(resonate_library::Error::Unreadable { op })
}

fn answered(
    client: &Client,
    op: LookupOp,
    fields: &Fields,
    secret: &str,
) -> resonate_library::Result<Answer> {
    let answer: Option<Answer> = client.posted(
        Host::LastFm,
        op,
        Host::LastFm.base(),
        &Posted {
            content_type: FORM.to_owned(),
            encoded: Encoded::Plain,
            bytes: fields.signed(secret).into_bytes(),
            authorization: None,
        },
    )?;
    answer.ok_or(resonate_library::Error::Unreadable { op })
}

fn refused(op: LookupOp, code: u32) -> resonate_library::Error {
    let status = match code {
        AUTHENTICATION_FAILED | INVALID_API_KEY | INVALID_SESSION | SUSPENDED_API_KEY => {
            REFUSED_FOR_THE_SESSION
        }

        RATE_LIMITED => REFUSED_FOR_NOW,
        code if OFFLINE_FOR_NOW.contains(&code) => UNAVAILABLE,
        _ => return resonate_library::Error::Unreadable { op },
    };
    resonate_library::Error::Refused { op, status }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use resonate_core::ListenId;

    use super::*;

    #[test]
    fn an_application_and_a_session_print_neither_secret_nor_session_key() {
        let application = Application {
            key: "public-key".to_owned(),
            secret: "application-hush".to_owned(),
        };
        let session = Session {
            name: "listener".to_owned(),
            key: "session-sesame".to_owned(),
        };

        let printed = format!("{application:?} {session:?}");

        assert!(printed.contains("public-key"));
        assert!(printed.contains("listener"));
        assert!(!printed.contains("application-hush"));
        assert!(!printed.contains("session-sesame"));
    }

    fn heard(title: &str, seconds: u64) -> Scrobble {
        Scrobble {
            listen: ListenId::new(1).expect("a listen"),
            at: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
            billed: Billed {
                title: title.to_owned(),
                artist: "Example Band".to_owned(),
                album: Some("Low Tide".to_owned()),
                recording: None,
                release: None,
                release_group: None,
                artist_mbid: None,
                isrc: None,
                number: Some(6),
                length: Some(Duration::from_secs(1_410)),
            },
        }
    }

    #[test]
    fn a_request_is_signed_by_its_fields_in_name_order_and_the_secret() {
        let fields = Fields::default()
            .with("method", GET_SESSION)
            .with("api_key", "key")
            .with("token", "approved");

        let mut expected = String::new();

        for byte in Md5::digest("api_keykeymethodauth.getSessiontokenapprovedsecret".as_bytes()) {
            let _ = write!(expected, "{byte:02x}");
        }

        assert_eq!(fields.signature("secret"), expected);
        assert!(fields.signed("secret").ends_with("&format=json"));
        assert!(!fields.signed("secret").contains("secret"));
    }

    #[test]
    fn a_batch_of_listens_is_numbered_and_each_carries_when_it_began() {
        let fields = scrobbled(&[heard("Slow Water", 100), heard("Harbour Lights", 200)]);

        assert_eq!(
            fields.0.get("track[0]").map(String::as_str),
            Some("Slow Water")
        );
        assert_eq!(
            fields.0.get("track[1]").map(String::as_str),
            Some("Harbour Lights")
        );
        assert_eq!(
            fields.0.get("timestamp[1]").map(String::as_str),
            Some("200")
        );
        assert_eq!(
            fields.0.get("duration[0]").map(String::as_str),
            Some("1410")
        );
        assert_eq!(
            fields.0.get("trackNumber[0]").map(String::as_str),
            Some("6")
        );
        assert!(!fields.0.contains_key("mbid[0]"));
    }

    #[test]
    fn a_love_names_the_track_by_its_artist_and_title() {
        let fields = loved_as(&LovedNames {
            title: "Slow Water".to_owned(),
            artist: "Example Band".to_owned(),
        });

        assert_eq!(
            fields.0.get("track").map(String::as_str),
            Some("Slow Water")
        );
        assert_eq!(
            fields.0.get("artist").map(String::as_str),
            Some("Example Band")
        );
        assert_eq!(fields.0.len(), 2);
    }

    #[test]
    fn an_answer_naming_a_refused_session_is_told_apart_from_a_busy_service() {
        assert!(matches!(
            refused(LookupOp::Submit, INVALID_SESSION),
            resonate_library::Error::Refused {
                status: REFUSED_FOR_THE_SESSION,
                ..
            }
        ));
        assert!(matches!(
            refused(LookupOp::Submit, RATE_LIMITED),
            resonate_library::Error::Refused {
                status: REFUSED_FOR_NOW,
                ..
            }
        ));
        assert!(matches!(
            refused(LookupOp::Submit, 6),
            resonate_library::Error::Unreadable { .. }
        ));
    }
}
