use std::{convert::Infallible, sync::Arc};

use rusqlite::{Connection, functions::FunctionFlags, types::ValueRef};
use smallvec::{SmallVec, smallvec};

use crate::{Column, Word, search, store};

pub(crate) const RELEVANCE: &str = "relevance";

const EXACT: f64 = 1.0;
const PREFIX_FLOOR: f64 = 0.3;
const PREFIX_SPAN: f64 = 0.25;
const OPENING: f64 = 0.25;
const LANDING_OVER_COVERING: f64 = 2.0;
const UNITS_HELD_INLINE: usize = 8;
const TOKENS_HELD_INLINE: usize = 24;

const UNITS_APART: char = '\n';
const PARTS_APART: char = '\t';
const PIECES_APART: char = ' ';
const ANY_NAME: &str = "*";
const PHRASED: &str = "p";
const BEGUN: &str = "b";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leading {
    Track,
    Album,
    Artist,
}

impl Leading {
    pub(crate) const fn code(self) -> i64 {
        match self {
            Self::Track => 0,
            Self::Album => 1,
            Self::Artist => 2,
        }
    }

    const fn of_code(code: i64) -> Self {
        match code {
            1 => Self::Album,
            2 => Self::Artist,
            _ => Self::Track,
        }
    }

    const fn weight(self, column: Column) -> f64 {
        match (self, column) {
            (
                _,
                Column::Lyrics
                | Column::AlbumArtist
                | Column::Composer
                | Column::Label
                | Column::Catalogue,
            ) => 0.0,
            (_, Column::Genre) => 1.0,
            (Self::Track, Column::Title)
            | (Self::Album, Column::Album)
            | (Self::Artist, Column::Artist) => 4.0,
            (Self::Track | Self::Album, Column::Artist) => 3.0,
            (Self::Track | Self::Artist, Column::Album) => 2.0,
            (Self::Album | Self::Artist, Column::Title) => 1.5,
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Sought {
    units: Vec<Unit>,
}

#[derive(Debug, PartialEq)]
struct Unit {
    column: Option<Column>,
    phrased: bool,
    pieces: Vec<String>,
}

impl Sought {
    pub(crate) fn of(words: &[&Word]) -> Self {
        let mut units = Vec::new();

        for word in words {
            let pieces = search::pieces_of(word);

            if pieces.is_empty() || word.column == Some(Column::Lyrics) {
                continue;
            }

            if word.reach.is_phrased() {
                units.push(Unit {
                    column: word.column,
                    phrased: true,
                    pieces: pieces.into_vec(),
                });
                continue;
            }

            units.extend(pieces.into_iter().map(|piece| Unit {
                column: word.column,
                phrased: false,
                pieces: vec![piece],
            }));
        }

        Self { units }
    }

    pub(crate) fn written(&self) -> String {
        let mut written = String::new();

        for (at, unit) in self.units.iter().enumerate() {
            if at > 0 {
                written.push(UNITS_APART);
            }

            written.push_str(unit.column.map_or(ANY_NAME, Column::name));
            written.push(PARTS_APART);
            written.push_str(if unit.phrased { PHRASED } else { BEGUN });
            written.push(PARTS_APART);
            written.push_str(&unit.pieces.join(&PIECES_APART.to_string()));
        }

        written
    }

    fn read(written: &str) -> Self {
        let units = written
            .split(UNITS_APART)
            .filter_map(|line| {
                let mut parts = line.split(PARTS_APART);

                let column = match parts.next()? {
                    ANY_NAME => None,
                    named => Some(
                        Column::ALL
                            .into_iter()
                            .find(|column| column.name() == named)?,
                    ),
                };
                let phrased = parts.next()? == PHRASED;
                let pieces: Vec<String> = parts
                    .next()?
                    .split(PIECES_APART)
                    .filter(|piece| !piece.is_empty())
                    .map(str::to_owned)
                    .collect();

                (!pieces.is_empty()).then_some(Unit {
                    column,
                    phrased,
                    pieces,
                })
            })
            .collect();

        Self { units }
    }

    fn weighed(&self, names: [&str; 4], leading: Leading) -> f64 {
        let mut found: SmallVec<[f64; UNITS_HELD_INLINE]> = smallvec![0.0; self.units.len()];
        let mut covered = 0.0;

        for (column, name) in Column::NAMES.into_iter().zip(names) {
            if !self.units.iter().any(|unit| unit.reaches(column)) {
                continue;
            }

            let weight = leading.weight(column);
            let tokens: Tokens<'_> = name
                .split(|letter: char| !store::is_lettered(letter))
                .filter(|token| !token.is_empty())
                .collect();
            let mut phrased: SmallVec<[bool; TOKENS_HELD_INLINE]> = smallvec![false; tokens.len()];

            for (unit, found) in self.units.iter().zip(found.iter_mut()) {
                if unit.phrased && unit.reaches(column) && unit.runs_through(&tokens, &mut phrased)
                {
                    *found = found.max(weight * EXACT);
                }
            }

            let mut credited = 0.0;
            let mut opening = 0.0;

            for (at, token) in tokens.iter().enumerate() {
                let mut credit: f64 = if phrased[at] { EXACT } else { 0.0 };

                for (unit, found) in self.units.iter().zip(found.iter_mut()) {
                    if unit.phrased || !unit.reaches(column) {
                        continue;
                    }

                    if let Some(quality) = begins(&unit.pieces[0], token) {
                        credit = credit.max(quality);
                        *found = found.max(weight * quality);
                    }
                }

                if at == 0 {
                    opening = credit;
                }

                credited += credit;
            }

            if !tokens.is_empty() {
                covered += weight * (credited / tokens.len() as f64 + OPENING * opening);
            }
        }

        LANDING_OVER_COVERING * found.iter().sum::<f64>() + covered
    }
}

type Tokens<'a> = SmallVec<[&'a str; TOKENS_HELD_INLINE]>;

impl Unit {
    fn reaches(&self, column: Column) -> bool {
        self.column.is_none_or(|reached| reached == column)
    }

    fn runs_through(&self, tokens: &[&str], phrased: &mut [bool]) -> bool {
        let run = self.pieces.len();
        let mut landed = false;

        for (at, window) in tokens.windows(run).enumerate() {
            if window
                .iter()
                .zip(&self.pieces)
                .all(|(one, other)| one == other)
            {
                phrased[at..at + run].fill(true);
                landed = true;
            }
        }

        landed
    }
}

fn begins(piece: &str, token: &str) -> Option<f64> {
    if piece == token {
        return Some(EXACT);
    }

    if !token.starts_with(piece) {
        return None;
    }

    let typed = piece.chars().count() as f64;
    let whole = token.chars().count() as f64;

    Some(PREFIX_FLOOR + PREFIX_SPAN * typed / whole)
}

pub(crate) fn rank(sought: &Sought, names: [&str; 4], leading: Leading) -> f64 {
    -sought.weighed(names, leading)
}

pub(crate) fn weigh_on(connection: &Connection) -> rusqlite::Result<()> {
    connection.create_scalar_function(
        RELEVANCE,
        6,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |context| {
            let sought: Arc<Sought> = context.get_or_create_aux(4, |written: ValueRef<'_>| {
                Ok::<_, Infallible>(written.as_str().map(Sought::read).unwrap_or_default())
            })?;
            let leading = Leading::of_code(context.get::<i64>(5)?);
            let names = [0, 1, 2, 3].map(|at| context.get_raw(at).as_str().unwrap_or_default());

            Ok(rank(&sought, names, leading))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Search;

    fn sought(text: &str) -> Sought {
        let search = Search::read(text);
        let words: Vec<&Word> = search
            .clauses
            .iter()
            .filter_map(|clause| clause.lone_word())
            .collect();

        Sought::of(&words)
    }

    fn ranked<'a>(text: &str, rows: &[[&'a str; 4]], leading: Leading) -> Vec<&'a str> {
        let sought = sought(text);
        let mut weighed: Vec<(f64, &str)> = rows
            .iter()
            .map(|row| (rank(&sought, *row, leading), row[0]))
            .collect();

