use std::{sync::Arc, time::Duration};

use parking_lot::Mutex;
use resonate_core::SourceId;
use resonate_providers::{Bearer, Error, Id, Named, PlaysInPlace, ProviderOp, Result, not_offered};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    SCHEME, Spotify, SpotifyUri,
    soloist::{Command, Mirror, Repeat, Running, Soloist, Status},
    uri::Kind,
    web::{Endpoints, Method, Shelf, WebAsker},
};

pub const QUEUED_FROM_A_SHELF_AT_MOST: usize = 50;

const MODIFY: &str = "user-modify-playback-state";
const DEVICES: &str = "me/player/devices";
const PLAY: &str = "me/player/play";
const QUEUE: &str = "me/player/queue";
const FIRST_ALBUM_ONLY: &str = "1";
const ALBUMS_ONLY: &str = "album";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Toggle,
    Pause,
    Next,
    Previous,
    Seek(Duration),
    Volume(u8),
    Shuffle(bool),
    Repeat(Repeat),
}

#[derive(Deserialize)]
struct Devices {
    #[serde(default)]
    devices: Vec<Device>,
}

#[derive(Deserialize)]
struct Device {
    id: Option<String>,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Albums {
    #[serde(default)]
    items: Vec<AlbumId>,
}

#[derive(Deserialize)]
struct AlbumId {
    id: String,
}

#[derive(Deserialize)]
struct Episode {
    resume_point: Option<ResumePoint>,
}

#[derive(Deserialize)]
struct ResumePoint {
    #[serde(default)]
    fully_played: bool,
    #[serde(default)]
    resume_position_ms: u64,
}

pub struct Connect {
    source: SourceId,
    soloist: Soloist,
    asker: WebAsker,
    device: Mutex<Option<String>>,
}

impl Connect {
    #[must_use]
    pub fn new(soloist: Soloist, bearer: Arc<dyn Bearer>, endpoints: Endpoints) -> Arc<Self> {
        Arc::new(Self {
            source: SourceId::new(SCHEME).expect("a source name that is usable"),
            soloist,
            asker: WebAsker::new(bearer, endpoints),
            device: Mutex::new(None),
        })
    }

    pub fn play(&self, what: &Named, from: Option<&Id>) -> Result<()> {
        let uri = self.uri_of(what)?;

        match (uri.kind, from) {
            (Kind::Artist, _) => self
                .soloist
                .send(Command::Play(Some(self.first_album_of(&uri)?))),

            (Kind::Track | Kind::Episode, _) | (_, None) => {
                self.soloist.send(Command::Play(Some(uri)))
            }

            (_, Some(song)) => self.played_from(&uri, song),
        }
    }

    pub fn play_songs(&self, songs: &[Id]) -> Result<()> {
        let (first, rest) = songs
            .split_first()
            .ok_or_else(|| not_offered(&self.source, ProviderOp::Playback))?;

        self.play(&Named::Song(first.clone()), None)?;

        for (queued, song) in rest.iter().take(QUEUED_FROM_A_SHELF_AT_MOST).enumerate() {
            if let Err(error) = self.enqueue(song) {
                tracing::warn!(%error, queued, "a shelf's queue stopped short of its songs");
                break;
            }
        }
        Ok(())
    }

    pub fn device_id(&self) -> Result<String> {
        if let Some(device) = self.device.lock().clone() {
            return Ok(device);
        }

        let name = self.soloist.device();
        let listed: Devices = self.asker.get(ProviderOp::Playback, DEVICES, &[])?;

        let device = listed
            .devices
            .into_iter()
            .find(|device| device.name == name)
            .and_then(|device| device.id)
            .ok_or_else(|| self.not_paired())?;

        *self.device.lock() = Some(device.clone());
        Ok(device)
    }

    pub fn enqueue(&self, song: &Id) -> Result<()> {
        let uri = self.uri_of(&Named::Song(song.clone()))?;

        match uri.kind {
            Kind::Episode => {
                let text = uri.to_string();
                self.on_the_device(|device| {
                    self.asker.send(
                        ProviderOp::Playback,
                        Method::Post,
                        QUEUE,
                        &[("uri", &text), ("device_id", device)],
                        None,
                        MODIFY,
                    )
                })
                .map(drop)
            }

            _ => match Command::enqueue(uri) {
                Some(command) => self.soloist.send(command),
                None => Err(not_offered(&self.source, ProviderOp::Control)),
            },
        }
    }

