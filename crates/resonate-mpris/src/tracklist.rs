use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use ahash::AHashMap;
use resonate_core::TrackId;
use resonate_engine::{Command, Placement, QueueItem, QueueRows, Span, unclaimed_id};
use zbus::{
    ObjectPath, OwnedObjectPath, OwnedVariant, fdo, interface, object_server::SignalEmitter,
};

use crate::{
    interfaces::{RowArt, Shared},
    track::{NO_TRACK, no_track, queued_metadata, track_of, track_path, unlisted_metadata},
};

const READ_BUDGET: Duration = Duration::from_millis(500);

const EDITS_ANNOUNCED_AT_MOST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Removed { at: usize },
    Added { at: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Unchanged,
    Edited(Vec<Edit>),
    Replaced,
}

pub(crate) fn change(before: &[Arc<QueueItem>], after: &[Arc<QueueItem>]) -> Change {
    if before == after {
        return Change::Unchanged;
    }

    let was_at: AHashMap<TrackId, usize> = before
        .iter()
        .enumerate()
        .map(|(at, item)| (item.id, at))
        .collect();
    let is_at: AHashMap<TrackId, usize> = after
        .iter()
        .enumerate()
        .map(|(at, item)| (item.id, at))
        .collect();

    if was_at.len() != before.len() || is_at.len() != after.len() {
        return Change::Replaced;
    }

    let kept: Vec<(usize, usize)> = after
        .iter()
        .enumerate()
        .filter_map(|(at, item)| was_at.get(&item.id).map(|&was| (at, was)))
        .collect();

    if kept.iter().any(|&(at, was)| before[was] != after[at]) {
        return Change::Replaced;
    }

    if kept.is_empty() && !before.is_empty() && !after.is_empty() {
        return Change::Replaced;
    }

    let rows_were: Vec<usize> = kept.iter().map(|&(_, was)| was).collect();
    let in_order = longest_rising(&rows_were);

    if kept.len() - in_order.len() > in_order.len() {
        return Change::Replaced;
    }

    let mut stays_before = vec![false; before.len()];
    let mut stays_after = vec![false; after.len()];

    for held in in_order {
        let (at, was) = kept[held];

        stays_before[was] = true;
        stays_after[at] = true;
    }

    let removed = (0..before.len())
        .filter(|&at| !stays_before[at])
        .map(|at| Edit::Removed { at });
    let added = (0..after.len())
        .filter(|&at| !stays_after[at])
        .map(|at| Edit::Added { at });

    let edits: Vec<Edit> = removed.chain(added).collect();

    if edits.len() > EDITS_ANNOUNCED_AT_MOST {
        return Change::Replaced;
    }
    Change::Edited(edits)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sample<'a> {
    pub(crate) rows: &'a [Arc<QueueItem>],
    pub(crate) revision: u64,
}

pub(crate) fn change_between(before: Sample<'_>, after: Sample<'_>) -> Change {
    match change(before.rows, after.rows) {
        Change::Unchanged if before.revision != after.revision => Change::Replaced,
        moved => moved,
    }
}

fn longest_rising(values: &[usize]) -> Vec<usize> {
    let mut ends: Vec<usize> = Vec::new();
    let mut beneath: Vec<Option<usize>> = vec![None; values.len()];

    for (at, value) in values.iter().enumerate() {
        let place = ends.partition_point(|&end| values[end] < *value);

        beneath[at] = place.checked_sub(1).map(|below| ends[below]);
        if place == ends.len() {
            ends.push(at);
        } else {
            ends[place] = at;
        }
    }

    let mut rising = Vec::with_capacity(ends.len());
    let mut next = ends.last().copied();

    while let Some(at) = next {
        rising.push(at);
        next = beneath[at];
    }

    rising.reverse();
    rising
}

pub(crate) struct TrackList {
    pub(crate) shared: Arc<Shared>,
}

impl TrackList {
    fn row_of(queue: &QueueRows, path: &str) -> Option<usize> {
        let track = track_of(path)?;
        queue.iter().position(|item| item.id == track)
    }

    pub(crate) fn landing(queue: &QueueRows, after: &ObjectPath<'_>) -> fdo::Result<usize> {
        if after.as_str() == NO_TRACK {
            return Ok(0);
        }
        Self::row_of(queue, after.as_str())
            .map(|row| row.saturating_add(1))
            .ok_or_else(|| {
                fdo::Error::InvalidArgs("that track is not in the track list".to_owned())
            })
    }
}

