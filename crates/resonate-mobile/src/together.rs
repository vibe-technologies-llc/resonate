use std::{
    io::{self, SeekFrom},
    sync::Arc,
    time::Duration,
};

use parking_lot::Mutex;
use resonate_codec::{FormatHint, Hinting, MediaStream, Sources};
use resonate_core::{MediaLocation, QueueStamp, Recording, Resumable, Span, ZoneId};
use resonate_engine::{Command, Moment, Placement, Player, QueueItem, Seat, Sounding, TakenUp};
use resonate_providers::{PlaysInPlace, found_exactly};
use resonate_sync::{
    DeviceId, HOSTED_SERVER, LocalPlaylistId,
    party::{
        Going, Mine, Party, PartyChat, PartyCopy, PartyCut, PartyFetched, PartyFinder,
        PartyFollowed, PartyHanding, PartyOpened, PartyReach, PartyReaction, PartySeat,
        PartyServed, PartySettings, PartySong, PartyStreamed, PartyWantingASong, RequestId,
        SeatHeard, SeatTakenUp, SittingOut, Standing, extension_of_media_type,
        known_where_they_moved,
    },
    shared::{Invited, MemberId, SharedShown, SharedStanding, invitation_in},
};
use rusqlite::OptionalExtension;

use crate::{
    Error, MobilePlayer, Result,
    catalog::Catalog,
    documents::{document_uri, location},
    error::SyncOp,
    party_streamed::{self, PartyStreaming, StreamedHere},
    served,
    sync::{RECORDING_COLUMNS, Resolving, recording_at},
};

