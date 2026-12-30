use std::iter;

const WIDTH: usize = 4;

pub(crate) const LONGEST_WORKING_PLACE: usize = 64;

const LONGEST_RESPREAD_PLACE: usize = 16;

const STEP_AT: usize = 2;

const FIRST: [u8; WIDTH] = [0x80, 0, 0, 1];

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(pub Vec<u8>);

impl Place {
    pub fn first() -> Self {
        Self(FIRST.to_vec())
    }

    pub fn after(low: &Self) -> Self {
        let mut bytes = low.0.clone();

        if bytes.len() < WIDTH {
            bytes.resize(WIDTH, 0);
        }

        bytes.truncate(WIDTH);

        for at in (0..=STEP_AT).rev() {
            let (stepped, carried) = bytes[at].overflowing_add(1);

            bytes[at] = stepped;

            if !carried {
                *bytes.last_mut().unwrap_or(&mut 1) = 1;

                let place = Self(bytes);

                return if place > *low {
                    place
                } else {
                    Self::between(Some(low), None)
                };
            }
        }

        Self::between(Some(low), None)
    }

    pub fn before(high: &Self) -> Self {
        let mut bytes = high.0.clone();

        if bytes.len() < WIDTH {
            bytes.resize(WIDTH, 0);
        }

        bytes.truncate(WIDTH);

        for at in (0..=STEP_AT).rev() {
            let (stepped, borrowed) = bytes[at].overflowing_sub(1);

            bytes[at] = stepped;

            if !borrowed {
                *bytes.last_mut().unwrap_or(&mut 1) = 1;

                let place = Self(bytes);

                return if place < *high && place.0.iter().any(|byte| *byte != 0) {
                    place
                } else {
                    Self::between(None, Some(high))
                };
            }
        }

        Self::between(None, Some(high))
    }

    pub fn between(low: Option<&Self>, high: Option<&Self>) -> Self {
        let low: &[u8] = low.map_or(&[], |place| &place.0);
        let mut high: Option<&[u8]> = high.map(|place| place.0.as_slice());
        let mut bytes = Vec::with_capacity(low.len().max(WIDTH) + 1);

        for at in 0.. {
            if high.is_some_and(|high| at >= high.len()) {
                high = None;
            }

            let from = u16::from(low.get(at).copied().unwrap_or(0));
            let to = match high {
                Some(high) => u16::from(high.get(at).copied().unwrap_or(0)),
                None => 256,
            };

            if to > from + 1 {
                bytes.push(((from + to) / 2).min(255) as u8);
                return Self(bytes);
            }

            bytes.push(from as u8);

            if to == from + 1 {
                high = None;
            }
        }

        Self(bytes)
    }

    fn run_between(
        low: Option<&Self>,
        high: Option<&Self>,
        count: usize,
        longest: usize,
    ) -> Option<Vec<Self>> {
        if let (Some(low), Some(high)) = (low, high)
            && low >= high
        {
            return None;
        }

        let stepped: Option<Vec<Self>> = match (low, high) {
            (low, None) => {
                let first = low.map_or_else(Self::first, Self::after);
                let onwards = iter::successors(Some(first), |place| Some(Self::after(place)));

                Some(
                    onwards
                        .take(count)
                        .take_while(|place| place.0.len() <= longest)
                        .collect(),
                )
            }

            (None, Some(high)) => {
                let backwards =
                    iter::successors(Some(Self::before(high)), |place| Some(Self::before(place)));
                let mut run: Vec<Self> = backwards
                    .take(count)
                    .take_while(|place| place.0.len() <= longest)
                    .collect();

                run.reverse();
                Some(run)
            }

            (Some(_), Some(_)) => None,
        };

        if let Some(run) = stepped.filter(|run| run.len() == count) {
            return Some(run);
        }

        let mut run = Vec::with_capacity(count);

        Self::halved(low, high, count, longest, &mut run).then_some(run)
    }

    fn halved(
        low: Option<&Self>,
        high: Option<&Self>,
        count: usize,
        longest: usize,
        into: &mut Vec<Self>,
    ) -> bool {
        if count == 0 {
            return true;
        }

        let middle = Self::between(low, high);
        let below = count / 2;

        if middle.0.len() > longest || !Self::halved(low, Some(&middle), below, longest, into) {
            return false;
        }

        into.push(middle.clone());
        Self::halved(Some(&middle), high, count - below - 1, longest, into)
    }
}

pub(crate) fn settled(mut places: Vec<Option<Place>>) -> Vec<Place> {
    let mut settled_to = 0;

    while let Some(unplaced) = places[settled_to..].iter().position(Option::is_none) {
        settled_to = settle_the_run_at(&mut places, settled_to + unplaced);
    }

    places.into_iter().flatten().collect()
}

