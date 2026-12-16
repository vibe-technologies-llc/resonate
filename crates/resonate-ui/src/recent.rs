use std::{
    collections::BTreeMap,
    hash::Hash,
    num::NonZeroUsize,
    time::{Duration, Instant},
};

use ahash::AHashMap;
use smallvec::SmallVec;

pub(crate) type Leaving<V> = SmallVec<[V; 1]>;

const IN_USE_FOR: Duration = Duration::from_secs(2);

struct Held<V> {
    value: V,
    used: u64,
    seen: Instant,
    bytes: usize,
}

pub(crate) struct Recent<K, V> {
    held: AHashMap<K, Held<V>>,
    order: BTreeMap<u64, K>,
    limit: NonZeroUsize,
    budget: Option<NonZeroUsize>,
    bytes: usize,
    clock: u64,
}

impl<K: Clone + Eq + Hash, V> Recent<K, V> {
    pub(crate) fn new(limit: NonZeroUsize) -> Self {
        Self {
            held: AHashMap::new(),
            order: BTreeMap::new(),
            limit,
            budget: None,
            bytes: 0,
            clock: 0,
        }
    }

    pub(crate) fn with_budget(limit: NonZeroUsize, budget: NonZeroUsize) -> Self {
        Self {
            budget: Some(budget),
            ..Self::new(limit)
        }
    }

    pub(crate) fn holds(&self, key: &K) -> bool {
        self.held.contains_key(key)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&K, &V)> {
        self.held.iter().map(|(key, held)| (key, &held.value))
    }

    pub(crate) fn peek(&self, key: &K) -> Option<&V> {
        self.held.get(key).map(|held| &held.value)
    }

    pub(crate) fn get(&mut self, key: &K) -> Option<&V> {
        self.get_seen_at(key, Instant::now())
    }

    fn get_seen_at(&mut self, key: &K, seen: Instant) -> Option<&V> {
        let now = self.tick();
        let held = self.held.get_mut(key)?;

        self.order.remove(&held.used);
        held.used = now;
        held.seen = seen;
        self.order.insert(now, key.clone());
        Some(&held.value)
    }

    pub(crate) fn insert(&mut self, key: K, value: V) -> Leaving<V> {
        self.insert_sized(key, value, 0)
    }

    pub(crate) fn insert_sized(&mut self, key: K, value: V, bytes: usize) -> Leaving<V> {
        self.insert_sized_at(key, value, bytes, Instant::now())
    }

    fn insert_sized_at(&mut self, key: K, value: V, bytes: usize, seen: Instant) -> Leaving<V> {
        let now = self.tick();
        let mut leaving = Leaving::new();

        if let Some(replaced) = self.held.remove(&key) {
            self.order.remove(&replaced.used);
            self.bytes = self.bytes.saturating_sub(replaced.bytes);
            leaving.push(replaced.value);
        }

        self.evict_until_one_fits(bytes, seen, &mut leaving);
        self.order.insert(now, key.clone());
        self.bytes = self.bytes.saturating_add(bytes);
        self.held.insert(
            key,
            Held {
                value,
                used: now,
                seen,
                bytes,
            },
        );
        leaving
    }

    pub(crate) fn forget_where(&mut self, forgotten: impl Fn(&V) -> bool) {
        let order = &mut self.order;
        let bytes = &mut self.bytes;

        self.held.retain(|_, held| {
            let keeps = !forgotten(&held.value);

            if !keeps {
                order.remove(&held.used);
                *bytes = bytes.saturating_sub(held.bytes);
            }
            keeps
        });
    }

    pub(crate) fn take_where(&mut self, taken: impl Fn(&K) -> bool) -> Leaving<V> {
        let gone: Vec<K> = self.held.keys().filter(|key| taken(key)).cloned().collect();
        let mut leaving = Leaving::new();

        for key in gone {
            if let Some(held) = self.held.remove(&key) {
                self.order.remove(&held.used);
                self.bytes = self.bytes.saturating_sub(held.bytes);
                leaving.push(held.value);
            }
        }
        leaving
    }