const SONGS_TOLD_AHEAD: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum InvitationKind {
    Playlist,
    Party,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct TogetherPerson {
    pub id: Vec<u8>,
    pub name: String,
    pub is_me: bool,
    pub is_host: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SharedPlaylistReach {
    Waiting,
    Reached,
    Unreached,
    ServerTooOld,
    TurnedAway,
    NoServer,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SharedPlaylist {
    pub playlist: Option<u64>,
    pub name: String,
    pub may_edit: bool,
    pub edit_link: Option<String>,
    pub follow_link: String,
    pub people: Vec<TogetherPerson>,
    pub not_held: Vec<String>,
    pub reach: SharedPlaylistReach,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PartyConnection {
    Connecting,
    Here,
    Reconnecting,
    Ended,
    HandedOver,
    NoSuchParty,
    TurnedAway,
    ServerTooOld,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PartyFollowing {
    WaitingForTheHost,
    Finding,
    NotHeld,
    CannotStartMidSong,
    SatOut,
    HostPaused,
    InStep,
    InStepStreamed,
    InStepStreamedFromAGuest,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PartyRequest {
    pub id: Vec<u8>,
    pub title: String,
    pub artist: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PartyReactionKind {
    Love,
    Fire,
    Laugh,
    Clap,
    Dance,
    Wow,
}

impl PartyReactionKind {
    const fn said(self) -> PartyReaction {
        match self {
            Self::Love => PartyReaction::Love,
            Self::Fire => PartyReaction::Fire,
            Self::Laugh => PartyReaction::Laugh,
            Self::Clap => PartyReaction::Clap,
            Self::Dance => PartyReaction::Dance,
            Self::Wow => PartyReaction::Wow,
        }
    }

    const fn heard(reaction: PartyReaction) -> Self {
        match reaction {
            PartyReaction::Love => Self::Love,
            PartyReaction::Fire => Self::Fire,
            PartyReaction::Laugh => Self::Laugh,
            PartyReaction::Clap => Self::Clap,
            PartyReaction::Dance => Self::Dance,
            PartyReaction::Wow => Self::Wow,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PartySaying {
    Words { text: String },
    Reaction { reaction: PartyReactionKind },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PartyChatLine {
    pub id: u64,
    pub name: String,
    pub is_me: bool,
    pub saying: PartySaying,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PartyHandingOver {
    Handing { name: String },
    NotTaken { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ListeningParty {
    pub hosting: bool,
    pub link: String,
    pub connection: PartyConnection,
    pub people: Vec<TogetherPerson>,
    pub following: PartyFollowing,
    pub song: Option<PartyRequest>,
    pub requests: Vec<PartyRequest>,
    pub round_trip_ms: Option<u64>,
    pub apart: Option<PartyClockApart>,
    pub chat: Vec<PartyChatLine>,
    pub handing: Option<PartyHandingOver>,
    pub streamed_by: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PartyClockApart {
    pub nanos: i64,
    pub corrected: bool,
}

fn following_of(followed: &PartyFollowed) -> PartyFollowing {
    match followed.standing {
        Standing::WaitingForTheHost => PartyFollowing::WaitingForTheHost,
        Standing::Finding => PartyFollowing::Finding,
        Standing::SittingOut(SittingOut::NotHeld) => PartyFollowing::NotHeld,
        Standing::SittingOut(SittingOut::CannotStartMidSong) => PartyFollowing::CannotStartMidSong,
        Standing::SittingOut(SittingOut::AskedTo) => PartyFollowing::SatOut,
        Standing::HostPaused => PartyFollowing::HostPaused,
        Standing::InStep => match followed.streamed {
            None => PartyFollowing::InStep,
            Some(PartyCopy::OfTheHost) => PartyFollowing::InStepStreamed,
            Some(PartyCopy::OfAGuest { .. }) => PartyFollowing::InStepStreamedFromAGuest,
        },
    }
}

fn streamed_by(followed: &PartyFollowed) -> Option<String> {
    match &followed.streamed {
        Some(PartyCopy::OfAGuest { name }) if followed.standing == Standing::InStep => name.clone(),
        Some(PartyCopy::OfAGuest { .. } | PartyCopy::OfTheHost) | None => None,
    }
}

#[derive(Default)]
pub(crate) struct Together {
    party: Mutex<Option<Room>>,
    streaming: Arc<PartyStreaming>,
    pub(crate) staged: Mutex<Option<ListeningParty>>,
}

impl Together {
    pub(crate) fn playing_from(
        &self,
        sources: Sources,
        hinting: Option<Arc<dyn Hinting>>,
    ) -> Sources {
        self.streaming.playing_from(sources, hinting)
    }

    pub(crate) fn streamed_track(&self, item: &QueueItem) -> crate::Track {
        self.streaming.track_of(item)
    }

    pub(crate) fn streaming(&self) -> &Arc<PartyStreaming> {
        &self.streaming
    }
}

struct Room {
    going: Going,
    _streamed: StreamedHere,
    zone: ZoneId,
    player: Arc<Player>,
    finder: Arc<Finder>,
}

struct UpNextCache {
    queue_revision: u64,
    position: Option<usize>,
    catalog_revision: u64,
    songs: (Option<PartySong>, Vec<PartySong>),
}

struct PhoneSeat {
    seat: Seat,
    catalog: Arc<Catalog>,
    served: Arc<served::Served>,
    sources: Arc<Sources>,
    up_next: Mutex<Option<UpNextCache>>,
}

struct ServedHere {
    sources: Arc<Sources>,
    location: MediaLocation,
    cut: Option<PartyCut>,
    open: Mutex<Option<Box<dyn MediaStream>>>,
}

impl ServedHere {
    fn with_the_stream<T>(
        &self,
        reading: impl FnOnce(&mut dyn MediaStream) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut open = self.open.lock();

        if open.is_none() {
            let media = self
                .sources
                .open(&self.location)
                .map_err(io::Error::other)?;

            *open = Some(media.stream);
        }

        let stream = open
            .as_mut()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;

        reading(stream.as_mut()).inspect_err(|_| {
            *open = None;
        })
    }
}

impl PartyServed for ServedHere {
    fn size(&self) -> io::Result<u64> {
        self.with_the_stream(|stream| {
            stream
                .byte_len()
                .ok_or_else(|| io::Error::from(io::ErrorKind::Unsupported))
        })
    }

    fn extension(&self) -> Option<String> {
        self.location.extension().map(str::to_owned)
    }

    fn read_at(&self, offset: u64, into: &mut [u8]) -> io::Result<usize> {
        self.with_the_stream(|stream| {
            stream.seek(SeekFrom::Start(offset))?;
            stream.read(into)
        })
    }

    fn cut(&self) -> Option<PartyCut> {
        self.cut
    }
}

fn extension_hinted(hint: &FormatHint) -> Option<String> {
    match hint {
        FormatHint::Extension(extension) => Some(extension.to_string()),
        FormatHint::MediaType(media_type) => extension_of_media_type(media_type),
    }
}

fn fetched_from(
    sources: Arc<Sources>,
    location: MediaLocation,
    cut: Option<PartyCut>,
) -> PartyFetched {
    PartyFetched::of(location.extension().map(str::to_owned), cut, move || {
        let media = sources.open(&location).map_err(io::Error::other)?;

        Ok(PartyOpened {
            size: media.stream.byte_len(),
            seekable: media.stream.is_seekable(),
            extension: media.hint.as_ref().and_then(extension_hinted),
            reader: Box::new(media.stream),
        })
    })
}

struct Finder {
    resolve: Resolving,
    services: Vec<Arc<dyn PlaysInPlace>>,
    streaming: Arc<PartyStreaming>,
}

#[uniffi::export]
pub fn invitation_kind(text: String) -> Option<InvitationKind> {
    invitation_in(&text).map(|invitation| match invitation.to {
        Invited::Playlist => InvitationKind::Playlist,
        Invited::Party => InvitationKind::Party,
    })
}

fn song_of(
    catalog: &Catalog,
    served: &served::Served,
    location: &MediaLocation,
    span: Option<resonate_core::FrameSpan>,
) -> Option<PartySong> {
    let row = QueueStamp::of([(location, span)]).value();

    if served::Served::names(location) {
        let known = served.song_at(location);

        return Some(PartySong {
            row,
            recording: Recording {
                mbid: None,
                title: known.title,
                artist: known.artist.unwrap_or_default(),
                album: known.album.unwrap_or_default(),
                length: known.duration_ms.map(Duration::from_millis),
            },
            isrc: None,
        });
    }

    let stored = document_uri(location).ok()?;
    let recording = catalog
        .0
        .lock()
        .query_row(
            &format!("SELECT {RECORDING_COLUMNS} FROM documents d WHERE d.uri = ?1"),
            [stored],
            |held| recording_at(held, 0),
        )
        .optional()
        .ok()
        .flatten()?;

    Some(PartySong {
        row,
        recording,
        isrc: None,
    })
}

fn stamps_of(moved: &[(QueueStamp, QueueStamp)]) -> Vec<(u64, u64)> {
    moved
        .iter()
        .map(|(from, to)| (from.value(), to.value()))
        .collect()
}

const fn as_the_party_reads(taken: TakenUp) -> SeatTakenUp {
    match taken {
        TakenUp::InStep => SeatTakenUp::InStep,
        TakenUp::Queued => SeatTakenUp::Queued,
        TakenUp::Untouched => SeatTakenUp::Untouched,
    }
}

impl PartySeat for PhoneSeat {
    type Row = Resumable;

    fn heard(&self) -> SeatHeard {
        let heard = self.seat.heard();

        SeatHeard {
            mine: match heard.sounding {
                Sounding::Playing => Mine::Playing,
                Sounding::Paused => Mine::Paused,
                Sounding::Stopped => Mine::Stopped,
            },
            row: heard.row.map(QueueStamp::value),
            position_nanos: heard.position.map(Seat::nanos_of),
            at_nanos: heard.at.nanos(),
            coarse: heard.holds_seconds_downstream,
        }
    }

    fn stamp_of(&self, row: &Resumable) -> u64 {
        Seat::stamp_of(row).value()
    }

    fn songs_up_next(&self) -> (Option<PartySong>, Vec<PartySong>) {
        let player = self.seat.player();
        let state = player.state();
        let queued = player.queued();
        let catalog_revision = self.catalog.revision();

        if let Some(cached) = self.up_next.lock().as_ref()
            && cached.queue_revision == queued.revision
            && cached.position == state.queue_position
            && cached.catalog_revision == catalog_revision
        {
            return cached.songs.clone();
        }

        let Some(at) = state.queue_position else {
            let empty = (None, Vec::new());

            *self.up_next.lock() = Some(UpNextCache {
                queue_revision: queued.revision,
                position: None,
                catalog_revision,
                songs: empty.clone(),
            });
            return empty;
        };

        let song = queued
            .rows
            .get(at)
            .and_then(|item| song_of(&self.catalog, &self.served, &item.location, item.span));
        let next = (at + 1..at + 1 + SONGS_TOLD_AHEAD)
            .filter_map(|row| queued.rows.get(row))
            .filter_map(|item| song_of(&self.catalog, &self.served, &item.location, item.span))
            .collect();

        let songs = (song, next);

        *self.up_next.lock() = Some(UpNextCache {
            queue_revision: queued.revision,
            position: Some(at),
            catalog_revision,
            songs: songs.clone(),
        });
        songs
    }

    fn moved(&self) -> Vec<(u64, u64)> {
        stamps_of(&self.seat.take_the_moves())
    }

    fn added_here(&self, known: &[u64]) -> Vec<PartySong> {
        let player = self.seat.player();
        let queued = player.queued();
        let known = known_where_they_moved(known, &stamps_of(&self.seat.moves_seen()));
        let mut added = Vec::new();

        for (row, item) in queued.rows.iter().enumerate().rev() {
            let stamp = QueueStamp::of([(&item.location, item.span)]).value();

            if known.contains(&stamp) {
                continue;
            }

            if let Some(song) = song_of(&self.catalog, &self.served, &item.location, item.span) {
                added.push(song);
            }

            if let Err(error) = player.send(Command::Remove(Span::one(row))) {
                tracing::warn!(%error, "a song added during a party was left in the queue");
            }
        }

        added
    }

    fn take_up(&self, rows: &[Resumable], position: u64, at: u64, sounding: bool) -> SeatTakenUp {
        self.seat
            .take_up(
                rows,
                Duration::from_nanos(position),
                Moment::from_nanos(at),
                sounding,
            )
            .map_or_else(
                |error| {
                    tracing::debug!(%error, "a party's song did not start here");
                    SeatTakenUp::Untouched
                },
                as_the_party_reads,
            )
    }

    fn keep_ahead(&self, rows: &[Resumable]) -> bool {
        self.seat
            .keep_ahead(rows)
            .inspect_err(|error| tracing::debug!(%error, "a party's queue ahead was not kept"))
            .unwrap_or(false)
    }

    fn nudge(&self, position: u64, at: u64) {
        let nudged = self
            .seat
            .nudge(Duration::from_nanos(position), Moment::from_nanos(at));

        if let Err(error) = nudged {
            tracing::debug!(%error, "a party could not move back into step");
        }
    }

    fn seek(&self, to: u64) {
        if let Err(error) = self.seat.seek(Duration::from_nanos(to)) {
            tracing::debug!(%error, "a party could not seek to its host");
        }
    }

    fn pause(&self) {
        if let Err(error) = self.seat.pause() {
            tracing::debug!(%error, "a party could not pause");
        }
    }

    fn play(&self) {
        if let Err(error) = self.seat.play() {
            tracing::debug!(%error, "a party could not play");
        }
    }

    fn put_back(&self) {
        if let Err(error) = self.seat.put_back() {
            tracing::warn!(%error, "the queue from before a party was not put back");
        }
    }

    fn served(&self, row: u64) -> Option<Arc<dyn PartyServed>> {
        let queued = self.seat.player().queued();
        let item = queued
            .rows
            .iter()
            .find(|item| QueueStamp::of([(&item.location, item.span)]).value() == row)?;
        let cut = item.span.map(|span| PartyCut::of(&item.location, span));

        if self.sources.kept_on_this_device(&item.location) {
            return Some(Arc::new(ServedHere {
                sources: Arc::clone(&self.sources),
                location: item.location.clone(),
                cut,
                open: Mutex::new(None),
            }));
        }

        if party_streamed::names(&item.location) {
            return None;
        }

        Some(Arc::new(fetched_from(
            Arc::clone(&self.sources),
            item.location.clone(),
            cut,
        )))
    }
}

impl PartyFinder for Finder {
    type Row = Resumable;

    fn found(&self, song: &PartySong) -> Option<Resumable> {
        let anywhere = Recording {
            album: String::new(),
            ..song.recording.clone()
        };
        let held = (self.resolve)(&song.recording).or_else(|| (self.resolve)(&anywhere));

        if let Some(uri) = held
            && let Ok(location) = location(&uri)
        {
            return Some(Resumable {
                location,
                span: None,
                held: None,
            });
        }

        found_exactly(&self.services, &song.recording).map(|location| Resumable {
            location,
            span: None,
            held: None,
        })
    }

    fn streamed(&self, song: &PartySong, streamed: PartyStreamed) -> Option<Resumable> {
        let span = streamed.span();

        self.streaming
            .queued(song, streamed)
            .map(|location| Resumable {
                location,
                span,
                held: None,
            })
    }
}

fn people_of(list: &SharedShown) -> Vec<TogetherPerson> {
    list.people
        .iter()
        .map(|person| TogetherPerson {
            id: person.member.0.to_vec(),
            name: person.name.clone(),
            is_me: person.me,
            is_host: false,
        })
        .collect()
}

fn shared_of(list: SharedShown) -> SharedPlaylist {
    let people = people_of(&list);

    SharedPlaylist {
        playlist: list.at.map(|at| at.id.cast_unsigned()),
        name: list.name,
        may_edit: list.may_edit,
        edit_link: list.invites.edit_page.or(list.invites.edit),
        follow_link: list.invites.view_page.unwrap_or(list.invites.view),
        people,
        not_held: list
            .unheld
            .into_iter()
            .map(|recording| recording.title)
            .collect(),
        reach: match list.standing {
            SharedStanding::Waiting => SharedPlaylistReach::Waiting,
            SharedStanding::Reached => SharedPlaylistReach::Reached,
            SharedStanding::Unreached => SharedPlaylistReach::Unreached,
            SharedStanding::ServerTooOld => SharedPlaylistReach::ServerTooOld,
            SharedStanding::TurnedAway(_) => SharedPlaylistReach::TurnedAway,
            SharedStanding::NoServer => SharedPlaylistReach::NoServer,
        },
    }
}

fn request_named(asked_for: &[PartyWantingASong], request: RequestId) -> Option<PartyWantingASong> {
    asked_for
        .iter()
        .find(|asked| asked.id() == request)
        .cloned()
}

fn member_from(bytes: &[u8]) -> Option<[u8; 16]> {
    bytes.try_into().ok()
}

#[uniffi::export]
impl MobilePlayer {
    pub fn shared_playlists(&self) -> Vec<SharedPlaylist> {
        self.syncing
            .shared()
            .map(|shared| shared.shown().into_iter().map(shared_of).collect())
            .unwrap_or_default()
    }

    pub fn share_playlist(&self, id: u64) -> Result<SharedPlaylist> {
        let shared = self.syncing.shared().ok_or(Error::SyncOff)?;
        let at = self.synced_playlist(id)?;

        shared
            .share(at)
            .map_err(|source| Error::sync(SyncOp::Start, source))?;

        self.a_shared_list_at(at).ok_or(Error::UnknownPlaylist)
    }

    pub fn invitation_naming_another_server(&self, text: String) -> Option<String> {
        let invitation = invitation_in(&text).filter(|one| one.to == Invited::Playlist)?;

        invitation
            .naming_a_server_other_than(&self.own_server())
            .map(str::to_owned)
    }

    pub fn accept_invitation(&self, text: String) -> Result<Option<InvitationKind>> {
        let Some(invitation) = invitation_in(&text) else {
            return Ok(None);
        };

        match invitation.to {
            Invited::Playlist => {
                let shared = self.syncing.shared().ok_or(Error::SyncOff)?;

                shared
                    .join(&invitation.code, invitation.server)
                    .map_err(|source| Error::sync(SyncOp::Start, source))?;

                Ok(Some(InvitationKind::Playlist))
            }

            Invited::Party => {
                self.party_join(&invitation.code, invitation.server)?;

                Ok(Some(InvitationKind::Party))
            }
        }
    }

    pub fn shared_leave(&self, id: u64) -> Result<()> {
        let (shared, list) = self.a_list_held(id)?;

        shared
            .leave(list.space)
            .map_err(|source| Error::sync(SyncOp::Forget, source))
    }

    pub fn shared_reset(&self, id: u64, removing: Option<Vec<u8>>) -> Result<SharedPlaylist> {
        let (shared, list) = self.a_list_held(id)?;
        let removing = removing.as_deref().and_then(member_from).map(MemberId);

        shared
            .reset(list.space, removing)
            .map_err(|source| Error::sync(SyncOp::Start, source))?;

        let at = self.synced_playlist(id)?;

        self.a_shared_list_at(at).ok_or(Error::UnknownPlaylist)
    }

    pub fn shared_watch(&self, id: Option<u64>) {
        let Some(shared) = self.syncing.shared() else {
            return;
        };
        let space = id
            .and_then(|id| self.a_list_held(id).ok())
            .map(|(_, list)| list.space);

        shared.watch(space);
    }

    pub fn together_server(&self, server: String) {
        let server = server.trim();

        *self.syncing.chosen_server.lock() = (!server.is_empty()).then(|| server.to_owned());
    }

    pub fn together_named(&self, name: String) {
        *self.syncing.shared_name.lock() = name.clone();

        if let Some(shared) = self.syncing.shared() {
            shared.named(name.clone());
        }

        if let Some(room) = self.together.party.lock().as_ref() {
            room.going.party().named(name);
        }
    }

    pub fn party_begin(&self) -> Result<ListeningParty> {
        let settings = self.party_settings(None)?;
        let party = Party::host(settings).map_err(|source| Error::sync(SyncOp::Start, source))?;

        self.party_seated(party)?;

        self.party_shown().ok_or(Error::SyncOff)
    }

    pub fn party_leave(&self) {
        let room = self.together.party.lock().take();

        drop(room);
    }

    pub fn party_shown(&self) -> Option<ListeningParty> {
        if let Some(staged) = self.together.staged.lock().clone() {
            return Some(staged);
        }

        let guard = self.together.party.lock();
        let room = guard.as_ref()?;
        let shown = room.going.shown();
        let followed = room.going.followed();
        let me = shown.me;
        let handing = shown.handing.map(|handing| {
            let name_of = |member: DeviceId| {
                shown
                    .people
                    .iter()
                    .find(|person| person.member == member)
                    .map(|person| person.name.clone())
                    .unwrap_or_default()
            };
            match handing {
                PartyHanding::To(member) => PartyHandingOver::Handing {
                    name: name_of(member),
                },
                PartyHanding::NotTaken(member) => PartyHandingOver::NotTaken {
                    name: name_of(member),
                },
            }
        });

        Some(ListeningParty {
            hosting: shown.hosting,
            link: shown.page.unwrap_or(shown.link),
            connection: match shown.reach {
                PartyReach::Connecting => PartyConnection::Connecting,
                PartyReach::Here => PartyConnection::Here,
                PartyReach::Reconnecting => PartyConnection::Reconnecting,
                PartyReach::Ended => PartyConnection::Ended,
                PartyReach::HandedOver => PartyConnection::HandedOver,
                PartyReach::NoSuchParty => PartyConnection::NoSuchParty,
                PartyReach::TurnedAway => PartyConnection::TurnedAway,
                PartyReach::ServerTooOld => PartyConnection::ServerTooOld,
            },
            people: shown
                .people
                .into_iter()
                .map(|person| TogetherPerson {
                    id: person.member.0.to_vec(),
                    name: person.name,
                    is_me: person.me,
                    is_host: person.host,
                })
                .collect(),
            following: following_of(&followed),
            song: shown.now.and_then(|now| now.song).map(|song| PartyRequest {
                id: song.row.to_be_bytes().to_vec(),
                title: song.recording.title,
                artist: song.recording.artist,
            }),
            requests: shown
                .asked_for
                .into_iter()
                .map(|asked| PartyRequest {
                    id: asked.id().to_bytes().to_vec(),
                    title: asked.song.recording.title,
                    artist: asked.song.recording.artist,
                })
                .collect(),
            round_trip_ms: shown
                .round_trip
                .map(|trip| u64::try_from(trip.as_millis()).unwrap_or(u64::MAX)),
            apart: shown.apart.map(|apart| PartyClockApart {
                nanos: apart.nanos,
                corrected: apart.corrected,
            }),
            handing,
            streamed_by: streamed_by(&followed),
            chat: shown
                .chat
                .into_iter()
                .map(|line| PartyChatLine {
                    id: line.id,
                    name: line.name,
                    is_me: line.from == me,
                    saying: match line.chat {
                        PartyChat::Words(text) => PartySaying::Words { text },
                        PartyChat::Reaction(reaction) => PartySaying::Reaction {
                            reaction: PartyReactionKind::heard(reaction),
                        },
                    },
                })
                .collect(),
        })
    }

    pub fn party_say(&self, words: String) {
        let Some(chat) = PartyChat::words(&words) else {
            return;
        };

        if let Some(room) = self.together.party.lock().as_ref() {
            room.going.party().say(chat);
        }
    }

    pub fn party_react(&self, reaction: PartyReactionKind) {
        if let Some(room) = self.together.party.lock().as_ref() {
            room.going.party().say(PartyChat::Reaction(reaction.said()));
        }
    }

    pub fn party_turn_out(&self, person: Vec<u8>) {
        let Some(member) = member_from(&person) else {
            return;
        };

        if let Some(room) = self.together.party.lock().as_ref() {
            room.going.party().turn_out(DeviceId(member));
        }
    }

    pub fn party_hand_over(&self, person: Vec<u8>) {
        let Some(member) = member_from(&person) else {
            return;
        };

        if let Some(room) = self.together.party.lock().as_ref() {
            room.going.party().hand_over(DeviceId(member));
        }
    }

    pub fn party_play_next(&self, request: Vec<u8>) -> bool {
        let Some(request) = RequestId::from_bytes(&request) else {
            return false;
        };
        let Some((party, player, finder, asked)) =
            self.together.party.lock().as_ref().and_then(|room| {
                let asked = request_named(&room.going.shown().asked_for, request)?;

                Some((
                    Arc::clone(room.going.party()),
                    Arc::clone(&room.player),
                    Arc::clone(&room.finder),
                    asked,
                ))
            })
        else {
            return false;
        };

        let Some(_claim) = party.claim_a_request(&asked) else {
            return true;
        };
        let Some(row) = finder.found(&asked.song) else {
            return false;
        };
        let queued = player.queued();
        let id = resonate_engine::unclaimed_id(queued.rows.iter().map(AsRef::as_ref));

        let placed = player.send(Command::Insert {
            items: vec![QueueItem {
                id,
                location: row.location,
                span: row.span,
            }],
            at: Placement::Next,
            play: false,
        });

        party.take_a_request(asked);

        placed.is_ok()
    }

    pub fn party_pass_over(&self, request: Vec<u8>) {
        let Some(request) = RequestId::from_bytes(&request) else {
            return;
        };

        if let Some(room) = self.together.party.lock().as_ref()
            && let Some(asked) = request_named(&room.going.shown().asked_for, request)
        {
            room.going.party().take_a_request(asked);
        }
    }
}

impl MobilePlayer {
    fn a_shared_list_at(&self, at: LocalPlaylistId) -> Option<SharedPlaylist> {
        self.syncing
            .shared()?
            .shown()
            .into_iter()
            .find(|list| list.at == Some(at))
            .map(shared_of)
    }

    fn a_list_held(&self, id: u64) -> Result<(Arc<resonate_sync::shared::Shared>, SharedShown)> {
        let shared = self.syncing.shared().ok_or(Error::SyncOff)?;
        let at = self.synced_playlist(id)?;

        let list = shared
            .shown()
            .into_iter()
            .find(|list| list.at == Some(at))
            .ok_or(Error::UnknownPlaylist)?;

        Ok((shared, list))
    }

    fn own_server(&self) -> String {
        self.syncing
            .server()
            .or_else(|| self.syncing.chosen_server.lock().clone())
            .unwrap_or_else(|| HOSTED_SERVER.to_owned())
    }

    pub(crate) fn party_settings(&self, server: Option<String>) -> Result<PartySettings> {
        self.require_online()?;

        let server = server.unwrap_or_else(|| self.own_server());

        Ok(PartySettings {
            server,
            trusted: self.syncing.reaching.lock().trusted.clone(),
            name: self.syncing.shared_name.lock().clone(),
            now_nanos: Arc::new(|| Moment::now().nanos()),
            time_server: Some(resonate_core::PARTY_TIME_SERVER.to_owned()),
        })
    }

    fn party_join(&self, code: &str, server: Option<String>) -> Result<()> {
        let settings = self.party_settings(server)?;
        let party =
            Party::join(settings, code).map_err(|source| Error::sync(SyncOp::Start, source))?;

        self.party_seated(party)
    }

    fn party_seated(&self, party: Party) -> Result<()> {
        self.party_leave();

        party.learn_the_public_address_from(self.syncing.reaching.lock().stun.clone());

        let zone = self.playing.shown();
        let player = self.playing.player_of(zone)?;
        let seat = PhoneSeat {
            seat: Seat::on(Arc::clone(&player)),
            catalog: Arc::clone(&self.catalog),
            served: Arc::clone(&self.served),
            sources: Arc::clone(&self.sources),
            up_next: Mutex::new(None),
        };
        let finder = Arc::new(Finder {
            resolve: self.syncing.resolver(),
            services: self.served.playing_services(),
            streaming: Arc::clone(&self.together.streaming),
        });
        let streamed = self.together.streaming.begun();

        let going = Going::begin(party, seat, Arc::clone(&finder))
            .map_err(|source| Error::sync(SyncOp::Start, source))?;

        *self.together.party.lock() = Some(Room {
            going,
            _streamed: streamed,
            zone,
            player,
            finder,
        });

        Ok(())
    }

    pub(crate) fn party_left_on(&self, zone: ZoneId) {
        let left = self.together.party.lock().take_if(|room| room.zone == zone);

        drop(left);
    }

    pub(crate) fn party_seated_on(&self, zone: ZoneId) -> bool {
        self.together
            .party
            .lock()
            .as_ref()
            .is_some_and(|room| room.zone == zone)
    }

    pub(crate) fn party_following(&self, zone: ZoneId) -> bool {
        self.together
            .party
            .lock()
            .as_ref()
            .is_some_and(|room| room.zone == zone && !room.going.shown().hosting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_heard_from_another_guests_copy_is_said_to_be_theirs_by_name_where_the_room_names_them()
     {
        let followed = |standing: Standing, streamed: Option<PartyCopy>| PartyFollowed {
            standing,
            song: None,
            streamed,
        };
        let named = followed(
            Standing::InStep,
            Some(PartyCopy::OfAGuest {
                name: Some("Ada".to_owned()),
            }),
        );
        let nameless = followed(Standing::InStep, Some(PartyCopy::OfAGuest { name: None }));
        let the_hosts = followed(Standing::InStep, Some(PartyCopy::OfTheHost));
        let paused = followed(
            Standing::HostPaused,
            Some(PartyCopy::OfAGuest {
                name: Some("Ada".to_owned()),
            }),
        );

        assert_eq!(
            (following_of(&named), streamed_by(&named)),
            (
                PartyFollowing::InStepStreamedFromAGuest,
                Some("Ada".to_owned())
            )
        );
        assert_eq!(
            (following_of(&nameless), streamed_by(&nameless)),
            (PartyFollowing::InStepStreamedFromAGuest, None)
        );
        assert_eq!(
            (following_of(&the_hosts), streamed_by(&the_hosts)),
            (PartyFollowing::InStepStreamed, None)
        );
        assert_eq!(
            (following_of(&paused), streamed_by(&paused)),
            (PartyFollowing::HostPaused, None)
        );
    }

    #[test]
    fn a_pasted_invitation_is_told_apart_from_anything_else() {
        assert_eq!(
            invitation_kind("resonate://shared/E-ABCDE".to_owned()),
            Some(InvitationKind::Playlist)
        );
        assert_eq!(
            invitation_kind("https://resonate.tecnio.dev/p/#ABCDE".to_owned()),
            Some(InvitationKind::Party)
        );
        assert_eq!(invitation_kind("love song".to_owned()), None);
    }

    #[test]
    fn a_shared_list_naming_a_server_other_than_the_phones_own_is_told_with_that_server() {
        let phone = crate::playlists::tests::player();
        let stranger = "resonate://shared/E-ABCDE?server=wss%3A%2F%2Fstranger.example%2F";
        let ask = |text: &str| phone.invitation_naming_another_server(text.to_owned());

        assert_eq!(ask("resonate://shared/E-ABCDE"), None);
        assert_eq!(ask("https://resonate.tecnio.dev/s/#E-ABCDE"), None);
        assert_eq!(ask(stranger), Some("wss://stranger.example/".to_owned()));
        assert_eq!(
            ask("resonate://party/ABCDE?server=wss%3A%2F%2Fstranger.example%2F"),
            None
        );

        phone.together_server("wss://stranger.example".to_owned());

        assert_eq!(ask(stranger), None);
    }

    #[test]
    fn a_party_is_refused_while_online_is_off() {
        let phone = crate::playlists::tests::player();

        phone.configure_online(false);

        assert!(matches!(phone.party_begin(), Err(Error::OnlineOff)));
        assert!(phone.party_shown().is_none());
    }

    #[test]
    fn a_party_refused_for_online_being_off_says_where_to_turn_it_on_as_a_sentence() {
        let phone = crate::playlists::tests::player();

        phone.configure_online(false);

        let said = phone.party_begin().expect_err("refused").to_string();

        assert_eq!(
            said,
            "Online features are switched off. Turn them on in Settings."
        );
        assert_eq!(
            Error::SyncOff.to_string(),
            "Device sync is switched off. Turn it on in Devices."
        );
    }

    #[test]
    fn a_party_reaches_the_server_chosen_even_while_sync_has_never_run() {
        let phone = crate::playlists::tests::player();

        phone.configure_online(true);

        let hosted = phone.party_settings(None).expect("settings").server;

        phone.together_server(" https://mine.example/ ".to_owned());

        assert_eq!(
            phone.party_settings(None).expect("settings").server,
            "https://mine.example/"
        );
        assert_eq!(
            phone
                .party_settings(Some("https://invited.example/".to_owned()))
                .expect("settings")
                .server,
            "https://invited.example/"
        );

        phone.together_server("  ".to_owned());

        assert_eq!(phone.party_settings(None).expect("settings").server, hosted);
    }

    #[test]
    fn a_document_whose_uri_holds_an_escape_is_named_to_the_party_by_its_catalog_row() {
        let phone = crate::playlists::tests::player();
        let granted = "content://com.android.externalstorage.documents/document/primary%3AMusic%2FSlow%20Water.flac";

        phone
            .catalog
            .upsert(crate::Track {
                uri: granted.to_owned(),
                name: "Slow Water.flac".to_owned(),
                title: "Slow Water".to_owned(),
                artist: "Example Band".to_owned(),
                ..crate::Track::default()
            })
            .expect("a document");

        let queued = location(granted).expect("a location");
        let song = song_of(&phone.catalog, &phone.served, &queued, None).expect("a song named");

        assert_eq!(song.recording.title, "Slow Water");
        assert_eq!(song.recording.artist, "Example Band");
    }

    fn a_party_nowhere_reached() -> PartySettings {
        PartySettings {
            server: "ws://127.0.0.1:9".to_owned(),
            trusted: None,
            name: String::new(),
            now_nanos: Arc::new(|| Moment::now().nanos()),
            time_server: None,
        }
    }

    #[test]
    fn a_zone_taken_away_from_under_a_party_leaves_it_and_a_zone_added_after_follows_nothing() {
        let harness = crate::harness::Harness::new();
        let host = Party::host(a_party_nowhere_reached()).expect("a host");
        let guest = Party::join(a_party_nowhere_reached(), &host.shown().code).expect("a guest");

        let study = harness
            .player
            .zone_added("Study", 0, String::new())
            .expect("a second zone");

        harness
            .player
            .show_zone(study.id.get())
            .expect("the study shown");
        harness.player.party_seated(guest).expect("seated");

        assert!(harness.player.party_following(study.id));

        harness
            .player
            .remove_zone(study.id.get())
            .expect("the study taken away");

        let kitchen = harness
            .player
            .zone_added("Kitchen", 0, String::new())
            .expect("another zone");

        assert_eq!(kitchen.id, study.id);
        assert!(harness.player.party_shown().is_none());
        assert!(!harness.player.party_following(kitchen.id));
    }

    #[test]
    fn a_seat_holds_its_zones_speed_and_the_snapshot_says_a_party_holds_it() {
        let harness = crate::harness::Harness::new();
        let host = Party::host(a_party_nowhere_reached()).expect("a host");

        harness.player.set_speed(1.5).expect("a speed chosen");
        harness.player.party_seated(host).expect("seated");

        let held = harness.settled(|snapshot| snapshot.speed_held.is_some());

        harness.player.party_leave();

        let free = harness.settled(|snapshot| snapshot.speed_held.is_none());

        assert_eq!(held.speed_held, Some(crate::pacing::SpeedHold::Party));
        assert_eq!((held.speed, held.speed_heard), (1.5, 1.0));
        assert_eq!((free.speed, free.speed_heard), (1.5, 1.5));
    }

    #[test]
    fn a_zone_taken_away_beside_a_party_leaves_the_party_where_it_is() {
        let harness = crate::harness::Harness::new();
        let host = Party::host(a_party_nowhere_reached()).expect("a host");

        let study = harness
            .player
            .zone_added("Study", 0, String::new())
            .expect("a second zone");

        harness.player.party_seated(host).expect("seated");
        harness
            .player
            .remove_zone(study.id.get())
            .expect("the study taken away");

        assert!(harness.player.party_shown().is_some());
    }

    fn a_document(uri: &str) -> Resumable {
        Resumable {
            location: location(uri).expect("a document"),
            span: None,
            held: None,
        }
    }

    #[test]
    fn a_guest_whose_song_moves_keeps_it_where_it_went_and_asks_the_host_nothing() {
        let harness = crate::harness::Harness::new();
        let host = Party::host(a_party_nowhere_reached()).expect("a host");
        let guest = Party::join(a_party_nowhere_reached(), &host.shown().code).expect("a guest");

        harness.player.party_seated(guest).expect("seated");

        let player = harness.player.playing.player().expect("an open player");
        let seat = PhoneSeat {
            seat: Seat::on(Arc::clone(&player)),
            catalog: Arc::clone(&harness.player.catalog),
            served: Arc::clone(&harness.player.served),
            sources: Arc::clone(&harness.player.sources),
            up_next: Mutex::new(None),
        };
        let rows = [
            a_document(&harness.song('b').uri),
            a_document(&harness.song('c').uri),
        ];
        let moving = harness.song('c').id;
        let moved_to = format!("{}e.wav", crate::harness::FOLDER);

        seat.take_up(&rows, 0, Moment::now().nanos(), false);

        let known: Vec<u64> = rows.iter().map(|row| seat.stamp_of(row)).collect();

        std::fs::rename(harness.folder.join("c.wav"), harness.folder.join("e.wav"))
            .expect("a file moved");
        harness
            .player
            .documents_moved(vec![crate::organising::MovedDocument {
                id: moving,
                uri: moved_to.clone(),
            }])
            .expect("documents moved");

        let asked_before_the_seat_looked = seat.added_here(&known);
        let moved = seat.moved();
        let known_now = [known[0], seat.stamp_of(&a_document(&moved_to))];
        let asked = seat.added_here(&known_now);

        player
            .request(Command::SetRepeat(resonate_engine::RepeatMode::Off))
            .expect("a command after any removal")
            .wait_for(crate::harness::SETTLED_WITHIN)
            .expect("every command before it settled");

        let queued: Vec<String> = player
            .queued()
            .rows
            .iter()
            .map(|row| document_uri(&row.location).expect("a document"))
            .collect();

        assert!(harness.player.party_following(ZoneId::FIRST));
        assert!(asked_before_the_seat_looked.is_empty());
        assert_eq!(moved, vec![(known[1], known_now[1])]);
        assert!(asked.is_empty());
        assert_eq!(queued, [harness.song('b').uri.clone(), moved_to]);
    }

    fn a_seat_on(harness: &crate::harness::Harness) -> PhoneSeat {
        PhoneSeat {
            seat: Seat::on(harness.player.playing.player().expect("an open player")),
            catalog: Arc::clone(&harness.player.catalog),
            served: Arc::clone(&harness.player.served),
            sources: Arc::clone(&harness.player.sources),
            up_next: Mutex::new(None),
        }
    }

    fn stamp_of(location: &MediaLocation, span: Option<resonate_core::FrameSpan>) -> u64 {
        QueueStamp::of([(location, span)]).value()
    }

    struct AService {
        source: resonate_core::SourceId,
        bytes: Vec<u8>,
    }

    impl resonate_codec::MediaProvider for AService {
        fn source(&self) -> &resonate_core::SourceId {
            &self.source
        }

        fn open(&self, _location: &MediaLocation) -> resonate_codec::Result<resonate_codec::Media> {
            Ok(resonate_codec::Media {
                stream: Box::new(resonate_codec::Reading::new(io::Cursor::new(
                    self.bytes.clone(),
                ))),
                hint: Some(FormatHint::MediaType(Box::from("audio/x-wav"))),
            })
        }
    }

    fn read_served(served: &dyn PartyServed) -> Vec<u8> {
        let size = usize::try_from(served.size().expect("its size")).expect("a size");
        let mut read = vec![0; size];
        let mut at = 0;

        while at < size {
            match served.read_at(u64::try_from(at).expect("an offset"), &mut read[at..]) {
                Ok(taken) => at += taken,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("{error}"),
            }
        }
        read
    }

    fn refusal_of(served: &dyn PartyServed) -> Option<resonate_sync::party::PartyRefusal> {
        served
            .size()
            .err()
            .and_then(|error| error.into_inner())
            .and_then(|inner| inner.downcast::<resonate_sync::party::PartyRefusal>().ok())
            .map(|refusal| *refusal)
    }

    #[test]
    fn a_phone_host_serves_a_document_a_cut_of_one_and_a_song_played_in_place_only_while_queued() {
        let harness = crate::harness::Harness::new();
        let seat = a_seat_on(&harness);
        let player = seat.seat.player();
        let whole = location(&harness.song('b').uri).expect("a document");
        let cut_from = location(&harness.song('c').uri).expect("a document");
        let cut = resonate_core::FrameSpan::between(
            resonate_core::Frames(0),
            resonate_core::Frames(4_410),
        );
        let played_in_place =
            MediaLocation::from_uri("subsonic:track/x").expect("a song played in place");
        let streamed = MediaLocation::from_uri("party:41.wav").expect("a streamed row");
        let not_queued = location(&harness.song('d').uri).expect("a document");
        let first = resonate_engine::unclaimed_id(std::iter::empty());
        let ids: Vec<resonate_core::TrackId> = (0..4)
            .map(|nth| resonate_core::TrackId::new(first.get() - nth).expect("an identity"))
            .collect();

        player
            .request(Command::Insert {
                items: vec![
                    QueueItem::whole(ids[0], whole.clone()),
                    QueueItem {
                        id: ids[1],
                        location: cut_from.clone(),
                        span: Some(cut),
                    },
                    QueueItem::whole(ids[2], played_in_place.clone()),
                    QueueItem::whole(ids[3], streamed.clone()),
                ],
                at: Placement::Queued,
                play: false,
            })
            .expect("the songs sent")
            .wait_for(crate::harness::SETTLED_WITHIN)
            .expect("the songs queued");

        let served = seat
            .served(stamp_of(&whole, None))
            .expect("a whole document is served");
        let served_cut = seat
            .served(stamp_of(&cut_from, Some(cut)))
            .expect("a cut of a document is served as the document");
        let unopened = seat
            .served(stamp_of(&played_in_place, None))
            .expect("a song played in place is served");
        let file = std::fs::read(harness.folder.join("b.wav")).expect("the file");
        let cut_file = std::fs::read(harness.folder.join("c.wav")).expect("the file");
        let mut head = vec![0; 64];

        let read = served.read_at(8, &mut head).expect("a range read");

        let in_place = PhoneSeat {
            sources: Arc::new(Sources::local().and(Arc::new(AService {
                source: resonate_core::SourceId::new("subsonic").expect("a scheme"),
                bytes: cut_file.clone(),
            }))),
            ..a_seat_on(&harness)
        };
        let fetched = in_place
            .served(stamp_of(&played_in_place, None))
            .expect("a song played in place is served");

        assert_eq!(served.size().expect("its size"), file.len() as u64);
        assert_eq!(served.extension().as_deref(), Some("wav"));
        assert_eq!(&head[..read], &file[8..8 + read]);
        assert_eq!(served.cut(), None);
        assert_eq!(served_cut.cut(), Some(PartyCut::of(&cut_from, cut)));
        assert_eq!(read_served(served_cut.as_ref()), cut_file);
        assert_eq!(
            refusal_of(unopened.as_ref()),
            Some(resonate_sync::party::PartyRefusal::ServiceRefused)
        );
        assert_eq!(read_served(fetched.as_ref()), cut_file);
        assert_eq!(fetched.extension().as_deref(), Some("wav"));
        assert!(seat.served(stamp_of(&cut_from, None)).is_none());
        assert!(seat.served(stamp_of(&streamed, None)).is_none());
        assert!(seat.served(stamp_of(&not_queued, None)).is_none());
    }

    #[test]
    fn a_queue_holding_a_streamed_row_shows_it_by_the_hosts_names_and_saves_without_it() {
        let harness = crate::harness::Harness::new();
        let streaming = Arc::clone(&harness.player.together.streaming);
        let _here = streaming.begun();
        let player = harness.player.playing.player().expect("an open player");
        let song = PartySong {
            row: 41,
            recording: Recording {
                mbid: None,
                title: "Lamplight".to_owned(),
                artist: "The Host's Band".to_owned(),
                album: String::new(),
                length: Some(Duration::from_secs(2)),
            },
            isrc: None,
        };

        let streamed = streaming
            .queued(
                &song,
                PartyStreamed::held_whole(41, Some("wav".to_owned()), &crate::harness::silence()),
            )
            .expect("queued at the party");
        let first = resonate_engine::unclaimed_id(std::iter::empty());
        let ids: Vec<resonate_core::TrackId> = (0..3)
            .map(|nth| resonate_core::TrackId::new(first.get() - nth).expect("an identity"))
            .collect();

        player
            .request(Command::Insert {
                items: vec![
                    QueueItem::whole(ids[0], location(&harness.song('b').uri).expect("a song")),
                    QueueItem::whole(ids[1], streamed),
                    QueueItem::whole(ids[2], location(&harness.song('c').uri).expect("a song")),
                ],
                at: Placement::Queued,
                play: false,
            })
            .expect("the songs sent")
            .wait_for(crate::harness::SETTLED_WITHIN)
            .expect("the songs queued");

        let shown: Vec<(String, String)> = harness
            .player
            .queue()
            .expect("the queue shown")
            .into_iter()
            .map(|track| (track.title, track.artist))
            .collect();

        harness.player.save().expect("the queue saved");

        let kept = harness
            .player
            .saved_resumption(ZoneId::FIRST)
            .expect("the kept queue read")
            .expect("a kept queue");
        let kept: Vec<String> = kept
            .rows
            .iter()
            .map(|row| document_uri(&row.location).expect("a document"))
            .collect();

        assert_eq!(
            shown[1],
            ("Lamplight".to_owned(), "The Host's Band".to_owned())
        );
        assert_eq!(shown.len(), 3);
        assert_eq!(
            kept,
            [harness.song('b').uri.clone(), harness.song('c').uri.clone()]
        );
    }

    struct Hosted {
        _runtime: tokio::runtime::Runtime,
        address: std::net::SocketAddr,
    }

    fn a_server_on_loopback() -> Hosted {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind((
                std::net::Ipv4Addr::LOCALHOST,
                0,
            )))
            .expect("listening");
        let address = listener.local_addr().expect("an address");
        let server = resonate_server::Server::new(
            resonate_server::Store::in_memory().expect("a store"),
            resonate_server::Limits::default(),
        );

        runtime.spawn(server.serve_web(listener, None));

        Hosted {
            _runtime: runtime,
            address,
        }
    }

    fn a_party_at(server: std::net::SocketAddr, name: &str) -> PartySettings {
        PartySettings {
            server: format!("ws://{server}"),
            trusted: None,
            name: name.to_owned(),
            now_nanos: Arc::new(|| Moment::now().nanos()),
            time_server: None,
        }
    }

    const STREAMED_WITHIN: Duration = Duration::from_secs(30);

    fn until(what: &str, reached: impl Fn() -> bool) {
        let began = std::time::Instant::now();

        while !reached() {
            assert!(began.elapsed() < STREAMED_WITHIN, "{what}");

            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn a_song_only_the_host_holds(
        host: &crate::harness::Harness,
        name: &str,
        level: i16,
        samples: usize,
    ) -> (crate::Track, Vec<u8>) {
        let bytes = crate::room::wave(&vec![level; samples]);

        std::fs::write(host.folder.join(format!("{name}.wav")), &bytes).expect("a song");

        let track = host
            .player
            .index_document(
                format!("{}{name}.wav", crate::harness::FOLDER),
                format!("{name}.wav"),
            )
            .expect("an indexed song");

        (track, bytes)
    }

    fn streamed_row_of(track: &crate::Track) -> u64 {
        track
            .uri
            .strip_prefix("party:")
            .and_then(|key| key.split_once('.'))
            .and_then(|(row, _)| row.parse().ok())
            .expect("a row streamed at the party")
    }

    #[test]
    fn a_phone_guest_holding_no_copy_hears_the_host_phones_copy_and_the_next_fetched_ahead() {
        let server = a_server_on_loopback();
        let host = crate::harness::Harness::sounding();
        let guest = crate::harness::Harness::sounding();
        let (lamplight, lamplight_bytes) =
            a_song_only_the_host_holds(&host, "lamplight", 1_000, 144_000);
        let (ember, ember_bytes) = a_song_only_the_host_holds(&host, "ember", -2_000, 96_000);

        host.player
            .load(vec![lamplight.id, ember.id], 0, true)
            .expect("the host's songs loaded");
        host.settled(|snapshot| snapshot.current.is_some());

        let hosting = Party::host(a_party_at(server.address, "Host")).expect("a host");
        let code = hosting.shown().code;

        host.player.party_seated(hosting).expect("the host seated");
        guest
            .player
            .party_seated(Party::join(a_party_at(server.address, "Guest"), &code).expect("joins"))
            .expect("the guest seated");

        let titles = || -> Vec<String> {
            guest
                .player
                .queue()
                .expect("the guest's queue")
                .into_iter()
                .map(|track| track.title)
                .collect()
        };

        until("the guest to queue the host's songs streamed", || {
            titles() == [lamplight.title.clone(), ember.title.clone()]
        });

        let queued = guest.player.queue().expect("the guest's queue");
        let playing = guest.settled(|snapshot| {
            snapshot
                .current
                .as_ref()
                .is_some_and(|track| track.uri.starts_with("party:"))
        });
        let next_row = streamed_row_of(&queued[1]);
        let streaming = Arc::clone(&guest.player.together.streaming);

        until("the next song to be fetched ahead of reaching it", || {
            streaming
                .held(next_row)
                .is_some_and(|streamed| streamed.whole())
        });
        until("the next song to be studied once whole and hinted", || {
            guest
                .player
                .sources
                .hints(
                    &MediaLocation::from_uri(&queued[1].uri).expect("a streamed location"),
                    None,
                )
                .true_peak
                .is_some()
        });
        until("the guest to say it hears the host's copy", || {
            guest
                .player
                .party_shown()
                .is_some_and(|party| party.following == PartyFollowing::InStepStreamed)
        });

        let heard: Vec<Vec<u8>> = queued
            .iter()
            .map(|track| {
                let mut bytes = Vec::new();

                guest
                    .player
                    .sources
                    .open(&MediaLocation::from_uri(&track.uri).expect("a streamed location"))
                    .expect("the streamed song opened")
                    .stream
                    .read_to_end(&mut bytes)
                    .expect("the streamed song read");
                bytes
            })
            .collect();

        assert!(queued.iter().all(|track| track.uri.starts_with("party:")));
        assert_eq!(
            playing.current.map(|track| track.title),
            Some(lamplight.title.clone())
        );
        assert_eq!(heard, [lamplight_bytes, ember_bytes]);

        guest.player.party_leave();

        let gone = MediaLocation::from_uri(&queued[0].uri).expect("a streamed location");

        assert!(guest.player.sources.open(&gone).is_err());
        assert!(streaming.held(next_row).is_none());
    }

    struct NamingSeat {
        song: PartySong,
        began: u64,
    }

    impl PartySeat for NamingSeat {
        type Row = Resumable;

        fn heard(&self) -> SeatHeard {
            let at_nanos = Moment::now().nanos();

            SeatHeard {
                mine: Mine::Playing,
                row: Some(self.song.row),
                position_nanos: Some(at_nanos.saturating_sub(self.began)),
                at_nanos,
                coarse: false,
            }
        }

        fn stamp_of(&self, row: &Resumable) -> u64 {
            QueueStamp::of([(&row.location, row.span)]).value()
        }

        fn songs_up_next(&self) -> (Option<PartySong>, Vec<PartySong>) {
            (Some(self.song.clone()), Vec::new())
        }

        fn moved(&self) -> Vec<(u64, u64)> {
            Vec::new()
        }

        fn added_here(&self, _known: &[u64]) -> Vec<PartySong> {
            Vec::new()
        }

        fn take_up(
            &self,
            _rows: &[Resumable],
            _position_nanos: u64,
            _at_nanos: u64,
            _sounding: bool,
        ) -> SeatTakenUp {
            SeatTakenUp::Untouched
        }

        fn keep_ahead(&self, _rows: &[Resumable]) -> bool {
            false
        }

        fn nudge(&self, _position_nanos: u64, _at_nanos: u64) {}

        fn seek(&self, _to_nanos: u64) {}

        fn pause(&self) {}

        fn play(&self) {}

        fn put_back(&self) {}
    }

    struct NoFinder;

    impl PartyFinder for NoFinder {
        type Row = Resumable;

        fn found(&self, _song: &PartySong) -> Option<Resumable> {
            None
        }
    }

    #[test]
    fn a_phone_guest_serves_another_guest_a_song_the_host_holds_no_copy_of() {
        let server = a_server_on_loopback();
        let serving = crate::harness::Harness::sounding();
        let (lamplight, bytes) = a_song_only_the_host_holds(&serving, "lamplight", 1_000, 144_000);
        let song = PartySong {
            row: 77,
            recording: Recording {
                mbid: None,
                title: lamplight.title.clone(),
                artist: lamplight.artist.clone(),
                album: lamplight.album.clone(),
                length: Some(Duration::from_secs(3)),
            },
            isrc: None,
        };

        let hosting = Party::host(a_party_at(server.address, "Host")).expect("a host");
        let code = hosting.shown().code;
        let _host = Going::begin(
            hosting,
            NamingSeat {
                song: song.clone(),
                began: Moment::now().nanos(),
            },
            Arc::new(NoFinder),
        )
        .expect("the host seated");

        let held = lamplight.uri.clone();
        let finder = Arc::new(Finder {
            resolve: Arc::new(move |_| Some(held.clone())),
            services: Vec::new(),
            streaming: Arc::clone(&serving.player.together.streaming),
        });
        let _serving = Going::begin(
            Party::join(a_party_at(server.address, "Serving"), &code).expect("joins"),
            a_seat_on(&serving),
            finder,
        )
        .expect("the serving phone seated");

        serving.settled(|snapshot| {
            snapshot
                .current
                .as_ref()
                .is_some_and(|track| track.uri == lamplight.uri)
        });

        let needing = Party::join(a_party_at(server.address, "Needing"), &code).expect("joins");

        until("the needing guest to reach the room", || {
            needing.shown().reach == PartyReach::Here
        });

        let streams = needing.streams();
        let began = std::time::Instant::now();
        let mut streamed = streams.streamed(song.row);

        while streamed.is_none() && began.elapsed() < STREAMED_WITHIN {
            std::thread::sleep(Duration::from_millis(100));
            streamed = streams.streamed(song.row);
        }

        let streamed = streamed.expect("the phone guest's copy streamed");
        let mut heard = Vec::new();

        std::io::Read::read_to_end(&mut streamed.reader(), &mut heard).expect("the song read");

        assert_eq!(heard, bytes);
    }

    #[test]
    fn a_phone_guest_hears_a_cut_the_host_phone_plays_as_the_cut_alone() {
        let server = a_server_on_loopback();
        let host = crate::harness::Harness::sounding();
        let guest = crate::harness::Harness::sounding();
        let (image, image_bytes) = a_song_only_the_host_holds(&host, "image", 1_500, 144_000);
        let cut = resonate_core::FrameSpan::between(
            resonate_core::Frames(48_000),
            resonate_core::Frames(96_000),
        );
        let hosts_player = host.player.playing.player().expect("an open player");

        hosts_player
            .request(Command::Load {
                items: vec![QueueItem {
                    id: resonate_engine::unclaimed_id(std::iter::empty()),
                    location: location(&image.uri).expect("a document"),
                    span: Some(cut),
                }],
                start_at: 0,
                autoplay: true,
            })
            .expect("the cut sent")
            .wait_for(crate::harness::SETTLED_WITHIN)
            .expect("the cut loaded");
        host.settled(|snapshot| snapshot.current.is_some());

        let hosting = Party::host(a_party_at(server.address, "Host")).expect("a host");
        let code = hosting.shown().code;

        host.player.party_seated(hosting).expect("the host seated");
        guest
            .player
            .party_seated(Party::join(a_party_at(server.address, "Guest"), &code).expect("joins"))
            .expect("the guest seated");

        let guests_player = guest.player.playing.player().expect("an open player");

        until("the guest to queue the host's cut streamed", || {
            guests_player
                .queued()
                .rows
                .first()
                .is_some_and(|row| party_streamed::names(&row.location))
        });

        let row = guests_player.queued().rows[0].clone();
        let streaming = Arc::clone(&guest.player.together.streaming);

        let streamed = streaming
            .held(streamed_row_of(&crate::Track {
                uri: row.location.to_uri(),
                ..crate::Track::default()
            }))
            .expect("the cut held");

        until("the image to arrive", || streamed.whole());

        let (mut decoder, info) =
            resonate_codec::Decoder::open_span(&guest.player.sources, &row.location, cut)
                .expect("the cut opens");
        let mut block = resonate_core::AudioBuffer::empty(info.spec);
        let mut heard = 0;

        while decoder.next_block(&mut block).expect("a block decoded")
            != resonate_codec::DecodeStatus::EndOfStream
        {
            heard += block.frames();
        }

        let mut bytes = Vec::new();

        std::io::Read::read_to_end(&mut streamed.reader(), &mut bytes).expect("the image read");

        assert_eq!(row.span, Some(cut));
        assert_eq!(heard, 48_000);
        assert_eq!(bytes, image_bytes);
    }

    #[test]
    fn a_member_is_read_only_from_the_length_a_member_is() {
        assert_eq!(member_from(&[1; 16]), Some([1; 16]));
        assert_eq!(member_from(&[1; 15]), None);
    }

    fn asked_by(guest: u8, row: u64, title: &str) -> PartyWantingASong {
        PartyWantingASong {
            from: DeviceId([guest; 16]),
            song: PartySong {
                row,
                recording: Recording {
                    mbid: None,
                    title: title.to_owned(),
                    artist: "Artist".to_owned(),
                    album: "Album".to_owned(),
                    length: None,
                },
                isrc: None,
            },
        }
    }

    #[test]
    fn a_request_is_found_by_its_name_whatever_place_the_list_has_moved_it_to() {
        let first = asked_by(1, 1, "Slow Water");
        let second = asked_by(2, 1, "Low Tide");

        let mut list = vec![first.clone(), second.clone()];
        let named_first = first.id();
        let named_second = second.id();

        assert_eq!(request_named(&list, named_second), Some(second.clone()));

        list.remove(0);

        assert_eq!(request_named(&list, named_second), Some(second));
        assert_eq!(request_named(&list, named_first), None);
    }

    #[test]
    fn a_request_named_by_bytes_that_are_not_a_name_is_neither_played_nor_passed_over() {
        let phone = crate::playlists::tests::player();

        assert!(!phone.party_play_next(vec![1, 2, 3]));

        phone.party_pass_over(vec![1, 2, 3]);

        assert!(phone.party_shown().is_none());
    }
}
