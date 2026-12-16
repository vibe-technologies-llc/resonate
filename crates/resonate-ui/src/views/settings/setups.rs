use gpui::{Context, Div, SharedString, Stateful, Window, div, prelude::*};
use resonate_core::{LONGEST_SETUP_NAME, SETUPS_AT_MOST, SetupName};
use resonate_engine::{NodeName, SinkInfo};

use crate::{
    Notice, ResonateApp,
    icons::Icon,
    theme,
    views::{
        kit,
        root::RootView,
        settings::{Armed, Rows, note},
    },
    words,
};

const SETUP_NAME_ID: &str = "setup-name";

const STANDARD_ID: &str = "setup-standard";

const SAVE_ID: &str = "setup-save";

const RENAME_ID: &str = "setup-rename";

const REMOVE_ID: &str = "setup-remove";

fn refusal(error: resonate_core::Error) -> String {
    match error {
        resonate_core::Error::SetupUnnamed => words::settings_setups::unnamed().to_owned(),

        resonate_core::Error::SetupNameTooLong(_) => {
            words::settings_setups::name_too_long(LONGEST_SETUP_NAME)
        }

        resonate_core::Error::SetupNameUnwritable => {
            words::settings_setups::name_unwritable().to_owned()
        }

        resonate_core::Error::SetupNameTaken => words::settings_setups::name_taken().to_owned(),
        resonate_core::Error::NoSuchSetup => words::settings_setups::no_such_setup().to_owned(),
        resonate_core::Error::TooManySetups => words::settings_setups::too_many(SETUPS_AT_MOST),
        _ => words::settings_setups::not_kept().to_owned(),
    }
}

impl RootView {
    pub(super) fn setups_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let Some(output) = self.output_shown(cx) else {
            return kit::rows().child(note(words::settings_setups::no_device()));
        };
        let held = &cx.global::<ResonateApp>().setups;

        let names = held.names_of(&output);
        let chosen = held.chosen_for(&output).cloned();
        let device = self.player.read(cx).sink_in_use().map_or_else(
            || output.as_str().to_owned(),
            |sink| sink.description.clone(),
        );

        let mut listed = kit::rows()
            .child(kit::row_name(words::settings_setups::setup_of(device)))
            .child(self.setup_row(None, chosen.is_none(), &output, cx));

        for name in names {
            let is_chosen = chosen.as_ref() == Some(&name);

            listed = listed.child(self.setup_row(Some(name), is_chosen, &output, cx));
        }

