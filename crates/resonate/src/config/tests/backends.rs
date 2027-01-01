use resonate_library::{
    Hosting, Reachable, SearchOrder, SearchSource, ServiceKind, ServiceOrder, TidalLogin,
    YoutubeMusicLogin,
};
use resonate_providers::{Backends, Roles};

use super::*;

const STREAM_ONLY: Roles = Roles {
    stream: true,
    download: false,
};

#[test]
fn a_service_missing_from_the_backends_table_keeps_every_role_it_offers() {
    let config = read("[backends]\ntidal = [\"stream\"]").expect("a well formed document");
    let youtube_music = Reachable::YoutubeMusic(YoutubeMusicLogin {
        cookies: String::new(),
        program: None,
    });

    assert_eq!(config.roles_of(&youtube_music), youtube_music.offers());
    assert_eq!(
        Config::default().roles_of(&youtube_music),
        youtube_music.offers()
    );
}

#[test]
fn a_role_the_service_does_not_offer_is_ignored() {
    let config = read("[backends]\nmonochrome = [\"download\"]\ntidal = [\"stream\"]")
        .expect("a well formed document");
    let monochrome = Reachable::Monochrome(Hosting::Hosted);
    let tidal = Reachable::Tidal(TidalLogin {
        client_id: String::new(),
        client_secret: None,
        refresh_token: String::new(),
    });

    assert_eq!(
        config.roles_of(&monochrome),
        Roles {
            stream: false,
            download: true
        }
    );
    assert_eq!(config.roles_of(&tidal), STREAM_ONLY);
}

#[test]
fn an_unknown_word_in_the_backends_table_is_refused_as_a_config_value() {
    let refused = read("[backends]\ntidal = [\"listen\"]").expect_err("an unknown role");

    assert!(matches!(
        refused,
        Error::ConfigValue {
            key: ConfigKey::Backends,
            ..
        }
    ));
}

#[test]
fn a_backends_entry_that_is_not_a_list_of_words_is_refused() {
    let refused = read("[backends]\ntidal = \"stream\"").expect_err("not a list");

    assert!(matches!(
        refused,
        Error::ConfigType {
            key: ConfigKey::Backends,
            ..
        }
    ));
}

#[test]
fn the_roles_are_written_back_into_the_backends_table_and_read_again() {
    let scratch = Scratch::new().seed("quality = \"high\"\n");

    edit(&scratch.path, |editing| {
        editing.store_roles("tidal", STREAM_ONLY)?;
        editing.store_roles("ytmusic", Roles::NONE)
    })
    .expect("a writable file");

    let text = scratch.text();
    let config = read(&text).expect("what was written reads back");

    assert!(text.contains("[backends]"), "{text}");
    assert!(text.contains("quality"), "{text}");
    assert_eq!(config.backends.chosen("tidal"), STREAM_ONLY);
    assert_eq!(config.backends.chosen("ytmusic"), Roles::NONE);
    assert_eq!(config.backends.chosen("subsonic"), Roles::BOTH);
    assert_ne!(config.backends, Backends::default());
}

#[test]
fn the_order_of_the_providers_leads_with_the_ones_named_and_passes_over_the_unknown() {
    let config = read("provider-order = [\"ytmusic\", \"gramophone\", \" tidal \"]")
        .expect("a well formed document");

    assert_eq!(
        config.provider_order,
        ServiceOrder::led_by([ServiceKind::YoutubeMusic, ServiceKind::Tidal])
    );
    assert_eq!(Config::default().provider_order, ServiceOrder::default());
}

#[test]
fn an_order_of_the_providers_that_is_not_a_list_of_words_is_refused() {
    for mistyped in ["provider-order = \"tidal\"", "provider-order = [3]"] {
        let refused = read(mistyped).expect_err("not a list of words");

        assert!(matches!(
            refused,
            Error::ConfigType {
                key: ConfigKey::ProviderOrder,
                ..
            }
        ));
    }
}

#[test]
fn a_search_asks_the_sources_named_in_their_order_and_passes_over_the_unknown() {
    let config =
        read("search-order = [\"apple-music\", \"gramophone\", \" ytmusic \", \"musicbrainz\"]")
            .expect("a well formed document");

    assert_eq!(
        config.search_order.sources(),
        [
            SearchSource::Service(ServiceKind::AppleMusic),
            SearchSource::Service(ServiceKind::YoutubeMusic),
            SearchSource::MusicBrainz,
        ]
    );
    assert_eq!(Config::default().search_order, SearchOrder::default());
    assert_eq!(
        SearchOrder::default().sources(),
        [SearchSource::MusicBrainz]
    );
}

#[test]
fn a_search_order_naming_no_source_keeps_a_search_to_the_library() {
    let config = read("search-order = []").expect("a well formed document");

    assert!(config.search_order.sources().is_empty());
}

#[test]
fn a_search_order_that_is_not_a_list_of_words_is_refused() {
    for mistyped in ["search-order = \"musicbrainz\"", "search-order = [3]"] {
        let refused = read(mistyped).expect_err("not a list of words");

        assert!(matches!(
            refused,
            Error::ConfigType {
                key: ConfigKey::SearchOrder,
                ..
            }
        ));
    }
}