    fn evict_until_one_fits(&mut self, incoming: usize, now: Instant, leaving: &mut Leaving<V>) {
        while self.held.len() >= self.limit.get()
            || (self.over_budget_with(incoming) && self.least_used_is_idle_at(now))
        {
            let Some((_, stale)) = self.order.pop_first() else {
                return;
            };

            if let Some(held) = self.held.remove(&stale) {
                self.bytes = self.bytes.saturating_sub(held.bytes);
                leaving.push(held.value);
            }
        }
    }

    fn over_budget_with(&self, incoming: usize) -> bool {
        self.budget
            .is_some_and(|budget| self.bytes.saturating_add(incoming) > budget.get())
    }

    fn least_used_is_idle_at(&self, now: Instant) -> bool {
        self.order
            .first_key_value()
            .and_then(|(_, key)| self.held.get(key))
            .is_some_and(|held| now.saturating_duration_since(held.seen) >= IN_USE_FOR)
    }

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound(n: usize) -> NonZeroUsize {
        NonZeroUsize::new(n).expect("a non-zero bound")
    }

    fn filled(limit: usize, keys: &[u32]) -> Recent<u32, u32> {
        let mut cache = Recent::new(bound(limit));

        for key in keys {
            cache.insert(*key, key * 10);
        }
        cache
    }

    #[test]
    fn what_is_forgotten_is_asked_again_and_the_rest_stays() {
        let mut cache = filled(4, &[1, 2, 3]);

        cache.forget_where(|value| *value == 20);

        assert_eq!(cache.get(&2), None);
        assert_eq!(cache.get(&1), Some(&10));

        cache.insert(4, 40);
        cache.insert(5, 50);

        assert_eq!(
            cache.get(&3),
            Some(&30),
            "a forgotten entry still held a place"
        );
    }

    #[test]
    fn what_is_taken_by_its_key_is_handed_back_and_frees_its_place() {
        let mut cache = filled(3, &[1, 2, 3]);

        let taken = cache.take_where(|key| *key % 2 == 1);

        assert_eq!(taken.into_iter().sum::<u32>(), 40);
        assert_eq!(cache.get(&1), None);

        cache.insert(4, 40);
        cache.insert(5, 50);

        assert_eq!(cache.get(&2), Some(&20), "a taken entry still held a place");
    }

    #[test]
    fn a_peek_reads_a_value_without_keeping_it_from_eviction() {
        let mut cache = filled(3, &[1, 2, 3]);

        assert_eq!(cache.peek(&1), Some(&10));
        assert_eq!(cache.peek(&9), None);

        cache.insert(4, 40);

        assert_eq!(cache.peek(&1), None, "a peek counted as a use");
        assert_eq!(cache.peek(&2), Some(&20));
    }

    #[test]
    fn a_held_value_comes_back_until_it_is_evicted() {
        let mut cache = filled(4, &[1, 2, 3]);

        assert_eq!(cache.get(&2), Some(&20));
        assert_eq!(cache.get(&9), None);
        assert_eq!(cache.get(&1), Some(&10));
    }

    #[test]
    fn the_entry_nothing_has_looked_at_is_the_one_that_goes() {
        let mut cache = filled(3, &[1, 2, 3]);

        assert_eq!(cache.get(&1), Some(&10));

        cache.insert(4, 40);

        assert_eq!(cache.get(&2), None, "the entry in use was evicted instead");
        assert_eq!(cache.get(&1), Some(&10));
        assert_eq!(cache.get(&3), Some(&30));
        assert_eq!(cache.get(&4), Some(&40));
    }

    #[test]
    fn a_scroll_longer_than_the_bound_keeps_what_it_just_read() {
        let mut cache = filled(8, &(0..64).collect::<Vec<_>>());

        for key in 0..56 {
            assert_eq!(cache.get(&key), None, "row {key} outstayed the bound");
        }

        for key in 56..64 {
            assert_eq!(cache.get(&key), Some(&(key * 10)), "row {key} was dropped");
        }
    }

