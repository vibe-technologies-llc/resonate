use std::sync::Arc;

use resonate_library::{Credit, Library, Result, TrackQuery};

use crate::support::{
    ALBUM, ALBUM_ARTIST, ARTIST, Canned, Fake, LABEL, TITLE, Tree, Wav, enrich, options, orbits,
    orbits_match, orbits_rows, scan, scanned_orbits,
};

const COMPOSER: &[u8; 4] = b"TCOM";

fn tagged() -> Result<(Tree, Library)> {
    let tree = Tree::new();

    tree.write(
        "harbour.wav",
        &Wav::new()
            .text(TITLE, "Harbour Light")
            .text(ARTIST, "Solo Voice")
            .text(ALBUM, "Coastlines")
            .text(ALBUM_ARTIST, "The Lantern Players")
            .text(COMPOSER, "Zoë Fairweather\0Ambrose Kell")
            .text(LABEL, "Northfield Records")
            .described("CATALOGNUMBER", "NFR 104")
            .build(),
    );
    tree.write(
        "salt.wav",
        &Wav::new()
            .text(TITLE, "Salt Road")
            .text(ARTIST, "Solo Voice")
            .text(ALBUM, "Inland")
            .text(ALBUM_ARTIST, "Solo Voice")
            .text(COMPOSER, "Ambrose Kellaway")
            .text(LABEL, "Northfield Records Group")
            .described("CATALOGNUMBER", "NFR 205")
            .build(),
    );
    tree.write(
        "bare.wav",
        &Wav::new()
            .text(TITLE, "Untagged")
            .text(ARTIST, "Nobody")
            .build(),
    );

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;
    Ok((tree, library))
}

fn found(library: &Library, text: &str) -> Result<Vec<String>> {
    let mut titles: Vec<String> = library
        .tracks(&TrackQuery {
            text: Some(text.to_owned()),
            ..TrackQuery::default()
        })?
        .into_iter()
        .map(|track| track.title)
        .collect();

    titles.sort_unstable();
    Ok(titles)
}

fn assert_finds(library: &Library, text: &str, expected: &[&str]) -> Result<()> {
    assert_eq!(found(library, text)?, expected, "{text}");
    Ok(())
}

#[test]
fn a_composer_is_searched_by_a_word_a_phrase_or_one_listed_name() -> Result<()> {
    let (_tree, library) = tagged()?;

    assert_finds(&library, "composer:zoe", &["Harbour Light"])?;
    assert_finds(&library, "composer:kel", &["Harbour Light", "Salt Road"])?;
    assert_finds(&library, "composer:\"ambrose kell\"", &["Harbour Light"])?;
    assert_finds(&library, "composer:=\"Ambrose Kell\"", &["Harbour Light"])?;
    assert_finds(&library, "composer:=kell", &[])?;
    assert_finds(
        &library,
        "-composer:=\"Ambrose Kell\"",
        &["Salt Road", "Untagged"],
    )?;
    assert_finds(&library, "-composer:ambrose", &["Untagged"])?;
    assert_finds(
        &library,
        "composer:zoe or composer:kellaway",
        &["Harbour Light", "Salt Road"],
    )?;
    assert_finds(&library, "composer:zoe salt", &[])
}

#[test]
fn a_label_and_a_catalogue_number_are_searched_under_every_spelling_of_the_key() -> Result<()> {
    let (_tree, library) = tagged()?;

    assert_finds(
        &library,
        "label:northfield",
        &["Harbour Light", "Salt Road"],
    )?;
    assert_finds(
        &library,
        "label:=\"Northfield Records\"",
        &["Harbour Light"],
    )?;
    assert_finds(
        &library,
        "-label:=\"Northfield Records\"",
        &["Salt Road", "Untagged"],
    )?;
    assert_finds(&library, "-label:northfield", &["Untagged"])?;

    for key in ["catalogue", "catalog", "catno", "CatNo"] {
        assert_finds(&library, &format!("{key}:104"), &["Harbour Light"])?;
        assert_finds(&library, &format!("{key}:=\"NFR 104\""), &["Harbour Light"])?;
        assert_finds(&library, &format!("{key}:=nfr"), &[])?;
        assert_finds(&library, &format!("-{key}:104"), &["Salt Road", "Untagged"])?;
    }

    assert_finds(&library, "catno:\"nfr 205\"", &["Salt Road"])
}

