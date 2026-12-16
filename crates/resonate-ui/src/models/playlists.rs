use std::{path::PathBuf, sync::Arc};

use gpui::Context;
use resonate_core::{PlaylistId, QueueStamp, Span};
use resonate_library::{
    AsDrawn, Cut, Direction, Kept, Playing, PlaylistEntry, RowOrder, SavedQuery,
};

use super::{
    Change, LibraryModel, arranged::read_in, put_it_back, unnamed_playlist, watched::put_into,
};
use crate::words;

impl LibraryModel {
    pub fn held_entries_of(&self, id: PlaylistId) -> Option<Vec<PlaylistEntry>> {
        (self.shelf.opened == Some(id) && self.narrowing().is_none())
            .then(|| self.shelf.entries.to_vec())
    }

    pub fn entries_are(&self, drawn: &[PlaylistEntry]) -> bool {
        *self.shelf.entries == *drawn
    }

    pub fn playlist_as_drawn(&self) -> AsDrawn {
        let entries = Arc::clone(&self.shelf.entries);
        match self.narrowing() {
            Some(_) => AsDrawn::narrowed(entries),
            None => AsDrawn::whole(entries),
        }
    }

    pub fn playing_playlist(&self, queue: QueueStamp) -> Option<PlaylistId> {
        self.library.playing_playlist(queue)
    }

    pub fn set_playing_playlist(&self, playing: Option<Playing>) {
        self.library.set_playing_playlist(playing);
    }

    pub fn open_playlist(&mut self, opened: Option<PlaylistId>, cx: &mut Context<Self>) {
        if self.shelf.opened == opened {
            return;
        }

        self.shelf.opened = opened;
        self.shelf.held = None;
        self.shelf.entries = Arc::default();
        self.reload_playlists(cx);
    }

