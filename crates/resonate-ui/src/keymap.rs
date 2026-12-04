use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, Keystroke, OperatingSystem};
use parking_lot::{Mutex, RwLock};

use crate::{
    Error, Result,
    app::{
        self, BAND_CONTEXT, CONTROL_CONTEXT, CycleRepeat, FocusFilter, FocusSearch, Listen, Next,
        ORDER_CONTEXT, OpenCommandPalette, PALETTE_CONTEXT, Previous, RAIL_CONTEXT, SEARCH_CONTEXT,
        SeekFurtherBackward, SeekFurtherForward, ShowShortcuts, Stop, ToggleFullScreen,
        ToggleListeningView, ToggleMute, TogglePlayPause, ToggleQueue, ToggleShuffle, VolumeDown,
        VolumeUp,
    },
    keys, words,
};

macro_rules! key_actions {
    ($($action:ident = $spelt:literal, $done:expr, $home:ident $(, $hint:ident)?;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum KeyAction {
            $($action,)*
        }

        impl KeyAction {
            pub const ALL: [Self; 0 $(+ key_actions!(@one $action))*] = [$(Self::$action,)*];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$action => $spelt,)*
                }
            }

            pub(crate) fn action(self) -> Box<dyn Action> {
                match self {
                    $(Self::$action => Box::new($done),)*
                }
            }

            fn bound_to(self, keys: &'static str, context: Where) -> KeyBinding {
                let predicate = context.predicate();

                match self {
                    $(Self::$action => KeyBinding::new(keys, $done, predicate.as_deref()),)*
                }
            }

            const fn home(self) -> Where {
                match self {
                    $(Self::$action => Where::$home,)*
                }
            }

            fn hinted_as_built(self) -> Option<&'static str> {
                match self {
                    $(Self::$action => key_actions!(@hint $($hint)?),)*
                }
            }
        }
    };
    (@one $action:ident) => { 1 };
    (@hint) => { None };
    (@hint $hint:ident) => { Some(key!($hint)) };
}

key_actions! {
    PlayPause = "play-pause", TogglePlayPause, AwayFromAField, play_pause;
    Stop = "stop", Stop, AwayFromAField, stop;
    Next = "next", Next, AwayFromAField, next;
    Previous = "previous", Previous, AwayFromAField, previous;
    Shuffle = "shuffle", ToggleShuffle, AwayFromAField, shuffle;
    Repeat = "repeat", CycleRepeat, AwayFromAField, repeat;
    Mute = "mute", ToggleMute, AwayFromAField, mute;
    Louder = "louder", VolumeUp, AwayFromAField, louder;
    Quieter = "quieter", VolumeDown, AwayFromAField, quieter;
    SeekFurtherForward = "seek-further-forward", SeekFurtherForward, AwayFromAField, seek_further;
    SeekFurtherBack = "seek-further-back", SeekFurtherBackward, AwayFromAField, seek_further_back;
    Queue = "queue", ToggleQueue, AwayFromAField, queue;
    Search = "search", FocusSearch, Anywhere, find;
    Listen = "listen", Listen, Anywhere, listen;
    Settings = "settings", FocusFilter, Anywhere, find_a_setting;
    FullScreen = "full-screen", ToggleFullScreen, Anywhere;
    CommandPalette = "command-palette", OpenCommandPalette, Anywhere, command_palette;
    Shortcuts = "shortcuts", ShowShortcuts, AwayFromAField, shortcuts;
    ListeningView = "listening-view", ToggleListeningView, Anywhere, listening_view;
}

impl KeyAction {
    pub fn parse(spelt: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.as_str() == spelt.trim())
    }
}

impl fmt::Display for KeyAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, gpui::Action)]
#[action(namespace = resonate, no_json)]
pub(crate) struct Pressed(pub(crate) KeyAction);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySpelling(String);

impl KeySpelling {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for KeySpelling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChordSpelling(String);

impl ChordSpelling {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ChordSpelling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyHolder {
    Action(KeyAction),
    Fixed(&'static str),
}

impl fmt::Display for KeyHolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Action(action) => action.fmt(f),
            Self::Fixed(named) => f.write_str(named),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Where {
    Anywhere,
    AwayFromAField,
    InAField,
    InTheSearchBox,
    OnAControl,
    OnABand,
    OnARail,
    InTheOrder,
    InThePalette,
}

impl Where {
    pub(crate) const ALL: [Self; 9] = [
        Self::Anywhere,
        Self::AwayFromAField,
        Self::InAField,
        Self::InTheSearchBox,
        Self::OnAControl,
        Self::OnABand,
        Self::OnARail,
        Self::InTheOrder,
        Self::InThePalette,
    ];

