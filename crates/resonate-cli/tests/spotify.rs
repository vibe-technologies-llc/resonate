use clap::error::ErrorKind;

fn parsed(arguments: &[&str]) -> Result<clap::ArgMatches, clap::Error> {
    resonate_cli::command().try_get_matches_from(
        ["resonate", "spotify"]
            .into_iter()
            .chain(arguments.iter().copied()),
    )
}

#[test]
fn the_spotify_flags_parse_and_conflict_as_the_grammar_says() {
    for alone in [
        &["--fetch-soloist"][..],
        &["--pair"],
        &["--status"],
        &["--play", "spotify:track:4uLU6hMCjMI75M1A2tKUQC"],
        &["--follow"],
        &[],
    ] {
        assert!(parsed(alone).is_ok(), "{alone:?}");
    }

    for beside in [
        &["--pair", "--play", "spotify:album:abc"][..],
        &["--fetch-soloist", "--status"],
        &["--pair", "--follow"],
        &["--play", "spotify:album:abc", "--forget"],
    ] {
        let refused = parsed(beside).expect_err("refused");

        assert_eq!(refused.kind(), ErrorKind::ArgumentConflict, "{beside:?}");
    }

    let without_a_uri = parsed(&["--play"]).expect_err("a uri is needed");

    assert_eq!(without_a_uri.kind(), ErrorKind::InvalidValue);
}
