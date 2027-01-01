mod alternatives;
mod answers;
mod arriving;
mod batched;
mod chosen;
mod copies;
mod covered;
mod credits;
mod db;
mod deleted;
mod elsewhere;
mod enrich;
mod enriched;
mod error;
mod everywhere;
mod explore;
#[cfg(feature = "faults")]
#[doc(hidden)]
pub mod faults;
mod filed;
mod filters;
mod fingerprint;
mod foresight;
mod forgetting;
mod hearing;
mod hinted;
mod history;
mod identical;
mod import;
mod json;
mod keeps;
mod kept_listens;
mod keyed;
mod learning;
#[cfg(test)]
mod left_alone;
mod likeness;
mod linked;
mod listen_lines;
mod loose;
mod m3u;
mod meant;
mod model;
mod moves;
mod new_releases;
mod numerals;
mod offered;
mod organise;
mod outcomes;
mod paged;
mod pass;
mod played_in_place;
mod playlist;
mod pls;
mod query;
mod reach;
mod reading;
mod recompress;
mod recompressing;
mod reference;
mod relevance;
mod renamed;
mod replacing;
mod rescaled;
mod resumed;
mod retag;
#[cfg(test)]
mod said;
mod scan;
mod schema;
mod scrobble;
mod search;
mod searching;
mod services;
mod share;
mod sheet;
mod sheeted;
mod songs;
mod sourced;
mod spelling;
mod statistics;
mod stem;
mod store;
mod studies;
mod suggest;
mod sung;
mod supply;
mod synced;
mod take_in;
mod traded;
#[cfg(unix)]
mod trash;
mod tuning;
mod undo;
mod unreplacing;
mod vaulted;
mod versions;
mod volumes;
mod walk;
mod watch;
mod weighing;
mod wrapped;
mod xspf;

mod words {
    include!(concat!(env!("OUT_DIR"), "/words.rs"));
}

pub use resonate_analysis::{Cutoff, LossyGuess, Study, Verdict};
pub use resonate_codec::{
    Codec, CoverArt, Covers, Drawing, FileTags, Hinting, ImageFormat, Pictured, Picturing,
    Popularity, Raster, Rated, SheetEdit, SheetField, SheetScope, Sources, StandIn, Standing,
    StoodIn, TagEdit, TagField, TagSet, TagSink, TagSource, Tagged,
};
pub use resonate_core::{Chromaprint, Isrc, Link, Mbid, Relation, Service, TextEncoding};
pub use resonate_vault::{
    BlockKind, Compacting, Encoding, Form, Halt, HeadFault, HeldFile, Holdings, Keeping,
    Kept as KeptInVault, KeptCover, Reframing, Refusal as VaultRefusal, Taking, Vault, VaultFiles,
    VaultKey,
};

#[cfg(fuzzing)]
pub fn read_a_playlist_sheet(text: &str) {
    let _ = crate::sheet::parse(
        text,
        std::path::Path::new("/music"),
        &resonate_core::ShareHosts::none(),
    );
}

pub use explore::{
    EXPLORE_CACHE_DAYS, ExploreBlueprint, ExploreCache, ExploreOffer, ExplorePlaylist,
    ExplorePlaylistKind, ExplorePlaylists, ExploreProfile, ExploreResult, ExploreSources,
    ExploreStore, ExploreTrack, HydratedBlueprints, MixEntry, artists_for_explore,
    explore_blueprints, explore_seeds, weave_mix,
};

