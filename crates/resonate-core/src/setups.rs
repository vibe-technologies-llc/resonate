use std::{collections::BTreeMap, fmt};

use crate::{Error, Result};

pub const LONGEST_SETUP_NAME: usize = 64;

pub const SETUPS_AT_MOST: usize = 16;

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct SetupName(Box<str>);

impl SetupName {
    pub fn new(name: &str) -> Result<Self> {
        let trimmed = name.trim();
        let letters = trimmed.chars().count();

        if trimmed.is_empty() {
            Err(Error::SetupUnnamed)
        } else if letters > LONGEST_SETUP_NAME {
            Err(Error::SetupNameTooLong(letters))
        } else if trimmed.chars().any(char::is_control) {
            Err(Error::SetupNameUnwritable)
        } else {
            Ok(Self(trimmed.into()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn folded(&self) -> String {
        self.0.to_lowercase()
    }
}

impl fmt::Display for SetupName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setups<S> {
    named: BTreeMap<SetupName, S>,
    chosen: Option<SetupName>,
}

impl<S> Default for Setups<S> {
    fn default() -> Self {
        Self {
            named: BTreeMap::new(),
            chosen: None,
        }
    }
}

impl<S> Setups<S> {
    pub fn from_parts(named: BTreeMap<SetupName, S>, chosen: Option<SetupName>) -> Self {
        let chosen = chosen.filter(|name| named.contains_key(name));
        Self { named, chosen }
    }

    pub fn named(&self) -> impl Iterator<Item = (&SetupName, &S)> {
        self.named.iter()
    }

    pub fn names(&self) -> impl Iterator<Item = &SetupName> {
        self.named.keys()
    }

    pub fn get(&self, name: &SetupName) -> Option<&S> {
        self.named.get(name)
    }

    pub fn is_empty(&self) -> bool {
        self.named.is_empty()
    }

    pub const fn chosen_name(&self) -> Option<&SetupName> {
        self.chosen.as_ref()
    }

    pub fn chosen(&self) -> Option<&S> {
        self.chosen.as_ref().and_then(|name| self.named.get(name))
    }

    pub fn chosen_mut(&mut self) -> Option<&mut S> {
        self.chosen
            .as_ref()
            .and_then(|name| self.named.get_mut(name))
    }

    fn holds_the_like_of(&self, name: &SetupName, besides: Option<&SetupName>) -> bool {
        let folded = name.folded();
        self.named
            .keys()
            .filter(|held| Some(*held) != besides)
            .any(|held| held.folded() == folded)
    }

    pub fn add(&mut self, name: SetupName, setup: S) -> Result<()> {
        if self.holds_the_like_of(&name, None) {
            return Err(Error::SetupNameTaken);
        }

        if self.named.len() >= SETUPS_AT_MOST {
            return Err(Error::TooManySetups);
        }

        self.named.insert(name, setup);
        Ok(())
    }

    pub fn keep(&mut self, name: &SetupName, setup: S) -> Result<()> {
        let held = self.named.get_mut(name).ok_or(Error::NoSuchSetup)?;

        *held = setup;
        Ok(())
    }

    pub fn rename(&mut self, from: &SetupName, to: SetupName) -> Result<()> {
        if !self.named.contains_key(from) {
            return Err(Error::NoSuchSetup);
        }

        if self.holds_the_like_of(&to, Some(from)) {
            return Err(Error::SetupNameTaken);
        }

        let setup = self.named.remove(from).ok_or(Error::NoSuchSetup)?;

        if self.chosen.as_ref() == Some(from) {
            self.chosen = Some(to.clone());
        }

        self.named.insert(to, setup);
        Ok(())
    }

    pub fn forget(&mut self, name: &SetupName) -> Result<S> {
        let setup = self.named.remove(name).ok_or(Error::NoSuchSetup)?;

        if self.chosen.as_ref() == Some(name) {
            self.chosen = None;
        }
        Ok(setup)
    }

    pub fn choose(&mut self, name: Option<&SetupName>) -> Result<Option<&S>> {
        match name {
            Some(name) => {
                let chosen = self.named.get(name).ok_or(Error::NoSuchSetup)?;

                self.chosen = Some(name.clone());
                Ok(Some(chosen))
            }

            None => {
                self.chosen = None;
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> SetupName {
        SetupName::new(name).expect("a name")
    }

    #[test]
    fn a_setup_name_is_trimmed_and_one_blank_too_long_or_holding_a_control_is_refused() {
        let long = "a".repeat(LONGEST_SETUP_NAME + 1);

        assert_eq!(named("  Speakers ").as_str(), "Speakers");
        assert_eq!(SetupName::new("   "), Err(Error::SetupUnnamed));
        assert_eq!(
            SetupName::new(&long),
            Err(Error::SetupNameTooLong(LONGEST_SETUP_NAME + 1))
        );
        assert_eq!(SetupName::new("a\nb"), Err(Error::SetupNameUnwritable));
        assert!(SetupName::new(&"é".repeat(LONGEST_SETUP_NAME)).is_ok());
    }

    #[test]
    fn a_second_setup_is_added_chosen_renamed_and_forgotten_and_the_choice_follows_it() {
        let mut setups = Setups::default();

        setups.add(named("Headphones"), 1).expect("added");
        setups.add(named("Speakers"), 2).expect("added");

        let refused = setups.add(named("speakers"), 3);
        let chosen = setups
            .choose(Some(&named("Speakers")))
            .expect("chosen")
            .copied();

        assert_eq!(refused, Err(Error::SetupNameTaken));
        assert_eq!(chosen, Some(2));
        assert_eq!(setups.chosen(), Some(&2));

        setups
            .rename(&named("Speakers"), named("Desk speakers"))
            .expect("renamed");

        assert_eq!(setups.chosen_name(), Some(&named("Desk speakers")));
        assert_eq!(setups.chosen(), Some(&2));
        assert_eq!(
            setups.rename(&named("Headphones"), named("DESK SPEAKERS")),
            Err(Error::SetupNameTaken)
        );
        assert_eq!(
            setups.rename(&named("Headphones"), named("HEADPHONES")),
            Ok(())
        );

        setups.keep(&named("Desk speakers"), 5).expect("kept");

        assert_eq!(setups.chosen(), Some(&5));
        assert_eq!(setups.forget(&named("Desk speakers")), Ok(5));
        assert_eq!(setups.chosen(), None);
        assert_eq!(
            setups.forget(&named("Desk speakers")),
            Err(Error::NoSuchSetup)
        );
        assert_eq!(setups.choose(Some(&named("Gone"))), Err(Error::NoSuchSetup));
        assert_eq!(setups.choose(None), Ok(None));
    }

    #[test]
    fn a_setup_past_the_most_an_output_keeps_is_refused() {
        let mut setups = Setups::default();

        for at in 0..SETUPS_AT_MOST {
            setups
                .add(named(&format!("Setup {at}")), at)
                .expect("added");
        }

        assert_eq!(
            setups.add(named("One more"), SETUPS_AT_MOST),
            Err(Error::TooManySetups)
        );
    }

    #[test]
    fn a_choice_naming_no_setup_held_is_dropped_when_read() {
        let held = BTreeMap::from([(named("Speakers"), 1)]);

        let read = Setups::from_parts(held.clone(), Some(named("Gone")));
        let kept = Setups::from_parts(held, Some(named("Speakers")));

        assert_eq!(read.chosen_name(), None);
        assert_eq!(kept.chosen(), Some(&1));
    }
}
