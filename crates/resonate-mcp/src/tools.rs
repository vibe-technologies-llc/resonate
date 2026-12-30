use std::{fmt, num::NonZeroU64, path::PathBuf, time::Duration};

use resonate_core::{AlbumId, ArtistId, ReleaseTrackId, Span, TrackId, Volume, ZoneId};
use resonate_engine::Until;
use resonate_library::{
    Favoured, Library, MOST_PLAYLIST_NAME_CHARS, PlaylistLink, ProfileLink, Upkeep, Window,
};
use resonate_mpris::{Seeking, ZoneAsked};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    Refusal, Result,
    catalog::{self, Wanted},
    controlling::Reach,
    edits::{self, Dropping, Filling, Marking},
    error::Field,
    linked,
    passes::{Pass, Passes, ScanAsked},
    replacing,
    transport::{self, Action, Adding},
};

const MOST_ROWS: usize = 1_000;
pub(crate) const MOST_QUERY_CHARS: usize = 4_096;
const NAME_FIELDS: [Field; 5] = [
    Field("name"),
    Field("named"),
    Field("playlist"),
    Field("to"),
    Field("zone"),
];
const QUERY_FIELDS: [Field; 4] = [
    Field("query"),
    Field("fills_from"),
    Field("matching"),
    Field("link"),
];
const SEARCHED_BY_DEFAULT: usize = 25;
pub(crate) const LISTED_BY_DEFAULT: usize = 200;
pub(crate) const QUEUED_BY_DEFAULT: usize = 100;
pub(crate) const TOP_BY_DEFAULT: usize = 10;
pub(crate) const MISSING_BY_DEFAULT: usize = 100;
const SECONDS_A_MINUTE: u64 = 60;
const WHOLE: f64 = 100.0;
const ZONE_ACTED_ON: &str = "The zone to act on, by the number or name list_zones gives it; none is \
                             the running player.";

const GRAMMAR: &str = "Words match the title, artist and album. `artist:`, `album:`, `title:`, \
                       `genre:`, `lyrics:`, `composer:`, `label:`, `catalogue:` and `albumartist:` \
                       scope the words after them; `year:1970-1979`, \
                       `added:<30d`, `plays:0`, `plays:>20@30d`, `played:>1y`, `length:>10:00`, \
                       `rate:>48000`, `depth:24`, `codec:flac`, `is:hires`, `is:lossless`, \
                       `is:lossy` and `is:favourite` narrow. What a study measured narrows too: \
                       `bpm:120..130` (whole beats), `key:Am` or `key:8A` (a name, Camelot or Open \
                       Key), `energy:>=7` (out of ten); `key:~8A` holds the key and its neighbours \
                       on the wheel and `bpm:~124` a tempo within a few per cent, half or double, \
                       and an unstudied song holds none of them. A leading `-` denies a token, \
                       `or` offers an alternative, and quotes make a phrase.";

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Tool {
    Search,
    Playlists,
    PlaylistTracks,
    PlaylistLossySongs,
    Favourites,
    Statistics,
    Suggestions,
    Missing,
    MarkFavourite,
    CreatePlaylist,
    AddToPlaylist,
    RemoveFromPlaylist,
    ReplaceLossySongs,
    RenamePlaylist,
    DiscardPlaylist,
    ImportPlaylistLink,
    RefreshPlaylist,
    KeepPlaylistInStep,
    FollowProfile,
    StopFollowing,
    UndoEdit,
    WantTracks,
    NowPlaying,
    Control,
    Seek,
    SetVolume,
    Queue,
    AddToQueue,
    RemoveFromQueue,
    PlayPlaylist,
    SleepTimer,
    Zones,
    MovePlayback,
    StartScan,
    ForgetFolder,
    StartLookup,
    StartPoll,
    LibraryPasses,
    StopPass,
}

