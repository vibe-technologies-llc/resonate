use std::collections::HashSet;

use resonate_codec::LISTED_APART_BY;
use rusqlite::{Transaction, params};

use crate::{
    error::{Error, Result, StoreOp},
    store::{self, folded_letters},
};

struct Joins {
    phrases: &'static [&'static str],
    wants_a_side_held: bool,
    yields_to_a_band: bool,
}

const FEATURING: Joins = Joins {
    phrases: &[" feat. ", " feat ", " ft. ", " ft ", " featuring "],
    wants_a_side_held: false,
    yields_to_a_band: false,
};

const VERSUS: Joins = Joins {
    phrases: &[" vs. ", " vs "],
    wants_a_side_held: false,
    yields_to_a_band: false,
};

const CROSSED_WITH: Joins = Joins {
    phrases: &[" x ", " × "],
    wants_a_side_held: false,
    yields_to_a_band: false,
};

const ALONGSIDE: Joins = Joins {
    phrases: &[" with "],
    wants_a_side_held: false,
    yields_to_a_band: true,
};

const ON_ONE_BILL: Joins = Joins {
    phrases: &[" & ", " and ", ", ", "; ", " / ", " + "],
    wants_a_side_held: true,
    yields_to_a_band: true,
};

const JOINS_LOOSEST_FIRST: [Joins; 5] = [FEATURING, VERSUS, CROSSED_WITH, ALONGSIDE, ON_ONE_BILL];

const A_BAND_IS_BILLED_BY: [&str; 4] = ["the ", "his ", "her ", "their "];

#[derive(Debug, Default)]
pub struct KnownArtists {
    held: HashSet<String>,
    billed_as_one: HashSet<String>,
}

impl KnownArtists {
    pub fn holding<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut known = Self::default();

        for name in names {
            known.hold(name);
        }
        known
    }

    fn hold(&mut self, name: &str) {
        for value in listed(name) {
            let key = folded_letters(value);

            if !key.is_empty() {
                self.held.insert(key);
            }
        }
    }

    pub fn credited<'a>(&self, credit: &'a str) -> Vec<&'a str> {
        let mut named = Vec::new();

        for value in listed(credit) {
            self.weigh(value, &JOINS_LOOSEST_FIRST, &mut named);
        }

        if named.len() < 2 {
            return named;
        }

        let mut keys = HashSet::with_capacity(named.len());

        named.retain(|name| {
            let key = folded_letters(name);
            !key.is_empty() && keys.insert(key)
        });
        named
    }

    fn weigh<'a>(&self, text: &'a str, joins: &[Joins], named: &mut Vec<&'a str>) {
        let Some((loosest, tighter)) = joins.split_first() else {
            named.push(text);
            return;
        };

        let sides = cut(text, loosest.phrases);

        if sides.len() < 2 {
            return self.weigh(text, tighter, named);
        }

        if self.bills_as_one(text) {
            named.push(text);
            return;
        }

        if !self.parted(loosest, &sides) {
            return self.weigh(text, tighter, named);
        }

        for side in sides {
            self.weigh(side, tighter, named);
        }
    }

    fn bills_as_one(&self, text: &str) -> bool {
        !self.billed_as_one.is_empty() && self.billed_as_one.contains(&folded_letters(text))
    }

    fn parted(&self, joins: &Joins, sides: &[&str]) -> bool {
        let held = |side: &str| self.held.contains(&folded_letters(side));

        let a_side_held = sides.iter().any(|side| held(side));
        let a_band_trails = sides
            .iter()
            .skip(1)
            .any(|side| !held(side) && billed_as_a_band(side));

        (a_side_held || !joins.wants_a_side_held) && !(joins.yields_to_a_band && a_band_trails)
    }
}

fn billed_as_a_band(side: &str) -> bool {
    let lowered = side.to_lowercase();

    A_BAND_IS_BILLED_BY
        .iter()
        .any(|article| lowered.starts_with(article))
}