#[test]
fn an_album_artist_is_searched_apart_from_the_artist_of_the_song() -> Result<()> {
    let (_tree, library) = tagged()?;

    for key in ["albumartist", "album-artist"] {
        assert_finds(&library, &format!("{key}:lantern"), &["Harbour Light"])?;
        assert_finds(
            &library,
            &format!("{key}:=\"The Lantern Players\""),
            &["Harbour Light"],
        )?;
        assert_finds(&library, &format!("{key}:=lantern"), &[])?;
        assert_finds(
            &library,
            &format!("-{key}:lantern"),
            &["Salt Road", "Untagged"],
        )?;
        assert_finds(&library, &format!("{key}:solo"), &["Salt Road"])?;
    }

    assert_finds(&library, "artist:lantern", &["Harbour Light"])
}

#[test]
fn a_bare_word_reaches_none_of_the_stored_credits() -> Result<()> {
    let (_tree, library) = tagged()?;

    assert_finds(&library, "northfield", &[])?;
    assert_finds(&library, "zoe", &[])?;
    assert_finds(&library, "nfr", &[])
}

#[test]
fn a_key_holds_nothing_where_no_file_names_the_fact() -> Result<()> {
    let tree = Tree::new();

    tree.write("bare.wav", &Wav::new().text(TITLE, "Untagged").build());

    let library = Library::open_in_memory()?;

    scan(&library, &options(&tree))?;

    for key in ["composer", "label", "catalogue", "albumartist"] {
        assert_finds(&library, &format!("{key}:a"), &[])?;
        assert_finds(&library, &format!("-{key}:a"), &["Untagged"])?;
    }
    Ok(())
}

#[test]
fn a_scanned_again_song_takes_up_a_composer_its_file_gained() -> Result<()> {
    let tree = Tree::new();
    let library = Library::open_in_memory()?;

    tree.write("one.wav", &Wav::new().text(TITLE, "One").build());
    scan(&library, &options(&tree))?;

    let before = found(&library, "composer:quill")?;

    tree.write(
        "one.wav",
        &Wav::new()
            .text(TITLE, "One")
            .text(COMPOSER, "Quill Ferry")
            .build(),
    );
    scan(&library, &options(&tree))?;

    assert!(before.is_empty());
    assert_finds(&library, "composer:quill", &["One"])
}

#[test]
fn a_misspelt_composer_or_label_is_offered_in_the_catalogs_spelling() -> Result<()> {
    let (_tree, library) = tagged()?;

    assert_eq!(
        library.did_you_mean("composer:fairwether")?,
        Some("composer:Fairweather".to_owned())
    );
    assert_eq!(
        library.did_you_mean("label:northfeild")?,
        Some("label:Northfield".to_owned())
    );
    assert_eq!(
        library.did_you_mean("albumartist:lanten")?,
        Some("albumartist:Lantern".to_owned())
    );
    assert_eq!(library.did_you_mean("fairwether")?, None);
    Ok(())
}

#[test]
fn enrichment_brings_a_label_a_catalogue_number_and_the_credited_artists() -> Result<()> {
    let (_tree, library) = scanned_orbits()?;
    let mut release = orbits(orbits_rows(), Vec::new());

    release.credit = ["The Orbiters", "Mirela Stoica"]
        .into_iter()
        .map(|name| Credit {
            name: name.to_owned(),
            joined_by: " & ".to_owned(),
            mbid: None,
        })
        .collect();

    let fake = Arc::new(Fake::new(Canned {
        found_releases: vec![orbits_match(100, Some("The Orbiters"), Some(3))],
        releases: vec![release],
        ..Canned::default()
    }));
    let songs = ["A Quilt of Winds", "Paper Boats!", "Small Mercies"];

    let before = found(&library, "label:harvest")?;

    enrich(&library, &fake, false)?;

    assert!(before.is_empty());

    assert_finds(&library, "label:harvest", &songs)?;
    assert_finds(&library, "label:=Harvest", &songs)?;
    assert_finds(&library, "catalogue:\"shvl 795\"", &songs)?;
    assert_finds(&library, "catno:=\"SHVL 795\"", &songs)?;
    assert_finds(&library, "-catno:795", &[])?;
    assert_finds(&library, "albumartist:stoica", &songs)?;
    assert_finds(&library, "albumartist:=\"Mirela Stoica\"", &songs)?;
    assert_finds(&library, "-albumartist:stoica", &[])?;
    Ok(())
}