        weighed.sort_by(|one, other| one.0.total_cmp(&other.0));
        weighed.into_iter().map(|(_, title)| title).collect()
    }

    #[test]
    fn a_song_named_by_the_words_leads_the_songs_of_an_album_named_alike() {
        let rows = [
            ["arto", "system of a down", "toxicity", "metal"],
            ["toxicity", "system of a down", "toxicity", "metal"],
            ["aerials", "system of a down", "toxicity", "metal"],
        ];

        assert_eq!(ranked("toxicity", &rows, Leading::Track)[0], "toxicity");
    }

    #[test]
    fn a_word_typed_whole_leads_a_word_it_only_begins() {
        let rows = [
            [
                "i didn t change my number",
                "billie eilish",
                "happier than ever",
                "",
            ],
            ["numb", "linkin park", "meteora", ""],
        ];

        assert_eq!(
            ranked("numb", &rows, Leading::Track),
            ["numb", "i didn t change my number"]
        );
    }

    #[test]
    fn a_title_the_words_cover_leads_one_they_only_touch() {
        let rows = [
            ["the wild hunt of the north", "percival", "the witcher", ""],
            ["wild hunt", "percival", "the witcher", ""],
        ];

        assert_eq!(ranked("wild hunt", &rows, Leading::Track)[0], "wild hunt");
    }

    #[test]
    fn a_title_holding_the_word_leads_a_title_the_word_only_begins() {
        let rows = [
            ["lovely", "someone", "songs", ""],
            ["i love you", "someone", "songs", ""],
        ];

        assert_eq!(
            ranked("love", &rows, Leading::Track),
            ["i love you", "lovely"]
        );
    }

    #[test]
    fn a_title_the_words_open_leads_one_they_end() {
        let rows = [
            ["i love you", "someone", "songs", ""],
            ["love you", "someone", "songs", ""],
            ["love me", "someone", "songs", ""],
        ];

        assert_eq!(ranked("love", &rows, Leading::Track)[2], "i love you");
    }

    #[test]
    fn words_split_between_artist_and_title_weigh_both() {
        let rows = [
            ["numb", "linkin park", "meteora", ""],
            ["numb", "some cover band", "linkin park covers", ""],
        ];

        assert_eq!(ranked("linkin park numb", &rows, Leading::Track)[0], "numb");
        assert!(
            rank(&sought("linkin park numb"), rows[0], Leading::Track)
                < rank(&sought("linkin park numb"), rows[1], Leading::Track)
        );
    }

    #[test]
    fn a_word_scoped_to_a_column_weighs_that_column_alone() {
        let rows = [
            ["meteora", "linkin park", "hybrid theory", ""],
            ["papercut", "linkin park", "meteora", ""],
        ];

        assert_eq!(
            ranked("album:meteora", &rows, Leading::Track)[0],
            "papercut"
        );
    }

    #[test]
    fn a_phrase_weighs_only_its_run_in_order() {
        let rows = [
            ["hunt the wild", "percival", "", ""],
            ["the wild hunt", "percival", "", ""],
        ];

        assert_eq!(
            ranked("\"wild hunt\"", &rows, Leading::Track)[0],
            "the wild hunt"
        );
    }

    #[test]
    fn an_album_list_leads_with_the_album_named_over_an_album_holding_a_song_named() {
        let sought = sought("numb");
        let named = rank(
            &sought,
            ["intro", "linkin park", "numb", ""],
            Leading::Album,
        );
        let holding = rank(
            &sought,
            ["numb", "linkin park", "meteora", ""],
            Leading::Album,
        );

        assert!(named < holding);
    }

    #[test]
    fn what_is_sought_reads_back_as_written() {
        let written = sought("title:\"wild hunt\" ac/dc lyrics:storm artist:park").written();

        assert_eq!(Sought::read(&written).written(), written);
        assert_eq!(Sought::read(&written).units.len(), 4);
    }

    #[test]
    fn a_lyric_word_weighs_nothing() {
        assert!(sought("lyrics:storm").units.is_empty());
    }
}