fn settle_the_run_at(places: &mut [Option<Place>], start: usize) -> usize {
    let mut from = start;
    let mut to = unplaced_until(places, start);
    let mut longest = LONGEST_WORKING_PLACE;

    loop {
        let (low, high) = around(places, from, to);

        if let Some(run) = Place::run_between(low, high, to - from, longest) {
            for (slot, place) in places[from..to].iter_mut().zip(run) {
                *slot = Some(place);
            }

            return to;
        }

        let worth_trying_again = (to - from) + (to - from) / 4 + 1;

        longest = LONGEST_RESPREAD_PLACE;

        loop {
            let (low, high) = around(places, from, to);
            let leftwards = match (low, high) {
                (Some(low), Some(high)) => low.0.len() > high.0.len(),
                (Some(_), None) => true,
                (None, _) => false,
            };

            if leftwards {
                from -= 1;
            } else {
                to = unplaced_until(places, to + 1);
            }

            let (low, high) = around(places, from, to);

            if (from == 0 && to == places.len())
                || (to - from >= worth_trying_again && leave_room(low, high))
            {
                break;
            }
        }
    }
}

fn unplaced_until(places: &[Option<Place>], from: usize) -> usize {
    from + places[from..]
        .iter()
        .take_while(|place| place.is_none())
        .count()
}

fn around(places: &[Option<Place>], from: usize, to: usize) -> (Option<&Place>, Option<&Place>) {
    let low = from.checked_sub(1).and_then(|at| places[at].as_ref());
    let high = places.get(to).and_then(Option::as_ref);

    (low, high)
}

