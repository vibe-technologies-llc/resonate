use std::time::Duration;

use resonate_core::Recording;
use resonate_sync::{BookmarkBody, LocalBookmark, LocalBookmarkId, Refused};

use super::{Inside, Shelf};

pub struct Mark {
    id: i64,
    song: i64,
    at: Duration,
    name: Option<String>,
}

fn song_id(inside: &mut Inside, held: &Recording) -> i64 {
    let known = inside.song_ids.iter().position(|known| known == held);
    let at = known.unwrap_or_else(|| {
        inside.song_ids.push(held.clone());
        inside.song_ids.len() - 1
    });

    i64::try_from(at).expect("an id") + 1
}

fn song_of(inside: &Inside, song: i64) -> Option<&Recording> {
    let known = inside.song_ids.get(usize::try_from(song - 1).ok()?)?;

    inside
        .songs
        .iter()
        .map(|(held, _)| held)
        .find(|held| *held == known)
}

fn made_of(id: i64) -> i64 {
    id * 7
}

fn local_of(inside: &Inside, mark: &Mark) -> Option<LocalBookmark> {
    let held = song_of(inside, mark.song)?;

    Some(LocalBookmark {
        at: LocalBookmarkId {
            id: mark.id,
            made: made_of(mark.id),
        },
        song: mark.song,
        body: BookmarkBody {
            recording: held.clone(),
            length: held.length?,
            at: mark.at,
            name: mark.name.clone(),
        },
    })
}

fn placed(inside: &mut Inside, held: &Recording, at: Duration, name: Option<&str>) -> i64 {
    let song = song_id(inside, held);

    inside.next_id += 1;

    let id = inside.next_id;

    inside.marks.push(Mark {
        id,
        song,
        at,
        name: name.map(str::to_owned),
    });
    id
}

#[allow(dead_code)]
impl Shelf {
    pub fn mark_here(
        &self,
        title: &str,
        length: Duration,
        at: Duration,
        name: Option<&str>,
    ) -> i64 {
        let mut inside = self.inside.lock();

        let held = inside
            .songs
            .iter()
            .map(|(held, _)| held.clone())
            .find(|held| held.title == title && held.length == Some(length))
            .expect("a copy of that length");
        let id = placed(&mut inside, &held, at, name);

        drop(inside);
        self.moved();
        id
    }

    pub fn rename_mark(&self, id: i64, name: Option<&str>) {
        let mut inside = self.inside.lock();

        if let Some(mark) = inside.marks.iter_mut().find(|mark| mark.id == id) {
            mark.name = name.map(str::to_owned);
        }

        drop(inside);
        self.moved();
    }

    pub fn forget_mark(&self, id: i64) {
        self.inside.lock().marks.retain(|mark| mark.id != id);
        self.moved();
    }

    pub fn drop_song(&self, title: &str, length: Duration) {
        let mut inside = self.inside.lock();

        inside
            .songs
            .retain(|(held, _)| !(held.title == title && held.length == Some(length)));

        let standing: Vec<bool> = inside
            .marks
            .iter()
            .map(|mark| song_of(&inside, mark.song).is_some())
            .collect();
        let mut at = 0;

        inside.marks.retain(|_| {
            at += 1;
            standing[at - 1]
        });
        drop(inside);
        self.moved();
    }

    pub fn marks(&self) -> Vec<(String, Duration, Duration, Option<String>)> {
        let inside = self.inside.lock();
        let mut marks: Vec<_> = inside
            .marks
            .iter()
            .filter_map(|mark| local_of(&inside, mark))
            .map(|local| {
                (
                    local.body.recording.title,
                    local.body.length,
                    local.body.at,
                    local.body.name,
                )
            })
            .collect();

        marks.sort();
        marks
    }

    pub fn mark_id(&self, title: &str) -> i64 {
        let inside = self.inside.lock();
        inside
            .marks
            .iter()
            .find(|mark| {
                local_of(&inside, mark).is_some_and(|local| local.body.recording.title == title)
            })
            .map(|mark| mark.id)
            .expect("a bookmark in that song")
    }

    pub(super) fn listed_marks(&self) -> Vec<LocalBookmark> {
        let inside = self.inside.lock();
        inside
            .marks
            .iter()
            .filter_map(|mark| local_of(&inside, mark))
            .collect()
    }

    pub(super) fn take_mark(&self, body: &BookmarkBody) -> Option<LocalBookmark> {
        let mut inside = self.inside.lock();

        let held = inside
            .songs
            .iter()
            .map(|(held, _)| held.clone())
            .find(|held| {
                held.names_the_same_song_as(&body.recording)
                    && held.length.is_some_and(|length| body.lands_on(length))
            })?;
        let id = placed(&mut inside, &held, body.at, body.name.as_deref());
        let local = inside.marks.last().and_then(|mark| local_of(&inside, mark));

        drop(inside);
        self.moved();
        local.filter(|local| local.at.id == id)
    }

    pub(super) fn renamed_mark(
        &self,
        at: LocalBookmarkId,
        name: Option<&str>,
    ) -> Result<(), Refused> {
        self.rename_mark(at.id, name);
        Ok(())
    }

    pub(super) fn forgotten_mark(&self, at: LocalBookmarkId) -> Result<(), Refused> {
        self.forget_mark(at.id);
        Ok(())
    }

    pub(super) fn song_still_stands(&self, song: i64) -> bool {
        song_of(&self.inside.lock(), song).is_some()
    }
}
