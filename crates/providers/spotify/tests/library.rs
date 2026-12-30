use resonate_providers::{Error, Id, Named, PlaysInPlace, ProviderOp};
use serde_json::{Value, json};

use crate::support::api::{Asked, Canned, Fake, Tokens};

const ALBUM: &str = include_str!("fixtures/album.json");

const ALBUM_ID: &str = "1DFixLWuPkv3KT3TnV35m3";
const ARTIST_ID: &str = "0TnOYISbd1XYRBk9myaseg";
const SHOW_ID: &str = "5CfCWKI5pZ28U0uOzXkDHe";
const PLAYLIST_ID: &str = "37i9dQZF1DXcBWIGoYBM5M";
const TRACK_ID: &str = "4uLU6hMCjMI75M1A2tKUQC";
const MODIFYING: &str = "user-library-modify user-follow-modify playlist-modify-private";
const READING: &str = "user-library-read user-follow-read user-top-read user-read-recently-played";
const OLD_SCOPES: &str = "playlist-read-private playlist-read-collaborative user-library-read";

fn id(text: &str) -> Id {
    Id::new(text).expect("an id")
}

fn plain(text: &str) -> String {
    text.replace("%3A", ":")
        .replace("%3a", ":")
        .replace("%2C", ",")
        .replace("%2c", ",")
}

fn uris_of(asked: &Asked) -> Vec<String> {
    asked
        .query
        .split('&')
        .find_map(|part| part.strip_prefix("uris="))
        .map(|uris| plain(uris).split(',').map(str::to_owned).collect())
        .unwrap_or_default()
}

fn offset_of(asked: &Asked) -> usize {
    asked
        .query
        .split('&')
        .find_map(|part| part.strip_prefix("offset="))
        .and_then(|offset| offset.parse().ok())
        .unwrap_or_default()
}

fn track(at: usize) -> Value {
    json!({
        "id": format!("{at:0>22}"),
        "name": format!("Track {at}"),
        "artists": [{"name": "Ada Lind"}],
        "duration_ms": 1000,
    })
}

fn tracks(from: usize, count: usize) -> Vec<Value> {
    (from..from + count).map(track).collect()
}

fn answered_by_parity(asked: &Asked) -> Canned {
    let held: Vec<bool> = uris_of(asked)
        .iter()
        .map(|uri| {
            uri.chars()
                .last()
                .and_then(|digit| digit.to_digit(10))
                .is_some_and(|digit| digit % 2 == 0)
        })
        .collect();
    Canned::json(&json!(held).to_string())
}

fn account(asked: &Asked, _heard: usize) -> Canned {
    match asked.path.trim_start_matches("/v1/") {
        "me/following" => Canned::json(
            &json!({"artists": {"items": [{"id": ARTIST_ID, "name": "Ada Lind"}], "next": null, "cursors": {"after": null}}})
                .to_string(),
        ),
        "me/albums" => Canned::json(
            &json!({"items": [{"album": {"id": ALBUM_ID, "name": "Saved Album"}}], "next": null})
                .to_string(),
        ),
        "me/shows" => Canned::json(
            &json!({"items": [{"show": {"id": SHOW_ID, "name": "Saved Show"}}], "next": null})
                .to_string(),
        ),
        "me/tracks" => Canned::json(
            &json!({"items": [{"track": track(7)}], "next": null}).to_string(),
        ),
        "me/playlists" => Canned::json(
            &json!({"items": [{"id": PLAYLIST_ID, "name": "Road", "owner": {"display_name": "Ada"}}], "next": null})
                .to_string(),
        ),
        _ => Canned::status(404),
    }
}

