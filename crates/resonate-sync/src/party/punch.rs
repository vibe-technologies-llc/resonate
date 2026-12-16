use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};

use crate::{
    DeviceId,
    fresh::{HeardOnce, Unfresh},
    party::said::PartyPunch,
    service::{PUNCH_SEALED_WITHIN, PUNCHES_HEARD_AT_MOST},
};

pub(crate) const PUNCHES_ANSWERED_AT_MOST_EVERY: Duration = Duration::from_secs(2);

const MEMBERS_ANSWERED_AT_MOST: usize = 64;

const FIRST_RESERVED_OCTET: u8 = 240;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Unpunched {
    #[error("it was sealed by {from:?} for {to:?}")]
    ForAnotherPair { from: DeviceId, to: DeviceId },

    #[error("it is not fresh")]
    Unfresh(#[source] Unfresh),

    #[error("{member:?} was answered a moment ago")]
    AnsweredLately { member: DeviceId },
}

pub(crate) struct PunchHeard<'a> {
    pub(crate) from: DeviceId,
    pub(crate) me: DeviceId,
    pub(crate) sealed: &'a [u8],
}

pub(crate) struct Punches {
    heard: HeardOnce,
    answered: BTreeMap<DeviceId, Instant>,
}

impl Punches {
    pub(crate) const fn new() -> Self {
        Self {
            heard: HeardOnce::new(PUNCH_SEALED_WITHIN, PUNCHES_HEARD_AT_MOST),
            answered: BTreeMap::new(),
        }
    }

    pub(crate) fn heard(
        &mut self,
        punch: PartyPunch,
        heard: &PunchHeard<'_>,
        now: u64,
    ) -> Result<Vec<SocketAddr>, Unpunched> {
        if punch.from != heard.from || punch.to != heard.me {
            return Err(Unpunched::ForAnotherPair {
                from: punch.from,
                to: punch.to,
            });
        }

        self.heard
            .admit(heard.sealed, punch.sealed_at, now)
            .map_err(Unpunched::Unfresh)?;

        Ok(dialled_toward(punch.addresses))
    }

    pub(crate) fn may_answer(&mut self, member: DeviceId, at: Instant) -> Result<(), Unpunched> {
        self.answered
            .retain(|_, then| at.saturating_duration_since(*then) < PUNCHES_ANSWERED_AT_MOST_EVERY);

        if self.answered.contains_key(&member) || self.answered.len() >= MEMBERS_ANSWERED_AT_MOST {
            return Err(Unpunched::AnsweredLately { member });
        }

        self.answered.insert(member, at);
        Ok(())
    }
}

fn may_be_dialled(address: SocketAddr) -> bool {
    let ip = address.ip().to_canonical();
    let ordinary = match ip {
        IpAddr::V4(ip) => !ip.is_broadcast() && ip.octets()[0] < FIRST_RESERVED_OCTET,
        IpAddr::V6(_) => true,
    };

    ordinary && address.port() != 0 && !ip.is_unspecified() && !ip.is_multicast()
}

