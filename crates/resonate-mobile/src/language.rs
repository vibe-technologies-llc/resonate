#[uniffi::export]
pub fn speak_languages(tags: Vec<String>) -> String {
    let language = resonate_words::negotiated(&tags);

    resonate_words::speak(language);
    resonate_words::settle(&resonate_words::Conventions::from_tags(&tags));

    language.tag().to_owned()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const PROPER: &[&str] = &[
        "Album",
        "Single",
        "Monochrome",
        "Apple Music",
        "Android",
        "Shazam",
        "AudD",
        "Android audio output",
        "iOS audio route",
        "System route",
        "OSStatus {}",
        "d.title, d.artist, d.album, d.recording, d.duration_ms",
    ];

    const ONLY_UNDER_TEST: &[&str] = &[
        "catalog_released_tests.rs",
        "catalog_steps_tests.rs",
        "harness.rs",
        "lantern.rs",
        "output_setups_tests.rs",
        "relaunch_tests.rs",
        "resuming_tests.rs",
        "search_parity.rs",
    ];

    const SQL_OPENINGS: &[&str] = &[
        "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "ALTER", "DROP", "WITH", "AND", "FROM",
        "PRAGMA", "BEGIN", "COALESCE",
    ];

    fn reads_as_sql(text: &str) -> bool {
        let mut rest = text.trim_start();

        while let Some(after) = rest.strip_prefix('{') {
            rest = after
                .split_once('}')
                .map_or("", |(_, after)| after)
                .trim_start();
        }

        let first = rest
            .split(|letter: char| letter.is_whitespace() || letter == '(')
            .next()
            .unwrap_or_default();

        SQL_OPENINGS.contains(&first)
    }

    #[test]
    fn every_word_the_phones_show_is_said_through_the_catalog() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let found =
            resonate_words_build::prose_in(&root, PROPER).expect("the boundary's sources read");

        let unmoved: Vec<String> = found
            .iter()
            .filter(|(path, _)| !ONLY_UNDER_TEST.contains(&path.to_string_lossy().as_ref()))
            .flat_map(|(path, prose)| {
                prose
                    .iter()
                    .filter(|said| !reads_as_sql(&said.text))
                    .map(move |said| format!("{}:{} {:?}", path.display(), said.line, said.text))
            })
            .collect();

        assert!(
            unmoved.is_empty(),
            "words written in the code:\n{}",
            unmoved.join("\n")
        );
    }

    #[test]
    fn the_phone_is_answered_in_the_first_language_it_lists_and_settles_the_region_of_its_first_tag()
     {
        assert_eq!(speak_languages(vec!["ja-JP".into(), "en-GB".into()]), "en");
        assert_eq!(speak_languages(Vec::new()), "en");
        assert_eq!(resonate_words::spoken(), resonate_words::Language::English);

        speak_languages(vec!["en-GB".into(), "en-US".into()]);

        let settled = resonate_words::settled_conventions();

        assert_eq!(
            settled.dates_region().map(|region| region.to_string()),
            Some("GB".to_owned())
        );
        assert_eq!(settled.numbers().id.to_string(), "en-GB");

        speak_languages(Vec::new());
    }
}