#[test]
fn the_first_page_is_followed_artists_saved_albums_and_shows_liked_songs_then_shelves_and_playlists()
 {
    let fake = Fake::serving(account);
    let spotify = fake.spotify(Tokens::granting(READING));

    let page = spotify.first_page().expect("a first page");

    let artists: Vec<&str> = page
        .artists
        .iter()
        .map(|artist| artist.name.as_str())
        .collect();
    let albums: Vec<&str> = page.albums.iter().map(|album| album.id.as_str()).collect();
    let shelves: Vec<&str> = page.mixes.iter().map(|mix| mix.id.as_str()).collect();

    assert_eq!(artists, ["Ada Lind"]);
    assert_eq!(albums, [ALBUM_ID, &format!("show:{SHOW_ID}")]);
    assert_eq!(
        shelves,
        [
            "top:short",
            "top:medium",
            "top:long",
            "recent",
            "new",
            "discover:albums",
            &format!("playlist:{PLAYLIST_ID}"),
        ]
    );
    assert_eq!(page.songs.len(), 1);
    assert_eq!(page.songs[0].favourite, Some(true));
    assert!(page.mixes[0].subtitle.is_some());
    assert_eq!(page.mixes[6].subtitle.as_deref(), Some("Ada"));
}

#[test]
fn a_song_is_saved_and_removed_through_the_library_route_by_its_uri() {
    let fake = Fake::serving(|_, _| Canned::status(200));
    let spotify = fake.spotify(Tokens::granting(MODIFYING));

    spotify.favour(&id(TRACK_ID), true).expect("saved");
    spotify.favour(&id(TRACK_ID), false).expect("removed");

    let heard = fake.heard();
    let wanted = format!("spotify:track:{TRACK_ID}");

    assert_eq!(heard.len(), 2);
    assert_eq!(heard[0].method, "PUT");
    assert_eq!(heard[1].method, "DELETE");

    for asked in &heard {
        assert_eq!(asked.path, "/v1/me/library");
        assert_eq!(uris_of(asked), std::slice::from_ref(&wanted));
    }

    assert!(spotify.keeps_favourites());
}

#[test]
fn an_artist_is_followed_by_its_uri_and_a_playlist_cannot_be_favoured() {
    let fake = Fake::serving(|_, _| Canned::status(200));
    let spotify = fake.spotify(Tokens::granting(MODIFYING));

    spotify
        .favour_named(&Named::Artist(id(ARTIST_ID)), true)
        .expect("followed");

    let playlist = spotify.favour_named(&Named::Mix(id(&format!("playlist:{PLAYLIST_ID}"))), true);

    let heard = fake.heard();

    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].method, "PUT");
    assert_eq!(uris_of(&heard[0]), [format!("spotify:artist:{ARTIST_ID}")]);
    assert!(matches!(
        playlist,
        Err(Error::NotOffered {
            op: ProviderOp::Favourite,
            ..
        })
    ));
}

#[test]
fn an_account_signed_in_with_the_old_scopes_is_told_to_sign_in_again_before_a_write() {
    let fake = Fake::serving(account);
    let spotify = fake.spotify(Tokens::granting(OLD_SCOPES));

    let favoured = spotify.favour_named(&Named::Song(id(TRACK_ID)), true);
    let followed = spotify.favour_named(&Named::Artist(id(ARTIST_ID)), true);
    let made = spotify.make_list("Road");
    let added = spotify.add_to_list(&id(&format!("playlist:{PLAYLIST_ID}")), &[id(TRACK_ID)]);
    let removed =
        spotify.remove_from_list(&id(&format!("playlist:{PLAYLIST_ID}")), &[id(TRACK_ID)]);

    assert!(matches!(
        favoured,
        Err(Error::NotGranted {
            scope: "user-library-modify",
            ..
        })
    ));
    assert!(matches!(
        followed,
        Err(Error::NotGranted {
            scope: "user-follow-modify",
            ..
        })
    ));
    assert!(matches!(
        made,
        Err(Error::NotGranted {
            scope: "playlist-modify-private",
            ..
        })
    ));
    assert!(matches!(added, Err(Error::NotGranted { .. })));
    assert!(matches!(removed, Err(Error::NotGranted { .. })));
    assert!(fake.heard().is_empty());
}