#[interface(name = "org.mpris.MediaPlayer2.TrackList")]
impl TrackList {
    pub(crate) fn get_tracks_metadata(
        &self,
        track_ids: Vec<OwnedObjectPath>,
    ) -> Vec<HashMap<String, OwnedVariant>> {
        let queue = self.shared.player.queue();
        let state = self.shared.player.state();
        let digest = self.shared.player.digest();

        let art = self.shared.art(&state, digest.as_ref());
        let until = Instant::now() + READ_BUDGET;

        track_ids
            .iter()
            .map(|path| {
                let Some(item) = Self::row_of(&queue, path.as_str()).and_then(|row| queue.get(row))
                else {
                    return unlisted_metadata(path);
                };
                let media = self.shared.player.media_within(
                    &item.location,
                    item.span,
                    until.saturating_duration_since(Instant::now()),
                );
                let cover = self.shared.row_art(item, &state, art.as_ref());

                if media.is_none() || matches!(cover, RowArt::NotYet) {
                    self.shared.owed.note(item.id);
                }
                queued_metadata(
                    item,
                    &state,
                    digest.as_ref(),
                    media.as_deref(),
                    cover.uri(),
                    self.shared.host.heard(&item.location, item.span),
                )
            })
            .collect()
    }

    fn add_track(
        &self,
        uri: &str,
        after_track: ObjectPath<'_>,
        set_as_current: bool,
    ) -> fdo::Result<()> {
        let (location, span) = self.shared.located(uri)?;
        let queue = self.shared.player.queue();
        let at = Self::landing(&queue, &after_track)?;

        let id = self
            .shared
            .host
            .held_as(&location, span)
            .unwrap_or_else(|| unclaimed_id(queue.iter().map(Arc::as_ref)));
        self.shared.settle(Command::Insert {
            items: vec![QueueItem { id, location, span }],
            at: Placement::At(at),
            play: set_as_current,
        })
    }

    pub(crate) fn remove_track(&self, track_id: ObjectPath<'_>) -> fdo::Result<()> {
        let queue = self.shared.player.queue();
        let Some(row) = Self::row_of(&queue, track_id.as_str()) else {
            return Ok(());
        };
        self.shared.settle(Command::Remove(Span::one(row)))
    }

    fn go_to(&self, track_id: ObjectPath<'_>) -> fdo::Result<()> {
        let queue = self.shared.player.queue();
        let Some(row) = Self::row_of(&queue, track_id.as_str()) else {
            return Ok(());
        };
        self.shared.settle(Command::JumpTo(row))
    }

    #[zbus(property(emits_changed_signal = "invalidates"))]
    pub(crate) fn tracks(&self) -> Vec<OwnedObjectPath> {
        self.shared
            .player
            .queued()
            .in_list_order()
            .iter()
            .map(|item| track_path(item.id))
            .collect()
    }

    #[zbus(property)]
    const fn can_edit_tracks(&self) -> bool {
        true
    }

