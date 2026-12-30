use std::collections::{BTreeMap, BTreeSet};

use resonate_core::Recording;

use crate::{
    DeviceId, Result, Stamp,
    shared::{
        op::{EntryId, Listed, MemberId, ROWS_AT_MOST, SharedList, SharedOp},
        place,
    },
};

pub struct Looking<'a> {
    pub list: &'a SharedList,
    pub written: &'a [EntryId],
    pub listed: &'a [Option<Recording>],
    pub by: Option<MemberId>,
}

pub trait Resolving {
    fn held_as(&mut self, recording: &Recording) -> Result<Option<Recording>>;
    fn minted(&mut self) -> Result<EntryId>;
    fn stamped(&mut self) -> Stamp;
    fn device(&self) -> DeviceId;
}

pub fn edits_seen(looking: &Looking<'_>, doing: &mut impl Resolving) -> Result<Vec<SharedOp>> {
    let every_row = looking.list.placed_rows();
    let rows = &every_row[..every_row.len().min(ROWS_AT_MOST)];
    let base: Vec<&Listed> = looking
        .written
        .iter()
        .filter_map(|entry| rows.iter().find(|row| row.entry == *entry))
        .collect();
    let named: Vec<(usize, &Recording)> = looking
        .listed
        .iter()
        .enumerate()
        .filter_map(|(at, row)| row.as_ref().map(|recording| (at, recording)))
        .collect();
    let some_row_is_unnamed = named.len() < looking.listed.len();

    let pairs = paired_with(&base, &named, doing)?;

    let mut ops = Vec::new();

    if !some_row_is_unnamed {
        for (row, pair) in base.iter().zip(&pairs) {
            if pair.is_none() {
                ops.push(SharedOp::Removed {
                    entry: row.entry,
                    stamp: doing.stamped(),
                });
            }
        }
    }

    let mut base_of_named: Vec<Option<usize>> = vec![None; named.len()];

    for (at, pair) in pairs.iter().enumerate() {
        if let Some(pair) = pair {
            base_of_named[*pair] = Some(at);
        }
    }

    let kept_in_order = longest_rising(&base_of_named);

    let moving: BTreeSet<EntryId> = base_of_named
        .iter()
        .enumerate()
        .filter_map(|(at, base_at)| {
            let base_at = (*base_at)?;
            (!kept_in_order.contains(&at)).then(|| base[base_at].entry)
        })
        .collect();
    let removed: BTreeSet<EntryId> = base
        .iter()
        .zip(&pairs)
        .filter(|(_, pair)| !some_row_is_unnamed && pair.is_none())
        .map(|(row, _)| row.entry)
        .collect();

    let standing: Vec<&Listed> = every_row
        .iter()
        .filter(|row| !moving.contains(&row.entry) && !removed.contains(&row.entry))
        .collect();
    let listed_here: BTreeSet<EntryId> = base
        .iter()
        .zip(&pairs)
        .filter_map(|(row, pair)| pair.map(|_| row.entry))
        .collect();
    let staying: Vec<Option<EntryId>> = base_of_named
        .iter()
        .enumerate()
        .map(|(at, base_at)| {
            base_at
                .filter(|_| kept_in_order.contains(&at))
                .map(|base_at| base[base_at].entry)
        })
        .collect();

    let order = as_listed(&standing, &listed_here, &staying);
    let places = place::settled(
        order
            .iter()
            .map(|slot| match slot {
                Slot::Standing(row) => Some(row.place.clone()),
                Slot::Placing(_) => None,
            })
            .collect(),
    );

    for (slot, place) in order.iter().zip(places) {
        match *slot {
            Slot::Standing(row) => {
                if row.place != place {
                    ops.push(SharedOp::Moved {
                        entry: row.entry,
                        place,
                        stamp: row.placed.just_after(doing.device()),
                    });
                }
            }

            Slot::Placing(at) => ops.push(match base_of_named[at] {
                Some(base_at) => SharedOp::Moved {
                    entry: base[base_at].entry,
                    place,
                    stamp: doing.stamped(),
                },
                None => SharedOp::Added {
                    entry: doing.minted()?,
                    recording: named[at].1.clone(),
                    place,
                    by: looking.by,
                    stamp: doing.stamped(),
                },
            }),
        }
    }

    Ok(ops)
}