impl Tool {
    pub const ALL: [Self; 39] = [
        Self::Search,
        Self::Playlists,
        Self::PlaylistTracks,
        Self::PlaylistLossySongs,
        Self::Favourites,
        Self::Statistics,
        Self::Suggestions,
        Self::Missing,
        Self::MarkFavourite,
        Self::CreatePlaylist,
        Self::AddToPlaylist,
        Self::RemoveFromPlaylist,
        Self::ReplaceLossySongs,
        Self::RenamePlaylist,
        Self::DiscardPlaylist,
        Self::ImportPlaylistLink,
        Self::RefreshPlaylist,
        Self::KeepPlaylistInStep,
        Self::FollowProfile,
        Self::StopFollowing,
        Self::UndoEdit,
        Self::WantTracks,
        Self::NowPlaying,
        Self::Control,
        Self::Seek,
        Self::SetVolume,
        Self::Queue,
        Self::AddToQueue,
        Self::RemoveFromQueue,
        Self::PlayPlaylist,
        Self::SleepTimer,
        Self::Zones,
        Self::MovePlayback,
        Self::StartScan,
        Self::ForgetFolder,
        Self::StartLookup,
        Self::StartPoll,
        Self::LibraryPasses,
        Self::StopPass,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Search => "search_library",
            Self::Playlists => "list_playlists",
            Self::PlaylistTracks => "playlist_tracks",
            Self::PlaylistLossySongs => "playlist_lossy_songs",
            Self::Favourites => "favourites",
            Self::Statistics => "listening_statistics",
            Self::Suggestions => "suggested_playlists",
            Self::Missing => "list_missing",
            Self::MarkFavourite => "mark_favourite",
            Self::CreatePlaylist => "create_playlist",
            Self::AddToPlaylist => "add_to_playlist",
            Self::RemoveFromPlaylist => "remove_from_playlist",
            Self::ReplaceLossySongs => "replace_lossy_songs",
            Self::RenamePlaylist => "rename_playlist",
            Self::DiscardPlaylist => "discard_playlist",
            Self::ImportPlaylistLink => "import_playlist_link",
            Self::RefreshPlaylist => "refresh_playlist",
            Self::KeepPlaylistInStep => "keep_playlist_in_step",
            Self::FollowProfile => "follow_profile",
            Self::StopFollowing => "stop_following",
            Self::UndoEdit => "undo_edit",
            Self::WantTracks => "want_tracks",
            Self::NowPlaying => "now_playing",
            Self::Control => "control_playback",
            Self::Seek => "seek",
            Self::SetVolume => "set_volume",
            Self::Queue => "show_queue",
            Self::AddToQueue => "add_to_queue",
            Self::RemoveFromQueue => "remove_from_queue",
            Self::PlayPlaylist => "play_playlist",
            Self::SleepTimer => "set_sleep_timer",
            Self::Zones => "list_zones",
            Self::MovePlayback => "move_playback",
            Self::StartScan => "start_scan",
            Self::ForgetFolder => "forget_folder",
            Self::StartLookup => "start_lookup",
            Self::StartPoll => "start_poll",
            Self::LibraryPasses => "library_passes",
            Self::StopPass => "stop_pass",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    pub const fn reads_only(self) -> bool {
        matches!(
            self,
            Self::Search
                | Self::Playlists
                | Self::PlaylistTracks
                | Self::PlaylistLossySongs
                | Self::Favourites
                | Self::Statistics
                | Self::Suggestions
                | Self::Missing
                | Self::NowPlaying
                | Self::Queue
                | Self::Zones
                | Self::LibraryPasses
        )
    }

    pub const fn destroys(self) -> bool {
        matches!(
            self,
            Self::RemoveFromPlaylist
                | Self::DiscardPlaylist
                | Self::RefreshPlaylist
                | Self::UndoEdit
                | Self::RemoveFromQueue
                | Self::PlayPlaylist
                | Self::MovePlayback
                | Self::ForgetFolder
        )
    }

    pub const fn reaches_the_network(self) -> bool {
        matches!(
            self,
            Self::StartLookup
                | Self::StartPoll
                | Self::ImportPlaylistLink
                | Self::RefreshPlaylist
                | Self::FollowProfile
        )
    }

    fn describes(self) -> String {
        match self {
            Self::Search => format!(
                "Search the music library's catalog for tracks, albums and artists. Needs no \
                 player. {GRAMMAR}"
            ),
            Self::Playlists => format!(
                "List the playlists the library holds, with their lengths, play counts and, for \
                 one that fills itself, the search it fills from, {LISTED_BY_DEFAULT} at a \
                 time: matched counts them all and skip passes over the ones already read. \
                 Needs no player."
            ),
            Self::PlaylistTracks => "List the tracks of one playlist, named as list_playlists \
                                     names it. Needs no player."
                .to_owned(),
            Self::PlaylistLossySongs => format!(
                "List the songs of one playlist a higher quality version could play for, named \
                 as list_playlists names it: every lossy song, and a lossless one where a copy \
                 of higher resolution is held. Each once, in the playlist's order, with its \
                 standing: held, a higher quality copy the library holds (better_copy) is kept \
                 beside it and played in its place; wanted, the song's \
                 release row (release_track_id) is wanted so the providers fetch a lossless \
                 copy; offered, matched nowhere but a service the window asked holds it \
                 lossless (offered_by), so it is downloaded from there; waiting, that is already \
                 so; unmatched, there is none of these, and replace_lossy_songs leaves it. replaceable counts the songs replace_lossy_songs would act on, \
                 matched all the songs listed, {LISTED_BY_DEFAULT} listed at a time. Needs no \
                 player."
            ),

            Self::Favourites => {
                "List the tracks, albums and artists marked as favourites, most recently marked \
                 first. Needs no player."
                    .to_owned()
            }

            Self::Statistics => "Say what was listened to over a window: the totals and the \
                                 tracks, albums and artists heard most. Needs no player."
                .to_owned(),
            Self::Suggestions => "List the playlists the catalog suggests to itself, each with \
                                  the search it would fill from. Needs no player."
                .to_owned(),
            Self::Missing => format!(
                "List the tracks of held albums the catalog knows of and holds no file for, each \
                 with the release_track_id want_tracks takes and whether it is wanted already. \
                 Needs no player. {GRAMMAR}"
            ),
            Self::MarkFavourite => "Mark tracks, albums or artists as favourites, or take the \
                                    mark away with favourite set to false, by the ids \
                                    search_library gives them. Needs no player."
                .to_owned(),
            Self::CreatePlaylist => format!(
                "Make a playlist in the library: empty, holding catalog track_ids or the matches \
                 of a query in album order, or one that fills itself from a search every time it \
                 is read, with fills_from. Needs no player. {GRAMMAR}"
            ),
            Self::AddToPlaylist => format!(
                "Append tracks to the end of a playlist: catalog track_ids, or the matches of a \
                 query in album order. A playlist that fills itself from a search takes none. \
                 Needs no player. {GRAMMAR}"
            ),
            Self::RemoveFromPlaylist => "Take rows out of a playlist: a row, or a run from row \
                                         to through_row, as playlist_tracks numbers them, or \
                                         every row a search matches. Needs no player."
                .to_owned(),
            Self::ReplaceLossySongs => "Find higher quality versions of the songs of one \
                                        playlist, as playlist_lossy_songs lists them. A higher \
                                        quality copy the library holds is kept beside the song \
                                        and played in its place from then on (played_beside): \
                                        the song, its file, plays and playlist rows stay as they \
                                        are and nothing is deleted. A lossy song with none is \
                                        wanted, so start_poll fetches a lossless copy to keep \
                                        beside it. A song a \
                                        service was found to hold lossless is queued to download \
                                        from it (downloading), which the window does once it \
                                        opens, unless no music folder is set \
                                        (need_a_music_folder). A song with none of these is \
                                        left, and one already waiting is passed over. \
                                        With track_ids, only those songs, a track_id the \
                                        listing does not hold failing the call; without, every \
                                        song listed. Needs no player."
                .to_owned(),
            Self::RenamePlaylist => "Give a playlist another name. Needs no player.".to_owned(),
            Self::DiscardPlaylist => "Take a playlist and its rows away for good, or the search \
                                      one that fills itself fills from. The files it named stay \
                                      where they are. Needs no player."
                .to_owned(),
            Self::ImportPlaylistLink => "Make a playlist of the songs a playlist on Spotify, \
                                         Deezer, Apple Music, TIDAL, YouTube or ListenBrainz \
                                         holds that the library has, and want the rest so the \
                                         providers fetch them. Imported once it appends to a \
                                         playlist of that name; kept in step it is a playlist of \
                                         its own that refresh_playlist (and the window, every six \
                                         hours) rewrites to the service's songs and order. Needs \
                                         no player."
                .to_owned(),
            Self::RefreshPlaylist => "Read a playlist again from the link it was imported from: \
                                      one kept in step takes the service's songs and order, \
                                      dropping what the service took out; one imported once only \
                                      gains what it lacks. Songs the library lacks are wanted. \
                                      Needs no player."
                .to_owned(),
            Self::KeepPlaylistInStep => "Say whether a playlist imported from a link is kept in \
                                         step with it or left as it stands. Needs no player."
                .to_owned(),
            Self::FollowProfile => "Follow a public Deezer profile, or the signed-in Spotify \
                                    account, whole: every playlist it made and its loved or liked \
                                    songs become playlists here kept in step, and following it \
                                    again takes its new playlists, lets go of those deleted there \
                                    and leaves alone any no longer kept in step. With in_step \
                                    false every playlist is moved to Resonate once and the \
                                    profile is followed no longer. Songs the library lacks are \
                                    wanted. A Spotify account is signed in to only by the listener, \
                                    in the window or with `resonate spotify`. Needs no player."
                .to_owned(),
            Self::StopFollowing => "Stop following a profile; its playlists stay as they \
                                    are, each still kept in step with its own link. Needs no \
                                    player."
                .to_owned(),
            Self::UndoEdit => "Put back the playlist edit this session made last, or with redo \
                               make again what undo put back. Reaches only this session's own \
                               edits, and is refused for a playlist something else changed since. \
                               A Resonate window open on the same catalog takes each playlist \
                               edit onto its own Undo as well. Answers what it walked, or null \
                               where nothing is left. Needs no player."
                .to_owned(),
            Self::WantTracks => "Mark missing tracks as wanted, by the release_track_id \
                                 list_missing gives them, so the library's providers look for \
                                 them. Needs no player."
                .to_owned(),
            Self::NowPlaying => "Say what the running player is playing: the track, where in it \
                                 the player is, whether it is playing or paused, the volume and \
                                 any sleep timer."
                .to_owned(),
            Self::Control => "Play, pause, toggle between the two, stop, or go to the next or \
                              previous track on the running player, and say what it is doing \
                              once it has."
                .to_owned(),
            Self::Seek => "Move the playing track forward by a number of seconds, or back by a \
                           negative number, and say where it landed."
                .to_owned(),
            Self::SetVolume => "Set the running player's volume, as a percentage, and read it \
                                back."
                .to_owned(),
            Self::Queue => "List the running player's queue in list order, each row with the \
                            queue_id remove_from_queue takes, marking the row being played. \
                            The list is the queue unshuffled; with shuffle true the next song \
                            is not the row after the playing one, and each row says in \
                            play_position where in the order the player plays them it comes, \
                            from 0, the rows already heard first."
                .to_owned(),
            Self::AddToQueue => format!(
                "Add tracks to the running player's queue: either catalog track_ids from \
                 search_library, playlist_tracks or favourites, or a search whose matches are \
                 queued in album order. They go after whatever is already queued to play next and \
                 before the rest of the album or playlist playing, or straight after the row \
                 being played with next, and play starts on the first of them with play. A song \
                 the listener chose another version of is queued as that version. {GRAMMAR}"
            ),
            Self::RemoveFromQueue => "Take one row out of the running player's queue, by the \
                                      queue_id show_queue gives it."
                .to_owned(),
            Self::PlayPlaylist => "Replace the running player's queue with a playlist, by the \
                                   name list_playlists gives it, and play it."
                .to_owned(),
            Self::SleepTimer => "Pause the running player after a number of minutes, at the end \
                                 of the track playing or at the end of the queue, or take a timer \
                                 away with off. Give minutes or at, not both."
                .to_owned(),
            Self::Zones => "List the zones playing, each a player of its own with its own queue and \
                            device: the zone's number and name, which the other player tools take \
                            as zone, the player it is on the session bus, the device it plays to, \
                            whether it is playing and the track it plays."
                .to_owned(),
            Self::MovePlayback => "Move what one zone plays onto another, as list_zones names \
                                   them: the other zone's queue is replaced by this one's, it \
                                   carries on from the same row and moment, and this zone stops. \
                                   Answers once the move has begun; list_zones or now_playing with \
                                   the zone says where it landed."
                .to_owned(),
            Self::StartScan => "Start reading the library's folders into its catalog, or new \
                                folders given as roots, which are kept as library roots from \
                                then on. Answers at once; library_passes says how far it has \
                                come. Where the settings ask for it, a lookup starts once the \
                                scan runs to its end (lookup_after says so). Needs no player."
                .to_owned(),
            Self::ForgetFolder => "Take a folder out of the library's roots, and every track \
                                   the catalog holds under it. The plays heard of those \
                                   tracks stay in the listening statistics and the playlist \
                                   rows that named them stay in their playlists. The files \
                                   stay where they are. Refused while a scan is walking the \
                                   library. Needs no player."
                .to_owned(),
            Self::StartLookup => "Start asking MusicBrainz and the other services this build \
                                  reaches about the albums, tracks and artists not asked about \
                                  lately, or about every one of them again with refresh. \
                                  Carries on a lookup an earlier run left unfinished. Answers at \
                                  once; library_passes says how far it has come. Needs no \
                                  player."
                .to_owned(),
            Self::StartPoll => "Start asking every registered provider for the wanted tracks \
                                not asked about lately, or every wanted track again with again. \
                                Answers at once; library_passes says how far it has come. Needs \
                                no player."
                .to_owned(),
            Self::LibraryPasses => "Say, for the scan, the lookup and the poll this session \
                                    started, whether each is idle, running with how far it has \
                                    come, or finished with what it found. Needs no player."
                .to_owned(),
            Self::StopPass => "Stop a scan, lookup or poll this session started at the next \
                               file, and say where it stands. What it has done stays done. \
                               Needs no player."
                .to_owned(),
        }
    }

    fn takes(self) -> Value {
        let properties = match self {
            Self::Search => json!({
                "query": { "type": "string", "description": "What to search for." },
                "limit": limit(SEARCHED_BY_DEFAULT, "The most of each kind to answer with."),
            }),
            Self::Playlists => json!({
                "named": {
                    "type": "string",
                    "description": "Only the playlists whose name holds every one of these words.",
                },
                "skip": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 0,
                    "description": "How many playlists to pass over first; matched says how many \
                                    there are in all.",
                },
                "limit": limit(LISTED_BY_DEFAULT, "The most playlists to answer with."),
            }),
            Self::PlaylistTracks => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "matching": {
                    "type": "string",
                    "description": "Only the rows this search matches, in the library's grammar.",
                },
                "limit": limit(LISTED_BY_DEFAULT, "The most rows to answer with."),
            }),
            Self::PlaylistLossySongs => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "limit": limit(LISTED_BY_DEFAULT, "The most songs to answer with."),
            }),
            Self::ReplaceLossySongs => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "track_ids": ids(
                    "Only these songs, by the track_id playlist_lossy_songs gives each; every \
                     song that can be bettered when left out.",
                ),
            }),
            Self::Favourites => json!({
                "limit": limit(LISTED_BY_DEFAULT, "The most of each kind to answer with."),
            }),
            Self::Statistics => json!({
                "window": {
                    "type": "string",
                    "enum": Window::ALL.map(Window::name),
                    "default": Window::Month.name(),
                    "description": "How far back to look.",
                },
                "top": limit(TOP_BY_DEFAULT, "How many of each kind heard most to list."),
            }),
            Self::Missing => json!({
                "query": {
                    "type": "string",
                    "description": "Only the albums holding a track this search matches.",
                },
                "limit": limit(MISSING_BY_DEFAULT, "The most rows to answer with."),
            }),
            Self::MarkFavourite => json!({
                "track_ids": ids("Catalog track ids."),
                "album_ids": ids("Catalog album ids."),
                "artist_ids": ids("Catalog artist ids."),
                "favourite": {
                    "type": "boolean",
                    "default": true,
                    "description": "False takes the mark away.",
                },
            }),
            Self::CreatePlaylist => json!({
                "name": { "type": "string", "description": "The new playlist's name." },
                "track_ids": ids("Catalog track ids it starts with, in the order given."),
                "query": {
                    "type": "string",
                    "description": "A search whose matches it starts with, in album order.",
                },
                "fills_from": {
                    "type": "string",
                    "description": "A search it fills itself from whenever it is read.",
                },
                "limit": limit(QUEUED_BY_DEFAULT, "The most matches of query or fills_from."),
            }),
            Self::AddToPlaylist => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "track_ids": ids("Catalog track ids, appended in the order given."),
                "query": {
                    "type": "string",
                    "description": "A search whose matches are appended in album order.",
                },
                "limit": limit(QUEUED_BY_DEFAULT, "The most matches of query to append."),
            }),
            Self::RemoveFromPlaylist => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "row": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "The row, as playlist_tracks numbers it.",
                },
                "through_row": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "The last row of a run starting at row.",
                },
                "matching": {
                    "type": "string",
                    "description": "Every row this search matches.",
                },
            }),
            Self::RenamePlaylist => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "to": { "type": "string", "description": "Its new name." },
            }),
            Self::ImportPlaylistLink => json!({
                "link": {
                    "type": "string",
                    "description": "The playlist's link, as the service shares it.",
                },
                "name": {
                    "type": "string",
                    "description": "A name for it; none takes the one the service shows.",
                },
                "in_step": {
                    "type": "boolean",
                    "default": false,
                    "description": "Keep it in step with the link rather than importing it once.",
                },
            }),
            Self::RefreshPlaylist => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
            }),
            Self::FollowProfile => json!({
                "link": {
                    "type": "string",
                    "description": "The profile's link, as deezer.com shares it, or \
                                    spotify:account for the Spotify account signed in.",
                },
                "in_step": {
                    "type": "boolean",
                    "default": true,
                    "description": "Follow it, rather than moving its playlists here once.",
                },
            }),
            Self::StopFollowing => json!({
                "link": {
                    "type": "string",
                    "description": "The profile's link, as deezer.com shares it, or \
                                    spotify:account for the Spotify account.",
                },
            }),
            Self::KeepPlaylistInStep => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "in_step": {
                    "type": "boolean",
                    "description": "Kept in step with its link, or left as it stands.",
                },
            }),
            Self::UndoEdit => json!({
                "redo": {
                    "type": "boolean",
                    "default": false,
                    "description": "Make again what an undo put back, instead of undoing.",
                },
            }),
            Self::WantTracks => json!({
                "release_track_ids": ids("Release track ids, as list_missing gives them."),
            }),
            Self::Suggestions | Self::Zones | Self::LibraryPasses => json!({}),
            Self::NowPlaying => json!({ "zone": zone(ZONE_ACTED_ON) }),
            Self::MovePlayback => json!({
                "zone": zone("The zone to move playback from; none is the running player."),
                "to": zone("The zone to move it to."),
            }),
            Self::StartScan => json!({
                "roots": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Folders to add to the library and scan; none scans every \
                                    root the library already holds.",
                },
                "full": {
                    "type": "boolean",
                    "default": false,
                    "description": "Read every file again, not only those whose size or time \
                                    moved since the last scan.",
                },
                "follow_links": {
                    "type": "boolean",
                    "default": false,
                    "description": "Walk into folders that symbolic links name.",
                },
            }),
            Self::ForgetFolder => json!({
                "folder": {
                    "type": "string",
                    "description": "One of the folders start_scan lists in its answer.",
                },
            }),
            Self::StartLookup => json!({
                "refresh": {
                    "type": "boolean",
                    "default": false,
                    "description": "Ask again about what was already answered.",
                },
            }),
            Self::StartPoll => json!({
                "again": {
                    "type": "boolean",
                    "default": false,
                    "description": "Ask about the wants asked about lately too.",
                },
            }),
            Self::StopPass => json!({
                "pass": {
                    "type": "string",
                    "enum": Pass::ALL.map(Pass::name),
                    "description": "Which pass to stop.",
                },
            }),
            Self::Control => json!({
                "action": {
                    "type": "string",
                    "enum": Action::ALL.map(Action::name),
                    "description": "What to do.",
                },
                "zone": zone(ZONE_ACTED_ON),
            }),
            Self::Seek => json!({
                "seconds": {
                    "type": "number",
                    "description": "How far to move; negative goes back.",
                },
                "zone": zone(ZONE_ACTED_ON),
            }),
            Self::SetVolume => json!({
                "percent": {
                    "type": "number",
                    "minimum": 0,
                    "maximum": WHOLE,
                    "description": "The volume, from 0 for silence to 100 for full.",
                },
                "zone": zone(ZONE_ACTED_ON),
            }),
            Self::Queue => json!({
                "limit": limit(QUEUED_BY_DEFAULT, "The most rows to answer with."),
                "zone": zone(ZONE_ACTED_ON),
            }),
            Self::AddToQueue => json!({
                "track_ids": ids("Catalog track ids, queued in the order given."),
                "query": {
                    "type": "string",
                    "description": "A search whose matches are queued in album order.",
                },
                "limit": limit(QUEUED_BY_DEFAULT, "The most matches of query to queue."),
                "next": {
                    "type": "boolean",
                    "default": false,
                    "description": "Play them straight after the row being played, ahead of anything \
                                    already queued.",
                },
                "play": {
                    "type": "boolean",
                    "default": false,
                    "description": "Start playing the first of them now.",
                },
                "zone": zone(ZONE_ACTED_ON),
            }),
            Self::RemoveFromQueue => json!({
                "queue_id": {
                    "type": "string",
                    "description": "The row's queue_id, exactly as show_queue gives it.",
                },
                "zone": zone(ZONE_ACTED_ON),
            }),
            Self::PlayPlaylist => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
                "zone": zone(ZONE_ACTED_ON),
            }),
            Self::DiscardPlaylist => json!({
                "playlist": { "type": "string", "description": "The playlist's name." },
            }),
            Self::SleepTimer => json!({
                "minutes": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Pause after this many minutes.",
                },
                "at": {
                    "type": "string",
                    "enum": SleepAt::ALL.map(SleepAt::name),
                    "description": "Pause at the end of the track or the queue, or take the \
                                    timer away.",
                },
                "zone": zone(ZONE_ACTED_ON),
            }),
        };

        json!({
            "type": "object",
            "properties": with_lengths_capped(properties),
            "required": self.requires(),
        })
    }

    const fn requires(self) -> &'static [&'static str] {
        match self {
            Self::Search => &["query"],
            Self::PlaylistTracks
            | Self::PlaylistLossySongs
            | Self::ReplaceLossySongs
            | Self::PlayPlaylist
            | Self::DiscardPlaylist
            | Self::AddToPlaylist
            | Self::RemoveFromPlaylist
            | Self::RefreshPlaylist => &["playlist"],
            Self::ImportPlaylistLink | Self::FollowProfile | Self::StopFollowing => &["link"],
            Self::KeepPlaylistInStep => &["playlist", "in_step"],
            Self::CreatePlaylist => &["name"],
            Self::RenamePlaylist => &["playlist", "to"],
            Self::WantTracks => &["release_track_ids"],
            Self::Control => &["action"],
            Self::Seek => &["seconds"],
            Self::SetVolume => &["percent"],
            Self::RemoveFromQueue => &["queue_id"],
            Self::MovePlayback => &["to"],
            Self::StopPass => &["pass"],
            Self::ForgetFolder => &["folder"],
            Self::Playlists
            | Self::Favourites
            | Self::Statistics
            | Self::Suggestions
            | Self::Missing
            | Self::MarkFavourite
            | Self::NowPlaying
            | Self::Zones
            | Self::Queue
            | Self::AddToQueue
            | Self::SleepTimer
            | Self::UndoEdit
            | Self::StartScan
            | Self::StartLookup
            | Self::StartPoll
            | Self::LibraryPasses => &[],
        }
    }

    pub(crate) fn listed(self) -> Value {
        json!({
            "name": self.name(),
            "description": self.describes(),
            "inputSchema": self.takes(),
            "outputSchema": self.gives(),
            "annotations": {
                "readOnlyHint": self.reads_only(),
                "destructiveHint": self.destroys(),
                "openWorldHint": self.reaches_the_network(),
            },
        })
    }

    pub(crate) fn run(
        self,
        arguments: Value,
        library: &Library,
        players: &dyn Reach,
        passes: &Passes,
    ) -> std::result::Result<Result<Value>, Refusal> {
        self.within_limits(&arguments)?;
        Ok(match self {
            Self::Search => {
                let asked: Searching = self.taken(arguments)?;
                catalog::search(
                    library,
                    &asked.query,
                    rows(asked.limit, SEARCHED_BY_DEFAULT),
                )
            }

            Self::Playlists => {
                let asked: Naming = self.taken(arguments)?;
                catalog::playlists(
                    library,
                    asked.named.as_deref(),
                    asked.skip.unwrap_or_default(),
                    rows(asked.limit, LISTED_BY_DEFAULT),
                )
            }

            Self::PlaylistTracks => {
                let asked: Listing = self.taken(arguments)?;
                catalog::playlist_tracks(
                    library,
                    &asked.playlist,
                    asked.matching.as_deref(),
                    rows(asked.limit, LISTED_BY_DEFAULT),
                )
            }

            Self::PlaylistLossySongs => {
                let asked: Listing = self.taken(arguments)?;
                replacing::lossy_songs(
                    library,
                    &asked.playlist,
                    rows(asked.limit, LISTED_BY_DEFAULT),
                )
            }

            Self::ReplaceLossySongs => {
                let asked: Replacement = self.taken(arguments)?;
                let chosen = asked
                    .track_ids
                    .map(|ids| self.chosen_songs(ids))
                    .transpose()?;
                replacing::replace_lossy_songs(library, &asked.playlist, chosen.as_deref())
            }

            Self::Favourites => {
                let asked: Limited = self.taken(arguments)?;
                catalog::favourites(library, rows(asked.limit, LISTED_BY_DEFAULT))
            }

            Self::Statistics => {
                let asked: Windowed = self.taken(arguments)?;
                catalog::statistics(
                    library,
                    asked.window.map_or(Window::Month, WindowArg::window),
                    rows(asked.top, TOP_BY_DEFAULT),
                )
            }

            Self::Suggestions => {
                let _: Nothing = self.taken(arguments)?;
                catalog::suggestions(library)
            }

            Self::Missing => {
                let asked: Narrowed = self.taken(arguments)?;
                catalog::missing(
                    library,
                    asked.query.as_deref(),
                    rows(asked.limit, MISSING_BY_DEFAULT),
                )
            }

            Self::MarkFavourite => {
                let marking = self.marking(arguments)?;
                edits::favour(library, &marking)
            }

            Self::CreatePlaylist => {
                let (name, filling) = self.filling(arguments)?;
                edits::create_playlist(library, &name, &filling)
            }

            Self::AddToPlaylist => {
                let asked: Appending = self.taken(arguments)?;
                let wanted = self.wanted(asked.track_ids, asked.query, asked.limit)?;
                edits::add_to_playlist(library, &asked.playlist, &wanted)
            }

            Self::RemoveFromPlaylist => {
                let (playlist, dropping) = self.dropping(arguments)?;
                edits::remove_from_playlist(library, &playlist, &dropping)
            }

            Self::RenamePlaylist => {
                let asked: Renaming = self.taken(arguments)?;
                edits::rename_playlist(library, &asked.playlist, &asked.to)
            }

            Self::DiscardPlaylist => {
                let asked: Choosing = self.taken(arguments)?;
                edits::discard_playlist(library, &asked.playlist)
            }

            Self::ImportPlaylistLink => {
                let asked: ImportingALink = self.taken(arguments)?;
                let link = PlaylistLink::read(&asked.link).ok_or(Refusal::Unreadable {
                    tool: self,
                    field: Field("link"),
                })?;
                passes.reference().and_then(|reference| {
                    linked::import(
                        library,
                        reference,
                        &link,
                        asked.name.as_deref(),
                        upkeep(asked.in_step),
                    )
                })
            }

            Self::RefreshPlaylist => {
                let asked: Choosing = self.taken(arguments)?;
                passes
                    .reference()
                    .and_then(|reference| linked::refresh(library, reference, &asked.playlist))
            }

            Self::FollowProfile => {
                let asked: FollowingAProfile = self.taken(arguments)?;
                let link = self.profile(&asked.link)?;
                passes.reference().and_then(|reference| {
                    linked::follow_profile(library, reference, &link, upkeep(asked.in_step))
                })
            }

            Self::StopFollowing => {
                let asked: StoppingAProfile = self.taken(arguments)?;
                let link = self.profile(&asked.link)?;
                linked::stop_following(library, &link)
            }

            Self::KeepPlaylistInStep => {
                let asked: KeepingInStep = self.taken(arguments)?;
                linked::keep(library, &asked.playlist, upkeep(asked.in_step))
            }

            Self::UndoEdit => {
                let asked: Undoing = self.taken(arguments)?;
                edits::undo_edit(library, asked.redo)
            }

            Self::WantTracks => {
                let asked: WantingTracks = self.taken(arguments)?;
                let release_tracks: Vec<ReleaseTrackId> = self
                    .capped(Field("release_track_ids"), asked.release_track_ids)?
                    .into_iter()
                    .map(ReleaseTrackId::of)
                    .collect();
                edits::want(library, &release_tracks)
            }

            Self::NowPlaying => {
                let zone = self.zone_in(&arguments)?;
                let _: Nothing = self.taken(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::now_playing(&*player))
            }

            Self::Control => {
                let zone = self.zone_in(&arguments)?;
                let asked: Controlled = self.taken(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::control(&*player, asked.action))
            }

            Self::Seek => {
                let zone = self.zone_in(&arguments)?;
                let by = self.seeking(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::seek(&*player, by))
            }

            Self::SetVolume => {
                let zone = self.zone_in(&arguments)?;
                let volume = self.volume(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::set_volume(&*player, volume))
            }

            Self::Queue => {
                let zone = self.zone_in(&arguments)?;
                let asked: Limited = self.taken(arguments)?;
                transport::player_in(players, zone.as_ref()).and_then(|player| {
                    transport::queue(&*player, rows(asked.limit, QUEUED_BY_DEFAULT))
                })
            }

            Self::AddToQueue => {
                let zone = self.zone_in(&arguments)?;
                let adding = self.adding(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::add(&*player, library, &adding))
            }

            Self::RemoveFromQueue => {
                let zone = self.zone_in(&arguments)?;
                let row = self.queue_row(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::remove(&*player, row))
            }

            Self::PlayPlaylist => {
                let zone = self.zone_in(&arguments)?;
                let asked: Choosing = self.taken(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::play_playlist(&*player, &asked.playlist))
            }

            Self::SleepTimer => {
                let zone = self.zone_in(&arguments)?;
                let until = self.sleeping(arguments)?;
                transport::player_in(players, zone.as_ref())
                    .and_then(|player| transport::set_sleep(&*player, until))
            }

            Self::Zones => {
                let _: Nothing = self.taken(arguments)?;
                transport::zones(players)
            }

            Self::MovePlayback => {
                let asked: Moving = self.taken(arguments)?;
                let from = asked
                    .zone
                    .map(|zone| self.zone_asked(Field("zone"), zone))
                    .transpose()?;
                let to = self.zone_asked(Field("to"), asked.to)?;
                transport::move_playback(players, from.as_ref(), &to)
            }

            Self::StartScan => {
                let asked: Scanning = self.taken(arguments)?;
                passes.scan(
                    library,
                    &ScanAsked {
                        roots: asked.roots,
                        full: asked.full,
                        follow_links: asked.follow_links,
                    },
                )
            }

            Self::ForgetFolder => {
                let asked: Forgetting = self.taken(arguments)?;
                passes.forget_folder(library, &asked.folder)
            }

            Self::StartLookup => {
                let asked: LookingUp = self.taken(arguments)?;
                passes.look_up(library, asked.refresh)
            }

            Self::StartPoll => {
                let asked: Polling = self.taken(arguments)?;
                passes.poll(library, asked.again)
            }

            Self::LibraryPasses => {
                let _: Nothing = self.taken(arguments)?;
                Ok(passes.states())
            }

            Self::StopPass => {
                let asked: Stopping = self.taken(arguments)?;
                Ok(passes.stop(asked.pass))
            }
        })
    }

    fn within_limits(self, arguments: &Value) -> std::result::Result<(), Refusal> {
        let Some(fields) = arguments.as_object() else {
            return Ok(());
        };

        for (key, value) in fields {
            let Some(text) = value.as_str() else {
                continue;
            };
            let Some((field, most)) = limit_of(key) else {
                continue;
            };

            if text.chars().nth(most).is_some() {
                return Err(Refusal::TooLongField {
                    tool: self,
                    field,
                    most,
                });
            }
        }
        Ok(())
    }

    fn taken<Asked: DeserializeOwned>(
        self,
        arguments: Value,
    ) -> std::result::Result<Asked, Refusal> {
        serde_json::from_value(arguments)
            .map_err(|source| Refusal::BadArguments { tool: self, source })
    }

    fn zone_in(self, arguments: &Value) -> std::result::Result<Option<ZoneAsked>, Refusal> {
        let asked: Zoned = self.taken(arguments.clone())?;

        asked
            .zone
            .map(|zone| self.zone_asked(Field("zone"), zone))
            .transpose()
    }

    fn zone_asked(self, field: Field, zone: ZoneArg) -> std::result::Result<ZoneAsked, Refusal> {
        match zone {
            ZoneArg::Numbered(number) => u32::try_from(number)
                .ok()
                .and_then(ZoneId::new)
                .map(ZoneAsked::Numbered)
                .ok_or(Refusal::OutOfRange { tool: self, field }),

            ZoneArg::Named(name) if name.trim().is_empty() => {
                Err(Refusal::Unreadable { tool: self, field })
            }

            ZoneArg::Named(name) => Ok(ZoneAsked::read(&name)),
        }
    }

    fn profile(self, text: &str) -> std::result::Result<ProfileLink, Refusal> {
        ProfileLink::read(text).ok_or(Refusal::Unreadable {
            tool: self,
            field: Field("link"),
        })
    }

    fn queue_row(self, arguments: Value) -> std::result::Result<TrackId, Refusal> {
        let asked: Removing = self.taken(arguments)?;

        asked
            .queue_id
            .trim()
            .parse()
            .map(TrackId::of)
            .map_err(|_| Refusal::Unreadable {
                tool: self,
                field: Field("queue_id"),
            })
    }

    fn seeking(self, arguments: Value) -> std::result::Result<Seeking, Refusal> {
        let asked: Seeked = self.taken(arguments)?;
        let out_of_range = || Refusal::OutOfRange {
            tool: self,
            field: Field("seconds"),
        };

        let span = Duration::try_from_secs_f64(asked.seconds.abs()).map_err(|_| out_of_range())?;

        Ok(if asked.seconds.is_sign_negative() {
            Seeking::Backward(span)
        } else {
            Seeking::Forward(span)
        })
    }

    fn volume(self, arguments: Value) -> std::result::Result<Volume, Refusal> {
        let asked: Loudness = self.taken(arguments)?;
        let out_of_range = || Refusal::OutOfRange {
            tool: self,
            field: Field("percent"),
        };

        if !(0.0..=WHOLE).contains(&asked.percent) {
            return Err(out_of_range());
        }
        Volume::new((asked.percent / WHOLE) as f32).map_err(|_| out_of_range())
    }

    fn adding(self, arguments: Value) -> std::result::Result<Adding, Refusal> {
        let asked: Queueing = self.taken(arguments)?;

        Ok(Adding {
            wanted: self.wanted(asked.track_ids, asked.query, asked.limit)?,
            next: asked.next,
            play: asked.play,
        })
    }

    fn wanted(
        self,
        track_ids: Option<Vec<NonZeroU64>>,
        query: Option<String>,
        limit: Option<usize>,
    ) -> std::result::Result<Wanted, Refusal> {
        match (track_ids, query) {
            (Some(ids), None) => Ok(Wanted::Tracks(self.track_ids(ids)?)),
            (None, Some(query)) => Ok(Wanted::Matching {
                query: self.unblank(Field("query"), query)?,
                most: rows(limit, QUEUED_BY_DEFAULT),
            }),
            (Some(_), Some(_)) | (None, None) => Err(Refusal::OneOf {
                tool: self,
                fields: &[Field("track_ids"), Field("query")],
            }),
        }
    }

    fn unblank(self, field: Field, text: String) -> std::result::Result<String, Refusal> {
        if text.trim().is_empty() {
            return Err(Refusal::BlankField { tool: self, field });
        }
        Ok(text)
    }

    fn chosen_songs(self, ids: Vec<NonZeroU64>) -> std::result::Result<Vec<TrackId>, Refusal> {
        if ids.is_empty() {
            return Err(Refusal::OutOfRange {
                tool: self,
                field: Field("track_ids"),
            });
        }
        self.track_ids(ids)
    }

    fn track_ids(self, ids: Vec<NonZeroU64>) -> std::result::Result<Vec<TrackId>, Refusal> {
        Ok(self
            .capped(Field("track_ids"), ids)?
            .into_iter()
            .map(TrackId::of)
            .collect())
    }

    fn capped(
        self,
        field: Field,
        ids: Vec<NonZeroU64>,
    ) -> std::result::Result<Vec<NonZeroU64>, Refusal> {
        if ids.len() > MOST_ROWS {
            return Err(Refusal::TooMany {
                tool: self,
                field,
                most: MOST_ROWS,
            });
        }
        Ok(ids)
    }

    fn marking(self, arguments: Value) -> std::result::Result<Marking, Refusal> {
        let asked: Marked = self.taken(arguments)?;
        let favoured: Vec<Favoured> = self
            .capped(Field("track_ids"), asked.track_ids)?
            .into_iter()
            .map(|id| Favoured::Track(TrackId::of(id)))
            .chain(
                self.capped(Field("album_ids"), asked.album_ids)?
                    .into_iter()
                    .map(|id| Favoured::Album(AlbumId::of(id))),
            )
            .chain(
                self.capped(Field("artist_ids"), asked.artist_ids)?
                    .into_iter()
                    .map(|id| Favoured::Artist(ArtistId::of(id))),
            )
            .collect();

        if favoured.is_empty() {
            return Err(Refusal::AtLeastOneOf {
                tool: self,
                fields: &[Field("track_ids"), Field("album_ids"), Field("artist_ids")],
            });
        }

        Ok(Marking {
            favoured,
            favourite: asked.favourite,
        })
    }

    fn filling(self, arguments: Value) -> std::result::Result<(String, Filling), Refusal> {
        let asked: Creating = self.taken(arguments)?;
        let filling = match (asked.track_ids, asked.query, asked.fills_from) {
            (None, None, None) => Filling::Empty,
            (Some(ids), None, None) => Filling::Rows(Wanted::Tracks(self.track_ids(ids)?)),
            (None, Some(query), None) => Filling::Rows(Wanted::Matching {
                query: self.unblank(Field("query"), query)?,
                most: rows(asked.limit, QUEUED_BY_DEFAULT),
            }),
            (None, None, Some(query)) => Filling::Search {
                query: self.unblank(Field("fills_from"), query)?,
                most: asked.limit.map(|most| most.clamp(1, MOST_ROWS)),
            },

            _ => {
                return Err(Refusal::AtMostOneOf {
                    tool: self,
                    fields: &[Field("track_ids"), Field("query"), Field("fills_from")],
                });
            }
        };

        Ok((asked.name, filling))
    }

    fn dropping(self, arguments: Value) -> std::result::Result<(String, Dropping), Refusal> {
        let asked: Dropped = self.taken(arguments)?;
        let dropping = match (asked.row, asked.through_row, asked.matching) {
            (Some(row), through, None) => {
                let through = through.unwrap_or(row);

                if through < row {
                    return Err(Refusal::OutOfRange {
                        tool: self,
                        field: Field("through_row"),
                    });
                }
                Dropping::Rows(Span::between(row, through))
            }

            (None, None, Some(matching)) => Dropping::Matching(matching),

            _ => {
                return Err(Refusal::OneOf {
                    tool: self,
                    fields: &[Field("row"), Field("matching")],
                });
            }
        };

        Ok((asked.playlist, dropping))
    }

    fn sleeping(self, arguments: Value) -> std::result::Result<Option<Until>, Refusal> {
        let asked: Sleeping = self.taken(arguments)?;

        match (asked.minutes, asked.at) {
            (Some(minutes), None) => Ok(Some(Until::After(Duration::from_secs(
                minutes.get().saturating_mul(SECONDS_A_MINUTE),
            )))),
            (None, Some(at)) => Ok(at.until()),
            (Some(_), Some(_)) | (None, None) => Err(Refusal::OneOf {
                tool: self,
                fields: &[Field("minutes"), Field("at")],
            }),
        }
    }
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

