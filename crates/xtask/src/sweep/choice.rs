use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime},
};

use super::units::Unit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub now: SystemTime,
    pub untouched_for: Option<Duration>,
    pub budget: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    Untouched,
    PastTheBudget,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub going: Vec<(usize, Why)>,
}

impl Chosen {
    pub fn bytes(&self, units: &[Unit]) -> u64 {
        self.going
            .iter()
            .map(|(index, _)| units[*index].bytes)
            .sum()
    }

    pub fn counted(&self, why: Why) -> usize {
        self.going
            .iter()
            .filter(|(_, reason)| *reason == why)
            .count()
    }
}

pub fn chosen(units: &[Unit], bytes: u64, rule: &Rule) -> Chosen {
    let kept = newest_of_each_group(units);
    let mut order: Vec<usize> = (0..units.len())
        .filter(|index| !kept.contains(index))
        .collect();

    order.sort_by(|one, other| {
        units[*one]
            .used
            .cmp(&units[*other].used)
            .then_with(|| units[*one].paths.cmp(&units[*other].paths))
    });

    let mut going = Vec::new();
    let mut left = bytes;
    let mut rest = Vec::new();

    for index in order {
        if rule
            .untouched_for
            .is_some_and(|window| untouched_for(&units[index], rule.now) > window)
        {
            left = left.saturating_sub(units[index].bytes);
            going.push((index, Why::Untouched));
        } else {
            rest.push(index);
        }
    }

    for index in rest {
        if left <= rule.budget {
            break;
        }

        left = left.saturating_sub(units[index].bytes);
        going.push((index, Why::PastTheBudget));
    }

    Chosen { going }
}

fn untouched_for(unit: &Unit, now: SystemTime) -> Duration {
    now.duration_since(unit.used).unwrap_or(Duration::ZERO)
}

fn newest_of_each_group(units: &[Unit]) -> Vec<usize> {
    let mut newest: BTreeMap<&str, usize> = BTreeMap::new();

    for (index, unit) in units.iter().enumerate() {
        let Some(group) = unit.group.as_deref() else {
            continue;
        };

        newest
            .entry(group)
            .and_modify(|kept| {
                if unit.used > units[*kept].used {
                    *kept = index;
                }
            })
            .or_insert(index);
    }
    newest.into_values().collect()
}