#[derive(Clone, Copy)]
enum Slot<'a> {
    Standing(&'a Listed),
    Placing(usize),
}

fn as_listed<'a>(
    standing: &[&'a Listed],
    listed_here: &BTreeSet<EntryId>,
    staying: &[Option<EntryId>],
) -> Vec<Slot<'a>> {
    let stands_at: BTreeMap<EntryId, usize> = standing
        .iter()
        .enumerate()
        .map(|(at, row)| (row.entry, at))
        .collect();
    let mut before_the_first = Vec::new();
    let mut behind: Vec<Vec<usize>> = vec![Vec::new(); standing.len()];
    let mut following: Option<usize> = None;

    for (at, entry) in staying.iter().enumerate() {
        match entry.and_then(|entry| stands_at.get(&entry)) {
            Some(stands) => {
                following = Some(past_the_unlisted_ties(standing, listed_here, *stands))
            }

            None => match following {
                Some(following) => behind[following].push(at),
                None => before_the_first.push(at),
            },
        }
    }

    let mut order: Vec<Slot<'a>> = before_the_first.into_iter().map(Slot::Placing).collect();

    for (row, placing) in standing.iter().zip(behind) {
        order.push(Slot::Standing(row));
        order.extend(placing.into_iter().map(Slot::Placing));
    }

    order
}

fn past_the_unlisted_ties(
    standing: &[&Listed],
    listed_here: &BTreeSet<EntryId>,
    from: usize,
) -> usize {
    let tied = standing[from + 1..]
        .iter()
        .take_while(|row| row.place == standing[from].place && !listed_here.contains(&row.entry))
        .count();

    from + tied
}

fn paired_with(
    base: &[&Listed],
    named: &[(usize, &Recording)],
    doing: &mut impl Resolving,
) -> Result<Vec<Option<usize>>> {
    let mut taken = vec![false; named.len()];
    let mut pairs = vec![None; base.len()];

    for (at, row) in base.iter().enumerate() {
        let found = (0..named.len())
            .find(|at| !taken[*at] && named[*at].1.names_the_same_song_as(&row.recording));

        if let Some(found) = found {
            taken[found] = true;
            pairs[at] = Some(found);
        }
    }

    for (at, row) in base.iter().enumerate() {
        if pairs[at].is_some() || taken.iter().all(|taken| *taken) {
            continue;
        }

        let Some(own) = doing.held_as(&row.recording)? else {
            continue;
        };
        let found =
            (0..named.len()).find(|at| !taken[*at] && named[*at].1.names_the_same_song_as(&own));

        if let Some(found) = found {
            taken[found] = true;
            pairs[at] = Some(found);
        }
    }

    Ok(pairs)
}

fn longest_rising(sequence: &[Option<usize>]) -> BTreeSet<usize> {
    let mut tails: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; sequence.len()];

    for (at, value) in sequence.iter().enumerate() {
        let Some(value) = *value else {
            continue;
        };
        let spot = tails.partition_point(|tail| sequence[*tail].is_some_and(|held| held < value));

        before[at] = spot.checked_sub(1).map(|earlier| tails[earlier]);
        if spot == tails.len() {
            tails.push(at);
        } else {
            tails[spot] = at;
        }
    }

    let mut kept = BTreeSet::new();
    let mut walking = tails.last().copied();

    while let Some(at) = walking {
        kept.insert(at);
        walking = before[at];
    }

    kept
}