    pub fn create_playlist(&mut self, name: String, holding: Vec<Cut>, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| {
                library.start_playlist(&name, &holding)?;

                Ok(Some(match holding.len() {
                    0 => words::models::Started {
                        name,
                        undo: put_it_back(),
                    }
                    .said(),
                    added => words::models::StartedWith {
                        count: added,
                        name,
                        undo: put_it_back(),
                    }
                    .said(),
                }))
            },
            cx,
        );
    }

    pub fn save_query(&mut self, name: String, query: SavedQuery, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| {
                let id = library.save_query(&name, &query)?;
                let held = library.playlist(id)?.map_or(0, |found| found.entries);

                Ok(Some(words::models::FillsItself { held, name }.said()))
            },
            cx,
        );
    }

    pub fn revise_query(
        &mut self,
        id: PlaylistId,
        name: String,
        query: SavedQuery,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                library.revise_query(id, &name, &query)?;

                let held = library.playlist(id)?.map_or(0, |found| found.entries);

                Ok(Some(
                    words::models::FillsItselfFromTheNewSearch { held, name }.said(),
                ))
            },
            cx,
        );
    }

    pub fn rename_playlist(&mut self, id: PlaylistId, name: String, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| library.rename_playlist(id, &name).map(|()| None),
            cx,
        );
    }

    pub fn drop_playlist(&mut self, id: PlaylistId, cx: &mut Context<Self>) {
        if self.shelf.opened == Some(id) {
            self.shelf.opened = None;
            self.shelf.held = None;
            self.shelf.entries = Arc::default();
        }

        self.edit(
            Change::Playlist,
            move |library| {
                let name = library.playlist(id)?.map(|found| found.name);
                let dropped = library.remove_playlist(id)?;

                Ok(name.filter(|_| dropped).map(|name| {
                    words::models::Discarded {
                        name,
                        undo: put_it_back(),
                    }
                    .said()
                }))
            },
            cx,
        );
    }

    pub fn duplicate_playlist(&mut self, id: PlaylistId, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| {
                let copy = library.duplicate_playlist(id)?;
                let name = library
                    .playlist(copy)?
                    .map_or_else(|| unnamed_playlist(copy), |found| found.name);

                Ok(Some(
                    words::models::Made {
                        name,
                        undo: put_it_back(),
                    }
                    .said(),
                ))
            },
            cx,
        );
    }

    pub fn pin_playlist(&mut self, id: PlaylistId, pinned: bool, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| library.pin_playlist(id, pinned).map(|_| None),
            cx,
        );
    }

    pub fn add_to_playlist(&mut self, id: PlaylistId, holding: Vec<Cut>, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| {
                let added = library.add_to_playlist(id, &holding)?;
                put_into(library, id, added).map(Some)
            },
            cx,
        );
    }

    pub fn insert_into_playlist(
        &mut self,
        id: PlaylistId,
        holding: Vec<Cut>,
        at: usize,
        drawn: AsDrawn,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                let added = library.insert_into_playlist_as_drawn(id, &holding, at, &drawn)?;
                put_into(library, id, added).map(Some)
            },
            cx,
        );
    }

    pub fn remove_from_playlist(
        &mut self,
        id: PlaylistId,
        rows: Span,
        drawn: AsDrawn,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                library
                    .remove_from_playlist_as_drawn(id, rows, &drawn)
                    .map(|_| None)
            },
            cx,
        );
    }

    pub fn remove_runs_from_playlist(
        &mut self,
        id: PlaylistId,
        runs: Vec<Span>,
        drawn: AsDrawn,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                library
                    .remove_runs_from_playlist_as_drawn(id, &runs, &drawn)
                    .map(|_| None)
            },
            cx,
        );
    }

    pub fn gather_in_playlist(
        &mut self,
        id: PlaylistId,
        runs: Vec<Span>,
        onto: usize,
        drawn: AsDrawn,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                library
                    .gather_in_playlist_as_drawn(id, &runs, onto, &drawn)
                    .map(|_| None)
            },
            cx,
        );
    }

    pub fn remove_matching(&mut self, id: PlaylistId, cx: &mut Context<Self>) {
        let Some(matching) = self.narrowing().map(ToOwned::to_owned) else {
            return;
        };

        self.edit(
            Change::Playlist,
            move |library| {
                Ok(Some(match library.remove_matching(id, &matching)? {
                    0 => words::models::nothing_shown_was_left_to_take_out().to_owned(),
                    dropped => words::models::took_rows_out(dropped),
                }))
            },
            cx,
        );
    }

    pub fn move_in_playlist(
        &mut self,
        id: PlaylistId,
        rows: Span,
        to: usize,
        drawn: AsDrawn,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                library
                    .move_in_playlist_as_drawn(id, rows, to, &drawn)
                    .map(|_| None)
            },
            cx,
        );
    }

    pub fn import_playlists(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }

        self.edit(
            Change::Playlist,
            move |library| {
                let mut said = Vec::with_capacity(files.len());

                for file in &files {
                    said.push(read_in(library.import_playlist(file, None)?));
                }
                Ok(Some(said.join(" · ")))
            },
            cx,
        );
    }

    pub fn export_playlist(&mut self, id: PlaylistId, path: PathBuf, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| {
                let written = library.export_playlist(id, &path)?;
                Ok(Some(
                    words::models::WroteRows {
                        count: written.rows,
                        format: written.format.name(),
                        path: path.display().to_string(),
                    }
                    .said(),
                ))
            },
            cx,
        );
    }

    pub fn sort_playlist(
        &mut self,
        id: PlaylistId,
        order: RowOrder,
        reading: Direction,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                Ok(Some(match library.sort_playlist(id, order, reading)? {
                    0 => words::models::already_in_that_order().to_owned(),
                    moved => words::models::moved_rows_into_that_order(moved),
                }))
            },
            cx,
        );
    }

    pub fn keep_playlist_in_order(
        &mut self,
        id: PlaylistId,
        kept: Option<Kept>,
        cx: &mut Context<Self>,
    ) {
        self.edit(
            Change::Playlist,
            move |library| {
                let moved = library.keep_playlist_in_order(id, kept)?;
                let Some(_) = kept else {
                    return Ok(Some(
                        words::models::back_in_hand_a_row_added_now().to_owned(),
                    ));
                };

                Ok(Some(match moved {
                    0 => words::models::kept_in_that_order_and_it_was().to_owned(),
                    moved => words::models::kept_in_that_order_and_rows_moved(moved),
                }))
            },
            cx,
        );
    }

    pub fn tidy_playlist(&mut self, id: PlaylistId, cx: &mut Context<Self>) {
        self.edit(
            Change::Playlist,
            move |library| {
                Ok(Some(match library.tidy_playlist(id)? {
                    0 => words::models::every_row_names_a_file_that_is().to_owned(),
                    removed => words::models::removed_missing_or_doubled_rows(removed),
                }))
            },
            cx,
        );
    }
}