pub use crate::{
    arriving::{ARRIVING, Arrived, HEARD_IF_ARRIVING_WITHIN},
    chosen::{Chosen, ChosenVersion, Played, Variants},
    copies::{Copies, IdenticalCopy},
    covered::FolderCovers,
    credits::KnownArtists,
    db::{
        Bookmark, BookmarkId, CatalogStamp, HiddenTracks, Library, ReaderShare, SizedAfter,
        SizedFile, SyncedBookmark, Turn, WrittenElsewhere,
    },
    deleted::{Deleted, Removal, Trashes},
    elsewhere::{
        ALBUMS_FOUND_ELSEWHERE_AT_MOST, ARTISTS_FOUND_ELSEWHERE_AT_MOST, AlbumFound, ArtistFound,
        Covering, FOUND_ELSEWHERE_AT_MOST, Found, Performer, SongsAsked, Sung, Uncovered,
        albums_still_answering, artists_still_answering, asks_elsewhere,
        in_the_order_worth_offering, ranked_songs, songs_asked, still_answering, weighed_for,
    },
    enrich::{
        Breadth, Certainty, EnrichOptions, EnrichProgress, EnrichStats, EnrichSummary, Fit,
        Fruitless, Identified, Pace, RECOGNITIONS_REFUSED_BEFORE_GIVING_UP, REFRESH_AFTER,
        REFRESH_SPREAD, REFUSALS_THAT_END_A_PASS, REFUSED_AGAIN_AFTER, RETRY_AFTER, Sought,
        Stopped, VARIOUS_ARTISTS, WAITS, Waits, agreement, best_recording, best_release,
        closest_release, group_asked, needs_its_releases_told, recording_asked, release_asked,
        the_strict_recording, top_group, top_release, worth_keeping,
    },
    enriched::{COVERS_ASKED_AGAIN_AFTER, PORTRAITS_ASKED_AGAIN_AFTER, due_again, due_parameters},
    error::{
        EncodedColumn, Error, FieldName, KeyColumn, LayoutFault, MoveOp, OrderedColumn,
        PlaylistName, RecompressOp, Result, SchemaFingerprint, StoreOp, TagName, TrashOp,
    },
    everywhere::DeletedEverywhere,
    filed::DeliveryFolder,
    filters::{MinimumLength, MusicExtensions, MusicFilters},
    fingerprint::{Fingerprinters, Fingerprints, NoFingerprints, Printed, Recognition, Sounded},
    foresight::FORESEEN_FOR,
    hearing::{RefusedBefore, Refusing, Reply, either_way},
    hinted::{StudiedHints, StudiedSong, album_loudness_of},
    history::{Aged, HistoryKept},
    identical::{identical_among, kept_first, same_bytes},
    import::{
        ImportOptions, ImportPlan, ImportProgress, ImportStats, ImportSummary, Passed, Passing,
        Vaulted, Wanted,
    },
    keeps::{
        KeepStopped, KeepSummary, Kept as KeptSong, KeptAs, KeptList, PlaylistToKeep, SongToKeep,
    },
    kept_listens::{
        HistoryLines, HistoryPages, KeptListens, LINES_READ_AS, LISTENS_READ_AT_ONCE, Unpinned,
        bring_in_file, bring_in_history, bring_in_lines, bring_in_stream, history_lines,
    },
    learning::Learning,
    linked::{
        AlbumLink, AlbumNames, ArtistLink, Barcode, FollowedLink, FollowedPlaylist, LinkNames,
        Linked, LinkedPlaylist, LinkedProfile, ListedSong, PlaylistLink, ProfileLink,
        ProfilePlaylist, SongLink, is_a_followed_link,
    },
    listen_lines::{ListenFault, heard_in_lines, line_of},
    meant::{ByArtist, Meant},
    model::{
        Album, AlbumToAsk, Artist, ArtistDetail, ArtistToAsk, ArtistTopTrack, ArtistTotals,
        AsDrawn, Compacted, Counted, CoverSource, Cut, Exported, Favoured, HeldMedium,
        HeldReleaseTrack, Imported, KeptCorrection, KeptIndex, KeptLyrics, Listen, Measured,
        Missing, MissingTrack, NamedPlaylist, Playing, Playlist, PlaylistEntry, PlaylistFormat,
        PortraitWanted, Pruned, ReleaseDetail, Released, Track, TrackToAsk, Unfinished,
        UnheldRelease, VaultObject, Want,
    },
    new_releases::{
        A_LATE_ENTRY_STAYS_NEW_FOR, NEW_RELEASES_ASKED_AGAIN_AFTER, NEW_RELEASES_LISTED_AT_MOST,
        NewFrom, NewRelease, NewReleasesHandle, NewReleasesOptions, NewReleasesProgress,
        NewReleasesStats, NewReleasesSummary, is_new, new_since, released_on,
    },
    organise::{
        Companion, DEFAULT_LAYOUT, Field, Layout, Move, Named, Naming, OrganiseOptions,
        OrganiseProgress, OrganiseStats, OrganiseSummary, Plan, Refusal, Refused, Sidecar,
    },
    outcomes::{Outcome, Section},
    pass::{
        Cancelling, EnrichHandle, ImportHandle, OrganiseHandle, PassHandle, PassKind, PollHandle,
        RetagHandle, ScanHandle, TakeInHandle, VaultWeighingHandle,
    },
    played_in_place::PlayedInPlace,
    playlist::{Filled, MOST_PLAYLIST_NAME_CHARS, Mirrored, cuts_listed_in},
    query::{
        AlbumOrder, AlbumQuery, ArtistOrder, ArtistQuery, Direction, Kept, LaterOrder,
        PlaylistOrder, RowOrder, SavedQuery, SearchResults, SortOrder, TrackQuery,
    },
    recompress::{
        Ceiling, KeptOriginal, RecompressStage, Recompressed, Shrunk, SoundShape, recompress_into,
    },
    recompressing::{
        RecompressCandidate, RecompressHandle, RecompressProgress, RecompressStats,
        RecompressSummary, RecompressedFile,
    },
    reference::{
        AlbumMatch, ArtistMatch, ArtistPressings, ArtistProfile, ArtistRelease, BarcodeMatch,
        Credit, Discography, Genre, GroupAsked, GroupMatch, GroupRelease, Issued, LifeSpan,
        LookupOp, LyricDetail, LyricText, LyricsAsked, Medium, Recording, RecordingAsked,
        RecordingMatch, RecordingRelease, Reference, Release, ReleaseAsked, ReleaseGroup,
        ReleaseMatch, ReleaseTrack, StreamAsked, Wording, apple_music_urls, deezer_urls,
        may_be_pictured, portrait_urls, soundcloud_urls, spotify_urls, wikidata_urls,
        wikipedia_urls,
    },
    renamed::NamesMoved,
    replacing::{Looked, LookingFor, Replaceable, Replaced, Replacing},
    retag::{
        PassedOver, RetagOptions, RetagProgress, RetagStats, RetagSummary, Retagging, Unwritten,
        Written,
    },
    scan::{
        Failure, Failures, NamedByTheFile, ScanObserver, ScanOptions, ScanProgress, ScanStats,
        ScanSummary, disc_in_folder, named_by_the_file,
    },
    scrobble::{
        Billed, Halted, LOVES_TOLD_AT_ONCE, LastfmApproval, LastfmSession, LastfmSignIn,
        ListeningService, Love, Loved, LovedNames, LovesTold, Pending, SUBMITTED_AT_ONCE, Scrobble,
        Scrobbler, Scrobblers, SignsInToSpotify, SpotifyApproval, SpotifySignInFailure, Submitted,
        TokenHeld, refused_for_good, told_chunk,
    },
    search::{
        Asked, Clause, ClockUnit, Column, Compare, Condition, Grain, KeySpelling, Lit, Reach,
        Search, Shape, Term, Word, codec_named,
    },
    searching::{
        ALBUMS_OFFERED_AT_MOST, ARTISTS_OFFERED_AT_MOST, OfferedAlbum, OfferedArtist, Offers,
        SearchAnswer, SearchFailed, SearchOrder, SearchPart, SearchSource, SearchStanding,
        SearchStep, SearchWalk, Searcher, Searchers,
    },
    services::{
        AppleMusicLogin, HostedServices, Hosting, JellyfinLogin, JellyfinSession, Key, Reachable,
        ServiceAccount, ServiceKind, ServiceOrder, SubsonicLogin, TidalLogin, YoutubeMusicLogin,
        planned, reachable,
    },
    share::Shared,
    sheet::{
        Described, Listed, Sheet, SheetRow, Timed, parse as read_sheet, text_of as written_sheet,
    },
    sheeted::{SheetWanted, SheetWrite},
    songs::{AlbumNotHeld, pressing_of},
    sourced::{
        FilledFromTheLink, FollowedProfile, FromTheLink, KEPT_IN_STEP_EVERY, PlaylistSource, Upkeep,
    },
    spelling::{Spellings, spelt_alike},
    statistics::{Day, Habits, Listened, MostListened, Statistics, Window},
    store::{A_SMALL_COVER_BELOW, betters, codec_code, folded_letters},
    studies::{
        Agreement, HEARD_AT_LEAST, Heard, HeardAs, KeptPrint, Studied, StudiedTrack, StudyFilter,
        weighed_again,
    },
    suggest::{
        ARTISTS_OF_LATE_AT_MOST, ArtistHeard, Candidate, FeltSong, Filing, HALF_A_YEAR,
        Kind as SuggestionKind, Kinship, OF_LATE, PICTURED_BY_AT_MOST, Reason,
        SONGS_FELT_OF_LATE_AT_MOST, Suggestion, Weighed, artists_as_heard, artists_heard_lately,
        genres_ranked_by, lists_to_offer, songs_of_the_genre, worth_offering,
    },
    sung::{BETTERED_AFTER, LyricsAhead, MISSED_AGAIN_AFTER},
    supply::{
        ANSWERS_WITHIN, POLL_AGAIN_AFTER, PollOptions, PollProgress, PollStats, PollSummary,
        REFUSALS_REMEMBERED_FOR, RETRY_WAITS, TRIES_BEFORE_GIVING_UP,
    },
    synced::{
        HeldSong, HeldTags, OpenedSong, SharedAsRead, SongFiled, SyncedListen, SyncedPlaylist,
        SyncedQuery, SyncedQueryBody,
    },
    take_in::{
        Dropped, Landed, Looks, Passed as TakenPassed, Passing as TakenPassing, TakeInOptions,
        TakeInProgress, TakeInStats, TakeInSummary, take_in, weigh,
    },
    traded::{
        BroughtIn, HeardElsewhere, HeardOnce, HeardPage, History, HistoryFrom, HistoryRead,
        SAME_LISTEN_WITHIN, origin_of_two_in_one_second, stands_for_the_same_listen,
    },
    tuning::{HeardFigures, KeyStep, Tuning},
    undo::{Edit, Maker, Undoable},
    versions::{Quality, SongHeard, TheSong, VersionSought, better_held, rated_held, rating_of},
    walk::{
        Lifted, PERFORMERS_WEIGHED_AT_MOST, PICTURES_WAITING_AT_MOST, Queue, Readers, Reads, Seeks,
        Step, Walker, walk,
    },
    watch::{Overheard, RootsWatch},
    weighing::{
        VaultMended, VaultReframed, VaultUnreached, VaultWeighing, VaultWeighingProgress,
        VaultWeighingStats,
    },
};