pub fn members_of(credit: &str) -> Vec<&str> {
    let every: Vec<&str> = JOINS_LOOSEST_FIRST
        .iter()
        .flat_map(|joins| joins.phrases.iter().copied())
        .collect();

    cut(credit, &every)
}

fn cut<'a>(text: &'a str, phrases: &[&str]) -> Vec<&'a str> {
    let mut sides = Vec::new();
    let mut rest = text;

    while let Some((at, length)) = next_join(rest, phrases) {
        sides.push(rest[..at].trim());
        rest = &rest[at + length..];
    }

    sides.push(rest.trim());
    sides.retain(|side| !side.is_empty());
    sides
}

fn next_join(text: &str, phrases: &[&str]) -> Option<(usize, usize)> {
    let lowered = text.to_ascii_lowercase();

    phrases
        .iter()
        .filter_map(|phrase| lowered.find(phrase).map(|at| (at, phrase.len())))
        .min_by_key(|(at, length)| (*at, usize::MAX - length))
}

pub(crate) fn listed(credit: &str) -> Vec<&str> {
    credit
        .split(LISTED_APART_BY)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect()
}

pub(crate) fn lead_of_a_list(credit: &str) -> Option<&str> {
    let values = listed(credit);
    (values.len() > 1).then(|| values[0])
}

pub(crate) fn credit_the_members(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch("DELETE FROM track_credits; DELETE FROM collaborations;")
        .map_err(|source| Error::store(StoreOp::Delete, source))?;
    hand_each_list_to_its_lead(tx)?;

    let credits = credits_held(tx)?;
    let known = known_artists(tx, &credits)?;

    for (row, name) in names_held(tx)? {
        let named = known.credited(&name);

        if named.len() > 1 {
            hand_a_collaboration_to_its_members(tx, row, &named)?;
        }
    }

    for credit in credits {
        let named = known.credited(&credit);

        match named.len() {
            0 => {}
            1 => take_back_a_credit_split_before(tx, &credit)?,

            _ => {
                let members = each_named(tx, &named)?;

                credit_each(tx, &credit, &members)?;
            }
        }
    }
    Ok(())
}

fn known_artists(tx: &Transaction<'_>, credits: &[String]) -> Result<KnownArtists> {
    let mut known = KnownArtists::default();

    for key in column_of(tx, "SELECT key FROM artists")? {
        known.held.insert(key);
    }

    for name in column_of(
        tx,
        "SELECT DISTINCT name FROM release_credits WHERE mbid IS NOT NULL",
    )? {
        let key = folded_letters(&name);

        known.held.insert(key.clone());
        known.billed_as_one.insert(key);
    }

    for credit in credits {
        if lead_of_a_list(credit).is_some() {
            known.hold(credit);
        }
    }
    Ok(known)
}

fn column_of(tx: &Transaction<'_>, sql: &str) -> Result<Vec<String>> {
    tx.prepare(sql)
        .and_then(|mut statement| {
            statement
                .query_map([], |row| row.get(0))
                .and_then(Iterator::collect::<rusqlite::Result<Vec<String>>>)
        })
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn names_held(tx: &Transaction<'_>) -> Result<Vec<(i64, String)>> {
    tx.prepare("SELECT id, name FROM artists")
        .and_then(|mut statement| {
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        })
        .map_err(|source| Error::store(StoreOp::Query, source))
}

fn each_named(tx: &Transaction<'_>, named: &[&str]) -> Result<Vec<i64>> {
    let mut artists: Vec<i64> = Vec::with_capacity(named.len());

    for name in named {
        let artist = store::artist_named_in(tx, name, None)?;

        if !artists.contains(&artist) {
            artists.push(artist);
        }
    }
    Ok(artists)
}

fn hand_a_collaboration_to_its_members(
    tx: &Transaction<'_>,
    collaboration: i64,
    named: &[&str],
) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO collaborations (artist_id) VALUES (?1)",
        params![collaboration],
    )
    .map_err(|source| Error::store(StoreOp::Insert, source))?;

    if !names_a_track(tx, collaboration)? {
        return Ok(());
    }

    let members = each_named(tx, named)?;

    for member in &members {
        tx.execute(
            "INSERT OR IGNORE INTO track_credits (track_id, artist_id)
             SELECT id, ?2 FROM tracks WHERE artist_id = ?1",
            params![collaboration, member],
        )
        .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }

    tx.execute(
        "UPDATE tracks SET artist_id = ?2 WHERE artist_id = ?1",
        params![collaboration, members[0]],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

const SPLIT_TOWARD_A_MEMBER: &str = "artist = ?1
    AND artist_id = (SELECT id FROM artists WHERE key = ?2)
    AND artist_id IS NOT (SELECT a.artist_id FROM albums a WHERE a.id = tracks.album_id)";

fn names_a_track(tx: &Transaction<'_>, artist: i64) -> Result<bool> {
    tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM tracks WHERE artist_id = ?1)",
        params![artist],
        |row| row.get(0),
    )
    .map_err(|source| Error::store(StoreOp::Query, source))
}