    pub fn press(&self, key: Key) -> Result<()> {
        let mirror = self.soloist.mirror();

        match key {
            Key::Toggle => self.soloist.send(match mirror.status {
                Status::Playing | Status::Buffering => Command::Pause,
                Status::Idle | Status::Paused => Command::Play(None),
            }),
            Key::Pause => self.soloist.send(Command::Pause),
            Key::Next => self.skipped(&mirror, Command::Next),
            Key::Previous => self.skipped(&mirror, Command::Previous),
            Key::Seek(to) if mirror.seekable() => self.soloist.send(Command::Seek(to)),
            Key::Seek(_) => Err(not_offered(&self.source, ProviderOp::Control)),
            Key::Volume(volume) => self.soloist.send(Command::Volume(volume.min(100))),
            Key::Shuffle(enabled) => self.soloist.send(Command::Shuffle(enabled)),

            Key::Repeat(Repeat::Off) => {
                self.soloist.send(Command::RepeatContext(false))?;
                self.soloist.send(Command::RepeatTrack(false))
            }

            Key::Repeat(Repeat::Context) => {
                self.soloist.send(Command::RepeatTrack(false))?;
                self.soloist.send(Command::RepeatContext(true))
            }

            Key::Repeat(Repeat::Track) => {
                self.soloist.send(Command::RepeatContext(false))?;
                self.soloist.send(Command::RepeatTrack(true))
            }
        }
    }

    #[must_use]
    pub fn mirror(&self) -> Mirror {
        self.soloist.mirror()
    }

    #[must_use]
    pub fn running(&self) -> Running {
        self.soloist.running()
    }

    fn skipped(&self, mirror: &Mirror, command: Command) -> Result<()> {
        if mirror.skippable() {
            self.soloist.send(command)
        } else {
            Err(not_offered(&self.source, ProviderOp::Control))
        }
    }

    fn uri_of(&self, named: &Named) -> Result<SpotifyUri> {
        SpotifyUri::of(named).ok_or_else(|| not_offered(&self.source, ProviderOp::Playback))
    }

    fn not_paired(&self) -> Error {
        Error::NotPaired {
            provider: self.source.clone(),
        }
    }

    fn first_album_of(&self, artist: &SpotifyUri) -> Result<SpotifyUri> {
        let albums: Albums = self.asker.get(
            ProviderOp::Playback,
            &format!("artists/{}/albums", artist.id),
            &[("include_groups", ALBUMS_ONLY), ("limit", FIRST_ALBUM_ONLY)],
        )?;

        albums
            .items
            .first()
            .and_then(|album| SpotifyUri::parse(&format!("{SCHEME}:album:{}", album.id)))
            .ok_or_else(|| not_offered(&self.source, ProviderOp::Playback))
    }

    fn played_from(&self, context: &SpotifyUri, song: &Id) -> Result<()> {
        self.asker.requiring(MODIFY, ProviderOp::Playback)?;

        let song = self.uri_of(&Named::Song(song.clone()))?;

        let mut body = json!({
            "context_uri": context.to_string(),
            "offset": {"uri": song.to_string()},
        });

        if song.kind == Kind::Episode
            && let Some(position) = self.resumed_at(&song)?
        {
            body["position_ms"] = json!(position);
        }

        self.on_the_device(|device| {
            self.asker.send(
                ProviderOp::Playback,
                Method::Put,
                PLAY,
                &[("device_id", device)],
                Some(body.clone()),
                MODIFY,
            )
        })
        .map(drop)
    }

    fn resumed_at(&self, episode: &SpotifyUri) -> Result<Option<u64>> {
        let read: Result<Episode> = self.asker.get(
            ProviderOp::Playback,
            &format!("episodes/{}", episode.id),
            &[],
        );

        match read {
            Ok(Episode {
                resume_point: Some(point),
            }) => Ok((!point.fully_played && point.resume_position_ms > 0)
                .then_some(point.resume_position_ms)),
            Ok(Episode { resume_point: None }) | Err(Error::Refused { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn on_the_device(
        &self,
        write: impl Fn(&str) -> Result<Option<Value>>,
    ) -> Result<Option<Value>> {
        self.asker.requiring(MODIFY, ProviderOp::Playback)?;

        match write(&self.device_id()?) {
            Err(Error::NotOffered { .. }) => {
                *self.device.lock() = None;
                match write(&self.device_id()?) {
                    Err(Error::NotOffered { .. }) => Err(self.not_paired()),
                    answered => answered,
                }
            }

            answered => answered,
        }
    }
}

impl Spotify {
    pub fn played(&self, what: &Named, from: Option<&Id>) -> Result<()> {
        let connect = self.connect.as_ref().ok_or_else(|| Error::NotPaired {
            provider: self.source.clone(),
        })?;

        match what {
            Named::Mix(mix) if Shelf::of(mix).is_some() => {
                let songs: Vec<Id> = self
                    .mix(mix)?
                    .songs
                    .into_iter()
                    .map(|song| song.id)
                    .collect();
                let begun = match from {
                    Some(from) => songs
                        .iter()
                        .position(|song| song == from)
                        .ok_or_else(|| not_offered(&self.source, ProviderOp::Control))?,
                    None => 0,
                };

                connect.play_songs(&songs[begun..])
            }

            _ => connect.play(what, from),
        }
    }
}