#[test]
fn a_playlist_is_made_private_and_named_by_its_id_and_songs_are_removed_by_uri() {
    let fake = Fake::serving(|asked, _| match asked.method.as_str() {
        "POST" => Canned::json(&json!({"id": PLAYLIST_ID}).to_string()),
        _ => Canned::status(200),
    });
    let spotify = fake.spotify(Tokens::granting(MODIFYING));

    let made = spotify.make_list("Road").expect("a playlist");

    spotify
        .remove_from_list(&id(&format!("playlist:{PLAYLIST_ID}")), &[id(TRACK_ID)])
        .expect("removed");

    let heard = fake.heard();
    let creation: Value = serde_json::from_str(&heard[0].body).expect("json");
    let removal: Value = serde_json::from_str(&heard[1].body).expect("json");

    assert_eq!(made, Named::Mix(id(&format!("playlist:{PLAYLIST_ID}"))));
    assert_eq!(heard[0].path, "/v1/me/playlists");
    assert_eq!(creation, json!({"name": "Road", "public": false}));
    assert_eq!(heard[1].method, "DELETE");
    assert_eq!(heard[1].path, format!("/v1/playlists/{PLAYLIST_ID}/items"));
    assert_eq!(
        removal,
        json!({"items": [{"uri": format!("spotify:track:{TRACK_ID}")}]})
    );
    assert!(spotify.edits_lists());
}

#[test]
fn a_hundred_and_one_songs_are_added_to_a_playlist_in_two_asks_in_order() {
    let fake = Fake::serving(|_, _| Canned::json(&json!({"snapshot_id": "s"}).to_string()));
    let spotify = fake.spotify(Tokens::granting(MODIFYING));
    let songs: Vec<Id> = (0..101).map(|at| id(&format!("{at:0>22}"))).collect();

    spotify
        .add_to_list(&id(&format!("playlist:{PLAYLIST_ID}")), &songs)
        .expect("added");

    let heard = fake.heard();
    let sent: Vec<Vec<String>> = heard
        .iter()
        .map(|asked| {
            let body: Value = serde_json::from_str(&asked.body).expect("json");
            serde_json::from_value(body["uris"].clone()).expect("uris")
        })
        .collect();
    let all: Vec<String> = sent.concat();
    let wanted: Vec<String> = songs
        .iter()
        .map(|song| format!("spotify:track:{song}"))
        .collect();

    assert_eq!(heard.len(), 2);
    assert_eq!(heard[0].method, "POST");
    assert_eq!(sent[0].len(), 100);
    assert_eq!(sent[1].len(), 1);
    assert_eq!(all, wanted);
}

#[test]
fn the_favourite_mark_is_asked_forty_uris_at_a_time() {
    let fake = Fake::serving(|asked, _| match asked.path.trim_start_matches("/v1/") {
        "albums/1DFixLWuPkv3KT3TnV35m3" => Canned::json(ALBUM),
        "albums/1DFixLWuPkv3KT3TnV35m3/tracks" => match offset_of(asked) {
            0 => Canned::json(&json!({"items": tracks(0, 50), "next": "more"}).to_string()),
            _ => Canned::json(&json!({"items": tracks(50, 3), "next": null}).to_string()),
        },
        "me/library/contains" => answered_by_parity(asked),
        _ => Canned::status(404),
    });
    let spotify = fake.spotify(Tokens::granting(OLD_SCOPES));

    let album = spotify.album(&id(ALBUM_ID)).expect("an album");

    let asks: Vec<usize> = fake
        .heard()
        .iter()
        .filter(|asked| asked.path == "/v1/me/library/contains")
        .map(|asked| uris_of(asked).len())
        .collect();

    assert_eq!(asks, [40, 13]);
    assert_eq!(album.songs.len(), 53);

    for (at, song) in album.songs.iter().enumerate() {
        assert_eq!(song.favourite, Some(at % 2 == 0), "song {at}");
    }
}

#[test]
fn a_failed_mark_leaves_the_songs_unmarked_and_the_browse_whole() {
    let fake = Fake::serving(|asked, _| match asked.path.trim_start_matches("/v1/") {
        "albums/1DFixLWuPkv3KT3TnV35m3" => Canned::json(ALBUM),

        "albums/1DFixLWuPkv3KT3TnV35m3/tracks" => {
            Canned::json(&json!({"items": tracks(0, 3), "next": null}).to_string())
        }

        _ => Canned::status(403),
    });
    let spotify = fake.spotify(Tokens::granting(OLD_SCOPES));

    let album = spotify.album(&id(ALBUM_ID)).expect("an album");

    assert_eq!(album.songs.len(), 3);
    assert!(album.songs.iter().all(|song| song.favourite.is_none()));
    assert!(
        fake.heard()
            .iter()
            .any(|asked| asked.path == "/v1/me/library/contains")
    );
}

