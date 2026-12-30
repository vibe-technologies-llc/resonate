use std::time::Duration;

use resonate_providers::{Error, Id, Named, PlaysInPlace, ProviderOp, Rating};
use serde_json::{Value, json};

use crate::support::api::{Asked, Canned, Fake, Tokens};

const SEARCH: &str = include_str!("fixtures/search.json");
const ALBUM: &str = include_str!("fixtures/album.json");
const ARTIST: &str = include_str!("fixtures/artist.json");
const ARTIST_ALBUMS: &str = include_str!("fixtures/artist_albums.json");
const SHOW: &str = include_str!("fixtures/show.json");
const SHOW_EPISODES: &str = include_str!("fixtures/show_episodes.json");
const PLAYLIST: &str = include_str!("fixtures/playlist.json");
const PLAYLIST_ITEMS: &str = include_str!("fixtures/playlist_items.json");

const ALBUM_ID: &str = "1DFixLWuPkv3KT3TnV35m3";
const ARTIST_ID: &str = "0TnOYISbd1XYRBk9myaseg";
const SHOW_ID: &str = "5CfCWKI5pZ28U0uOzXkDHe";
const PLAYLIST_ID: &str = "37i9dQZF1DXcBWIGoYBM5M";

fn id(text: &str) -> Id {
    Id::new(text).expect("an id")
}

fn query_has(asked: &Asked, pair: &str) -> bool {
    asked.query.split('&').any(|part| part == pair)
}

fn offset_of(asked: &Asked) -> usize {
    asked
        .query
        .split('&')
        .find_map(|part| part.strip_prefix("offset="))
        .and_then(|offset| offset.parse().ok())
        .unwrap_or_default()
}

fn track_names(from: usize, count: usize) -> Value {
    Value::Array(
        (from..from + count)
            .map(|at| {
                json!({
                    "id": format!("{at:0>22}"),
                    "name": format!("Track {at}"),
                    "artists": [{"name": "Ada Lind"}],
                    "disc_number": 1 + at / 30,
                    "track_number": at + 1,
                    "duration_ms": 1000,
                })
            })
            .collect(),
    )
}

fn fixtures(asked: &Asked, _heard: usize) -> Canned {
    let path = asked.path.trim_start_matches("/v1/");

    match path {
        "search" => Canned::json(SEARCH),
        "artists/0TnOYISbd1XYRBk9myaseg" => Canned::json(ARTIST),
        "artists/0TnOYISbd1XYRBk9myaseg/albums" => Canned::json(ARTIST_ALBUMS),
        "shows/5CfCWKI5pZ28U0uOzXkDHe" => Canned::json(SHOW),
        "shows/5CfCWKI5pZ28U0uOzXkDHe/episodes" => Canned::json(SHOW_EPISODES),
        "playlists/37i9dQZF1DXcBWIGoYBM5M" => Canned::json(PLAYLIST),
        "playlists/37i9dQZF1DXcBWIGoYBM5M/items" => Canned::json(PLAYLIST_ITEMS),
        "albums/1DFixLWuPkv3KT3TnV35m3" => Canned::json(ALBUM),
        "albums/1DFixLWuPkv3KT3TnV35m3/tracks" => match offset_of(asked) {
            0 => Canned::json(&json!({"items": track_names(0, 50), "next": "more"}).to_string()),
            _ => Canned::json(&json!({"items": track_names(50, 3), "next": null}).to_string()),
        },
        _ => Canned::status(404),
    }
}

#[test]
fn a_search_lists_songs_albums_artists_playlists_shows_and_episodes_from_one_ask() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let found = spotify.search("slow water").expect("a search");

    assert_eq!(found.songs.len(), 2);
    assert_eq!(found.albums.len(), 2);
    assert_eq!(found.artists.len(), 1);
    assert_eq!(found.mixes.len(), 1);
    assert_eq!(found.songs[1].id.as_str(), "episode:512ojhOuo1ktJprKbVcKyQ");
    assert!(
        found
            .albums
            .iter()
            .any(|album| album.id.as_str() == format!("show:{SHOW_ID}"))
    );
    assert_eq!(
        found.mixes[0].id.as_str(),
        format!("playlist:{PLAYLIST_ID}")
    );

    let asked = fake.heard();

    assert_eq!(asked.len(), 1);
    assert!(query_has(&asked[0], "limit=10"));
    assert!(query_has(
        &asked[0],
        "type=track%2Calbum%2Cartist%2Cplaylist%2Cshow%2Cepisode"
    ));
}