fn limit(default: usize, description: &str) -> Value {
    json!({
        "type": "integer",
        "minimum": 1,
        "maximum": MOST_ROWS,
        "default": default,
        "description": description,
    })
}

fn ids(description: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "integer", "minimum": 1 },
        "maxItems": MOST_ROWS,
        "description": description,
    })
}

fn zone(description: &str) -> Value {
    json!({
        "type": ["integer", "string"],
        "minimum": 1,
        "description": description,
    })
}

fn rows(asked: Option<usize>, default: usize) -> usize {
    asked.unwrap_or(default).clamp(1, MOST_ROWS)
}

#[derive(Deserialize)]
struct Nothing {}

#[derive(Deserialize)]
#[serde(untagged)]
enum ZoneArg {
    Numbered(u64),
    Named(String),
}

#[derive(Deserialize)]
struct Zoned {
    zone: Option<ZoneArg>,
}

#[derive(Deserialize)]
struct Moving {
    zone: Option<ZoneArg>,
    to: ZoneArg,
}

fn limit_of(key: &str) -> Option<(Field, usize)> {
    let named = NAME_FIELDS.into_iter().find(|field| field.0 == key);
    let queried = QUERY_FIELDS.into_iter().find(|field| field.0 == key);

    named
        .map(|field| (field, MOST_PLAYLIST_NAME_CHARS))
        .or_else(|| queried.map(|field| (field, MOST_QUERY_CHARS)))
}

