use std::{collections::VecDeque, mem};

use ahash::AHashMap;
use gpui::{Context, Task};
use resonate_core::ZoneId;

use super::RootView;

pub(crate) type Landing = Box<dyn FnOnce(&mut RootView, &mut Context<RootView>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QueuePress {
    Plays,
    Adds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ticket(u64);

enum Turn<L> {
    Reading { _read: Task<()> },
    Read(L),
}

struct Waiting<L> {
    ticket: Ticket,
    turn: Turn<L>,
}

struct Line<L> {
    waiting: VecDeque<Waiting<L>>,
    started_over: Option<u64>,
}

impl<L> Default for Line<L> {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            started_over: None,
        }
    }
}

pub(crate) struct Gathering<L = Landing> {
    lines: AHashMap<ZoneId, Line<L>>,
    tickets: u64,
    landing: Option<ZoneId>,
    picking: Task<()>,
}

impl<L> Default for Gathering<L> {
    fn default() -> Self {
        Self {
            lines: AHashMap::new(),
            tickets: 0,
            landing: None,
            picking: Task::ready(()),
        }
    }
}

impl<L> Gathering<L> {
    pub(super) fn ticket(&mut self) -> Ticket {
        self.tickets += 1;
        Ticket(self.tickets)
    }

    pub(super) fn reads(
        &mut self,
        zone: ZoneId,
        ticket: Ticket,
        press: QueuePress,
        read: Task<()>,
    ) {
        let following_on = self.landing == Some(zone);
        let line = self.lines.entry(zone).or_default();
        let waiting = Waiting {
            ticket,
            turn: Turn::Reading { _read: read },
        };

        if following_on {
            line.waiting.push_front(waiting);
            return;
        }

        if press == QueuePress::Plays {
            line.waiting.clear();
        }

        line.waiting.push_back(waiting);
    }

    pub(super) fn has_read(&mut self, zone: ZoneId, ticket: Ticket, landing: L) {
        let held = self
            .lines
            .get_mut(&zone)
            .and_then(|line| line.waiting.iter_mut().find(|held| held.ticket == ticket));

        if let Some(held) = held {
            held.turn = Turn::Read(landing);
        }
    }

    pub(super) fn is_behind_another(&self, zone: ZoneId) -> bool {
        self.landing != Some(zone)
            && self
                .lines
                .get(&zone)
                .is_some_and(|line| !line.waiting.is_empty())
    }

    pub(super) fn waits_behind(&mut self, zone: ZoneId, ticket: Ticket, landing: L) {
        self.lines
            .entry(zone)
            .or_default()
            .waiting
            .push_back(Waiting {
                ticket,
                turn: Turn::Read(landing),
            });
    }

    pub(super) fn next_to_land(&mut self, zone: ZoneId) -> Option<L> {
        let waiting = &mut self.lines.get_mut(&zone)?.waiting;

        match waiting.pop_front()? {
            Waiting {
                turn: Turn::Read(landing),
                ..
            } => Some(landing),

            unread => {
                waiting.push_front(unread);
                None
            }
        }
    }

    pub(super) fn lands_on(&mut self, zone: Option<ZoneId>) -> Option<ZoneId> {
        mem::replace(&mut self.landing, zone)
    }

    pub(super) fn played_at_once(&mut self, zone: ZoneId) {
        if self.landing == Some(zone) {
            return;
        }

        if let Some(line) = self.lines.get_mut(&zone) {
            line.waiting.clear();
        }
    }

    pub(super) fn starts_over(&mut self, zone: ZoneId, queued_at: u64) {
        self.lines.entry(zone).or_default().started_over = Some(queued_at);
    }

    pub(super) fn is_starting(&self, zone: ZoneId, queued_at: u64) -> bool {
        self.lines
            .get(&zone)
            .is_some_and(|line| line.started_over == Some(queued_at))
    }

    pub(super) fn picks(&mut self, reading: Task<()>) {
        self.picking = reading;
    }

    #[cfg(test)]
    pub(crate) fn is_waiting_on_nothing(&self) -> bool {
        self.lines.values().all(|line| line.waiting.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use gpui::Task;
    use resonate_core::ZoneId;

    use super::{Gathering, QueuePress, Ticket};

    fn pressed(gathering: &mut Gathering<&'static str>, zone: ZoneId, press: QueuePress) -> Ticket {
        let ticket = gathering.ticket();

        gathering.reads(zone, ticket, press, Task::ready(()));
        ticket
    }

    fn landed(gathering: &mut Gathering<&'static str>, zone: ZoneId) -> Vec<&'static str> {
        std::iter::from_fn(|| gathering.next_to_land(zone)).collect()
    }

    #[test]
    fn additions_land_in_the_order_pressed_however_their_reads_finish() {
        let mut gathering = Gathering::default();
        let zone = ZoneId::FIRST;

        let first = pressed(&mut gathering, zone, QueuePress::Adds);
        let second = pressed(&mut gathering, zone, QueuePress::Adds);

        gathering.has_read(zone, second, "second");

        assert_eq!(landed(&mut gathering, zone), [""; 0]);

        gathering.has_read(zone, first, "first");

        assert_eq!(landed(&mut gathering, zone), ["first", "second"]);
    }

    #[test]
    fn a_play_drops_every_older_press_and_a_read_finishing_late_lands_nothing() {
        let mut gathering = Gathering::default();
        let zone = ZoneId::FIRST;

        let added = pressed(&mut gathering, zone, QueuePress::Adds);
        let played = pressed(&mut gathering, zone, QueuePress::Plays);
        let again = pressed(&mut gathering, zone, QueuePress::Plays);

        gathering.has_read(zone, added, "added");
        gathering.has_read(zone, played, "played");
        gathering.has_read(zone, again, "again");

        assert_eq!(landed(&mut gathering, zone), ["again"]);
    }

    #[test]
    fn a_play_made_at_once_drops_what_is_being_read_on_its_zone_alone() {
        let mut gathering = Gathering::default();
        let (here, there) = (ZoneId::FIRST, ZoneId::new(2).expect("a second zone"));

        let dropped = pressed(&mut gathering, here, QueuePress::Plays);
        let kept = pressed(&mut gathering, there, QueuePress::Plays);

        gathering.played_at_once(here);
        gathering.has_read(here, dropped, "here");
        gathering.has_read(there, kept, "there");

        assert_eq!(landed(&mut gathering, here), [""; 0]);
        assert_eq!(landed(&mut gathering, there), ["there"]);
    }

    #[test]
    fn a_read_made_while_a_press_lands_goes_ahead_of_what_waits_and_drops_none_of_it() {
        let mut gathering = Gathering::default();
        let zone = ZoneId::FIRST;

        let added = pressed(&mut gathering, zone, QueuePress::Adds);

        gathering.lands_on(Some(zone));

        let followed = pressed(&mut gathering, zone, QueuePress::Plays);

        gathering.lands_on(None);
        gathering.has_read(zone, added, "added");

        assert_eq!(landed(&mut gathering, zone), [""; 0]);

        gathering.has_read(zone, followed, "followed");

        assert_eq!(landed(&mut gathering, zone), ["followed", "added"]);
    }
}