fn take_back_a_credit_split_before(tx: &Transaction<'_>, credit: &str) -> Result<()> {
    let members = members_of(credit);

    if members.len() < 2 {
        return Ok(());
    }

    let whole = folded_letters(credit);
    let mut taken_back = None;

    for member in members {
        let key = folded_letters(member);

        if key.is_empty() || key == whole || !split_toward(tx, credit, &key)? {
            continue;
        }

        let artist = match taken_back {
            Some(artist) => artist,
            None => *taken_back.insert(store::artist_named_in(tx, credit, None)?),
        };

        tx.execute(
            &format!("UPDATE tracks SET artist_id = ?3 WHERE {SPLIT_TOWARD_A_MEMBER}"),
            params![credit, key, artist],
        )
        .map_err(|source| Error::store(StoreOp::Update, source))?;
    }
    Ok(())
}

fn split_toward(tx: &Transaction<'_>, credit: &str, member: &str) -> Result<bool> {
    tx.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM tracks WHERE {SPLIT_TOWARD_A_MEMBER})"),
        params![credit, member],
        |row| row.get(0),
    )
    .map_err(|source| Error::store(StoreOp::Query, source))
}

fn hand_each_list_to_its_lead(tx: &Transaction<'_>) -> Result<()> {
    let lists: Vec<(i64, String)> = tx
        .prepare("SELECT id, name FROM artists WHERE instr(name, ?1) > 0")
        .and_then(|mut statement| {
            statement
                .query_map(params![LISTED_APART_BY], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        })
        .map_err(|source| Error::store(StoreOp::Query, source))?;

    for (list, name) in lists {
        let Some(lead) = lead_of_a_list(&name) else {
            continue;
        };
        let keeps = store::artist_named_in(tx, lead, None)?;

        if keeps != list {
            store::take_over_artist(tx, list, keeps)?;
        }
    }
    Ok(())
}

fn credits_held(tx: &Transaction<'_>) -> Result<Vec<String>> {
    column_of(
        tx,
        "SELECT DISTINCT artist FROM tracks WHERE artist IS NOT NULL",
    )
}

fn credit_each(tx: &Transaction<'_>, credit: &str, artists: &[i64]) -> Result<()> {
    for artist in artists {
        tx.execute(
            "INSERT OR IGNORE INTO track_credits (track_id, artist_id)
             SELECT id, ?2 FROM tracks WHERE artist = ?1",
            params![credit, artist],
        )
        .map_err(|source| Error::store(StoreOp::Insert, source))?;
    }

    let lead = artists[0];
    tx.execute(
        "UPDATE tracks SET artist_id = ?2
          WHERE artist = ?1
            AND (artist_id IS NULL
                 OR artist_id NOT IN (SELECT artist_id FROM track_credits c
                                       WHERE c.track_id = tracks.id)
                    AND artist_id IS NOT (SELECT a.artist_id FROM albums a
                                           WHERE a.id = tracks.album_id))",
        params![credit, lead],
    )
    .map(drop)
    .map_err(|source| Error::store(StoreOp::Update, source))
}

#[cfg(test)]
#[path = "credits_tests.rs"]
mod tests;
