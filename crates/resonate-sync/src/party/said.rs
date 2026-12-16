use std::net::SocketAddr;

use resonate_core::Recording;

use crate::{
    DeviceId, Result, Token,
    error::{Error, Malformed},
    key::TOKEN_BYTES,
    party::time::PartyTimed,
    wire::{LONGEST_TEXT, Reader, Writer},
};

const SAID_HELLO: u8 = 0;

const SAID_PEOPLE: u8 = 1;

const SAID_NOW: u8 = 2;

const SAID_ASK: u8 = 3;

const SAID_CHAT: u8 = 4;

const SAID_CHATTED: u8 = 5;

const SAID_HAND_OVER: u8 = 6;

const SAID_TIMED: u8 = 7;

const SAID_WOULD_STREAM: u8 = 8;

const SAID_SERVING: u8 = 9;

const SAID_PUNCH: u8 = 10;

const SAID_HOLDING: u8 = 11;

const SAID_WHO_SERVES: u8 = 12;

const SAID_SERVED_BY: u8 = 13;

const SAID_VOUCHED: u8 = 14;

pub const ROWS_HELD_TOLD_AT_MOST: usize = 8;

pub const CANDIDATES_TOLD_AT_MOST: usize = 8;

const CHAT_WORDS: u8 = 0;

const CHAT_REACTION: u8 = 1;

pub const SONGS_AHEAD_TOLD_AT_MOST: usize = 8;

const PEOPLE_TOLD_AT_MOST: usize = 64;

pub const LONGEST_NAME: usize = 64;

pub const LONGEST_LINE: usize = 280;

pub const LINES_TOLD_AT_MOST: usize = 64;

pub const LARGEST_SAID_OPENED: usize = 512 * 1024;

const _: () = assert!(PEOPLE_TOLD_AT_MOST * (LONGEST_TEXT + 32) <= LARGEST_SAID_OPENED);

const _: () =
    assert!(LINES_TOLD_AT_MOST * (LONGEST_LINE + LONGEST_NAME + 48) <= LARGEST_SAID_OPENED);

fn cut_to_a_name(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(LONGEST_NAME));
    text
}