pub(crate) fn dialled_toward(addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let mut once = Vec::with_capacity(addresses.len());

    for address in addresses {
        if may_be_dialled(address) && !once.contains(&address) {
            once.push(address);
        }
    }
    once
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Token,
        party::{
            key::PartyKey,
            said::{LARGEST_SAID_OPENED, PartySaid},
        },
        seal::{opened, sealed},
    };

    const NOW: u64 = 1_790_000_000;
    const GUEST: DeviceId = DeviceId([5; 16]);
    const HOST: DeviceId = DeviceId([6; 16]);
    const ANOTHER: DeviceId = DeviceId([7; 16]);

    fn public() -> SocketAddr {
        "203.0.113.9:40000".parse().unwrap()
    }

    fn a_punch(from: DeviceId, to: DeviceId, sealed_at: u64) -> PartyPunch {
        PartyPunch {
            from,
            to,
            sealed_at,
            addresses: vec![
                public(),
                "192.168.1.20:40000".parse().unwrap(),
                public(),
                "0.0.0.0:40000".parse().unwrap(),
                "240.82.0.1:443".parse().unwrap(),
                "224.0.0.251:5353".parse().unwrap(),
                "[::ffff:255.255.255.255]:9".parse().unwrap(),
                "192.168.1.20:0".parse().unwrap(),
            ],
        }
    }

    fn heard_by(
        key: &PartyKey,
        punches: &mut Punches,
        sealed: &[u8],
        from: DeviceId,
        me: DeviceId,
        now: u64,
    ) -> Result<Vec<SocketAddr>, String> {
        let keys = key.keys().unwrap();
        let plain = opened(&keys.sealer, keys.room, sealed, LARGEST_SAID_OPENED)
            .map_err(|error| error.to_string())?;
        let PartySaid::Punch(punch) = PartySaid::decoded(&plain).unwrap() else {
            panic!("a punch");
        };

        punches
            .heard(punch, &PunchHeard { from, me, sealed }, now)
            .map_err(|unpunched| unpunched.to_string())
    }

    #[test]
    fn a_guests_candidates_reach_the_host_sealed_and_only_the_ones_worth_dialling_are_dialled() {
        let key = PartyKey::hosted_by(&Token([1; 32])).unwrap();
        let keys = key.keys().unwrap();
        let mut punches = Punches::new();

        let said = PartySaid::Punch(a_punch(GUEST, HOST, NOW)).encoded();
        let blob = sealed(&keys.sealer, keys.room, &said).unwrap();

        assert!(!blob.windows(4).any(|window| window == [203, 0, 113, 9]));
        assert_eq!(
            heard_by(&key, &mut punches, &blob, GUEST, HOST, NOW),
            Ok(vec![public(), "192.168.1.20:40000".parse().unwrap()])
        );
    }

    #[test]
    fn a_punch_replayed_under_another_pair_late_twice_or_another_partys_dials_nothing() {
        let key = PartyKey::hosted_by(&Token([1; 32])).unwrap();
        let keys = key.keys().unwrap();
        let elsewhere = PartyKey::hosted_by(&Token([2; 32])).unwrap();
        let mut punches = Punches::new();
        let seal = |punch: PartyPunch| {
            sealed(&keys.sealer, keys.room, &PartySaid::Punch(punch).encoded()).unwrap()
        };

        let fresh = seal(a_punch(GUEST, HOST, NOW));
        let late = seal(a_punch(
            GUEST,
            HOST,
            NOW - PUNCH_SEALED_WITHIN.as_secs() - 1,
        ));
        let to_another = seal(a_punch(GUEST, ANOTHER, NOW));

        assert!(heard_by(&key, &mut punches, &fresh, GUEST, HOST, NOW).is_ok());
        assert!(heard_by(&key, &mut punches, &fresh, GUEST, HOST, NOW).is_err());
        assert!(heard_by(&key, &mut punches, &late, GUEST, HOST, NOW).is_err());
        assert!(heard_by(&key, &mut punches, &to_another, GUEST, HOST, NOW).is_err());
        assert!(heard_by(&key, &mut punches, &to_another, ANOTHER, HOST, NOW).is_err());
        assert!(heard_by(&elsewhere, &mut punches, &fresh, GUEST, HOST, NOW).is_err());
    }

    #[test]
    fn a_member_is_answered_once_in_a_while_and_others_apart() {
        let mut punches = Punches::new();
        let at = Instant::now();

        assert!(punches.may_answer(GUEST, at).is_ok());
        assert!(punches.may_answer(GUEST, at).is_err());
        assert!(punches.may_answer(ANOTHER, at).is_ok());
        assert!(
            punches
                .may_answer(GUEST, at + PUNCHES_ANSWERED_AT_MOST_EVERY)
                .is_ok()
        );
    }
}
