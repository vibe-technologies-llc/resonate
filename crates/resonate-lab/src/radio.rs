use crate::Cover;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broadcast {
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub cover: Cover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Radio {
    pub service: &'static str,
    pub stations: &'static [Broadcast],
    pub live: &'static [Broadcast],
    pub shows: &'static [Broadcast],
}

const fn broadcast(
    key: &'static str,
    name: &'static str,
    about: &'static str,
    seed: u64,
) -> Broadcast {
    Broadcast {
        key,
        name,
        about,
        cover: Cover { seed },
    }
}

pub const RADIO: Radio = Radio {
    service: "Lantern Music",
    stations: &[
        broadcast(
            "ra.own",
            "Your Station",
            "Picked from what you play most",
            401,
        ),
        broadcast("ra.tide", "Low Tide", "Slow songs for the late hours", 402),
        broadcast("ra.copper", "Copper Coast Radio", "Folk and its edges", 403),
        broadcast(
            "ra.glass",
            "Glasshouse Sessions: Chamber Pop and Everything Near It",
            "Strings, woodwind and quiet voices recorded close to the microphone",
            404,
        ),
        broadcast("ra.static", "Northbound Static", "Loud guitars", 405),
        broadcast("ra.engines", "Quiet Engines", "Electronic, mostly", 406),
    ],
    live: &[
        broadcast("ra.one", "Lantern One", "The new music station", 411),
        broadcast("ra.hits", "Lantern Hits", "Songs everyone knows", 412),
        broadcast("ra.country", "Lantern Country", "Where it goes next", 413),
    ],
    shows: &[
        broadcast(
            "ra.ferry",
            "The Midnight Ferry",
            "An hour with Mira Okafor",
            421,
        ),
        broadcast(
            "ra.weather",
            "Satellite Weather",
            "New releases, played in full",
            422,
        ),
    ],
};

impl Radio {
    pub fn find(&self, key: &str) -> Option<&'static Broadcast> {
        [self.stations, self.live, self.shows]
            .into_iter()
            .flatten()
            .find(|broadcast| broadcast.key == key)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_broadcast_of_the_radio_is_found_by_a_key_of_its_own() {
        let listed: Vec<&Broadcast> = [RADIO.stations, RADIO.live, RADIO.shows]
            .into_iter()
            .flatten()
            .collect();
        let keys: HashSet<&str> = listed.iter().map(|broadcast| broadcast.key).collect();

        assert_eq!(keys.len(), listed.len());
        assert!(
            listed
                .iter()
                .all(|broadcast| RADIO.find(broadcast.key) == Some(*broadcast))
        );
    }
}