    #[test]
    fn what_an_insert_pushes_out_or_writes_over_is_handed_back() {
        let mut cache = filled(3, &[1, 2, 3]);

        assert_eq!(cache.insert(2, 99).as_slice(), [20]);
        assert_eq!(cache.insert(4, 40).as_slice(), [10]);
        assert_eq!(cache.insert(5, 50).as_slice(), [30]);
    }

    #[test]
    fn writing_over_a_held_key_evicts_nothing() {
        let mut cache = filled(3, &[1, 2, 3]);

        cache.insert(2, 99);

        assert_eq!(
            cache.get(&1),
            Some(&10),
            "writing over a key evicted another"
        );
        assert_eq!(cache.get(&2), Some(&99));
        assert_eq!(cache.get(&3), Some(&30));
    }

    #[test]
    fn the_order_keeps_one_entry_for_every_key_held() {
        let mut cache = filled(8, &(0..64).collect::<Vec<_>>());

        for key in 0..64 {
            cache.get(&key);
        }

        for key in 0..64 {
            cache.insert(key, key * 100);
        }

        assert_eq!(cache.held.len(), 8);
        assert_eq!(
            cache.order.len(),
            cache.held.len(),
            "the use order and the entries it evicts by fell out of step"
        );
    }

    #[test]
    fn a_bound_of_one_holds_only_what_it_last_saw() {
        let mut cache = filled(1, &[1, 2]);

        assert_eq!(cache.get(&1), None);
        assert_eq!(cache.get(&2), Some(&20));
    }

    #[test]
    fn a_byte_budget_evicts_the_oldest_idle_entries_before_exceeding_its_limit() {
        let mut cache = Recent::with_budget(bound(16), bound(100));
        let began = Instant::now();
        let later = |by: u64| began + IN_USE_FOR * 2 + Duration::from_secs(by);

        assert!(cache.insert_sized_at(1, "a", 40, began).is_empty());
        assert!(cache.insert_sized_at(2, "b", 40, began).is_empty());
        assert_eq!(cache.get_seen_at(&1, later(0)), Some(&"a"));
        assert_eq!(
            cache.insert_sized_at(3, "c", 40, later(0)).as_slice(),
            ["b"]
        );
        assert_eq!(cache.peek(&1), Some(&"a"));
        assert_eq!(cache.peek(&2), None);
        assert_eq!(cache.peek(&3), Some(&"c"));
        assert_eq!(cache.bytes, 80);

        cache.forget_where(|value| *value == "a");

        assert_eq!(cache.bytes, 40);
        assert!(cache.insert_sized_at(4, "d", 60, later(0)).is_empty());
        assert_eq!(cache.bytes, 100);
        assert_eq!(
            cache
                .insert_sized_at(5, "e", 120, later(0) + IN_USE_FOR)
                .as_slice(),
            ["c", "d"]
        );
        assert_eq!(cache.peek(&5), Some(&"e"));
        assert_eq!(cache.bytes, 120);
    }

    #[test]
    fn a_page_drawing_more_than_the_budget_keeps_every_picture_it_draws_until_it_is_left() {
        let mut cache = Recent::with_budget(bound(64), bound(100));
        let drawn: Vec<u32> = (0..10).collect();
        let began = Instant::now();
        let frame = |at: u32| began + Duration::from_millis(u64::from(at) * 16);

        for (at, key) in drawn.iter().enumerate() {
            let at = u32::try_from(at).expect("a few frames");

            for shown in &drawn {
                cache.get_seen_at(shown, frame(at));
            }

            assert!(
                cache
                    .insert_sized_at(*key, key * 10, 40, frame(at))
                    .is_empty(),
                "picture {key} pushed out one the page still draws"
            );
        }

        for (at, key) in drawn.iter().enumerate() {
            let at = u32::try_from(at).expect("a few frames");

            assert_eq!(
                cache.get_seen_at(key, frame(at + 10)),
                Some(&(key * 10)),
                "picture {key} was asked for again while drawn"
            );
        }

        assert_eq!(cache.bytes, 400);

        let left = frame(20) + IN_USE_FOR;

        assert_eq!(cache.insert_sized_at(99, 990, 80, left).len(), 10);
        assert_eq!(cache.bytes, 80);
    }
}