fn cut_to_a_line(text: &str) -> String {
    let mut line: String = text
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();

    line.truncate(line.floor_char_boundary(LONGEST_LINE));
    line
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum PartyReaction {
    Love,
    Fire,
    Laugh,
    Clap,
    Dance,
    Wow,
}

impl PartyReaction {
    pub const ALL: [Self; 6] = [
        Self::Love,
        Self::Fire,
        Self::Laugh,
        Self::Clap,
        Self::Dance,
        Self::Wow,
    ];

    pub const fn code(self) -> u8 {
        match self {
            Self::Love => 0,
            Self::Fire => 1,
            Self::Laugh => 2,
            Self::Clap => 3,
            Self::Dance => 4,
            Self::Wow => 5,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Love),
            1 => Some(Self::Fire),
            2 => Some(Self::Laugh),
            3 => Some(Self::Clap),
            4 => Some(Self::Dance),
            5 => Some(Self::Wow),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartyChat {
    Words(String),
    Reaction(PartyReaction),
}

impl PartyChat {
    pub fn words(text: &str) -> Option<Self> {
        let line = cut_to_a_line(text.trim());
        let line = line.trim();

        (!line.is_empty()).then(|| Self::Words(line.to_owned()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyLine {
    pub id: u64,
    pub from: DeviceId,
    pub name: String,
    pub chat: PartyChat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartySong {
    pub row: u64,
    pub recording: Recording,
    pub isrc: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyNow {
    pub song: Option<PartySong>,
    pub next: Vec<PartySong>,
    pub playing: bool,
    pub position_nanos: u64,
    pub anchor_nanos: u64,
    pub coarse: bool,
}

impl PartyNow {
    pub fn position_at(&self, server_nanos: u64) -> u64 {
        if self.playing {
            self.position_nanos
                .saturating_add(server_nanos.saturating_sub(self.anchor_nanos))
        } else {
            self.position_nanos
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyServing {
    pub ticket: Token,
    pub candidates: Vec<SocketAddr>,
    pub relayed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyHolding {
    pub rows: Vec<u64>,
    pub candidates: Vec<SocketAddr>,
    pub relayed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartySource {
    pub member: DeviceId,
    pub serving: PartyServing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyPunch {
    pub from: DeviceId,
    pub to: DeviceId,
    pub sealed_at: u64,
    pub addresses: Vec<SocketAddr>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartySaid {
    Hello { name: String },
    People(Vec<(DeviceId, String)>),
    Now(PartyNow),
    Ask(PartySong),
    Chat(PartyChat),
    Chatted(Vec<PartyLine>),
    HandOver(Token),
    Timed(PartyTimed),
    WouldStream,
    Serving(PartyServing),
    Punch(PartyPunch),
    Holding(PartyHolding),
    WhoServes(u64),
    ServedBy { row: u64, by: Option<PartySource> },
    Vouched { member: DeviceId, ticket: Token },
}

fn written_chat(writer: &mut Writer, chat: &PartyChat) {
    match chat {
        PartyChat::Words(words) => {
            writer.byte(CHAT_WORDS);
            writer.text(&cut_to_a_line(words));
        }

        PartyChat::Reaction(reaction) => {
            writer.byte(CHAT_REACTION);
            writer.byte(reaction.code());
        }
    }
}

enum ChatRead {
    Known(PartyChat),
    LaterReaction(u8),
}

fn read_chat(reader: &mut Reader<'_>) -> Result<ChatRead> {
    match reader.byte()? {
        CHAT_WORDS => Ok(ChatRead::Known(PartyChat::Words(cut_to_a_line(
            &reader.text()?,
        )))),

        CHAT_REACTION => {
            let code = reader.byte()?;
            Ok(
                PartyReaction::from_code(code).map_or(ChatRead::LaterReaction(code), |reaction| {
                    ChatRead::Known(PartyChat::Reaction(reaction))
                }),
            )
        }

        tag => Err(Error::Malformed(Malformed::Tag { tag })),
    }
}

fn written_song(writer: &mut Writer, song: &PartySong) {
    writer.number(song.row);
    writer.recording(&song.recording);
    writer.flag(song.isrc.is_some());

    if let Some(isrc) = &song.isrc {
        writer.text(isrc);
    }
}

fn read_song(reader: &mut Reader<'_>) -> Result<PartySong> {
    let row = reader.number()?;
    let recording = reader.recording()?;
    let isrc = if reader.flag()? {
        Some(reader.text()?)
    } else {
        None
    };

    Ok(PartySong {
        row,
        recording,
        isrc,
    })
}

fn written_addresses(writer: &mut Writer, addresses: &[SocketAddr]) {
    let told = &addresses[..addresses.len().min(CANDIDATES_TOLD_AT_MOST)];

    writer.length(told.len());

    for address in told {
        writer.address(*address);
    }
}

fn read_addresses(reader: &mut Reader<'_>) -> Result<Vec<SocketAddr>> {
    let count = reader.length(CANDIDATES_TOLD_AT_MOST)?;
    let mut addresses = crate::wire::reserved(count);

    for _ in 0..count {
        addresses.push(reader.address()?);
    }
    Ok(addresses)
}

fn written_serving(writer: &mut Writer, serving: &PartyServing) {
    writer.fixed(&serving.ticket.0);
    written_addresses(writer, &serving.candidates);
    writer.flag(serving.relayed);
}

fn read_serving(reader: &mut Reader<'_>) -> Result<PartyServing> {
    let ticket = Token(reader.fixed::<TOKEN_BYTES>()?);
    let candidates = read_addresses(reader)?;

    Ok(PartyServing {
        ticket,
        candidates,
        relayed: reader.flag()?,
    })
}

impl PartySaid {
    pub fn encoded(&self) -> Vec<u8> {
        let mut writer = Writer::new();

        match self {
            Self::Hello { name } => {
                writer.byte(SAID_HELLO);
                writer.text(name);
            }

            Self::People(people) => {
                writer.byte(SAID_PEOPLE);
                writer.length(people.len());

                for (member, name) in people {
                    writer.device(*member);
                    writer.text(name);
                }
            }

            Self::Now(now) => {
                writer.byte(SAID_NOW);
                writer.flag(now.song.is_some());

                if let Some(song) = &now.song {
                    written_song(&mut writer, song);
                }

                let next = &now.next[..now.next.len().min(SONGS_AHEAD_TOLD_AT_MOST)];

                writer.length(next.len());

                for song in next {
                    written_song(&mut writer, song);
                }

                writer.flag(now.playing);
                writer.number(now.position_nanos);
                writer.number(now.anchor_nanos);
                writer.flag(now.coarse);
            }

            Self::Ask(song) => {
                writer.byte(SAID_ASK);
                written_song(&mut writer, song);
            }

            Self::Chat(chat) => {
                writer.byte(SAID_CHAT);
                written_chat(&mut writer, chat);
            }

            Self::Chatted(lines) => {
                writer.byte(SAID_CHATTED);

                let lines = &lines[..lines.len().min(LINES_TOLD_AT_MOST)];

                writer.length(lines.len());

                for line in lines {
                    writer.number(line.id);
                    writer.device(line.from);
                    writer.text(&cut_to_a_name(line.name.clone()));
                    written_chat(&mut writer, &line.chat);
                }
            }

            Self::HandOver(token) => {
                writer.byte(SAID_HAND_OVER);
                writer.fixed(&token.0);
            }

            Self::Timed(timed) => {
                writer.byte(SAID_TIMED);
                writer.signed(timed.server_ahead_of_utc);
                writer.number(timed.server_round_trip);
                writer.number(timed.utc_round_trip);
            }

            Self::WouldStream => writer.byte(SAID_WOULD_STREAM),

            Self::Serving(serving) => {
                writer.byte(SAID_SERVING);
                written_serving(&mut writer, serving);
            }

            Self::Punch(punch) => {
                writer.byte(SAID_PUNCH);
                writer.device(punch.from);
                writer.device(punch.to);
                writer.number(punch.sealed_at);
                written_addresses(&mut writer, &punch.addresses);
            }

            Self::Holding(holding) => {
                writer.byte(SAID_HOLDING);

                let rows = &holding.rows[..holding.rows.len().min(ROWS_HELD_TOLD_AT_MOST)];

                writer.length(rows.len());

                for row in rows {
                    writer.number(*row);
                }

                written_addresses(&mut writer, &holding.candidates);
                writer.flag(holding.relayed);
            }

            Self::WhoServes(row) => {
                writer.byte(SAID_WHO_SERVES);
                writer.number(*row);
            }

            Self::ServedBy { row, by } => {
                writer.byte(SAID_SERVED_BY);
                writer.number(*row);
                writer.flag(by.is_some());

                if let Some(by) = by {
                    writer.device(by.member);
                    written_serving(&mut writer, &by.serving);
                }
            }

            Self::Vouched { member, ticket } => {
                writer.byte(SAID_VOUCHED);
                writer.device(*member);
                writer.fixed(&ticket.0);
            }
        }

        writer.finish()
    }

    pub fn decoded(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);

        let said = match reader.byte()? {
            SAID_HELLO => Self::Hello {
                name: cut_to_a_name(reader.text()?),
            },

            SAID_PEOPLE => {
                let count = reader.length(PEOPLE_TOLD_AT_MOST)?;
                let mut people = crate::wire::reserved(count);

                for _ in 0..count {
                    let member = reader.device()?;

                    people.push((member, cut_to_a_name(reader.text()?)));
                }
                Self::People(people)
            }

            SAID_NOW => {
                let song = if reader.flag()? {
                    Some(read_song(&mut reader)?)
                } else {
                    None
                };
                let count = reader.length(SONGS_AHEAD_TOLD_AT_MOST)?;
                let mut next = crate::wire::reserved(count);

                for _ in 0..count {
                    next.push(read_song(&mut reader)?);
                }
                Self::Now(PartyNow {
                    song,
                    next,
                    playing: reader.flag()?,
                    position_nanos: reader.number()?,
                    anchor_nanos: reader.number()?,
                    coarse: reader.flag()?,
                })
            }

            SAID_ASK => Self::Ask(read_song(&mut reader)?),
            SAID_CHAT => match read_chat(&mut reader)? {
                ChatRead::Known(chat) => Self::Chat(chat),

                ChatRead::LaterReaction(code) => {
                    return Err(Error::Malformed(Malformed::Reaction { code }));
                }
            },

            SAID_CHATTED => {
                let count = reader.length(LINES_TOLD_AT_MOST)?;
                let mut lines = crate::wire::reserved(count);

                for _ in 0..count {
                    let id = reader.number()?;
                    let from = reader.device()?;
                    let name = cut_to_a_name(reader.text()?);

                    if let ChatRead::Known(chat) = read_chat(&mut reader)? {
                        lines.push(PartyLine {
                            id,
                            from,
                            name,
                            chat,
                        });
                    }
                }
                Self::Chatted(lines)
            }

            SAID_HAND_OVER => Self::HandOver(Token(reader.fixed::<TOKEN_BYTES>()?)),
            SAID_TIMED => Self::Timed(PartyTimed {
                server_ahead_of_utc: reader.signed()?,
                server_round_trip: reader.number()?,
                utc_round_trip: reader.number()?,
            }),
            SAID_WOULD_STREAM => Self::WouldStream,
            SAID_SERVING => Self::Serving(read_serving(&mut reader)?),
            SAID_PUNCH => Self::Punch(PartyPunch {
                from: reader.device()?,
                to: reader.device()?,
                sealed_at: reader.number()?,
                addresses: read_addresses(&mut reader)?,
            }),

            SAID_HOLDING => {
                let count = reader.length(ROWS_HELD_TOLD_AT_MOST)?;
                let mut rows = crate::wire::reserved(count);

                for _ in 0..count {
                    rows.push(reader.number()?);
                }
                Self::Holding(PartyHolding {
                    rows,
                    candidates: read_addresses(&mut reader)?,
                    relayed: reader.flag()?,
                })
            }

            SAID_WHO_SERVES => Self::WhoServes(reader.number()?),

            SAID_SERVED_BY => {
                let row = reader.number()?;
                let by = if reader.flag()? {
                    Some(PartySource {
                        member: reader.device()?,
                        serving: read_serving(&mut reader)?,
                    })
                } else {
                    None
                };

                Self::ServedBy { row, by }
            }

            SAID_VOUCHED => Self::Vouched {
                member: reader.device()?,
                ticket: Token(reader.fixed::<TOKEN_BYTES>()?),
            },
            tag => return Err(Error::Malformed(Malformed::Tag { tag })),
        };

        reader.done()?;

        Ok(said)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn song(row: u64) -> PartySong {
        PartySong {
            row,
            recording: Recording {
                mbid: None,
                title: "Song".to_owned(),
                artist: "Artist".to_owned(),
                album: "Album".to_owned(),
                length: Some(Duration::from_secs(200)),
            },
            isrc: Some("USRC17607839".to_owned()),
        }
    }

    #[test]
    fn everything_said_in_a_party_reads_back_as_it_was_said() {
        let now = PartyNow {
            song: Some(song(1)),
            next: vec![song(2), song(3)],
            playing: true,
            position_nanos: 12,
            anchor_nanos: 34,
            coarse: true,
        };
        let said = [
            PartySaid::Hello {
                name: "Ada".to_owned(),
            },
            PartySaid::People(vec![(DeviceId([7; 16]), "Ada".to_owned())]),
            PartySaid::Now(now),
            PartySaid::Ask(song(4)),
            PartySaid::Chat(PartyChat::Words("Lovely".to_owned())),
            PartySaid::Chat(PartyChat::Reaction(PartyReaction::Fire)),
            PartySaid::HandOver(Token([9; TOKEN_BYTES])),
            PartySaid::Timed(PartyTimed {
                server_ahead_of_utc: -1_700_000_000_000_000_000,
                server_round_trip: 76_000_000,
                utc_round_trip: 4_000_000,
            }),
            PartySaid::WouldStream,
            PartySaid::Serving(PartyServing {
                ticket: Token([4; TOKEN_BYTES]),
                candidates: vec![
                    "192.0.2.7:4100".parse().unwrap(),
                    "[2001:db8::7]:4100".parse().unwrap(),
                ],
                relayed: true,
            }),
            PartySaid::Punch(PartyPunch {
                from: DeviceId([5; 16]),
                to: DeviceId([6; 16]),
                sealed_at: 1_790_000_000,
                addresses: vec![
                    "203.0.113.9:40000".parse().unwrap(),
                    "[2001:db8::9]:40000".parse().unwrap(),
                ],
            }),
            PartySaid::Holding(PartyHolding {
                rows: vec![1, u64::MAX],
                candidates: vec!["192.0.2.8:4200".parse().unwrap()],
                relayed: true,
            }),
            PartySaid::Holding(PartyHolding {
                rows: Vec::new(),
                candidates: Vec::new(),
                relayed: false,
            }),
            PartySaid::WhoServes(41),
            PartySaid::ServedBy {
                row: 41,
                by: Some(PartySource {
                    member: DeviceId([8; 16]),
                    serving: PartyServing {
                        ticket: Token([2; TOKEN_BYTES]),
                        candidates: vec!["[2001:db8::8]:4200".parse().unwrap()],
                        relayed: false,
                    },
                }),
            },
            PartySaid::ServedBy { row: 42, by: None },
            PartySaid::Vouched {
                member: DeviceId([9; 16]),
                ticket: Token([3; TOKEN_BYTES]),
            },
            PartySaid::Chatted(vec![
                PartyLine {
                    id: u64::MAX,
                    from: DeviceId([3; 16]),
                    name: "Ada".to_owned(),
                    chat: PartyChat::Words("Turn it up".to_owned()),
                },
                PartyLine {
                    id: 1,
                    from: DeviceId([4; 16]),
                    name: String::new(),
                    chat: PartyChat::Reaction(PartyReaction::Love),
                },
            ]),
        ];

        for one in said {
            assert_eq!(PartySaid::decoded(&one.encoded()).unwrap(), one);
        }
    }

    #[test]
    fn asking_to_be_served_and_the_answer_keep_their_bytes_and_a_punch_takes_a_tag_of_its_own() {
        let mut serving = vec![SAID_SERVING];

        serving.extend([4; TOKEN_BYTES]);
        serving.extend([1, 4, 192, 0, 2, 7, 0x84, 0x20, 1]);

        let punch = PartySaid::Punch(PartyPunch {
            from: DeviceId([5; 16]),
            to: DeviceId([6; 16]),
            sealed_at: 0,
            addresses: Vec::new(),
        })
        .encoded();

        assert_eq!(PartySaid::WouldStream.encoded(), [8]);
        assert_eq!(
            PartySaid::Serving(PartyServing {
                ticket: Token([4; TOKEN_BYTES]),
                candidates: vec!["192.0.2.7:4100".parse().unwrap()],
                relayed: true,
            })
            .encoded(),
            serving
        );
        assert_eq!(punch[0], 10);
        assert_eq!(punch.len(), 1 + 16 + 16 + 1 + 1);
    }

    #[test]
    fn what_a_guest_holds_asks_and_is_vouched_for_takes_tags_older_builds_refuse_alone() {
        let rows: Vec<u64> = (0..20).collect();
        let holding = PartySaid::Holding(PartyHolding {
            rows: rows.clone(),
            candidates: Vec::new(),
            relayed: false,
        });
        let said = [
            holding.encoded(),
            PartySaid::WhoServes(1).encoded(),
            PartySaid::ServedBy { row: 1, by: None }.encoded(),
            PartySaid::Vouched {
                member: DeviceId([1; 16]),
                ticket: Token([1; TOKEN_BYTES]),
            }
            .encoded(),
        ];

        let PartySaid::Holding(read) = PartySaid::decoded(&said[0]).unwrap() else {
            panic!("a holding");
        };

        assert_eq!(said.map(|said| said[0]), [11, 12, 13, 14]);
        assert_eq!(read.rows, rows[..ROWS_HELD_TOLD_AT_MOST]);
        assert_eq!(PartySaid::WhoServes(1).encoded(), [12, 1]);
    }

    #[test]
    fn a_punch_names_no_more_addresses_than_are_told() {
        let addresses: Vec<SocketAddr> = (0..20_u16)
            .map(|port| SocketAddr::from(([192, 0, 2, 7], 4000 + port)))
            .collect();
        let said = PartySaid::Punch(PartyPunch {
            from: DeviceId([5; 16]),
            to: DeviceId([6; 16]),
            sealed_at: 9,
            addresses: addresses.clone(),
        });

        let PartySaid::Punch(read) = PartySaid::decoded(&said.encoded()).unwrap() else {
            panic!("a punch");
        };

        assert_eq!(read.addresses, addresses[..CANDIDATES_TOLD_AT_MOST]);
    }

    #[test]
    fn a_later_kind_of_saying_is_refused_rather_than_misread() {
        assert!(PartySaid::decoded(&[200]).is_err());
    }

    #[test]
    fn every_reaction_reads_back_from_its_code_and_a_code_past_them_reads_as_none() {
        for reaction in PartyReaction::ALL {
            assert_eq!(PartyReaction::from_code(reaction.code()), Some(reaction));
        }

        assert_eq!(PartyReaction::from_code(6), None);
    }

    #[test]
    fn a_reaction_of_a_later_build_is_refused_alone_and_passed_over_among_lines() {
        let lone = [SAID_CHAT, CHAT_REACTION, 200];
        let mut among = vec![SAID_CHATTED, 2];

        for (id, code) in [(1, 200), (2, PartyReaction::Clap.code())] {
            among.push(id);
            among.extend([7; 16]);
            among.extend([0, CHAT_REACTION, code]);
        }

        assert!(matches!(
            PartySaid::decoded(&lone),
            Err(Error::Malformed(Malformed::Reaction { code: 200 }))
        ));
        assert_eq!(
            PartySaid::decoded(&among).unwrap(),
            PartySaid::Chatted(vec![PartyLine {
                id: 2,
                from: DeviceId([7; 16]),
                name: String::new(),
                chat: PartyChat::Reaction(PartyReaction::Clap),
            }])
        );
    }

    #[test]
    fn a_line_is_cut_on_a_letter_its_controls_read_as_spaces_and_a_blank_one_is_not_said() {
        let long = format!("a\nb{}", "é".repeat(LONGEST_LINE));
        let said = PartySaid::Chat(PartyChat::Words(long)).encoded();

        let PartySaid::Chat(PartyChat::Words(line)) = PartySaid::decoded(&said).unwrap() else {
            panic!("words");
        };

        assert!(line.len() <= LONGEST_LINE);
        assert!(line.starts_with("a b"));
        assert_eq!(PartyChat::words("  \t "), None);
        assert_eq!(
            PartyChat::words("  hi there "),
            Some(PartyChat::Words("hi there".to_owned()))
        );
    }

    #[test]
    fn a_host_at_rest_stays_where_it_stopped_and_a_playing_host_moves_on() {
        let mut now = PartyNow {
            song: None,
            next: Vec::new(),
            playing: true,
            position_nanos: 100,
            anchor_nanos: 1_000,
            coarse: false,
        };

        assert_eq!(now.position_at(1_500), 600);
        assert_eq!(now.position_at(500), 100);

        now.playing = false;

        assert_eq!(now.position_at(9_000), 100);
    }

    #[test]
    fn a_name_is_cut_short_where_it_is_read_on_a_letter() {
        let long = "é".repeat(LONGEST_NAME);
        let hello = PartySaid::Hello { name: long.clone() }.encoded();
        let people = PartySaid::People(vec![(DeviceId([1; 16]), long)]).encoded();

        let PartySaid::Hello { name } = PartySaid::decoded(&hello).unwrap() else {
            panic!("a hello");
        };
        let PartySaid::People(people) = PartySaid::decoded(&people).unwrap() else {
            panic!("people");
        };

        assert_eq!(name.len(), LONGEST_NAME);
        assert_eq!(people[0].1.len(), LONGEST_NAME);
        assert!(name.chars().all(|letter| letter == 'é'));
    }
}
