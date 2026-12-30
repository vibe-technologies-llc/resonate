use std::{mem, sync::Arc};

use resonate_codec::Decoder;

use super::{Engine, HeardKind, Opening, Retuning, Track};
use crate::{
    GainKind, ReplayGainMode, Result,
    albums::{AlbumPlace, RowKey},
    queue::{Around, QueueItem},
};

impl Engine {
    pub(super) fn re_level(&mut self) -> Result<()> {
        self.settle_the_kind();

        if self.owes_a_kind() {
            return Ok(());
        }
        self.level_the_track()
    }

    fn level_the_track(&mut self) -> Result<()> {
        if let Some(track) = self.track.as_mut() {
            track.level(&self.config);
            track.measure_where_wanted(&self.sources, &self.config);
        }
        self.retune_heard_past_the_buffer(Retuning::Level)
    }

    pub(super) fn heed_the_album_places(&mut self) {
        self.places.land();
        self.ask_for_the_album_places();

        if self.settle_the_kind()
            && let Err(error) = self.level_the_track()
        {
            tracing::warn!(%error, "the gain chosen for the playing row could not be heeded");
        }
    }

    fn levels_by_album(&self) -> bool {
        self.config.replay_gain == ReplayGainMode::Auto
    }

    pub(super) fn owes_a_kind(&self) -> bool {
        self.levels_by_album()
            && self
                .track
                .as_ref()
                .is_some_and(|track| track.kind.is_none())
    }

    fn ask_for_the_album_places(&mut self) {
        if !self.levels_by_album() {
            return;
        }

        let ahead = self.boundaries.len();
        let held: Vec<RowKey> = (0..=ahead + 1)
            .filter_map(|rows| self.queue.around(rows))
            .flat_map(|around| [around.before, Some(around.at), around.after])
            .flatten()
            .map(RowKey::of)
            .collect();
        let unsettled = self.track.as_ref().is_none_or(|track| track.kind.is_none());

        let beside_this = self.queue.around(ahead).map(|around| {
            if unsettled {
                [around.before, around.after]
            } else {
                [
                    around.after,
                    self.queue.around(ahead + 1).and_then(|next| next.after),
                ]
            }
        });
        let wanted: Vec<RowKey> = beside_this
            .into_iter()
            .flatten()
            .flatten()
            .map(RowKey::of)
            .collect();

        self.places.keep_only(&held);

        for row in wanted {
            self.places.ask(row, &self.sources);
        }
    }

    fn awaits_the_place_of(&self, row: Option<&QueueItem>) -> bool {
        row.is_some_and(|row| self.places.awaits(&RowKey::of(row)))
    }

    pub(super) fn opening_to_be_heard(&self) -> Option<&Opening> {
        let opening = self.opening.as_ref()?;
        let awaits_its_neighbours = self.levels_by_album()
            && self.queue.around(0).is_some_and(|around| {
                self.awaits_the_place_of(around.before) || self.awaits_the_place_of(around.after)
            });

        (!awaits_its_neighbours).then_some(opening)
    }

    pub(super) fn kind_of_the_row(
        &self,
        row: &QueueItem,
        place: Option<&AlbumPlace>,
        leaving: Option<&Track>,
        rows_ahead: usize,
    ) -> Option<GainKind> {
        if let Some(leaving) = leaving
            && leaving.plays(row)
            && let Some(kind) = leaving.kind
        {
            return Some(kind);
        }

        let (Some(place), Some(around)) = (
            place,
            self.queue
                .around(rows_ahead)
                .filter(|around| around.at == row),
        ) else {
            return Some(GainKind::Track);
        };
        let Around { before, after, .. } = around;

        let came_before = match leaving {
            Some(leaving) => Some((leaving.place.as_ref(), leaving.kind)),
            None => before.map(|before| {
                (
                    self.places.of(&RowKey::of(before)),
                    self.kind_heard_of(before),
                )
            }),
        };

        if let Some((Some(before), kind)) = came_before
            && before.is_followed_by(place)
        {
            return Some(kind.unwrap_or(GainKind::Album));
        }

        if self.awaits_the_place_of(after) {
            return None;
        }

        let runs_on = after
            .and_then(|after| self.places.of(&RowKey::of(after)))
            .is_some_and(|after| place.is_followed_by(after));

        Some(if runs_on {
            GainKind::Album
        } else {
            GainKind::Track
        })
    }

    fn kind_heard_of(&self, row: &QueueItem) -> Option<GainKind> {
        self.heard_kind
            .as_ref()
            .filter(|heard| heard.row == *row)
            .map(|heard| heard.kind)
    }

    fn settle_the_kind(&mut self) -> bool {
        if !self.owes_a_kind() {
            return false;
        }

        let Some(track) = self.track.as_ref() else {
            return false;
        };
        let leaving = self.boundaries.back().map(|boundary| &boundary.leaving);

        let Some(kind) = self.kind_of_the_row(
            &track.row(),
            track.place.as_ref(),
            leaving,
            self.boundaries.len(),
        ) else {
            return false;
        };

        if let Some(track) = self.track.as_mut() {
            track.kind = Some(kind);
        }

        if self.boundaries.is_empty() {
            self.remember_the_kind_heard();
        }
        true
    }

    pub(super) fn remember_the_kind_heard(&mut self) {
        let heard = self.heard_track().and_then(|track| {
            track.kind.map(|kind| HeardKind {
                row: track.row(),
                kind,
            })
        });

        self.heard_kind = heard;
    }

    pub(super) fn settle_what_was_spooled(&mut self) {
        let Some(track) = self.track.as_mut() else {
            return;
        };

        if track.info.is_seekable {
            return;
        }

        let Some(settled) = track.decoding.home().and_then(Decoder::settle_the_spool) else {
            return;
        };
        let seekable = settled.is_seekable;
        let info = Arc::make_mut(&mut track.info);

        info.is_seekable = seekable;
        info.duration = settled.duration;
        info.playable = settled.playable;
        info.splices = settled.splices.clone();
        track.published = None;

        if !seekable || !mem::take(&mut self.rebind_owed) {
            return;
        }

        if let Err(error) = self.rebind_where_it_stands() {
            self.fail(error);
        }
    }

    pub(super) fn heed_the_measured_peak(&mut self) {
        let heeded = self
            .track
            .as_mut()
            .is_some_and(|track| track.heed_what_was_measured(&self.config));

        if !heeded {
            return;
        }

        if let Err(error) = self.retune() {
            tracing::warn!(%error, "the peak measured for the playing track could not be heeded");
        }
    }
}
