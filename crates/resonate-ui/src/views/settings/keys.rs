use std::fmt;

use gpui::{
    Context, Div, FocusHandle, Keystroke, OperatingSystem, Stateful, Subscription, Window, div,
    prelude::*,
};

use crate::{
    ChordSpelling, Error, KeyAction, Notice, Rebinding, ResonateApp, Setting,
    icons::Icon,
    keymap, toast,
    views::{
        kit::{self, Reading as _, Tone},
        root::RootView,
        settings::Rows,
    },
    words,
};

pub(crate) struct Capturing {
    pub(crate) action: KeyAction,
    pub(crate) replacing: Option<ChordSpelling>,
    control: FocusHandle,
    _heard: Subscription,
}

const LEAVE: &str = "escape";

fn control_named(action: KeyAction, part: impl fmt::Display) -> String {
    format!("key-{}-{part}", action.as_str())
}

impl RootView {
    pub(super) fn key_bindings_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let system = cx.platform_info().os;
        let rebinding = cx.global::<ResonateApp>().keys.clone();
        let mut rows = kit::rows().child(self.every_key_shown(cx));

        for action in KeyAction::ALL {
            rows = rows.child(self.key_row(action, &rebinding, system, cx));
        }
        rows.note(words::settings_keys::note())
    }

    fn every_key_shown(&self, cx: &mut Context<Self>) -> Div {
        let id = "keys-show-every-key";

        kit::row(
            words::shortcuts::heading(),
            "",
            self.in_the_ring_at(
                id,
                kit::button(
                    id,
                    Some(Icon::Keyboard),
                    words::settings_keys::show_every_key(),
                    words::settings_keys::show_every_key(),
                    Tone::Outlined,
                ),
                |this, _, cx| this.open_the_shortcuts(cx),
                cx,
            ),
        )
    }

    fn key_row(
        &self,
        action: KeyAction,
        rebinding: &Rebinding,
        system: OperatingSystem,
        cx: &mut Context<Self>,
    ) -> Div {
        let chords = keymap::chords_of(rebinding, action, system);
        let listening = self.listening_for(action, cx);
        let mut held = div()
            .flex_in_reading_order()
            .flex_wrap()
            .items_center()
            .justify_at_the_end()
            .gap_1();

        if chords.is_empty() && listening.is_none() {
            held = held.child(kit::row_under(words::keys::no_key()));
        }

        for (place, chord) in chords.into_iter().enumerate() {
            let replacing = listening.as_ref() == Some(&Some(chord.clone()));

            held = held
                .child(self.key_held(action, place, &chord, replacing, system, cx))
                .child(self.key_taken_away(action, place, &chord, system, cx));
        }

        held = held.child(self.key_added(action, listening == Some(None), cx));

        if rebinding.rebinds(action) {
            held = held.child(self.in_the_ring_at(
                control_named(action, "built"),
                kit::icon_button(
                    control_named(action, "built"),
                    Icon::Undo,
                    words::settings_keys::put_back_the_keys(action.said()),
                ),
                move |this, _, cx| this.put_the_keys_back(action, cx),
                cx,
            ));
        }

        kit::row(action.said(), "", held)
    }

    fn key_held(
        &self,
        action: KeyAction,
        place: usize,
        chord: &ChordSpelling,
        replacing: bool,
        system: OperatingSystem,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let named = keymap::named(chord, system);
        let id = control_named(action, place);
        let (label, saying, tone) = if replacing {
            (
                words::settings_keys::press_a_key().to_owned(),
                words::settings_keys::listening_for_a_key().to_owned(),
                Tone::Primary,
            )
        } else {
            (
                named.clone(),
                words::settings_keys::replace_the_key(named.as_str()),
                Tone::Outlined,
            )
        };
        let held = chord.clone();
        let control = id.clone();

        self.in_the_ring_at(
            id.clone(),
            kit::button(id, None, label, saying, tone),
            move |this, _, cx| this.listen_for_a_key(action, Some(held.clone()), &control, cx),
            cx,
        )
    }

    fn key_taken_away(
        &self,
        action: KeyAction,
        place: usize,
        chord: &ChordSpelling,
        system: OperatingSystem,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = control_named(action, format!("{place}-away"));
        let taken = chord.clone();

        self.in_the_ring_at(
            id.clone(),
            kit::icon_button(
                id,
                Icon::Close,
                words::settings_keys::take_the_key_away(keymap::named(chord, system)),
            ),
            move |this, _, cx| this.take_a_key_away(action, &taken, cx),
            cx,
        )
    }

    fn key_added(
        &self,
        action: KeyAction,
        listening: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = control_named(action, "add");
        let control = if listening {
            kit::button(
                id.clone(),
                None,
                words::settings_keys::press_a_key(),
                words::settings_keys::listening_for_a_key(),
                Tone::Primary,
            )
        } else {
            kit::icon_button(
                id.clone(),
                Icon::Plus,
                words::settings_keys::add_a_key(action.said()),
            )
        };

        let named = id.clone();

        self.in_the_ring_at(
            id,
            control,
            move |this, _, cx| this.listen_for_a_key(action, None, &named, cx),
            cx,
        )
    }

    fn listening_for(
        &self,
        action: KeyAction,
        cx: &Context<Self>,
    ) -> Option<Option<ChordSpelling>> {
        self.settings_pane
            .read(cx)
            .shown
            .capturing
            .as_ref()
            .filter(|capturing| capturing.action == action)
            .map(|capturing| capturing.replacing.clone())
    }

    pub(crate) fn listen_for_a_key(
        &mut self,
        action: KeyAction,
        replacing: Option<ChordSpelling>,
        control: &str,
        cx: &mut Context<Self>,
    ) {
        if self.listening_for(action, cx) == Some(replacing.clone()) {
            self.stop_listening_for_a_key(cx);
            return;
        }

        let root = cx.entity().downgrade();
        let control = self.controls.at(control.to_owned(), cx);
        let heard = cx.intercept_keystrokes(move |event, window, cx| {
            let Some(root) = root.upgrade() else {
                return;
            };

            if root.update(cx, |root, cx| root.key_heard(&event.keystroke, window, cx)) {
                cx.stop_propagation();
            }
        });

        self.settings_pane.update(cx, |pane, _| {
            pane.shown.capturing = Some(Capturing {
                action,
                replacing,
                control,
                _heard: heard,
            });
        });
        cx.notify();
    }

    pub(crate) fn stop_listening_for_a_key(&mut self, cx: &mut Context<Self>) {
        if self
            .settings_pane
            .update(cx, |pane, _| pane.shown.capturing.take())
            .is_some()
        {
            cx.notify();
        }
    }

    fn key_heard(&mut self, stroke: &Keystroke, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some((action, replacing, held)) = self
            .settings_pane
            .read(cx)
            .shown
            .capturing
            .as_ref()
            .map(|capturing| {
                (
                    capturing.action,
                    capturing.replacing.clone(),
                    capturing.control.is_focused(window),
                )
            })
        else {
            return false;
        };

        if !held {
            self.stop_listening_for_a_key(cx);
            return false;
        }

        if stroke.is_modifier_key() {
            return false;
        }

        self.stop_listening_for_a_key(cx);

        if stroke.key == LEAVE && stroke.modifiers.number_of_modifiers() == 0 {
            return true;
        }

        let system = cx.platform_info().os;
        let pressed = keymap::written(stroke, system);
        let mut chords = keymap::chords_of(&cx.global::<ResonateApp>().keys, action, system);

        match replacing.and_then(|held| chords.iter().position(|chord| *chord == held)) {
            Some(place) => chords[place] = pressed,
            None => chords.push(pressed),
        }

        let mut kept: Vec<ChordSpelling> = Vec::new();

        for chord in chords {
            if !kept.contains(&chord) {
                kept.push(chord);
            }
        }

        self.rebind_the_keys(action, kept, cx);
        true
    }

    fn take_a_key_away(
        &mut self,
        action: KeyAction,
        taken: &ChordSpelling,
        cx: &mut Context<Self>,
    ) {
        let system = cx.platform_info().os;
        let left = keymap::chords_of(&cx.global::<ResonateApp>().keys, action, system)
            .into_iter()
            .filter(|chord| chord != taken)
            .collect();

        self.stop_listening_for_a_key(cx);
        self.rebind_the_keys(action, left, cx);
    }

    fn put_the_keys_back(&mut self, action: KeyAction, cx: &mut Context<Self>) {
        self.stop_listening_for_a_key(cx);
        self.settle_the_keys(action, None, cx);
    }

    fn rebind_the_keys(
        &mut self,
        action: KeyAction,
        chords: Vec<ChordSpelling>,
        cx: &mut Context<Self>,
    ) {
        let system = cx.platform_info().os;
        let as_built = keymap::chords_of(&Rebinding::default(), action, system);
        let chords = (chords != as_built).then_some(chords);

        self.settle_the_keys(action, chords, cx);
    }

    fn settle_the_keys(
        &mut self,
        action: KeyAction,
        chords: Option<Vec<ChordSpelling>>,
        cx: &mut Context<Self>,
    ) {
        let system = cx.platform_info().os;
        let held = cx.global::<ResonateApp>().keys.clone();

        match held.rebound(action, chords.as_deref(), system) {
            Ok(rebound) => {
                self.store(&Setting::KeysFor { action, chords }, cx);
                self.bind_the_keys(&rebound, cx);
            }

            Err(Error::KeysCollide { chord, one, other }) => {
                let refused = words::settings_keys::KeysCollide {
                    chord: keymap::named(&chord, system),
                    action: one.said(),
                    other: other.said(system),
                }
                .said();

                toast::tell(Notice::Trouble(refused), cx);
            }

            Err(Error::ChordUnread { chord, .. }) => {
                toast::tell(
                    Notice::Trouble(words::settings_keys::not_a_key(chord.as_str())),
                    cx,
                );
            }

            Err(error) => tracing::warn!(%error, "a key the pane heard would not bind"),
        }

        cx.notify();
    }

    pub(crate) fn put_every_key_back(&mut self, cx: &mut Context<Self>) {
        self.stop_listening_for_a_key(cx);
        self.bind_the_keys(&Rebinding::default(), cx);
    }

    fn bind_the_keys(&self, rebinding: &Rebinding, cx: &mut Context<Self>) {
        let in_force = keymap::bind(rebinding, cx);

        cx.update_global::<ResonateApp, _>(|app, _| app.keys = in_force);
        crate::app_menu::say_the_menus(cx);
        cx.refresh_windows();
    }
}