pub fn written_order(
    rows: &[Listed],
    listed: &[Option<Recording>],
    doing: &mut impl Resolving,
) -> Result<Vec<EntryId>> {
    let named: Vec<(usize, &Recording)> = listed
        .iter()
        .enumerate()
        .filter_map(|(at, row)| row.as_ref().map(|recording| (at, recording)))
        .collect();
    let base: Vec<&Listed> = rows.iter().collect();

    let pairs = paired_with(&base, &named, doing)?;

    let mut by_position: Vec<(usize, EntryId)> = pairs
        .iter()
        .zip(rows)
        .filter_map(|(pair, row)| pair.map(|pair| (pair, row.entry)))
        .collect();

    by_position.sort_by_key(|(at, _)| *at);

    Ok(by_position.into_iter().map(|(_, entry)| entry).collect())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use proptest::prelude::*;

    use super::*;
    use crate::{
        DeviceId,
        shared::{
            op::{BUNDLE_OPS_AT_MOST, ENTRY_BYTES, decoded_ops, encoded_ops},
            place::{LONGEST_WORKING_PLACE, Place},
        },
    };

    struct Doing {
        minted: u64,
        nanos: i64,
        device: u8,
        spelled: Vec<(Recording, Recording)>,
    }

    impl Doing {
        fn new() -> Self {
            Self {
                minted: 100,
                nanos: 1_000,
                device: 1,
                spelled: Vec::new(),
            }
        }
    }

    impl Resolving for Doing {
        fn held_as(&mut self, recording: &Recording) -> Result<Option<Recording>> {
            Ok(self
                .spelled
                .iter()
                .find(|(asked, _)| asked == recording)
                .map(|(_, own)| own.clone()))
        }

        fn minted(&mut self) -> Result<EntryId> {
            self.minted += 1;

            let mut entry = [0xee; ENTRY_BYTES];

            entry[..8].copy_from_slice(&self.minted.to_be_bytes());
            Ok(EntryId(entry))
        }

        fn stamped(&mut self) -> Stamp {
            self.nanos += 1;
            Stamp {
                nanos: self.nanos,
                device: self.device(),
            }
        }

        fn device(&self) -> DeviceId {
            DeviceId([self.device; 16])
        }
    }

    fn song(title: &str) -> Recording {
        Recording {
            mbid: None,
            title: title.to_owned(),
            artist: "Ada".to_owned(),
            album: "Album".to_owned(),
            length: Some(Duration::from_secs(200)),
        }
    }

    fn a_list(titles: &[&str]) -> (SharedList, Vec<EntryId>) {
        let mut list = SharedList::default();
        let mut written = Vec::new();
        let mut place = Place::first();

        for (at, title) in titles.iter().enumerate() {
            let entry = EntryId([u8::try_from(at).expect("few") + 1; ENTRY_BYTES]);

            list.apply(&SharedOp::Added {
                entry,
                recording: song(title),
                place: place.clone(),
                by: None,
                stamp: Stamp {
                    nanos: 1,
                    device: DeviceId([9; 16]),
                },
            });
            written.push(entry);
            place = Place::after(&place);
        }

        (list, written)
    }

    fn looked_at(
        list: &mut SharedList,
        written: &[EntryId],
        listed: &[Option<Recording>],
    ) -> Vec<String> {
        let mut doing = Doing::new();

        let ops = edits_seen(
            &Looking {
                list,
                written,
                listed,
                by: None,
            },
            &mut doing,
        )
        .expect("looked");

        for op in &ops {
            list.apply(op);
        }

        list.rows()
            .into_iter()
            .map(|row| row.recording.title)
            .collect()
    }

    fn listed(titles: &[&str]) -> Vec<Option<Recording>> {
        titles.iter().map(|title| Some(song(title))).collect()
    }

    #[test]
    fn nothing_edited_writes_nothing() {
        let (list, written) = a_list(&["A", "B", "C"]);
        let mut doing = Doing::new();

        let ops = edits_seen(
            &Looking {
                list: &list,
                written: &written,
                listed: &listed(&["A", "B", "C"]),
                by: None,
            },
            &mut doing,
        )
        .expect("looked");

        assert!(ops.is_empty());
    }

    #[test]
    fn a_song_added_removed_or_moved_is_that_one_edit_and_no_more() {
        let (mut added, written) = a_list(&["A", "B", "C"]);

        assert_eq!(
            looked_at(&mut added, &written, &listed(&["A", "New", "B", "C"])),
            ["A", "New", "B", "C"]
        );

        let (mut removed, written) = a_list(&["A", "B", "C"]);

        assert_eq!(
            looked_at(&mut removed, &written, &listed(&["A", "C"])),
            ["A", "C"]
        );

        let (mut moved, written) = a_list(&["A", "B", "C", "D"]);
        let mut doing = Doing::new();

        let ops = edits_seen(
            &Looking {
                list: &moved,
                written: &written,
                listed: &listed(&["D", "A", "B", "C"]),
                by: None,
            },
            &mut doing,
        )
        .expect("looked");

        assert_eq!(ops.len(), 1, "one drag is one move");

        for op in &ops {
            moved.apply(op);
        }

        assert_eq!(
            moved
                .rows()
                .into_iter()
                .map(|row| row.recording.title)
                .collect::<Vec<_>>(),
            ["D", "A", "B", "C"]
        );
    }

    #[test]
    fn the_same_song_twice_stays_twice_and_only_the_one_taken_out_goes() {
        let (mut list, written) = a_list(&["A", "B", "A"]);

        assert_eq!(
            looked_at(&mut list, &written, &listed(&["A", "B"])),
            ["A", "B"]
        );
    }

    #[test]
    fn a_row_a_rescan_left_unnamed_removes_nothing() {
        let (mut list, written) = a_list(&["A", "B", "C"]);
        let rows = vec![Some(song("A")), None, Some(song("C"))];

        assert_eq!(
            looked_at(&mut list, &written, &rows),
            ["A", "B", "C"],
            "a song the catalog cannot name now was told to everyone as removed"
        );
    }

    #[test]
    fn a_song_someone_else_added_and_this_device_lacks_keeps_its_place_through_an_edit() {
        let (mut list, written) = a_list(&["A", "Unheld", "B"]);
        let held_here = vec![written[0], written[2]];

        assert_eq!(
            looked_at(&mut list, &held_here, &listed(&["A", "New", "B"])),
            ["A", "New", "Unheld", "B"]
        );
    }

    #[test]
    fn a_song_the_catalog_holds_under_other_names_is_no_edit() {
        let (list, written) = a_list(&["Their spelling"]);
        let own = song("My spelling");
        let mut doing = Doing::new();

        doing.spelled.push((song("Their spelling"), own.clone()));

        let ops = edits_seen(
            &Looking {
                list: &list,
                written: &written,
                listed: &[Some(own)],
                by: None,
            },
            &mut doing,
        )
        .expect("looked");

        assert!(ops.is_empty());
    }

    #[test]
    fn written_order_follows_the_rows_the_catalog_kept() {
        let (list, written) = a_list(&["A", "Unheld", "B"]);
        let mut doing = Doing::new();

        let kept = written_order(&list.rows(), &listed(&["A", "B"]), &mut doing).expect("paired");

        assert_eq!(kept, [written[0], written[2]]);
    }

    const INSERTIONS: usize = 3_000;
    const A_LONG_PLACE: usize = 4_095;

    fn sent_and_heard(ops: &[SharedOp]) -> Vec<SharedOp> {
        ops.chunks(BUNDLE_OPS_AT_MOST)
            .flat_map(|bundle| decoded_ops(&encoded_ops(bundle)).expect("every op reads back"))
            .collect()
    }

    fn edited(
        list: &mut SharedList,
        written: &[EntryId],
        listed: &[Option<Recording>],
        doing: &mut Doing,
    ) -> Vec<SharedOp> {
        let ops = edits_seen(
            &Looking {
                list,
                written,
                listed,
                by: None,
            },
            doing,
        )
        .expect("looked");

        for op in sent_and_heard(&ops) {
            list.apply(&op);
        }

        ops
    }

    fn titles(list: &SharedList) -> Vec<String> {
        list.rows()
            .into_iter()
            .map(|row| row.recording.title)
            .collect()
    }

    #[derive(Clone, Copy)]
    enum Beside {
        TheFirst,
        TheLast,
    }

    #[test]
    fn thousands_of_songs_put_between_the_same_two_are_all_read_back_and_in_order() {
        for beside in [Beside::TheFirst, Beside::TheLast] {
            let (mut list, written) = a_list(&["First", "Last"]);
            let (first, last) = (written[0], written[1]);
            let mut doing = Doing::new();
            let mut newest: Option<(EntryId, String)> = None;
            let mut wanted = vec!["First".to_owned(), "Last".to_owned()];

            for at in 0..INSERTIONS {
                let title = format!("Song {at}");
                let (neighbour, neighbour_title) = newest.clone().unwrap_or(match beside {
                    Beside::TheFirst => (last, "Last".to_owned()),
                    Beside::TheLast => (first, "First".to_owned()),
                });

                let (written, listing) = match beside {
                    Beside::TheFirst => {
                        wanted.insert(1, title.clone());
                        (
                            [first, neighbour],
                            ["First", title.as_str(), neighbour_title.as_str()],
                        )
                    }

                    Beside::TheLast => {
                        wanted.insert(wanted.len() - 1, title.clone());
                        (
                            [neighbour, last],
                            [neighbour_title.as_str(), title.as_str(), "Last"],
                        )
                    }
                };

                let ops = edited(&mut list, &written, &listed(&listing), &mut doing);

                let added = ops
                    .iter()
                    .find_map(|op| match op {
                        SharedOp::Added { entry, .. } => Some(*entry),
                        _ => None,
                    })
                    .expect("a song added");

                newest = Some((added, title));
            }

            assert_eq!(titles(&list), wanted);
            assert!(
                list.rows()
                    .iter()
                    .all(|row| row.place.0.len() <= LONGEST_WORKING_PLACE)
            );
        }
    }

    impl Doing {
        fn replica(device: u8) -> Self {
            Self {
                minted: u64::from(device) * 1_000_000,
                nanos: i64::from(device) * 1_000_000,
                device,
                spelled: Vec::new(),
            }
        }
    }

    fn tied(titles: &[&str]) -> (SharedList, Vec<EntryId>) {
        let (mut list, written) = a_list(titles);

        for entry in &written {
            list.apply(&SharedOp::Moved {
                entry: *entry,
                place: Place::first(),
                stamp: Stamp {
                    nanos: 2,
                    device: DeviceId([9; 16]),
                },
            });
        }

        (list, written)
    }

    fn crowded(titles: &[&str]) -> (SharedList, Vec<EntryId>) {
        let (mut list, written) = a_list(titles);
        let last = written.len() - 1;

        for (at, entry) in written.iter().enumerate().skip(1) {
            let mut place = vec![0x90; A_LONG_PLACE];

            place.push(u8::try_from(at).expect("few"));

            list.apply(&SharedOp::Moved {
                entry: *entry,
                place: Place(if at == last { vec![0xa0] } else { place }),
                stamp: Stamp {
                    nanos: 2,
                    device: DeviceId([9; 16]),
                },
            });
        }

        (list, written)
    }

    #[test]
    fn a_song_put_between_two_sharing_a_place_lands_where_it_was_put() {
        let (mut list, written) = tied(&["A", "B", "C"]);
        let mut doing = Doing::new();

        edited(
            &mut list,
            &written,
            &listed(&["A", "New", "B", "C"]),
            &mut doing,
        );

        assert_eq!(titles(&list), ["A", "New", "B", "C"]);
    }

    #[test]
    fn a_song_put_after_one_tied_with_a_song_not_held_here_moves_no_row() {
        let (mut list, written) = tied(&["A", "Unheld"]);
        let mut doing = Doing::new();

        let ops = edited(&mut list, &written[..1], &listed(&["A", "New"]), &mut doing);

        assert_eq!(ops.len(), 1);
        assert_eq!(titles(&list), ["A", "Unheld", "New"]);
    }

    #[test]
    fn a_list_holding_places_near_the_longest_read_back_takes_a_song_between_them() {
        let (mut list, written) = crowded(&["A", "B", "C", "D", "E"]);
        let mut doing = Doing::new();
        let wanted = ["A", "B", "New", "C", "D", "E"];

        edited(&mut list, &written, &listed(&wanted), &mut doing);

        assert_eq!(titles(&list), wanted);
        assert!(
            list.rows()
                .iter()
                .all(|row| row.place.0.len() <= LONGEST_WORKING_PLACE)
        );
    }

    #[test]
    fn a_song_dragged_while_another_makes_room_around_it_stays_where_it_was_dragged() {
        let (base, written) = crowded(&["A", "B", "C", "D", "E", "F"]);
        let (mut dragging, mut adding) = (base.clone(), base.clone());

        let dragged = edited(
            &mut dragging,
            &written,
            &listed(&["D", "A", "B", "C", "E", "F"]),
            &mut Doing::replica(1),
        );
        let added = edited(
            &mut adding,
            &written,
            &listed(&["A", "B", "New", "C", "D", "E", "F"]),
            &mut Doing::replica(2),
        );

        for op in sent_and_heard(&added) {
            dragging.apply(&op);
        }

        for op in sent_and_heard(&dragged) {
            adding.apply(&op);
        }

        assert!(
            added
                .iter()
                .any(|op| matches!(op, SharedOp::Moved { entry, .. } if *entry == written[3]))
        );
        assert_eq!(dragging, adding);
        assert_eq!(titles(&adding).first().map(String::as_str), Some("D"));
    }

    #[test]
    fn making_room_never_takes_a_row_past_the_ones_shown() {
        let numbered = |at: usize| {
            let mut entry = [0; ENTRY_BYTES];

            entry[..8].copy_from_slice(&u64::try_from(at).expect("a number").to_be_bytes());
            EntryId(entry)
        };
        let mut list = SharedList::default();

        for at in 0..=ROWS_AT_MOST {
            list.apply(&SharedOp::Added {
                entry: numbered(at),
                recording: song(&at.to_string()),
                place: Place::first(),
                by: None,
                stamp: Stamp {
                    nanos: 1,
                    device: DeviceId([9; 16]),
                },
            });
        }

        edited(
            &mut list,
            &[numbered(0), numbered(1)],
            &listed(&["0", "New", "1"]),
            &mut Doing::new(),
        );

        let shown = list.rows();

        assert_eq!(shown[1].recording.title, "New");
        assert!(shown.iter().all(|row| row.entry != numbered(ROWS_AT_MOST)));
    }

    #[test]
    fn two_people_re_placing_the_same_rows_at_once_end_on_the_same_list() {
        let (base, written) = crowded(&["A", "B", "C", "D", "E", "F"]);
        let (mut one, mut other) = (base.clone(), base.clone());
        let mut one_doing = Doing::replica(1);
        let mut other_doing = Doing::replica(2);

        let ones = edited(
            &mut one,
            &written,
            &listed(&["A", "B", "Mine", "C", "D", "E", "F"]),
            &mut one_doing,
        );
        let others = edited(
            &mut other,
            &written,
            &listed(&["A", "E", "B", "C", "Theirs", "D", "F"]),
            &mut other_doing,
        );

        for op in sent_and_heard(&others) {
            one.apply(&op);
        }

        for op in sent_and_heard(&ones) {
            other.apply(&op);
        }

        assert!(
            ones.iter()
                .any(|op| matches!(op, SharedOp::Moved { entry, .. } if written.contains(entry)))
        );
        assert_eq!(one, other);
        assert_eq!(titles(&one).len(), 8);
        assert_eq!(titles(&one).first().map(String::as_str), Some("A"));
        assert_eq!(titles(&one).last().map(String::as_str), Some("F"));
    }

    proptest! {
        #[test]
        fn whatever_the_listener_did_the_list_comes_to_read_as_the_catalog_does(
            from in proptest::collection::vec(0_u8..12, 0..12),
            to in proptest::collection::vec(0_u8..12, 0..12),
        ) {
            let from: Vec<String> = from.iter().map(u8::to_string).collect();
            let to: Vec<String> = to.iter().map(u8::to_string).collect();
            let from: Vec<&str> = from.iter().map(String::as_str).collect();
            let to: Vec<&str> = to.iter().map(String::as_str).collect();
            let (mut list, written) = a_list(&from);

            let rows = looked_at(&mut list, &written, &listed(&to));

            prop_assert_eq!(rows, to);
        }
    }
}