    pub(crate) fn predicate(self) -> Option<String> {
        match self {
            Self::Anywhere => None,
            Self::AwayFromAField => Some(format!("!{SEARCH_CONTEXT} && !{CONTROL_CONTEXT}")),
            Self::InAField => Some(SEARCH_CONTEXT.to_owned()),
            Self::InTheSearchBox => Some(format!("{SEARCH_CONTEXT} && !{PALETTE_CONTEXT}")),
            Self::OnAControl => Some(CONTROL_CONTEXT.to_owned()),
            Self::OnABand => Some(BAND_CONTEXT.to_owned()),
            Self::OnARail => Some(RAIL_CONTEXT.to_owned()),
            Self::InTheOrder => Some(ORDER_CONTEXT.to_owned()),
            Self::InThePalette => Some(PALETTE_CONTEXT.to_owned()),
        }
    }

    pub(crate) fn of(predicate: Option<&KeyBindingContextPredicate>) -> Option<Self> {
        Self::ALL.into_iter().find(|context| {
            let parsed = context
                .predicate()
                .and_then(|written| KeyBindingContextPredicate::parse(&written).ok());

            parsed.as_ref() == predicate
        })
    }

    const fn overlaps(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Anywhere, _)
                | (_, Self::Anywhere)
                | (Self::AwayFromAField, Self::AwayFromAField)
        )
    }

    pub(crate) fn said(self) -> &'static str {
        match self {
            Self::Anywhere => words::shortcuts::anywhere(),
            Self::AwayFromAField => words::shortcuts::away_from_a_field(),
            Self::InAField => words::shortcuts::in_a_field(),
            Self::InTheSearchBox => words::shortcuts::in_the_search_box(),
            Self::OnAControl => words::shortcuts::on_a_control(),
            Self::OnABand => words::shortcuts::on_a_band(),
            Self::OnARail => words::shortcuts::on_a_rail(),
            Self::InTheOrder => words::shortcuts::in_the_order(),
            Self::InThePalette => words::shortcuts::in_the_palette(),
        }
    }
}

pub(crate) struct Entry {
    pub(crate) binding: KeyBinding,
    pub(crate) context: Where,
    pub(crate) owner: Option<KeyAction>,
    the_listeners: bool,
}

impl Entry {
    pub(crate) fn fixed<A: Action>(keys: &'static str, action: A, context: Where) -> Self {
        let predicate = context.predicate();

        Self {
            binding: KeyBinding::new(keys, action, predicate.as_deref()),
            context,
            owner: None,
            the_listeners: false,
        }
    }

    pub(crate) fn of<A: Action>(
        owner: KeyAction,
        keys: &'static str,
        action: A,
        context: Where,
    ) -> Self {
        Self {
            owner: Some(owner),
            ..Self::fixed(keys, action, context)
        }
    }

    pub(crate) fn within(binding: KeyBinding, context: Where) -> Self {
        Self {
            binding,
            context,
            owner: None,
            the_listeners: false,
        }
    }

    fn the_listeners(owner: KeyAction, typed: &Keystroke, system: OperatingSystem) -> Self {
        let keys = interned(typed.unparse(system));
        let steers = typed.modifiers.control || typed.modifiers.platform;

        let (binding, context) = if steers {
            (owner.bound_to(keys, owner.home()), owner.home())
        } else {
            let away = Where::AwayFromAField;
            let predicate = away.predicate();

            (
                KeyBinding::new(keys, Pressed(owner), predicate.as_deref()),
                away,
            )
        };

        Self {
            binding,
            context,
            owner: Some(owner),
            the_listeners: true,
        }
    }

    fn spelt(&self, system: OperatingSystem) -> String {
        spelt(&self.binding, system)
    }

    fn holder(&self) -> KeyHolder {
        self.owner.map_or_else(
            || KeyHolder::Fixed(self.binding.action().name()),
            KeyHolder::Action,
        )
    }
}

pub(crate) fn spelt(binding: &KeyBinding, system: OperatingSystem) -> String {
    binding
        .keystrokes()
        .iter()
        .map(|stroke| stroke.inner().unparse(system))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) struct Keymap {
    entries: Vec<Entry>,
}

impl Keymap {
    pub(crate) fn as_built(system: OperatingSystem) -> Self {
        Self {
            entries: app::entries(system),
        }
    }