#[test]
fn a_song_is_read_with_its_artists_album_disc_track_length_cover_and_explicit_mark() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let found = spotify.search("slow water").expect("a search");
    let song = &found.songs[0];

    assert_eq!(song.title, "Slow Water");
    assert_eq!(song.artist_line().as_deref(), Some("Ada Lind, Bo Park"));
    assert_eq!(song.album.as_deref(), Some("Low Tide"));
    assert_eq!((song.disc, song.track), (Some(1), Some(3)));
    assert_eq!(song.length, Some(Duration::from_secs(215)));
    assert_eq!(song.suffix, None);
    assert_eq!(song.favourite, None);
    assert_eq!(song.rating, Rating::Explicit);
    assert_eq!(
        song.cover.as_ref().map(Id::as_str),
        Some("ab67616d0000b2731111111111111111111111aa")
    );

    let episode = &found.songs[1];

    assert_eq!(episode.artist_line().as_deref(), Some("Notes Radio"));
    assert_eq!(episode.album.as_deref(), Some("Signal Notes"));
    assert_eq!(episode.length, Some(Duration::from_secs(1800)));

    let show = found
        .albums
        .iter()
        .find(|album| album.id.as_str().starts_with("show:"))
        .expect("a show");

    assert_eq!(show.artist.as_deref(), Some("Notes Radio"));
    assert_eq!(show.songs, Some(42));
}

#[test]
fn an_album_is_read_whole_across_pages_with_disc_and_track() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let album = spotify.album(&id(ALBUM_ID)).expect("an album");

    assert_eq!(album.album.name, "Low Tide");
    assert_eq!(album.album.year, Some(2021));
    assert_eq!(album.songs.len(), 53);
    assert_eq!(album.songs[0].title, "Track 0");
    assert_eq!(album.songs[52].title, "Track 52");
    assert_eq!(album.songs[52].track, Some(53));
    assert_eq!(album.songs[52].disc, Some(2));
    assert_eq!(album.songs[0].album.as_deref(), Some("Low Tide"));
    assert!(album.songs.iter().all(|song| song.cover.is_some()));

    let offsets: Vec<usize> = fake
        .heard()
        .iter()
        .filter(|asked| asked.path.ends_with("/tracks"))
        .map(offset_of)
        .collect();

    assert_eq!(offsets, [0, 50]);
}

#[test]
fn a_page_that_repeats_its_next_forever_ends_when_it_adds_nothing() {
    let fake = Fake::serving(|asked, heard| {
        if asked.path.ends_with("/tracks") {
            let items = if offset_of(asked) == 0 {
                track_names(0, 2)
            } else {
                json!([])
            };

            return Canned::json(&json!({"items": items, "next": "again"}).to_string());
        }
        fixtures(asked, heard)
    });
    let spotify = fake.spotify(Tokens::granting(""));

    let album = spotify.album(&id(ALBUM_ID)).expect("an album");

    let page_asks = fake
        .heard()
        .iter()
        .filter(|asked| asked.path.ends_with("/tracks"))
        .count();

    assert_eq!(album.songs.len(), 2);
    assert_eq!(page_asks, 2);
}

#[test]
fn a_podcast_is_an_album_of_its_episodes_newest_first() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let show = spotify
        .album(&id(&format!("show:{SHOW_ID}")))
        .expect("a show");

    let titles: Vec<&str> = show.songs.iter().map(|song| song.title.as_str()).collect();

    assert_eq!(show.album.name, "Signal Notes");
    assert_eq!(show.album.songs, Some(3));
    assert_eq!(titles, ["On Tape Hiss", "On Cartridges", "On Cables"]);
    assert!(
        show.songs
            .iter()
            .all(|song| song.id.as_str().starts_with("episode:"))
    );
    assert_eq!(show.songs[0].artist_line().as_deref(), Some("Notes Radio"));
    assert_eq!(show.songs[2].rating, Rating::Explicit);
}

