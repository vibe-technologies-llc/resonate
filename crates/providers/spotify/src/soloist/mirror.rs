use super::socket::{EntityKind, Event, Item, Playback, Position, Repeat, Status};

#[derive(Clone, Debug, PartialEq)]
pub struct Mirror {
    pub logged_in: bool,
    pub active: bool,
    pub status: Status,
    pub item: Option<Item>,
    pub context: Option<Item>,
    pub position: Option<Position>,
    pub volume: u8,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub upcoming: Vec<Item>,
}

impl Default for Mirror {
    fn default() -> Self {
        Self {
            logged_in: false,
            active: false,
            status: Status::Idle,
            item: None,
            context: None,
            position: None,
            volume: 0,
            shuffle: false,
            repeat: Repeat::Off,
            upcoming: Vec::new(),
        }
    }
}

impl Mirror {
    pub fn apply(&mut self, event: Event, now_ms: u64) {
        match event {
            Event::Auth { logged_in, active } => {
                self.logged_in = logged_in;
                self.active = active;
            }

            Event::Playback(playback) => self.apply_playback(*playback),

            Event::Track(item) => {
                self.item = item;

                let length = self.item.as_ref().and_then(|item| item.length);

                self.position = Some(Position::nought(now_ms, length));
            }

            Event::Status(status) => self.status = status,

            Event::Position(position) => {
                self.position = Some(position);
                self.bound_the_position();
            }

            Event::Queue { upcoming } => self.upcoming = upcoming,
            Event::Volume(volume) => self.volume = volume.unwrap_or(self.volume),
            Event::Device { active } => self.active = active,
            Event::Context(context) => self.context = context,

            Event::Options { shuffle, repeat } => {
                self.shuffle = shuffle;
                self.repeat = repeat;
            }

            Event::Accepted | Event::Refused => {}
        }

        if self.status != Status::Playing {
            self.position = self.position.map(|position| position.frozen(now_ms));
        }
    }

    fn apply_playback(&mut self, playback: Playback) {
        self.status = playback.status;
        self.item = playback.item;
        self.context = playback.context;
        self.position = playback.position;
        self.volume = playback.volume.unwrap_or(self.volume);
        self.active = playback.active;
        self.shuffle = playback.shuffle;
        self.repeat = playback.repeat;
        self.bound_the_position();
    }

    fn bound_the_position(&mut self) {
        let length = self.item.as_ref().and_then(|item| item.length);

        if let Some(position) = &mut self.position {
            position.length = length;
        }
    }

    #[must_use]
    pub fn seekable(&self) -> bool {
        self.item
            .as_ref()
            .is_some_and(|item| item.kind != EntityKind::Ad)
    }

    #[must_use]
    pub fn skippable(&self) -> bool {
        self.item
            .as_ref()
            .is_none_or(|item| item.kind != EntityKind::Ad)
    }
}
