use std::{
    collections::BTreeMap,
    fs,
    io::Cursor,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use parking_lot::{Condvar, Mutex};
use resonate_core::{
    Answer, Answered, AnswersMark, Mbid, Recording, SharedLyricsfile, SharedPrint, WholeFile,
};
use resonate_sync::{
    BookmarkBody, Catalog, DeletedEverywhere, Held, HeldMark, HeldShare, HeldSince, LocalBookmark,
    LocalBookmarkId, LocalListen, LocalPlaylist, LocalPlaylistId, LocalQuery, Opened, QueryBody,
    Refused, RemoteListen, Resumed, SongTags, SongsHeldAfter,
};

mod marks;

#[derive(Default)]
pub struct Shelf {
    pub inside: Mutex<Inside>,
    pub opening: Gate,
    pub listing: Gate,
    pub weighing: Gate,
    revision: AtomicU64,
}

#[derive(Default)]
pub struct Gate {
    shut: Mutex<bool>,
    moved: Condvar,
}

#[allow(dead_code)]
impl Gate {
    pub fn shut(&self) {
        *self.shut.lock() = true;
    }

    pub fn open(&self) {
        *self.shut.lock() = false;
        self.moved.notify_all();
    }

    fn pass(&self) {
        let mut shut = self.shut.lock();

        while *shut {
            self.moved.wait(&mut shut);
        }
    }
}

#[derive(Default)]
pub struct Inside {
    pub songs: Vec<(Recording, Vec<u8>)>,
    pub received_as: Vec<(Recording, Recording)>,
    pub declared: Vec<(Recording, SongTags)>,
    pub landed_with: Vec<(Recording, SongTags)>,
    pub playlists: BTreeMap<i64, (i64, String, Vec<Recording>)>,
    pub queries: BTreeMap<i64, (i64, QueryBody)>,
    pub without_queries: bool,
    pub favourites: Vec<Recording>,
    pub listens: Vec<LocalListen>,
    pub credited: Vec<RemoteListen>,
    pub credits_asked: usize,
    pub refuses_crediting: bool,
    pub dies_after_crediting: bool,
    pub resumed: Option<Resumed>,
    pub deleted_by_hand: Vec<String>,
    pub deleted_here: Vec<String>,
    pub deleted_after_the_first_look: Vec<String>,
    pub answers: Vec<Answered>,
    pub takes_no_answers: bool,
    pub answers_offered: usize,
    pub arrivals_untracked: bool,
    pub held_listings_before_refusing: Option<usize>,
    pub answer_listings_before_refusing: Option<usize>,
    pub arriving_after_the_last_page: Option<Recording>,
    pub covers: BTreeMap<String, Vec<u8>>,
    pub uncovered: Vec<Mbid>,
    pub lyricsfiles: Vec<(Recording, SharedLyricsfile)>,
    pub lacking_lyricsfiles: Vec<Recording>,
    pub prints: Vec<(WholeFile, SharedPrint)>,
    pub lacking_prints: Vec<WholeFile>,
    pub opened: usize,
    pub listed: usize,
    pub weighed: usize,
    pub refuses_landing: bool,
    pub refuses_favouring: bool,
    pub favours_refused: usize,
    pub refuses_opening: bool,
    pub refuses_resolving: bool,
    pub unwritable_sorts_from: Option<u8>,
    pub hidden_as_shared: Vec<LocalPlaylistId>,
    pub shares: Option<Vec<HeldShare>>,
    pub shares_taken: Vec<HeldShare>,
    pub shares_dropped: Vec<String>,
    pub layout: Option<String>,
    pub arrivals: Vec<(Recording, i64, bool)>,
    pub to_tell: Vec<DeletedEverywhere>,
    pub refuses_deletions: bool,
    pub deletions_weighed: usize,
    pub trash_refuses: bool,
    pub deletions_wait: bool,
    pub platform_removes: bool,
    pub waiting_removal: Vec<Recording>,
    pub deletions_taken: usize,
    marks: Vec<marks::Mark>,
    song_ids: Vec<Recording>,
    next_id: i64,
    next_answered: i64,
}

pub fn song(title: &str) -> Recording {
    Recording {
        mbid: None,
        title: title.into(),
        artist: "Artist".into(),
        album: "Album".into(),
        length: Some(Duration::from_secs(180)),
    }
}

impl Shelf {
    pub fn holding(titles: &[&str]) -> Self {
        let shelf = Self::default();

        for title in titles {
            shelf.add_song(song(title), title.as_bytes().repeat(1000));
        }
        shelf
    }

    pub fn add_song(&self, recording: Recording, bytes: Vec<u8>) {
        self.arrive(recording, bytes, false);
    }

    fn arrive(&self, recording: Recording, bytes: Vec<u8>, received: bool) {
        let mut inside = self.inside.lock();

        inside
            .arrivals
            .push((recording.clone(), resonate_sync::wall_nanos(), received));
        inside.songs.push((recording, bytes));
        drop(inside);
        self.moved();
    }

    pub fn moved(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
    }

    pub fn make_playlist(&self, name: &str, titles: &[&str]) -> i64 {
        let mut inside = self.inside.lock();

        inside.next_id += 1;

        let id = inside.next_id;
        let entries = titles.iter().map(|title| song(title)).collect();

        inside
            .playlists
            .insert(id, (id * 1000, name.into(), entries));
        drop(inside);
        self.moved();
        id
    }
}

#[allow(dead_code)]
impl Shelf {
    pub fn answer_here_in_one_instant(&self, answers: &[(Recording, Answer)], at: i64) {
        let mut inside = self.inside.lock();

        for (recording, answer) in answers {
            Self::answered_at(&mut inside, recording.clone(), answer.clone(), at);
        }

        drop(inside);
        self.moved();
    }

    pub fn add_songs_in_one_instant(&self, recordings: &[Recording], at: i64) {
        let mut inside = self.inside.lock();

        for recording in recordings {
            let bytes = recording.title.as_bytes().repeat(1000);

            inside.arrivals.push((recording.clone(), at, false));
            inside.songs.push((recording.clone(), bytes));
        }

        drop(inside);
        self.moved();
    }

    pub fn delete_everywhere(&self, title: &str) {
        let mut inside = self.inside.lock();
        let gone = song(title);

        Self::remove_where(&mut inside, |held, _| held.names_the_same_song_as(&gone));
        inside.deleted_here.push(title.into());
        inside.next_id += 1;

        let id = inside.next_id;

        inside.to_tell.push(DeletedEverywhere {
            id,
            recording: gone,
            at: resonate_sync::wall_nanos(),
        });
        drop(inside);
        self.moved();
    }

    pub fn remove_waiting(&self) {
        let mut inside = self.inside.lock();

        let waiting = std::mem::take(&mut inside.waiting_removal);

        Self::remove_where(&mut inside, |held, _| waiting.contains(held));
        inside
            .deleted_here
            .extend(waiting.iter().map(|gone| gone.title.clone()));
        drop(inside);
        self.moved();
    }

    pub fn song_titles(&self) -> Vec<String> {
        let mut titles = self
            .inside
            .lock()
            .songs
            .iter()
            .map(|(recording, _)| recording.title.clone())
            .collect::<Vec<_>>();

        titles.sort();
        titles
    }

    pub fn receive_named_otherwise(&self, asked: Recording, own: Recording) {
        let bytes = own.title.as_bytes().repeat(1000);

        self.inside.lock().received_as.push((asked, own.clone()));
        self.add_song(own, bytes);
    }

    pub fn answer_here(&self, title: &str, answer: Answer) {
        let mut inside = self.inside.lock();

        Self::answered(&mut inside, song(title), answer);
        drop(inside);
        self.moved();
    }

    pub fn answers_of(&self, title: &str) -> Vec<Answer> {
        self.inside
            .lock()
            .answers
            .iter()
            .filter(|answered| answered.recording.title == title)
            .map(|answered| answered.answer.clone())
            .collect()
    }

    fn answered(inside: &mut Inside, recording: Recording, answer: Answer) {
        let at = inside.next_answered + 1;

        Self::answered_at(inside, recording, answer, at);
    }

    fn answered_at(inside: &mut Inside, recording: Recording, answer: Answer, at: i64) {
        inside.next_answered += 1;

        let id = inside.next_answered;

        inside.answers.retain(|held| {
            !(held.recording.names_the_same_song_as(&recording)
                && std::mem::discriminant(&held.answer) == std::mem::discriminant(&answer)
                && held.answer.file() == answer.file())
        });
        inside.answers.push(Answered {
            recording,
            at,
            id,
            answer,
        });
    }

    pub fn declare(&self, title: &str, tags: SongTags) {
        self.inside.lock().declared.push((song(title), tags));
    }

    pub fn landed_with(&self, title: &str) -> Option<SongTags> {
        self.inside
            .lock()
            .landed_with
            .iter()
            .find(|(recording, _)| recording.title == title)
            .map(|(_, tags)| tags.clone())
    }

    pub fn make_query(&self, name: &str, text: &str) -> i64 {
        let mut inside = self.inside.lock();

        inside.next_id += 1;

        let id = inside.next_id;

        inside.queries.insert(
            id,
            (
                id * 1000,
                QueryBody {
                    name: name.into(),
                    text: Some(text.into()),
                    sort: 0,
                    reading: 0,
                    rows: None,
                },
            ),
        );
        drop(inside);
        self.moved();
        id
    }

    pub fn revise_query(&self, id: i64, name: &str, text: &str) {
        let mut inside = self.inside.lock();

        let body = &mut inside.queries.get_mut(&id).expect("a query").1;

        body.name = name.into();
        body.text = Some(text.into());
        drop(inside);
        self.moved();
    }

    pub fn drop_query(&self, id: i64) {
        self.inside.lock().queries.remove(&id);
        self.moved();
    }

    pub fn query_named(&self, name: &str) -> Option<(i64, Option<String>)> {
        self.inside
            .lock()
            .queries
            .iter()
            .find(|(_, (_, body))| body.name == name)
            .map(|(id, (_, body))| (*id, body.text.clone()))
    }

    pub fn query_names(&self) -> Vec<String> {
        self.inside
            .lock()
            .queries
            .values()
            .map(|(_, body)| body.name.clone())
            .collect()
    }
}

impl Shelf {
    pub fn rename_playlist(&self, id: i64, name: &str) {
        self.inside
            .lock()
            .playlists
            .get_mut(&id)
            .expect("a playlist")
            .1 = name.into();
        self.moved();
    }

    pub fn playlist_named(&self, name: &str) -> Option<(i64, Vec<String>)> {
        let inside = self.inside.lock();
        inside
            .playlists
            .iter()
            .find(|(_, (_, named, _))| named == name)
            .map(|(id, (_, _, entries))| {
                (
                    *id,
                    entries.iter().map(|entry| entry.title.clone()).collect(),
                )
            })
    }

    pub fn favour_here(&self, title: &str, on: bool) {
        let mut inside = self.inside.lock();

        inside
            .favourites
            .retain(|recording| recording.title != title);

        if on {
            inside.favourites.push(song(title));
        }

        drop(inside);
        self.moved();
    }

    pub fn favourite_titles(&self) -> Vec<String> {
        let mut titles = self
            .inside
            .lock()
            .favourites
            .iter()
            .map(|recording| recording.title.clone())
            .collect::<Vec<_>>();

        titles.sort();
        titles
    }

    fn remove_where(inside: &mut Inside, gone: impl Fn(&Recording, i64) -> bool) -> usize {
        let doomed: Vec<bool> = inside
            .arrivals
            .iter()
            .map(|(held, at, _)| gone(held, *at))
            .collect();
        let mut at = 0;

        inside.songs.retain(|_| {
            at += 1;
            !doomed[at - 1]
        });

        let mut at = 0;

        inside.arrivals.retain(|_| {
            at += 1;
            !doomed[at - 1]
        });
        doomed.iter().filter(|doomed| **doomed).count()
    }

    fn queued_for_removal(inside: &mut Inside, recording: &Recording, before: i64) -> u64 {
        let doomed: Vec<Recording> = inside
            .arrivals
            .iter()
            .filter(|(held, at, _)| held.names_the_same_song_as(recording) && *at < before)
            .map(|(held, _, _)| held.clone())
            .filter(|held| !inside.waiting_removal.contains(held))
            .collect();

        inside.waiting_removal.extend(doomed.iter().cloned());
        u64::try_from(doomed.len()).expect("a count")
    }

    fn holds_song(inside: &Inside, recording: &Recording) -> bool {
        Self::own_of(inside, recording).is_some()
    }

    fn own_of(inside: &Inside, recording: &Recording) -> Option<Recording> {
        if inside
            .songs
            .iter()
            .any(|(held, _)| held.names_the_same_song_as(recording))
        {
            return Some(recording.clone());
        }
        inside
            .received_as
            .iter()
            .find(|(asked, _)| asked.names_the_same_song_as(recording))
            .map(|(_, own)| own.clone())
    }
}

impl Catalog for Shelf {
    fn hides_as_shared(&self, at: LocalPlaylistId) -> Result<bool, Refused> {
        Ok(self.inside.lock().hidden_as_shared.contains(&at))
    }

    fn shares_here(&self) -> Result<Option<Vec<HeldShare>>, Refused> {
        Ok(self.inside.lock().shares.clone())
    }

    fn take_share(
        &self,
        share: &HeldShare,
        _taking_over: Option<LocalPlaylistId>,
    ) -> Result<(), Refused> {
        self.inside.lock().shares_taken.push(share.clone());
        Ok(())
    }

    fn drop_share(&self, code: &str) -> Result<(), Refused> {
        self.inside.lock().shares_dropped.push(code.to_owned());
        Ok(())
    }

    fn playlists(&self) -> Result<Vec<LocalPlaylist>, Refused> {
        let inside = self.inside.lock();
        Ok(inside
            .playlists
            .iter()
            .filter(|(id, (created, ..))| {
                !inside.hidden_as_shared.contains(&LocalPlaylistId {
                    id: **id,
                    created: *created,
                })
            })
            .map(|(id, (created, name, entries))| LocalPlaylist {
                at: LocalPlaylistId {
                    id: *id,
                    created: *created,
                },
                name: name.clone(),
                entries: entries.iter().cloned().map(Some).collect(),
            })
            .collect())
    }

    fn write_playlist(
        &self,
        at: Option<LocalPlaylistId>,
        name: &str,
        entries: &[Recording],
    ) -> Result<LocalPlaylist, Refused> {
        let mut inside = self.inside.lock();

        let held = entries
            .iter()
            .filter_map(|entry| Self::own_of(&inside, entry))
            .collect::<Vec<_>>();
        let taken = |inside: &Inside, candidate: &str| {
            inside
                .playlists
                .iter()
                .any(|(id, (_, named, _))| named == candidate && at.is_none_or(|at| at.id != *id))
        };
        let mut used = name.to_owned();
        let mut copy = 2;

        while taken(&inside, &used) {
            used = format!("{name} ({copy})");
            copy += 1;
        }

        let at = match at.filter(|at| inside.playlists.contains_key(&at.id)) {
            Some(at) => at,

            None => {
                inside.next_id += 1;

                let id = inside.next_id;
                LocalPlaylistId {
                    id,
                    created: id * 1000,
                }
            }
        };

        inside
            .playlists
            .insert(at.id, (at.created, used.clone(), held.clone()));
        drop(inside);
        self.moved();
        Ok(LocalPlaylist {
            at,
            name: used,
            entries: held.into_iter().map(Some).collect(),
        })
    }

    fn remove_playlist(&self, at: LocalPlaylistId) -> Result<(), Refused> {
        let mut inside = self.inside.lock();

        inside.playlists.remove(&at.id);
        inside.queries.remove(&at.id);
        drop(inside);
        self.moved();
        Ok(())
    }

    fn keeps_queries(&self) -> bool {
        !self.inside.lock().without_queries
    }

    fn queries(&self) -> Result<Vec<LocalQuery>, Refused> {
        Ok(self
            .inside
            .lock()
            .queries
            .iter()
            .map(|(id, (created, body))| LocalQuery {
                at: LocalPlaylistId {
                    id: *id,
                    created: *created,
                },
                body: body.clone(),
            })
            .collect())
    }

    fn write_query(
        &self,
        at: Option<LocalPlaylistId>,
        body: &QueryBody,
    ) -> Result<LocalQuery, Refused> {
        let mut inside = self.inside.lock();

        if inside
            .unwritable_sorts_from
            .is_some_and(|unwritable| body.sort >= unwritable)
        {
            return Err(Refused::Unwritable);
        }

        let taken = |inside: &Inside, candidate: &str| {
            inside
                .queries
                .iter()
                .any(|(id, (_, held))| held.name == candidate && at.is_none_or(|at| at.id != *id))
        };
        let mut used = body.name.clone();
        let mut copy = 2;

        while taken(&inside, &used) {
            used = format!("{} ({copy})", body.name);
            copy += 1;
        }

        let at = match at.filter(|at| inside.queries.contains_key(&at.id)) {
            Some(at) => at,

            None => {
                inside.next_id += 1;

                let id = inside.next_id;
                LocalPlaylistId {
                    id,
                    created: id * 1000,
                }
            }
        };
        let written = QueryBody {
            name: used,
            ..body.clone()
        };

        inside.queries.insert(at.id, (at.created, written.clone()));
        drop(inside);
        self.moved();
        Ok(LocalQuery { at, body: written })
    }

    fn bookmarks(&self) -> Result<Vec<LocalBookmark>, Refused> {
        Ok(self.listed_marks())
    }

    fn take_bookmark(&self, body: &BookmarkBody) -> Result<Option<LocalBookmark>, Refused> {
        Ok(self.take_mark(body))
    }

    fn rename_bookmark(&self, at: LocalBookmarkId, name: Option<&str>) -> Result<(), Refused> {
        self.renamed_mark(at, name)
    }

    fn forget_bookmark(&self, at: LocalBookmarkId) -> Result<(), Refused> {
        self.forgotten_mark(at)
    }

    fn song_stands(&self, song: i64) -> Result<bool, Refused> {
        Ok(self.song_still_stands(song))
    }

    fn favourites(&self) -> Result<Vec<Recording>, Refused> {
        Ok(self.inside.lock().favourites.clone())
    }

    fn favour(&self, recording: &Recording, favoured: bool) -> Result<bool, Refused> {
        let mut inside = self.inside.lock();

        if inside.refuses_favouring {
            inside.favours_refused += 1;
            return Err(Refused::Unavailable);
        }

        let Some(own) = Self::own_of(&inside, recording) else {
            return Ok(false);
        };

        inside
            .favourites
            .retain(|held| !held.names_the_same_song_as(&own));

        if favoured {
            inside.favourites.push(own);
        }

        drop(inside);
        self.moved();
        Ok(true)
    }

    fn listens_after(&self, mark: u64, most: usize) -> Result<Vec<LocalListen>, Refused> {
        Ok(self
            .inside
            .lock()
            .listens
            .iter()
            .filter(|listen| listen.id > mark)
            .take(most)
            .cloned()
            .collect())
    }

    fn credit(&self, listen: &RemoteListen) -> Result<bool, Refused> {
        let mut inside = self.inside.lock();

        inside.credits_asked += 1;

        if inside.refuses_crediting {
            return Err(Refused::Unavailable);
        }

        if !Self::holds_song(&inside, &listen.recording) {
            return Ok(false);
        }

        if !inside
            .credited
            .iter()
            .any(|credited| (credited.from, credited.id) == (listen.from, listen.id))
        {
            inside.credited.push(listen.clone());
        }

        if inside.dies_after_crediting {
            return Err(Refused::Unavailable);
        }
        Ok(true)
    }

    fn resumption(&self) -> Result<Option<Resumed>, Refused> {
        Ok(self.inside.lock().resumed.clone())
    }

    fn holds(&self, recording: &Recording) -> Result<bool, Refused> {
        let inside = self.inside.lock();
        Ok(Self::holds_song(&inside, recording)
            && !inside.deleted_by_hand.contains(&recording.title))
    }

    fn deleted_here(&self, recording: &Recording) -> Result<bool, Refused> {
        let mut inside = self.inside.lock();

        if let Some(at) = inside
            .deleted_after_the_first_look
            .iter()
            .position(|title| *title == recording.title)
        {
            let title = inside.deleted_after_the_first_look.remove(at);

            inside.deleted_here.push(title);
            return Ok(false);
        }

        let deleted = inside.deleted_here.contains(&recording.title);

        inside.weighed += 1;
        drop(inside);
        self.weighing.pass();

        Ok(deleted)
    }

    fn forgive_deletion(&self, recording: &Recording) -> Result<(), Refused> {
        self.inside
            .lock()
            .deleted_here
            .retain(|title| *title != recording.title);
        Ok(())
    }

    fn forgive_deletions(&self) -> Result<(), Refused> {
        self.inside.lock().deleted_here.clear();
        Ok(())
    }

    fn deleted_everywhere(&self) -> Result<Vec<DeletedEverywhere>, Refused> {
        Ok(self.inside.lock().to_tell.clone())
    }

    fn deletions_told(&self, told: &[i64]) -> Result<(), Refused> {
        self.inside
            .lock()
            .to_tell
            .retain(|deleted| !told.contains(&deleted.id));
        Ok(())
    }

    fn takes_deletions(&self) -> bool {
        let mut inside = self.inside.lock();

        inside.deletions_weighed += 1;
        !inside.refuses_deletions
    }

    fn take_deletion(&self, recording: &Recording, before: i64) -> Result<u64, Refused> {
        let mut inside = self.inside.lock();

        if inside.deletions_wait {
            return Err(Refused::Unavailable);
        }

        if inside.trash_refuses {
            return Ok(0);
        }

        inside.deletions_taken += 1;

        if inside.platform_removes {
            return Ok(Self::queued_for_removal(&mut inside, recording, before));
        }

        let removed = Self::remove_where(&mut inside, |held, at| {
            held.names_the_same_song_as(recording) && at < before
        });

        if removed > 0 {
            inside.deleted_here.push(recording.title.clone());
        }

        drop(inside);
        self.moved();
        Ok(u64::try_from(removed).expect("a count"))
    }

    fn deletion_waits(&self, recording: &Recording) -> Result<bool, Refused> {
        Ok(self
            .inside
            .lock()
            .waiting_removal
            .iter()
            .any(|waiting| waiting.names_the_same_song_as(recording)))
    }

    fn withdraw_deletion(&self, recording: &Recording) -> Result<(), Refused> {
        self.inside
            .lock()
            .waiting_removal
            .retain(|waiting| !waiting.names_the_same_song_as(recording));
        Ok(())
    }

    fn added_by_hand_since(&self, recording: &Recording, since: i64) -> Result<bool, Refused> {
        Ok(self
            .inside
            .lock()
            .arrivals
            .iter()
            .any(|(held, at, received)| {
                held.names_the_same_song_as(recording) && *at > since && !*received
            }))
    }

    fn held_as(&self, recording: &Recording) -> Result<Option<Recording>, Refused> {
        let inside = self.inside.lock();

        if inside.refuses_resolving {
            return Err(Refused::Unavailable);
        }
        Ok(Self::own_of(&inside, recording))
    }

    fn holdings(&self) -> Result<Vec<Held>, Refused> {
        self.inside.lock().listed += 1;
        self.listing.pass();
        Ok(self
            .inside
            .lock()
            .songs
            .iter()
            .map(|(recording, bytes)| Held {
                recording: recording.clone(),
                size: u64::try_from(bytes.len()).expect("a size"),
                extension: "flac".into(),
            })
            .collect())
    }

    fn open(&self, recording: &Recording) -> Result<Option<Opened>, Refused> {
        self.inside.lock().opened += 1;
        self.opening.pass();

        let inside = self.inside.lock();

        if inside.refuses_opening {
            return Ok(None);
        }
        Ok(inside
            .songs
            .iter()
            .find(|(held, _)| held.names_the_same_song_as(recording))
            .map(|(_, bytes)| Opened {
                size: u64::try_from(bytes.len()).expect("a size"),
                reader: Box::new(Cursor::new(bytes.clone())),
                extension: "flac".into(),
            }))
    }

    fn tags(&self, recording: &Recording) -> Result<SongTags, Refused> {
        Ok(self
            .inside
            .lock()
            .declared
            .iter()
            .find(|(declared, _)| declared.names_the_same_song_as(recording))
            .map(|(_, tags)| tags.clone())
            .unwrap_or_default())
    }

    fn land(
        &self,
        recording: &Recording,
        tags: &SongTags,
        _extension: &str,
        staged: &Path,
    ) -> Result<bool, Refused> {
        let bytes = fs::read(staged).map_err(|_| Refused::Unwritable)?;

        if self.inside.lock().refuses_landing {
            return Ok(false);
        }

        self.inside
            .lock()
            .landed_with
            .push((recording.clone(), tags.clone()));
        self.arrive(recording.clone(), bytes, true);
        Ok(true)
    }

    fn takes_answers(&self) -> bool {
        !self.inside.lock().takes_no_answers
    }

    fn answers_after(&self, mark: AnswersMark, most: usize) -> Result<Vec<Answered>, Refused> {
        let mut inside = self.inside.lock();

        if let Some(left) = inside.answer_listings_before_refusing.as_mut() {
            if *left == 0 {
                return Err(Refused::Unavailable);
            }

            *left -= 1;
        }

        let mut answers = inside
            .answers
            .iter()
            .filter(|answered| mark.lists(answered))
            .cloned()
            .collect::<Vec<_>>();

        answers.sort_by_key(|answered| (answered.at, answered.id));
        answers.truncate(most);
        Ok(answers)
    }

    fn songs_held_after(&self, mark: HeldMark, most: usize) -> Result<SongsHeldAfter, Refused> {
        let mut inside = self.inside.lock();

        if inside.arrivals_untracked {
            return Ok(SongsHeldAfter::Untracked);
        }

        if let Some(left) = inside.held_listings_before_refusing.as_mut() {
            if *left == 0 {
                return Err(Refused::Unavailable);
            }

            *left -= 1;
        }

        let mut held = inside
            .arrivals
            .iter()
            .zip(0_i64..)
            .map(|((recording, at, _), id)| HeldSince {
                at: *at,
                id,
                recording: recording.clone(),
                received_under: inside
                    .received_as
                    .iter()
                    .filter(|(_, own)| own == recording)
                    .map(|(asked, _)| asked.key().as_str().to_owned())
                    .collect(),
                file: None,
            })
            .filter(|song| mark.lists(song))
            .collect::<Vec<_>>();

        held.sort_by_key(|song| (song.at, song.id));
        held.truncate(most);

        let last_page = held.len() < most;
        let arriving = inside.arriving_after_the_last_page.take_if(|_| last_page);

        drop(inside);

        if let Some(arriving) = arriving {
            let bytes = arriving.title.as_bytes().repeat(1000);

            self.add_song(arriving, bytes);
        }
        Ok(SongsHeldAfter::Listed(held))
    }

    fn take_answer(&self, recording: &Recording, answer: &Answer) -> Result<bool, Refused> {
        let mut inside = self.inside.lock();

        inside.answers_offered += 1;

        let Some(own) = inside
            .songs
            .iter()
            .find(|(held, _)| held.names_the_same_song_as(recording))
            .map(|(held, _)| held.clone())
        else {
            return Ok(false);
        };
        let richer_here = inside.answers.iter().any(|held| {
            held.recording.names_the_same_song_as(recording)
                && match (&held.answer, answer) {
                    (Answer::Lyrics(held), Answer::Lyrics(told)) => held.synced && !told.synced,
                    (held, told) => held == told,
                }
        });

        if !richer_here {
            Self::answered(&mut inside, own, answer.clone());
            drop(inside);
            self.moved();
        }
        Ok(true)
    }

    fn covers_wanted(&self, most: usize) -> Result<Vec<Mbid>, Refused> {
        let inside = self.inside.lock();
        Ok(inside
            .uncovered
            .iter()
            .filter(|release| !inside.covers.contains_key(release.as_str()))
            .take(most)
            .cloned()
            .collect())
    }

    fn cover(&self, release: &Mbid) -> Result<Option<Vec<u8>>, Refused> {
        Ok(self.inside.lock().covers.get(release.as_str()).cloned())
    }

    fn take_cover(&self, release: &Mbid, picture: &[u8]) -> Result<bool, Refused> {
        let mut inside = self.inside.lock();

        if !inside.uncovered.contains(release) || inside.covers.contains_key(release.as_str()) {
            return Ok(false);
        }

        inside
            .covers
            .insert(release.as_str().to_owned(), picture.to_vec());
        Ok(true)
    }

    fn lyricsfiles_wanted(&self, skip: usize, most: usize) -> Result<Vec<Recording>, Refused> {
        let inside = self.inside.lock();
        Ok(inside
            .lacking_lyricsfiles
            .iter()
            .filter(|recording| {
                !inside
                    .lyricsfiles
                    .iter()
                    .any(|(held, _)| held.names_the_same_song_as(recording))
            })
            .skip(skip)
            .take(most)
            .cloned()
            .collect())
    }

    fn lyricsfile(&self, recording: &Recording) -> Result<Option<SharedLyricsfile>, Refused> {
        Ok(self
            .inside
            .lock()
            .lyricsfiles
            .iter()
            .find(|(held, _)| held.names_the_same_song_as(recording))
            .map(|(_, lyricsfile)| lyricsfile.clone()))
    }

    fn take_lyricsfile(
        &self,
        recording: &Recording,
        lyricsfile: &SharedLyricsfile,
    ) -> Result<bool, Refused> {
        let mut inside = self.inside.lock();

        let lacking = inside
            .lacking_lyricsfiles
            .iter()
            .any(|held| held.names_the_same_song_as(recording));
        let held = inside
            .lyricsfiles
            .iter()
            .any(|(held, _)| held.names_the_same_song_as(recording));

        if !lacking || held {
            return Ok(false);
        }

        inside
            .lyricsfiles
            .push((recording.clone(), lyricsfile.clone()));
        Ok(true)
    }

    fn prints_wanted(&self, skip: usize, most: usize) -> Result<Vec<WholeFile>, Refused> {
        let inside = self.inside.lock();
        Ok(inside
            .lacking_prints
            .iter()
            .filter(|file| !inside.prints.iter().any(|(held, _)| held == *file))
            .skip(skip)
            .take(most)
            .copied()
            .collect())
    }

    fn print(&self, file: WholeFile) -> Result<Option<SharedPrint>, Refused> {
        Ok(self
            .inside
            .lock()
            .prints
            .iter()
            .find(|(held, _)| *held == file)
            .map(|(_, print)| print.clone()))
    }

    fn take_print(&self, file: WholeFile, print: &SharedPrint) -> Result<bool, Refused> {
        let mut inside = self.inside.lock();

        let lacking = inside.lacking_prints.contains(&file);
        let held = inside.prints.iter().any(|(held, _)| *held == file);

        if !lacking || held {
            return Ok(false);
        }

        inside.prints.push((file, print.clone()));
        Ok(true)
    }

    fn organise_layout(&self) -> Option<String> {
        self.inside.lock().layout.clone()
    }

    fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }
}