    pub(crate) fn merged(system: OperatingSystem, rebinding: &Rebinding) -> Result<Self> {
        let mut built = app::entries(system);
        let mut theirs = Vec::new();

        for (&owner, typed) in &rebinding.chords {
            let (mut defaults, kept): (Vec<Entry>, Vec<Entry>) = built
                .into_iter()
                .partition(|entry| entry.owner == Some(owner));
            let mut taken = BTreeSet::new();

            built = kept;

            for chord in typed {
                let keystroke = chord.on(system);
                let named = keystroke.unparse(system);

                if !taken.insert(named.clone()) {
                    continue;
                }
                match defaults
                    .iter()
                    .position(|entry| entry.spelt(system) == named)
                {
                    Some(default) => theirs.push(defaults.swap_remove(default)),
                    None => theirs.push(Entry::the_listeners(owner, keystroke, system)),
                }
            }
        }

        theirs.extend(built);

        let keymap = Self { entries: theirs };

        keymap.refuse_a_collision(system)?;
        Ok(keymap)
    }

    fn refuse_a_collision(&self, system: OperatingSystem) -> Result<()> {
        for (place, made) in self.entries.iter().enumerate() {
            let (true, Some(one)) = (made.the_listeners, made.owner) else {
                continue;
            };
            let chord = made.spelt(system);

            for (other_place, other) in self.entries.iter().enumerate() {
                let collides = other_place != place
                    && other.owner != Some(one)
                    && made.context.overlaps(other.context)
                    && other.spelt(system) == chord;

                if collides {
                    return Err(Error::KeysCollide {
                        chord: ChordSpelling(chord),
                        one,
                        other: other.holder(),
                    });
                }
            }
        }
        Ok(())
    }

    pub(crate) fn bindings(&self) -> Vec<KeyBinding> {
        self.entries
            .iter()
            .map(|entry| entry.binding.clone())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Typed {
    on_a_mac: Keystroke,
    elsewhere: Keystroke,
}

const UNBOUND: &str = "none";

const NAMED_KEYS: [&str; 24] = [
    "space",
    "enter",
    "tab",
    "escape",
    "backspace",
    "delete",
    "insert",
    "home",
    "end",
    "pageup",
    "pagedown",
    "up",
    "down",
    "left",
    "right",
    "menu",
    "forward",
    "back",
    "xf86audioplay",
    "xf86audiopause",
    "xf86audiostop",
    "xf86audionext",
    "xf86audioprev",
    "xf86audiomute",
];

const FUNCTION_KEYS_AT_MOST: u8 = 24;

fn names_a_key(key: &str) -> bool {
    let mut letters = key.chars();

    let lone =
        matches!((letters.next(), letters.next()), (Some(only), None) if !only.is_whitespace());
    let function = key
        .strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=FUNCTION_KEYS_AT_MOST).contains(&number));

    lone || function || NAMED_KEYS.contains(&key)
}

impl Typed {
    fn read(spelt: &str) -> Option<Self> {
        let spelt = spelt.trim();

        if spelt.split_whitespace().nth(1).is_some() {
            return None;
        }

        let on_a_mac = Keystroke::parse_with_os(spelt, OperatingSystem::Mac).ok()?;
        let elsewhere = Keystroke::parse_with_os(spelt, OperatingSystem::Linux).ok()?;

        names_a_key(&on_a_mac.key).then_some(Self {
            on_a_mac,
            elsewhere,
        })
    }

    fn on(&self, system: OperatingSystem) -> &Keystroke {
        if system == OperatingSystem::Mac {
            &self.on_a_mac
        } else {
            &self.elsewhere
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rebinding {
    chords: BTreeMap<KeyAction, Vec<Typed>>,
}

impl Rebinding {
    pub fn bind(&mut self, action: &str, chords: &[&str]) -> Result<()> {
        let bound = KeyAction::parse(action).ok_or_else(|| Error::KeyActionUnknown {
            action: KeySpelling(action.to_owned()),
        })?;
        let typed = chords
            .iter()
            .map(|chord| chord.trim())
            .filter(|chord| !chord.is_empty() && *chord != UNBOUND)
            .map(|chord| {
                Typed::read(chord).ok_or_else(|| Error::ChordUnread {
                    action: bound,
                    chord: ChordSpelling((*chord).to_owned()),
                })
            })
            .collect::<Result<Vec<_>>>()?;

        self.chords.insert(bound, typed);
        Ok(())
    }

    pub fn checked(self) -> Result<Self> {
        Keymap::merged(this_system(), &self)?;
        Ok(self)
    }

    pub fn is_empty(&self) -> bool {
        self.chords.is_empty()
    }

    fn first_shown(&self, system: OperatingSystem) -> BTreeMap<KeyAction, Option<&'static str>> {
        self.chords
            .iter()
            .map(|(&action, typed)| {
                let shown = typed.first().map(|chord| {
                    interned(keys::named_on(&chord.on(system).unparse(system), system))
                });

                (action, shown)
            })
            .collect()
    }
}

pub(crate) const fn this_system() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(windows) {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    }
}

static REBOUND: RwLock<BTreeMap<KeyAction, Option<&'static str>>> = RwLock::new(BTreeMap::new());

static INTERNED: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

fn interned(text: String) -> &'static str {
    let mut held = INTERNED.lock();