#[test]
fn a_playlist_passes_over_local_and_vanished_items_and_keeps_episodes() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let mix = spotify
        .mix(&id(&format!("playlist:{PLAYLIST_ID}")))
        .expect("a playlist");

    let ids: Vec<&str> = mix.songs.iter().map(|song| song.id.as_str()).collect();

    assert_eq!(mix.mix.name, "Quiet Hours");
    assert_eq!(
        ids,
        ["4uLU6hMCjMI75M1A2tKUQC", "episode:512ojhOuo1ktJprKbVcKyQ"]
    );

    let asked = fake.heard();
    let items = asked
        .iter()
        .find(|asked| asked.path.ends_with("/items"))
        .expect("the items asked");

    assert!(query_has(items, "limit=100"));
}

#[test]
fn an_artist_lists_its_albums_singles_and_compilations_but_not_its_appearances() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let artist = spotify.artist(&id(ARTIST_ID)).expect("an artist");

    let names: Vec<&str> = artist
        .albums
        .iter()
        .map(|album| album.name.as_str())
        .collect();

    assert_eq!(artist.artist.name, "Ada Lind");
    assert_eq!(artist.artist.albums, Some(3));
    assert_eq!(names, ["Low Tide", "Slow Water", "Collected"]);
    assert_eq!(artist.albums[1].year, Some(2022));

    let asked = fake.heard();
    let albums = asked
        .iter()
        .find(|asked| asked.path.ends_with("/albums"))
        .expect("the albums asked");

    assert!(query_has(
        albums,
        "include_groups=album%2Csingle%2Ccompilation"
    ));
    assert!(query_has(albums, "limit=50"));
}

#[test]
fn a_spotify_song_is_never_streamed_and_a_browse_only_account_plays_nothing_away() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let streamed = spotify.streamed(&id("4uLU6hMCjMI75M1A2tKUQC"));

    assert!(matches!(
        streamed,
        Err(Error::NotOffered {
            op: ProviderOp::Stream,
            ..
        })
    ));
    assert!(!spotify.plays_away());
    assert!(!spotify.plays_songs());
    assert!(!spotify.keeps_songs());
    assert_eq!(spotify.title(), "Spotify");
    assert_eq!(spotify.artists().expect("none").len(), 0);
    assert!(fake.heard().is_empty());
}

#[test]
fn a_cover_from_any_host_but_spotifys_image_host_is_never_asked() {
    let fake = Fake::serving(|asked, heard| {
        if asked.path.ends_with("/search") {
            return Canned::json(
                &json!({"albums": {"items": [{
                    "id": ALBUM_ID, "name": "Elsewhere",
                    "images": [
                        {"url": "https://evil.example/image/ab67616d0000b273aaaa", "width": 640},
                        {"url": "http://i.scdn.co/image/ab67616d0000b273bbbb", "width": 640},
                        {"url": "https://i.scdn.co.evil.example/image/ab67616d0000b273cccc", "width": 640}
                    ]
                }]}})
                .to_string(),
            );
        }
        fixtures(asked, heard)
    });
    let spotify = fake.spotify(Tokens::granting(""));

    let found = spotify.search("elsewhere").expect("a search");

    assert_eq!(found.albums.len(), 1);
    assert_eq!(found.albums[0].cover, None);
    assert_eq!(fake.heard().len(), 1);

    let refused = spotify.cover(&id("../../v1/me"), 300);

    assert!(refused.is_err());
    assert_eq!(fake.heard().len(), 1);
}

#[test]
fn a_cover_is_fetched_from_the_image_path_by_its_id() {
    let fake = Fake::serving(|asked, heard| {
        if asked.path.starts_with("/image/") {
            return Canned::json("image-bytes");
        }
        fixtures(asked, heard)
    });
    let spotify = fake.spotify(Tokens::granting(""));

    let bytes = spotify
        .cover(&id("ab67616d0000b2731111111111111111111111aa"), 300)
        .expect("a cover");

    assert_eq!(bytes, b"image-bytes");
    assert_eq!(
        fake.heard()[0].path,
        "/image/ab67616d0000b2731111111111111111111111aa"
    );
    assert_eq!(fake.heard()[0].authorization, None);
}

#[test]
fn a_cover_of_a_named_item_is_the_first_image_it_carries() {
    let fake = Fake::serving(fixtures);
    let spotify = fake.spotify(Tokens::granting(""));

    let cover = spotify
        .cover_of(&Named::Artist(id(ARTIST_ID)))
        .expect("a cover");

    assert_eq!(cover.as_str(), "ab6761610000e5eb2222222222222222222222bb");
}