        listed
            .child(kit::field(
                words::settings_setups::setup_name(),
                self.text_field(
                    SETUP_NAME_ID,
                    &self.settings_fields.read(cx).setup_name.clone(),
                    |this, window, cx| this.let_go_of_the_field(window, cx),
                    cx,
                ),
            ))
            .child(self.setup_actions(chosen.as_ref(), cx))
            .note(words::settings_setups::setups_note())
    }

    fn setup_row(
        &self,
        name: Option<SetupName>,
        chosen: bool,
        output: &NodeName,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = name.as_ref().map_or_else(
            || STANDARD_ID.to_owned(),
            |name| format!("setup-{}", name.as_str()),
        );
        let label = name.as_ref().map_or_else(
            || words::settings_setups::standard().to_owned(),
            |name| name.as_str().to_owned(),
        );
        let detail = name
            .is_none()
            .then(|| kit::details([kit::detail(words::settings_setups::standard_detail())]));
        let pressed = output.clone();
        let saying = label.clone();

        self.in_the_ring_at(
            id.clone(),
            kit::choice_row(SharedString::from(id), &label, move || saying, chosen)
                .child(kit::level_with_the_choice(kit::radio(chosen)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(kit::choice_name(label, true))
                        .children(detail),
                ),
            move |this, _, cx| this.choose_a_setup(&pressed, name.as_ref(), cx),
            cx,
        )
    }

    fn setup_actions(&self, chosen: Option<&SetupName>, cx: &mut Context<Self>) -> Div {
        let save = self.in_the_ring_at(
            SAVE_ID,
            kit::button(
                SAVE_ID,
                Some(Icon::Plus),
                words::settings_setups::save_as_new(),
                words::settings_setups::save_as_new_hint(),
                kit::Tone::Outlined,
            ),
            |this, window, cx| this.save_a_new_setup(window, cx),
            cx,
        );
        let named = chosen.map(|chosen| {
            let renamed = chosen.clone();
            let removed = chosen.clone();
            let asked = self.is_armed(&Armed::ForgetTheSetup(chosen.clone()), cx);

            let rename = self.in_the_ring_at(
                RENAME_ID,
                kit::button(
                    RENAME_ID,
                    Some(Icon::Rename),
                    words::settings_setups::rename(),
                    words::settings_setups::rename_hint(),
                    kit::Tone::Outlined,
                ),
                move |this, window, cx| this.rename_the_setup(&renamed, window, cx),
                cx,
            );
            let remove = self.in_the_ring_at(
                REMOVE_ID,
                kit::button(
                    REMOVE_ID,
                    Some(Icon::Discard),
                    if asked {
                        words::settings_setups::remove_asked()
                    } else {
                        words::settings_setups::remove()
                    },
                    words::settings_setups::remove_hint(),
                    if asked {
                        kit::Tone::Destructive
                    } else {
                        kit::Tone::Outlined
                    },
                ),
                move |this, _, cx| this.ask_to_remove_the_setup(&removed, cx),
                cx,
            );

            [rename, remove]
        });

        kit::action_row()
            .child(save)
            .children(named.into_iter().flatten())
    }

    fn typed_setup_name(&self, cx: &mut Context<Self>) -> resonate_core::Result<SetupName> {
        let typed = self
            .settings_fields
            .read(cx)
            .setup_name
            .read(cx)
            .text()
            .to_owned();

        SetupName::new(&typed)
    }

    fn clear_the_setup_name(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_fields
            .read(cx)
            .setup_name
            .clone()
            .update(cx, |field, cx| field.hold(String::new(), cx));
        window.focus(&self.focus, cx);
    }

    pub(crate) fn choose_a_setup(
        &mut self,
        output: &NodeName,
        name: Option<&SetupName>,
        cx: &mut Context<Self>,
    ) {
        self.lower_every_armed_press(cx);

        let changed =
            cx.update_global::<ResonateApp, _>(|global, _| global.setups.choose(output, name));

        if let Err(error) = self.keep_the_setups(changed, cx) {
            self.report(Notice::Trouble(refusal(error)), cx);
        }

        cx.notify();
    }

    pub(crate) fn save_a_new_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let named = self.typed_setup_name(cx);
        let Some((output, mut setup)) = self.setup_in_force_shown(cx) else {
            return;
        };
        let name = match named {
            Ok(name) => name,

            Err(error) => {
                self.report(Notice::Trouble(refusal(error)), cx);
                return;
            }
        };

        let kept_apart = self.equaliser.update(cx, |model, _| {
            model.kept_apart(&output, setup.equaliser.clone(), name.as_str())
        });

        setup.equaliser = match kept_apart {
            Ok(binding) => binding,

            Err(error) => {
                tracing::warn!(%error, "the device's own curve could not be copied into a setup");
                self.report(
                    Notice::Trouble(words::settings_setups::curve_not_copied().to_owned()),
                    cx,
                );
                return;
            }
        };

        let changed = cx.update_global::<ResonateApp, _>(|global, _| {
            global.setups.keep_as_new(&output, name.clone(), setup)
        });

        match self.keep_the_setups(changed, cx) {
            Ok(()) => {
                self.clear_the_setup_name(window, cx);
                self.report(
                    Notice::Done(words::settings_setups::kept(name.as_str())),
                    cx,
                );
            }

            Err(error) => self.report(Notice::Trouble(refusal(error)), cx),
        }

        cx.notify();
    }

    fn rename_the_setup(&mut self, from: &SetupName, window: &mut Window, cx: &mut Context<Self>) {
        self.lower_every_armed_press(cx);

        let Some(output) = self.output_shown(cx) else {
            return;
        };
        let renamed = self.typed_setup_name(cx).and_then(|to| {
            cx.update_global::<ResonateApp, _>(|global, _| {
                global.setups.rename(&output, from, to.clone())
            })
            .map(|setting| (to, setting))
        });

        match renamed {
            Ok((to, setting)) => {
                self.write_unredirected(&setting, cx);
                self.clear_the_setup_name(window, cx);
                self.report(
                    Notice::Done(words::settings_setups::renamed(to.as_str())),
                    cx,
                );
            }

            Err(error) => self.report(Notice::Trouble(refusal(error)), cx),
        }

        cx.notify();
    }

    fn ask_to_remove_the_setup(&mut self, name: &SetupName, cx: &mut Context<Self>) {
        let armed = Armed::ForgetTheSetup(name.clone());

        if !self.is_armed(&armed, cx) {
            self.lower_every_armed_press(cx);
            self.arm(armed, cx);
            cx.notify();
            return;
        }

        self.lower(&armed, cx);

        let Some(output) = self.output_shown(cx) else {
            return;
        };
        let changed =
            cx.update_global::<ResonateApp, _>(|global, _| global.setups.forget(&output, name));

        match self.keep_the_setups(changed, cx) {
            Ok(()) => self.report(
                Notice::Done(words::settings_setups::removed(name.as_str())),
                cx,
            ),
            Err(error) => self.report(Notice::Trouble(refusal(error)), cx),
        }

        cx.notify();
    }

    pub(super) fn setup_badge(&self, sink: &SinkInfo, cx: &Context<Self>) -> Option<Div> {
        let held = &cx.global::<ResonateApp>().setups;
        let owner = held.owner_of(sink);

        held.chosen_for(&owner)
            .map(|name| kit::badge(name.as_str().to_owned(), theme::accent()))
    }
}