fn with_lengths_capped(mut properties: Value) -> Value {
    if let Some(fields) = properties.as_object_mut() {
        for (key, schema) in fields {
            let is_text = schema["type"] == "string";

            if let (true, Some((_, most)), Some(schema)) =
                (is_text, limit_of(key), schema.as_object_mut())
            {
                schema.insert("maxLength".to_owned(), json!(most));
            }
        }
    }
    properties
}

#[derive(Deserialize)]
struct Searching {
    query: String,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Naming {
    named: Option<String>,
    skip: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Choosing {
    playlist: String,
}

#[derive(Deserialize)]
struct Replacement {
    playlist: String,
    track_ids: Option<Vec<NonZeroU64>>,
}

#[derive(Deserialize)]
struct Listing {
    playlist: String,
    matching: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Limited {
    limit: Option<usize>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WindowArg {
    Week,
    Month,
    Year,
    Everything,
}

impl WindowArg {
    pub(crate) const fn window(self) -> Window {
        match self {
            Self::Week => Window::Week,
            Self::Month => Window::Month,
            Self::Year => Window::Year,
            Self::Everything => Window::Everything,
        }
    }
}

#[derive(Deserialize)]
struct Windowed {
    window: Option<WindowArg>,
    top: Option<usize>,
}

#[derive(Deserialize)]
struct Controlled {
    action: Action,
}

#[derive(Deserialize)]
struct Seeked {
    seconds: f64,
}

#[derive(Deserialize)]
struct Loudness {
    percent: f64,
}

#[derive(Deserialize)]
struct Queueing {
    track_ids: Option<Vec<NonZeroU64>>,
    query: Option<String>,
    limit: Option<usize>,
    #[serde(default)]
    next: bool,
    #[serde(default)]
    play: bool,
}

#[derive(Deserialize)]
struct Narrowed {
    query: Option<String>,
    limit: Option<usize>,
}

const fn favoured_by_default() -> bool {
    true
}

#[derive(Deserialize)]
struct Marked {
    #[serde(default)]
    track_ids: Vec<NonZeroU64>,
    #[serde(default)]
    album_ids: Vec<NonZeroU64>,
    #[serde(default)]
    artist_ids: Vec<NonZeroU64>,
    #[serde(default = "favoured_by_default")]
    favourite: bool,
}

#[derive(Deserialize)]
struct Creating {
    name: String,
    track_ids: Option<Vec<NonZeroU64>>,
    query: Option<String>,
    fills_from: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Appending {
    playlist: String,
    track_ids: Option<Vec<NonZeroU64>>,
    query: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Dropped {
    playlist: String,
    row: Option<usize>,
    through_row: Option<usize>,
    matching: Option<String>,
}

const fn upkeep(in_step: bool) -> Upkeep {
    match in_step {
        true => Upkeep::InStep,
        false => Upkeep::Once,
    }
}

#[derive(Deserialize)]
struct ImportingALink {
    link: String,
    name: Option<String>,
    #[serde(default)]
    in_step: bool,
}

const fn followed_by_default() -> bool {
    true
}

#[derive(Deserialize)]
struct FollowingAProfile {
    link: String,
    #[serde(default = "followed_by_default")]
    in_step: bool,
}

#[derive(Deserialize)]
struct StoppingAProfile {
    link: String,
}

#[derive(Deserialize)]
struct KeepingInStep {
    playlist: String,
    in_step: bool,
}

#[derive(Deserialize)]
struct Renaming {
    playlist: String,
    to: String,
}

#[derive(Deserialize)]
struct WantingTracks {
    release_track_ids: Vec<NonZeroU64>,
}

#[derive(Deserialize)]
struct Removing {
    queue_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SleepAt {
    EndOfTrack,
    EndOfQueue,
    Off,
}

impl SleepAt {
    const ALL: [Self; 3] = [Self::EndOfTrack, Self::EndOfQueue, Self::Off];

    const fn name(self) -> &'static str {
        match self {
            Self::EndOfTrack => "end_of_track",
            Self::EndOfQueue => "end_of_queue",
            Self::Off => "off",
        }
    }

    const fn until(self) -> Option<Until> {
        match self {
            Self::EndOfTrack => Some(Until::EndOfTrack),
            Self::EndOfQueue => Some(Until::EndOfQueue),
            Self::Off => None,
        }
    }
}

#[derive(Deserialize)]
struct Sleeping {
    minutes: Option<NonZeroU64>,
    at: Option<SleepAt>,
}

#[derive(Deserialize)]
struct Scanning {
    #[serde(default)]
    roots: Vec<PathBuf>,
    #[serde(default)]
    full: bool,
    #[serde(default)]
    follow_links: bool,
}

#[derive(Deserialize)]
struct Undoing {
    #[serde(default)]
    redo: bool,
}

#[derive(Deserialize)]
struct Forgetting {
    folder: PathBuf,
}

#[derive(Deserialize)]
struct LookingUp {
    #[serde(default)]
    refresh: bool,
}

#[derive(Deserialize)]
struct Polling {
    #[serde(default)]
    again: bool,
}

#[derive(Deserialize)]
struct Stopping {
    pass: Pass,
}