#[test]
fn an_account_signed_in_before_follows_were_asked_still_browses_its_saved_albums_songs_and_playlists()
 {
    let fake = Fake::serving(|asked, heard| match asked.path.trim_start_matches("/v1/") {
        "me/following" | "me/top/tracks" | "me/top/artists" | "me/player/recently-played" => {
            Canned::status(403)
        }

        _ => account(asked, heard),
    });
    let spotify = fake.spotify(Tokens::granting(OLD_SCOPES));

    let page = spotify.first_page().expect("a first page");

    assert!(page.artists.is_empty());
    assert_eq!(page.albums.len(), 2);
    assert_eq!(page.songs.len(), 1);
    assert_eq!(page.mixes.len(), 1);
    assert_eq!(page.mixes[0].id.as_str(), format!("playlist:{PLAYLIST_ID}"));
}

#[test]
fn a_shelf_the_grant_cannot_read_is_not_offered() {
    let fake = Fake::serving(account);
    let spotify = fake.spotify(Tokens::granting("user-library-read user-top-read"));

    let page = spotify.first_page().expect("a first page");
    let shelves: Vec<&str> = page.mixes.iter().map(|mix| mix.id.as_str()).collect();

    assert_eq!(
        shelves,
        [
            "top:short",
            "top:medium",
            "top:long",
            "discover:albums",
            &format!("playlist:{PLAYLIST_ID}"),
        ]
    );
}

#[test]
fn opening_a_shelf_the_grant_cannot_read_says_to_sign_in_again() {
    let fake = Fake::serving(account);
    let spotify = fake.spotify(Tokens::granting(OLD_SCOPES));

    let opened = spotify.mix(&id("top:short"));

    assert!(matches!(
        opened,
        Err(Error::NotGranted {
            op: ProviderOp::Browse,
            scope: "user-top-read",
            ..
        })
    ));
    assert!(fake.heard().is_empty());
}

#[test]
fn the_marks_the_library_answers_land_on_the_songs_they_were_asked_for() {
    let fake = Fake::serving(|asked, _| match asked.path.trim_start_matches("/v1/") {
        "albums/1DFixLWuPkv3KT3TnV35m3" => Canned::json(ALBUM),

        "albums/1DFixLWuPkv3KT3TnV35m3/tracks" => {
            Canned::json(&json!({"items": tracks(0, 3), "next": null}).to_string())
        }

        "me/library/contains" => Canned::json("[true, false, true]"),
        _ => Canned::status(404),
    });
    let spotify = fake.spotify(Tokens::granting(OLD_SCOPES));

    let album = spotify.album(&id(ALBUM_ID)).expect("an album");

    let marks: Vec<Option<bool>> = album.songs.iter().map(|song| song.favourite).collect();
    let asked = fake
        .heard()
        .into_iter()
        .find(|asked| asked.path == "/v1/me/library/contains")
        .expect("a contains ask");
    let wanted: Vec<String> = (0..3)
        .map(|at| format!("spotify:track:{at:0>22}"))
        .collect();

    assert_eq!(marks, [Some(true), Some(false), Some(true)]);
    assert_eq!(uris_of(&asked), wanted);
}

#[test]
fn an_album_is_known_to_be_saved_through_the_library_route() {
    let fake = Fake::serving(|asked, _| match asked.path.trim_start_matches("/v1/") {
        "me/library/contains" => Canned::json("[true]"),
        _ => Canned::status(404),
    });
    let spotify = fake.spotify(Tokens::granting(OLD_SCOPES));

    let album = spotify
        .is_favoured(&Named::Album(id(ALBUM_ID)))
        .expect("an answer");
    let playlist = spotify
        .is_favoured(&Named::Mix(id(&format!("playlist:{PLAYLIST_ID}"))))
        .expect("an answer");

    let heard = fake.heard();

    assert_eq!(album, Some(true));
    assert_eq!(playlist, None);
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].method, "GET");
    assert_eq!(uris_of(&heard[0]), [format!("spotify:album:{ALBUM_ID}")]);
}
