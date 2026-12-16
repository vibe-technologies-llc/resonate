mod connect;
mod in_place;
pub mod soloist;
mod uri;
mod web;

use std::{sync::Arc, time::SystemTime};

use resonate_core::{CivilDate, Gate, SourceId};
use resonate_providers::Bearer;

mod words {
    include!(concat!(env!("OUT_DIR"), "/words.rs"));
}

pub use crate::{
    connect::{Connect, Key},
    uri::{Kind, SCHEME, SpotifyUri},
    web::{Endpoints, Method, WebAsker},
};

pub struct Spotify {
    source: SourceId,
    asker: WebAsker,
    today: fn() -> CivilDate,
    connect: Option<Arc<Connect>>,
}

impl Spotify {
    #[must_use]
    pub fn new(bearer: Arc<dyn Bearer>, connect: Option<Arc<Connect>>) -> Self {
        Self::at(bearer, Endpoints::spotify(), connect)
    }

    #[must_use]
    pub fn at(
        bearer: Arc<dyn Bearer>,
        endpoints: Endpoints,
        connect: Option<Arc<Connect>>,
    ) -> Self {
        Self {
            source: SourceId::new(SCHEME).expect("a source name that is usable"),
            asker: WebAsker::new(bearer, endpoints),
            today: today_by_the_clock,
            connect,
        }
    }

    #[must_use]
    pub fn gated(self, reads: Gate) -> Self {
        Self {
            asker: self.asker.gated(reads),
            ..self
        }
    }

    #[must_use]
    pub fn dated(self, today: fn() -> CivilDate) -> Self {
        Self { today, ..self }
    }
}

fn today_by_the_clock() -> CivilDate {
    CivilDate::at(SystemTime::now())
}

#[cfg(test)]
mod said_through_the_catalog {
    use std::{fs, path::Path};

    const SAYS_WORDS: [&str; 4] = [
        "uri.rs",
        "web/asker.rs",
        "web/library.rs",
        "web/discovery.rs",
    ];

    const PROPER: [&str; 3] = ["Spotify", "Soloist", "Bearer"];

    #[test]
    fn every_word_spotify_names_for_a_listener_is_said_through_its_catalog() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");

        let written: Vec<String> = SAYS_WORDS
            .iter()
            .flat_map(|file| {
                let source = fs::read_to_string(root.join(file)).expect("a file that says words");
                resonate_words_build::prose_of(&source)
                    .into_iter()
                    .filter(|said| !PROPER.contains(&said.text.as_str()))
                    .map(move |said| format!("{file}:{} {:?}", said.line, said.text))
            })
            .collect();

        assert!(
            written.is_empty(),
            "words written in the code:\n{}",
            written.join("\n")
        );
    }
}