    if let Some(kept) = held.get(text.as_str()) {
        return kept;
    }

    let kept: &'static str = Box::leak(text.into_boxed_str());

    held.insert(kept);
    kept
}

pub(crate) fn shown(action: KeyAction) -> Option<&'static str> {
    match REBOUND.read().get(&action) {
        Some(rebound) => *rebound,
        None => action.hinted_as_built(),
    }
}

pub(crate) fn hinted(action: KeyAction) -> &'static str {
    shown(action).unwrap_or_else(words::keys::no_key)
}

pub(crate) fn bind(rebinding: &Rebinding, cx: &mut App) {
    let system = cx.platform_info().os;

    let (keymap, settled) = match Keymap::merged(system, rebinding) {
        Ok(keymap) => (keymap, rebinding.first_shown(system)),
        Err(error) => {
            tracing::warn!(%error, "leaving the keys as built, since the listener's would not bind");
            (Keymap::as_built(system), BTreeMap::new())
        }
    };

    *REBOUND.write() = settled;
    cx.clear_key_bindings();
    cx.bind_keys(keymap.bindings());
}

#[cfg(test)]
mod tests {
    use gpui::{KeyBinding, OperatingSystem, TestAppContext};

    use super::{KeyAction, KeyHolder, Keymap, Pressed, Rebinding, Where, hinted, shown, spelt};
    use crate::{Error, app, keys, words};

    const SYSTEMS: [OperatingSystem; 3] = [
        OperatingSystem::Linux,
        OperatingSystem::Windows,
        OperatingSystem::Mac,
    ];

    fn rebound(said: &[(&str, &[&str])]) -> Rebinding {
        let mut rebinding = Rebinding::default();

        for (action, chords) in said {
            rebinding
                .bind(action, chords)
                .unwrap_or_else(|error| panic!("{action} would not bind: {error}"));
        }
        rebinding
    }