fn leave_room(low: Option<&Place>, high: Option<&Place>) -> bool {
    match (low, high) {
        (Some(low), Some(high)) => {
            low < high
                && low.0.len() <= LONGEST_RESPREAD_PLACE
                && high.0.len() <= LONGEST_RESPREAD_PLACE
        }

        (Some(low), None) => Place::after(low).0.len() <= WIDTH,
        (None, Some(high)) => Place::before(high).0.len() <= WIDTH,
        (None, None) => true,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn places_after_the_first_keep_their_length_for_a_long_run_of_songs_added_at_the_end() {
        let mut place = Place::first();

        for _ in 0..20_000 {
            let next = Place::after(&place);

            assert!(next > place);
            assert_eq!(next.0.len(), WIDTH);

            place = next;
        }
    }

    #[test]
    fn places_before_the_first_stand_ahead_of_it_and_leave_room_between() {
        let first = Place::first();
        let ahead = Place::before(&first);

        let between = Place::between(Some(&ahead), Some(&first));

        assert!(ahead < first);
        assert!(ahead < between && between < first);
    }

    #[test]
    fn a_place_can_always_be_found_before_the_very_lowest() {
        let mut place = Place::first();

        for _ in 0..1_000 {
            let lower = Place::between(None, Some(&place));

            assert!(lower < place, "{lower:?} is not below {place:?}");
            assert!(lower.0.iter().any(|byte| *byte != 0));

            place = lower;
        }
    }

    #[test]
    fn a_high_place_leaving_no_room_below_it_still_answers_a_place_after_the_low_one() {
        let low = Place(vec![1]);
        let trailing_zeros = Place(vec![1, 0]);
        let all_zeros = Place(vec![0, 0]);

        let past_low = Place::between(Some(&low), Some(&trailing_zeros));
        let below_zeros = Place::before(&all_zeros);
        let from_nothing = Place::between(None, Some(&all_zeros));

        assert!(past_low > low);
        assert!(past_low.0.len() <= WIDTH);
        assert!(below_zeros.0.iter().any(|byte| *byte != 0));
        assert!(from_nothing.0.len() <= WIDTH);
    }

    proptest! {
        #[test]
        fn a_place_between_two_lies_strictly_between_them(
            one in proptest::collection::vec(any::<u8>(), 1..8),
            other in proptest::collection::vec(any::<u8>(), 1..8),
        ) {
            let mut one = one;
            let mut other = other;
            *one.last_mut().expect("not empty") |= 1;
            *other.last_mut().expect("not empty") |= 1;
            prop_assume!(one != other);
            let (low, high) = if one < other {
                (Place(one), Place(other))
            } else {
                (Place(other), Place(one))
            };

            let between = Place::between(Some(&low), Some(&high));

            prop_assert!(low < between, "{low:?} {between:?} {high:?}");
            prop_assert!(between < high, "{low:?} {between:?} {high:?}");
        }

        #[test]
        fn song_after_song_at_one_spot_keeps_finding_room(count in 1_usize..200) {
            let low = Place(vec![0x40, 0, 0, 1]);
            let high = Place(vec![0x40, 0, 0, 3]);
            let mut last = low.clone();

            for _ in 0..count {
                let next = Place::between(Some(&last), Some(&high));
                prop_assert!(last < next && next < high);
                last = next;
            }
        }
    }

    const INSERTIONS: usize = 3_000;
    const A_LONG_PLACE: usize = 4_095;
    const A_BLOCK_OF_TIES: usize = 2_000;

    fn inserted(places: &[Place], at: usize) -> Vec<Place> {
        let mut slots: Vec<Option<Place>> = places.iter().cloned().map(Some).collect();

        slots.insert(at, None);
        settled(slots)
    }

    fn rows_moved(before: &[Place], after: &[Place], at: usize) -> usize {
        before
            .iter()
            .zip(after[..at].iter().chain(&after[at + 1..]))
            .filter(|(before, after)| before != after)
            .count()
    }

    fn assert_readable_and_in_order(places: &[Place]) {
        for place in places {
            assert!(place.0.len() <= LONGEST_WORKING_PLACE, "{place:?}");
            assert_ne!(place.0.last(), Some(&0), "{place:?}");
        }

        assert!(places.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn songs_added_again_and_again_at_one_spot_stay_short_and_move_few_rows() {
        let just_after_the_first: fn(usize) -> usize = |_| 1;
        let just_before_the_last: fn(usize) -> usize = |rows| rows - 1;
        let in_the_middle: fn(usize) -> usize = |rows| rows / 2;

        for spot in [just_after_the_first, just_before_the_last, in_the_middle] {
            let mut places = settled(vec![None; 2]);
            let mut moved = 0;

            for _ in 0..INSERTIONS {
                let at = spot(places.len());
                let next = inserted(&places, at);

                moved += rows_moved(&places, &next, at);
                assert_readable_and_in_order(&next);
                places = next;
            }

            assert!(moved > 0, "the spot never grew long enough to be re-placed");
            assert!(moved < 2 * INSERTIONS, "{moved} rows moved");
        }
    }

    fn assert_placed_between_its_neighbours(places: &[Place], at: usize) {
        let place = &places[at];

        assert!(place.0.len() <= LONGEST_WORKING_PLACE, "{place:?}");
        assert_ne!(place.0.last(), Some(&0), "{place:?}");
        assert!(at == 0 || places[at - 1] < *place);
        assert!(places.get(at + 1).is_none_or(|next| place < next));
    }

    #[test]
    fn a_song_put_between_rows_sharing_a_place_lands_between_them() {
        let tied = vec![Place(vec![7]); A_BLOCK_OF_TIES];
        let middle = A_BLOCK_OF_TIES / 2;

        let places = inserted(&tied, middle);

        assert_placed_between_its_neighbours(&places, middle);

        assert_eq!(places[..middle], tied[..middle]);
        assert!(places.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn rows_left_with_long_places_are_given_short_ones_when_a_song_goes_between_them() {
        let long = |last: u8| {
            let mut bytes = vec![9; A_LONG_PLACE];

            bytes.push(last);
            Place(bytes)
        };
        let held = vec![Place(vec![1]), long(1), long(2), long(3), Place(vec![200])];

        let places = inserted(&held, 2);

        assert_readable_and_in_order(&places);

        assert_eq!(places.first(), held.first());
        assert_eq!(places.last(), held.last());
    }

    #[test]
    fn a_song_put_before_the_lowest_or_after_the_highest_places_there_are_stays_short() {
        let mut lowest = vec![0; A_LONG_PLACE];
        let mut highest = vec![255; A_LONG_PLACE];

        lowest.push(1);
        highest.push(1);

        let held = vec![Place(lowest), Place(highest)];

        let before = inserted(&held, 0);
        let after = inserted(&held, held.len());

        assert_placed_between_its_neighbours(&before, 0);
        assert_placed_between_its_neighbours(&after, held.len());
    }

    fn a_held_place() -> impl Strategy<Value = Place> {
        let spelled = prop_oneof![
            proptest::collection::vec(any::<u8>(), 0..6),
            proptest::collection::vec(prop_oneof![Just(0_u8), Just(255_u8)], 0..90),
        ];

        (spelled, 1_u8..).prop_map(|(mut bytes, last)| {
            bytes.push(last);
            Place(bytes)
        })
    }

    proptest! {
        #[test]
        fn whatever_places_are_held_every_new_one_is_short_and_between_its_neighbours(
            mut held in proptest::collection::vec(a_held_place(), 0..24),
            unplaced in proptest::collection::vec(any::<proptest::sample::Index>(), 1..24),
        ) {
            held.sort();

            let mut slots: Vec<Option<Place>> = held.into_iter().map(Some).collect();

            for index in unplaced {
                slots.insert(index.index(slots.len() + 1), None);
            }

            let places = settled(slots.clone());

            prop_assert_eq!(places.len(), slots.len());

            for (at, (slot, place)) in slots.iter().zip(&places).enumerate() {
                if slot.as_ref() == Some(place) {
                    continue;
                }

                prop_assert!(place.0.len() <= LONGEST_WORKING_PLACE);
                prop_assert_ne!(place.0.last(), Some(&0));
                prop_assert!(at == 0 || places[at - 1] < *place);
                prop_assert!(places.get(at + 1).is_none_or(|next| place < next));
            }

            prop_assert!(places.windows(2).all(|pair| pair[0] <= pair[1]));
        }
    }
}