    #[zbus(signal)]
    pub(crate) async fn track_list_replaced(
        emitter: &SignalEmitter<'_>,
        tracks: Vec<OwnedObjectPath>,
        current_track: OwnedObjectPath,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn track_added(
        emitter: &SignalEmitter<'_>,
        metadata: HashMap<String, OwnedVariant>,
        after_track: OwnedObjectPath,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn track_removed(
        emitter: &SignalEmitter<'_>,
        track_id: OwnedObjectPath,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn track_metadata_changed(
        emitter: &SignalEmitter<'_>,
        track_id: OwnedObjectPath,
        metadata: HashMap<String, OwnedVariant>,
    ) -> zbus::Result<()>;
}

pub(crate) fn after_row(queue: &[Arc<QueueItem>], at: usize) -> OwnedObjectPath {
    at.checked_sub(1)
        .and_then(|before| queue.get(before))
        .map_or_else(no_track, |item| track_path(item.id))
}

#[cfg(test)]
mod tests {
    use resonate_core::{MediaLocation, TrackId};

    use super::*;

    fn queue(ids: &[u64]) -> Vec<Arc<QueueItem>> {
        ids.iter()
            .map(|id| {
                Arc::new(QueueItem {
                    id: TrackId::new(*id).expect("track ids start at one"),
                    location: MediaLocation::local(format!("/music/{id}.flac")),
                    span: None,
                })
            })
            .collect()
    }

    fn edited(edits: &[Edit]) -> Change {
        Change::Edited(edits.to_vec())
    }

    #[test]
    fn a_queue_that_did_not_move_is_announced_as_nothing_at_all() {
        assert_eq!(
            change(&queue(&[1, 2, 3]), &queue(&[1, 2, 3])),
            Change::Unchanged
        );
        assert_eq!(change(&[], &[]), Change::Unchanged);
    }

    #[test]
    fn one_row_arriving_is_announced_as_an_addition_wherever_it_lands() {
        for (at, after) in [
            (0, vec![9, 1, 2, 3]),
            (1, vec![1, 9, 2, 3]),
            (3, vec![1, 2, 3, 9]),
        ] {
            assert_eq!(
                change(&queue(&[1, 2, 3]), &queue(&after)),
                edited(&[Edit::Added { at }])
            );
        }

        assert_eq!(change(&[], &queue(&[9])), edited(&[Edit::Added { at: 0 }]));
    }

    #[test]
    fn one_row_leaving_is_announced_as_a_removal_of_the_row_it_held() {
        for (at, after) in [(0, vec![2, 3]), (1, vec![1, 3]), (2, vec![1, 2])] {
            assert_eq!(
                change(&queue(&[1, 2, 3]), &queue(&after)),
                edited(&[Edit::Removed { at }])
            );
        }

        assert_eq!(
            change(&queue(&[9]), &[]),
            edited(&[Edit::Removed { at: 0 }])
        );
    }

    #[test]
    fn two_edits_inside_one_sample_are_announced_as_two() {
        assert_eq!(
            change(&queue(&[1, 2, 3]), &queue(&[1, 8, 2, 3, 9])),
            edited(&[Edit::Added { at: 1 }, Edit::Added { at: 4 }])
        );
        assert_eq!(
            change(&queue(&[1, 2, 3]), &queue(&[1, 3, 9])),
            edited(&[Edit::Removed { at: 1 }, Edit::Added { at: 2 }])
        );
        assert_eq!(
            change(&queue(&[1, 2, 3]), &queue(&[1])),
            edited(&[Edit::Removed { at: 1 }, Edit::Removed { at: 2 }])
        );
    }

    #[test]
    fn a_row_moved_is_announced_as_that_row_removed_and_added_where_it_landed() {
        assert_eq!(
            change(&queue(&[1, 2, 3]), &queue(&[3, 1, 2])),
            edited(&[Edit::Removed { at: 2 }, Edit::Added { at: 0 }])
        );
        assert_eq!(
            change(&queue(&[1, 2, 3, 4, 5]), &queue(&[1, 3, 4, 2, 5])),
            edited(&[Edit::Removed { at: 1 }, Edit::Added { at: 3 }])
        );
        assert_eq!(
            change(&queue(&[1, 2, 3]), &queue(&[1, 3, 2, 9])),
            edited(&[
                Edit::Removed { at: 2 },
                Edit::Added { at: 1 },
                Edit::Added { at: 3 },
            ])
        );
    }

    #[test]
    fn a_span_moved_is_announced_row_by_row() {
        assert_eq!(
            change(&queue(&[1, 2, 3, 4, 5, 6]), &queue(&[1, 5, 6, 2, 3, 4])),
            edited(&[
                Edit::Removed { at: 4 },
                Edit::Removed { at: 5 },
                Edit::Added { at: 1 },
                Edit::Added { at: 2 },
            ])
        );
    }

    #[test]
    fn a_reshuffle_or_a_list_with_nothing_kept_is_announced_as_a_whole_new_list() {
        assert_eq!(
            change(&queue(&[1, 2, 3, 4, 5, 6]), &queue(&[6, 4, 2, 5, 1, 3])),
            Change::Replaced
        );
        assert_eq!(
            change(&queue(&[1, 2, 3, 4]), &queue(&[4, 3, 2, 1])),
            Change::Replaced
        );
        assert_eq!(
            change(&queue(&[1, 2]), &queue(&[3, 4, 5])),
            Change::Replaced
        );
    }

    #[test]
    fn a_row_that_came_and_went_between_two_samples_is_announced_as_the_list_replaced() {
        let rows = queue(&[1, 2, 3]);
        let sample = |revision| Sample {
            rows: &rows,
            revision,
        };

        assert_eq!(change_between(sample(4), sample(4)), Change::Unchanged);
        assert_eq!(
            change_between(sample(4), sample(6)),
            Change::Replaced,
            "an edit undone inside one poll went unannounced"
        );
        assert_eq!(
            change_between(
                sample(4),
                Sample {
                    rows: &queue(&[1, 2, 3, 9]),
                    revision: 5,
                }
            ),
            edited(&[Edit::Added { at: 3 }])
        );
    }

    #[test]
    fn the_rows_left_standing_are_the_longest_run_still_in_order() {
        assert_eq!(longest_rising(&[]), Vec::<usize>::new());
        assert_eq!(longest_rising(&[4, 0, 1, 2, 3]), vec![1, 2, 3, 4]);
        assert_eq!(longest_rising(&[0, 3, 1, 2, 4]), vec![0, 2, 3, 4]);
        assert_eq!(longest_rising(&[2, 1, 0]).len(), 1);
    }

    #[test]
    fn more_edits_than_a_listener_should_replay_are_a_whole_new_list() {
        let before: Vec<u64> = (1..=10).collect();
        let after: Vec<u64> = (1..=10)
            .chain(100..100 + EDITS_ANNOUNCED_AT_MOST as u64 + 1)
            .collect();

        assert_eq!(change(&queue(&before), &queue(&after)), Change::Replaced);
    }

    #[test]
    fn an_added_row_names_the_row_it_follows_or_no_track_at_all() {
        let queue = queue(&[1, 2, 3]);

        assert_eq!(after_row(&queue, 0).as_str(), NO_TRACK);
        assert_eq!(after_row(&queue, 1), track_path(queue[0].id));
        assert_eq!(after_row(&queue, 3), track_path(queue[2].id));
    }
}
