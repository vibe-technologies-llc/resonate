use clap::error::ErrorKind;

fn parsed(arguments: &[&str]) -> Result<clap::ArgMatches, clap::Error> {
    resonate_cli::command().try_get_matches_from(
        ["resonate", "new"]
            .into_iter()
            .chain(arguments.iter().copied()),
    )
}

#[test]
fn new_releases_are_listed_looked_for_wanted_or_dismissed_one_way_at_a_time() {
    assert!(parsed(&[]).is_ok());
    assert!(parsed(&["--look"]).is_ok());
    assert!(parsed(&["--look", "--favourites"]).is_ok());
    assert!(parsed(&["--want", "First Light", "--artist", "Oda Vale"]).is_ok());
    assert!(parsed(&["--dismiss", "First Light"]).is_ok());

    let both = parsed(&["--want", "First Light", "--dismiss", "First Light"]).expect_err("refused");
    let looking_and_acting = parsed(&["--look", "--want", "First Light"]).expect_err("refused");
    let favourites_alone = parsed(&["--favourites"]).expect_err("refused");
    let artist_alone = parsed(&["--artist", "Oda Vale"]).expect_err("refused");

    assert_eq!(both.kind(), ErrorKind::ArgumentConflict);
    assert_eq!(looking_and_acting.kind(), ErrorKind::ArgumentConflict);
    assert_eq!(favourites_alone.kind(), ErrorKind::MissingRequiredArgument);
    assert_eq!(artist_alone.kind(), ErrorKind::MissingRequiredArgument);
}
