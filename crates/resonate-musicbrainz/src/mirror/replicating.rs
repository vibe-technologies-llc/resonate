use parking_lot::Mutex;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplicationStep {
    #[default]
    Asking,
    Applying,
    Rewriting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplicationStanding {
    pub step: ReplicationStep,
    pub from: u64,
    pub packet: u64,
    pub newest: Option<u64>,
    pub applied: u64,
    pub done: u64,
    pub of: u64,
}

impl ReplicationStanding {
    pub fn due(&self) -> Option<u64> {
        self.newest.map(|newest| {
            newest
                .max(self.from + self.applied)
                .saturating_sub(self.from)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketApplied {
    pub sequence: u64,
    pub changes: u64,
    pub newest: Option<u64>,
}

type Telling = Box<dyn Fn(PacketApplied) + Send + Sync>;

#[derive(Default)]
pub struct Replicating {
    standing: Mutex<ReplicationStanding>,
    telling: Option<Telling>,
}

impl Replicating {
    pub fn telling(told: impl Fn(PacketApplied) + Send + Sync + 'static) -> Self {
        Self {
            standing: Mutex::default(),
            telling: Some(Box::new(told)),
        }
    }

    pub fn standing(&self) -> ReplicationStanding {
        *self.standing.lock()
    }

    pub fn newest_published(&self, newest: Option<u64>) {
        self.standing.lock().newest = newest;
    }

    pub(crate) fn began(&self, from: u64) {
        let mut standing = self.standing.lock();

        standing.from = from;
        standing.packet = from + 1;
        standing.applied = 0;
        standing.step = ReplicationStep::Asking;
        standing.done = 0;
        standing.of = 0;
    }

    pub(crate) fn asking(&self, packet: u64) {
        let mut standing = self.standing.lock();

        standing.step = ReplicationStep::Asking;
        standing.packet = packet;
        standing.done = 0;
        standing.of = 0;
    }

    pub(crate) fn applying(&self, packet: u64, changes: u64) {
        let mut standing = self.standing.lock();

        standing.step = ReplicationStep::Applying;
        standing.packet = packet;
        standing.newest = standing.newest.map(|newest| newest.max(packet));
        standing.done = 0;
        standing.of = changes;
    }

    pub(crate) fn rewriting(&self, documents: u64) {
        let mut standing = self.standing.lock();

        standing.step = ReplicationStep::Rewriting;
        standing.done = 0;
        standing.of = documents;
    }

    pub(crate) fn reached(&self, done: u64) {
        self.standing.lock().done = done;
    }

    pub(crate) fn applied(&self, sequence: u64, changes: u64) {
        let newest = {
            let mut standing = self.standing.lock();

            standing.done = changes;
            standing.applied += 1;
            standing.newest
        };

        if let Some(told) = &self.telling {
            told(PacketApplied {
                sequence,
                changes,
                newest,
            });
        }
    }
}
