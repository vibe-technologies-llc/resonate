use std::sync::atomic::{AtomicBool, Ordering};

static WATCHED_CLOSELY: AtomicBool = AtomicBool::new(true);
static IN_SIGHT: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watched {
    Closely,
    Loosely,
}

impl Watched {
    pub fn set(self) {
        WATCHED_CLOSELY.store(self == Self::Closely, Ordering::Relaxed);
    }

    #[must_use]
    pub fn now() -> Self {
        if WATCHED_CLOSELY.load(Ordering::Relaxed) {
            Self::Closely
        } else {
            Self::Loosely
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    InSight,
    Away,
}

impl Sight {
    pub fn set(self) {
        IN_SIGHT.store(self == Self::InSight, Ordering::Relaxed);
    }

    #[must_use]
    pub fn now() -> Self {
        if IN_SIGHT.load(Ordering::Relaxed) {
            Self::InSight
        } else {
            Self::Away
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Sight, Watched};

    #[test]
    fn a_player_is_in_sight_until_its_front_end_goes_away_and_again_once_it_is_back() {
        assert_eq!(Sight::now(), Sight::InSight);

        Sight::Away.set();

        assert_eq!(Sight::now(), Sight::Away);

        Sight::InSight.set();

        assert_eq!(Sight::now(), Sight::InSight);
    }

    #[test]
    fn a_player_is_watched_closely_until_told_otherwise_and_follows_each_telling() {
        assert_eq!(Watched::now(), Watched::Closely);

        Watched::Loosely.set();

        assert_eq!(Watched::now(), Watched::Loosely);

        Watched::Closely.set();

        assert_eq!(Watched::now(), Watched::Closely);
    }
}