    fn done_by(binding: &KeyBinding) -> &'static str {
        binding
            .action()
            .name()
            .rsplit("::")
            .next()
            .expect("an action is named")
    }

    fn bound_to(
        keymap: &Keymap,
        keys: &str,
        system: OperatingSystem,
    ) -> Vec<(&'static str, Where)> {
        keymap
            .entries
            .iter()
            .filter(|entry| spelt(&entry.binding, system) == keys)
            .map(|entry| (done_by(&entry.binding), entry.context))
            .collect()
    }

    fn merged(system: OperatingSystem, said: &[(&str, &[&str])]) -> Keymap {
        Keymap::merged(system, &rebound(said))
            .unwrap_or_else(|error| panic!("the keys would not merge: {error}"))
    }

    #[test]
    fn every_action_a_key_can_be_bound_to_reads_back_from_its_spelling() {
        for action in KeyAction::ALL {
            let spelt = action.as_str();

            assert_eq!(KeyAction::parse(spelt), Some(action));
            assert!(
                spelt
                    .chars()
                    .all(|letter| letter.is_ascii_lowercase() || letter == '-'),
                "{spelt} is not written in kebab case"
            );
        }
    }

    #[test]
    fn every_key_an_action_is_hinted_by_is_bound_to_it_as_built_on_every_system() {
        for system in SYSTEMS {
            let keymap = Keymap::as_built(system);

            for action in KeyAction::ALL {
                let owned = keymap
                    .entries
                    .iter()
                    .filter(|entry| entry.owner == Some(action))
                    .count();

                if action.hinted_as_built().is_some() {
                    assert!(
                        owned > 0,
                        "{action} is hinted with a key it is not bound to"
                    );
                }
            }
        }
    }

    #[test]
    fn a_key_of_the_listeners_takes_the_place_of_the_actions_own() {
        for system in [OperatingSystem::Linux, OperatingSystem::Windows] {
            let keymap = merged(system, &[("next", &["ctrl-n"])]);

            assert_eq!(
                bound_to(&keymap, "ctrl-n", system),
                [("Next", Where::AwayFromAField)]
            );
            assert!(
                keymap
                    .entries
                    .iter()
                    .filter(|entry| done_by(&entry.binding) == "Next")
                    .all(|entry| entry.owner.is_none() || spelt(&entry.binding, system) == "ctrl-n"),
                "a key next had as built still answers"
            );
            assert_eq!(
                bound_to(&keymap, "xf86audionext", system),
                [("Next", Where::Anywhere)]
            );
        }
    }

    #[test]
    fn a_key_of_the_listeners_adds_one_to_an_action_that_had_none() {
        let linux = OperatingSystem::Linux;

        assert!(
            Keymap::as_built(linux)
                .entries
                .iter()
                .all(|entry| done_by(&entry.binding) != "ToggleFullScreen")
        );

        let keymap = merged(linux, &[("full-screen", &["f11"])]);

        assert_eq!(
            bound_to(&keymap, "f11", linux),
            [("Pressed", Where::AwayFromAField)]
        );

        let keymap = merged(linux, &[("full-screen", &["ctrl-shift-f"])]);

        assert_eq!(
            bound_to(&keymap, "ctrl-shift-f", linux),
            [("ToggleFullScreen", Where::Anywhere)]
        );
    }

    #[test]
    fn none_or_nothing_takes_an_actions_keys_away() {
        for said in [&["none"][..], &[][..], &[""][..]] {
            for system in SYSTEMS {
                let keymap = merged(system, &[("mute", said)]);

                assert!(
                    keymap
                        .entries
                        .iter()
                        .all(|entry| done_by(&entry.binding) != "ToggleMute"),
                    "mute = {said:?} left a key on {system:?}"
                );
            }
        }
    }

    #[test]
    fn a_key_the_action_already_had_keeps_what_it_did() {
        let linux = OperatingSystem::Linux;
        let keymap = merged(linux, &[("play-pause", &["space", "ctrl-j"])]);

        assert_eq!(
            bound_to(&keymap, "space", linux),
            [
                ("PlayPauseUnlessTyping", Where::AwayFromAField),
                ("PressControl", Where::OnAControl)
            ]
        );
        assert_eq!(
            bound_to(&keymap, "ctrl-j", linux),
            [("TogglePlayPause", Where::AwayFromAField)]
        );
    }

    #[test]
    fn a_key_held_with_neither_control_nor_command_answers_only_away_from_a_field() {
        let linux = OperatingSystem::Linux;
        let keymap = merged(linux, &[("search", &["/"]), ("queue", &["alt-q"])]);

        assert_eq!(
            bound_to(&keymap, "/", linux),
            [("Pressed", Where::AwayFromAField)]
        );
        assert_eq!(
            bound_to(&keymap, "alt-q", linux),
            [("Pressed", Where::AwayFromAField)]
        );

        let pressed = keymap
            .entries
            .iter()
            .find(|entry| spelt(&entry.binding, linux) == "/")
            .expect("the slash is bound");

        assert!(
            pressed
                .binding
                .action()
                .partial_eq(&Pressed(KeyAction::Search))
        );
    }

    #[test]
    fn secondary_is_command_on_a_mac_and_control_elsewhere() {
        let said: &[(&str, &[&str])] = &[("queue", &["secondary-j"])];

        assert_eq!(
            bound_to(
                &merged(OperatingSystem::Mac, said),
                "cmd-j",
                OperatingSystem::Mac
            ),
            [("ToggleQueue", Where::AwayFromAField)]
        );
        assert_eq!(
            bound_to(
                &merged(OperatingSystem::Linux, said),
                "ctrl-j",
                OperatingSystem::Linux
            ),
            [("ToggleQueue", Where::AwayFromAField)]
        );
    }

    #[test]
    fn an_action_no_key_can_be_bound_to_is_refused_by_its_name() {
        let refused = Rebinding::default().bind("dance", &["ctrl-d"]);

        assert!(matches!(
            refused,
            Err(Error::KeyActionUnknown { action }) if action.as_str() == "dance"
        ));
    }

    #[test]
    fn a_chord_that_is_not_one_key_and_its_modifiers_is_refused_with_its_action() {
        for chord in [
            "ctrl-shift",
            "ctrl-n ctrl-m",
            "ctrl-bogus",
            "ctrl-",
            "hyper-k",
        ] {
            let refused = Rebinding::default().bind("next", &[chord]);

            assert!(
                matches!(
                    &refused,
                    Err(Error::ChordUnread { action: KeyAction::Next, chord: said }) if said.as_str() == chord
                ),
                "{chord} was read as {refused:?}"
            );
        }
    }

    #[test]
    fn a_chord_any_keyboard_carries_is_read() {
        for chord in [
            "ctrl-n",
            "?",
            "shift-/",
            "f5",
            "alt-shift-up",
            "N",
            "secondary-,",
            "ctrl--",
        ] {
            assert!(
                Rebinding::default().bind("next", &[chord]).is_ok(),
                "{chord} was refused"
            );
        }
    }

    #[test]
    fn two_actions_on_one_chord_are_refused_naming_both() {
        let linux = OperatingSystem::Linux;

        let against_a_default = Keymap::merged(linux, &rebound(&[("next", &["ctrl-u"])]));
        let against_another = Keymap::merged(
            linux,
            &rebound(&[("next", &["ctrl-j"]), ("previous", &["ctrl-j"])]),
        );
        let against_a_fixed_key = Keymap::merged(linux, &rebound(&[("stop", &["up"])]));

        assert!(matches!(
            against_a_default,
            Err(Error::KeysCollide {
                chord,
                one: KeyAction::Next,
                other: KeyHolder::Action(KeyAction::Queue),
            }) if chord.as_str() == "ctrl-u"
        ));
        assert!(matches!(
            against_another,
            Err(Error::KeysCollide {
                one: KeyAction::Next,
                other: KeyHolder::Action(KeyAction::Previous),
                ..
            }) | Err(Error::KeysCollide {
                one: KeyAction::Previous,
                other: KeyHolder::Action(KeyAction::Next),
                ..
            })
        ));
        assert!(matches!(
            against_a_fixed_key,
            Err(Error::KeysCollide {
                one: KeyAction::Stop,
                other: KeyHolder::Fixed(named),
                ..
            }) if named.ends_with("ReachAbove")
        ));
    }

    #[test]
    fn a_key_that_answers_anywhere_collides_with_a_fields_own() {
        let refused = Keymap::merged(OperatingSystem::Linux, &rebound(&[("search", &["ctrl-a"])]));

        assert!(matches!(
            refused,
            Err(Error::KeysCollide {
                one: KeyAction::Search,
                ..
            })
        ));
    }

    #[test]
    fn a_chord_freed_by_another_rebinding_can_be_taken() {
        for system in [OperatingSystem::Linux, OperatingSystem::Windows] {
            let keymap = merged(
                system,
                &[("next", &["ctrl-u"]), ("queue", &["ctrl-shift-u"])],
            );

            assert_eq!(
                bound_to(&keymap, "ctrl-u", system),
                [("Next", Where::AwayFromAField)]
            );
        }
    }

    #[test]
    fn a_collision_names_the_chord_the_way_gpui_spells_it() {
        let refused = Keymap::merged(
            OperatingSystem::Mac,
            &rebound(&[("next", &["secondary-u"])]),
        );

        assert!(matches!(
            refused,
            Err(Error::KeysCollide { chord, .. }) if chord.as_str() == "cmd-u"
        ));
    }

    #[gpui::test]
    fn the_hints_follow_the_keys_bound(cx: &mut TestAppContext) {
        cx.update(|cx| {
            super::bind(&rebound(&[("next", &["ctrl-n"]), ("mute", &["none"])]), cx);
        });

        let system = cx.update(|cx| cx.platform_info().os);
        let bound = cx.update(|cx| cx.key_bindings().borrow().bindings().len());

        assert_eq!(
            shown(KeyAction::Next),
            Some(keys::named_on("ctrl-n", system).as_str())
        );
        assert_eq!(shown(KeyAction::Mute), None);
        assert_eq!(hinted(KeyAction::Mute), words::keys::no_key());
        assert_eq!(
            shown(KeyAction::Previous),
            KeyAction::Previous.hinted_as_built()
        );
        assert_eq!(
            bound,
            Keymap::merged(
                system,
                &rebound(&[("next", &["ctrl-n"]), ("mute", &["none"])])
            )
            .map(|keymap| keymap.bindings().len())
            .ok()
            .unwrap_or_default()
        );
        assert!(bound < app::bindings(system).len());
    }
}
