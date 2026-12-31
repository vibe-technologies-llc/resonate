use std::sync::Arc;

use gpui::{
    App, AppContext as _, Context, Div, Entity, GlobalContext as _, ParentElement as _, Task,
    Window,
};

use crate::{
    AppleMusicAnswer, AppleMusicCode, AppleMusicRefusal, Notice, ResonateApp, Setting,
    SignsInToAppleMusic,
    icons::Icon,
    views::{
        field::Field,
        kit,
        root::RootView,
        settings::{Entered, Group, Rows, SettingsFields, action, note, reading},
    },
    words,
};

const CODE_DIGITS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asking {
    Verifying,
    Texting,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    SigningIn,
    Code {
        sent: AppleMusicCode,
        asking: Option<Asking>,
    },
}

pub(crate) struct AppleMusicSigning {
    step: Step,
    task: Task<()>,
}

impl Default for AppleMusicSigning {
    fn default() -> Self {
        Self {
            step: Step::Idle,
            task: Task::ready(()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AppleMusicField {
    AppleId,
    Password,
    Code,
}

impl AppleMusicField {
    const ALL: [Self; 3] = [Self::AppleId, Self::Password, Self::Code];

    fn placeholder(self) -> &'static str {
        match self {
            Self::AppleId => words::settings_apple_music::the_email_you_sign_in_with(),
            Self::Password => words::settings_apple_music::its_password_then_press_enter(),
            Self::Code => words::settings_apple_music::the_six_digits_then_press_enter(),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::AppleId => words::settings_apple_music::apple_id(),
            Self::Password => words::settings_apple_music::password(),
            Self::Code => words::settings_apple_music::code(),
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::AppleId => "apple-music-apple-id",
            Self::Password => "apple-music-password",
            Self::Code => "apple-music-code",
        }
    }

    const fn nth(self) -> usize {
        match self {
            Self::AppleId => 0,
            Self::Password => 1,
            Self::Code => 2,
        }
    }

    pub(crate) fn fields(
        window: &mut Window,
        cx: &mut Context<SettingsFields>,
    ) -> [Entity<Field>; 3] {
        Self::ALL.map(|named| {
            let field = cx.new(|cx| {
                let field = Field::new(move || named.placeholder(), window, cx);
                match named {
                    Self::Password => field.masked(),
                    Self::AppleId | Self::Code => field,
                }
            });

            SettingsFields::says_when_entered(&field, Entered::AppleMusic(named), cx);
            field
        })
    }
}

fn code_in(typed: &str) -> Option<String> {
    let code: String = typed
        .chars()
        .filter(|typed| !typed.is_whitespace() && *typed != '-')
        .collect();
    let whole = code.len() == CODE_DIGITS && code.bytes().all(|digit| digit.is_ascii_digit());
    whole.then_some(code)
}

fn refused(refusal: AppleMusicRefusal) -> Notice {
    let said = match refusal {
        AppleMusicRefusal::WrongPassword => words::settings_apple_music::wrong_password(),
        AppleMusicRefusal::WrongCode => words::settings_apple_music::wrong_code(),
        AppleMusicRefusal::Locked => words::settings_apple_music::locked(),
        AppleMusicRefusal::Busy => words::settings_apple_music::busy(),
        AppleMusicRefusal::Unreached => words::settings_apple_music::unreached(),
        AppleMusicRefusal::NotKept => words::settings_apple_music::not_kept(),
        AppleMusicRefusal::Failed => words::settings_apple_music::failed(),
    };
    Notice::Trouble(said.to_owned())
}

fn where_it_went(sent: &AppleMusicCode) -> String {
    match sent {
        AppleMusicCode::ToTrustedDevices => {
            words::settings_apple_music::code_on_your_devices().to_owned()
        }

        AppleMusicCode::Texted(Some(number)) => {
            words::settings_apple_music::code_texted_to(number.as_str())
        }

        AppleMusicCode::Texted(None) => words::settings_apple_music::code_texted().to_owned(),
    }
}

impl RootView {
    fn apple_music_field(&self, named: AppleMusicField, cx: &App) -> Entity<Field> {
        self.settings_fields.read(cx).apple_music[named.nth()].clone()
    }

    fn apple_music_typed(&self, named: AppleMusicField, cx: &App) -> String {
        self.apple_music_field(named, cx).read(cx).text().to_owned()
    }

    fn empty_the_apple_music_field(&self, named: AppleMusicField, cx: &mut Context<Self>) {
        self.apple_music_field(named, cx)
            .update(cx, |field, cx| field.hold(String::new(), cx));
    }

    fn apple_music_step(&self, cx: &App) -> Step {
        self.settings_pane
            .read(cx)
            .accounts
            .apple_music
            .step
            .clone()
    }

    fn stand_at_the_apple_music_step(&self, step: Step, cx: &mut Context<Self>) {
        self.settings_pane
            .update(cx, |pane, _| pane.accounts.apple_music.step = step);
        cx.notify();
    }

    pub(crate) fn apple_music_given(
        &mut self,
        named: AppleMusicField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match named {
            AppleMusicField::AppleId => self
                .apple_music_field(AppleMusicField::Password, cx)
                .update(cx, |field, cx| field.take_focus(window, cx)),
            AppleMusicField::Password => self.sign_in_to_apple_music(window, cx),
            AppleMusicField::Code => self.verify_the_apple_music_code(window, cx),
        }
    }

    fn sign_in_to_apple_music(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.apple_music_step(cx) != Step::Idle {
            return;
        }

        let apple_id = self
            .apple_music_typed(AppleMusicField::AppleId, cx)
            .trim()
            .to_owned();
        let password = self.apple_music_typed(AppleMusicField::Password, cx);

        if apple_id.is_empty() || password.is_empty() {
            let said = words::settings_apple_music::both_are_needed().to_owned();

            self.report(Notice::Noted(said), cx);
            return;
        }

        self.ask_apple(
            Step::SigningIn,
            move |apple| apple.begun(&apple_id, &password),
            window,
            cx,
        );
    }

    fn verify_the_apple_music_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Code { sent, asking: None } = self.apple_music_step(cx) else {
            return;
        };
        let Some(code) = code_in(&self.apple_music_typed(AppleMusicField::Code, cx)) else {
            let said = words::settings_apple_music::six_digits_are_needed().to_owned();

            self.report(Notice::Noted(said), cx);
            return;
        };

        self.ask_apple(
            Step::Code {
                sent,
                asking: Some(Asking::Verifying),
            },
            move |apple| apple.verified(&code),
            window,
            cx,
        );
    }

    fn have_the_apple_music_code_texted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Code { sent, asking: None } = self.apple_music_step(cx) else {
            return;
        };

        self.ask_apple(
            Step::Code {
                sent,
                asking: Some(Asking::Texting),
            },
            |apple| apple.texted(),
            window,
            cx,
        );
    }

    fn ask_apple(
        &mut self,
        meanwhile: Step,
        asks: impl FnOnce(&dyn SignsInToAppleMusic) -> AppleMusicAnswer + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = cx.global::<ResonateApp>();
        let Some(apple) = app.signs_in_to_apple_music.clone() else {
            return;
        };

        if !app.online.enabled {
            let said = words::settings_apple_music::online_is_off().to_owned();

            self.report(Notice::Noted(said), cx);
            return;
        }

        self.stand_at_the_apple_music_step(meanwhile, cx);
        window.focus(&self.focus, cx);

        let task = cx.spawn(async move |this, cx| {
            let answered = cx
                .background_executor()
                .spawn(async move { asks(apple.as_ref()) })
                .await;
            let told = this.update(cx, |this, cx| this.apple_answered(answered, cx));
            let _ = told;
        });

        self.settings_pane
            .update(cx, |pane, _| pane.accounts.apple_music.task = task);
    }

    fn apple_answered(&mut self, answered: AppleMusicAnswer, cx: &mut Context<Self>) {
        match answered {
            AppleMusicAnswer::SignedIn { session } => {
                for named in AppleMusicField::ALL {
                    self.empty_the_apple_music_field(named, cx);
                }

                self.stand_at_the_apple_music_step(Step::Idle, cx);
                self.hold_the_apple_music_session(session, cx);

                let said = words::settings_apple_music::signed_in().to_owned();

                self.report(Notice::Done(said), cx);
            }

            AppleMusicAnswer::CodeSent(sent) => {
                self.empty_the_apple_music_field(AppleMusicField::Password, cx);
                self.empty_the_apple_music_field(AppleMusicField::Code, cx);
                self.stand_at_the_apple_music_step(Step::Code { sent, asking: None }, cx);
            }

            AppleMusicAnswer::Refused(refusal) => {
                let standing = match self.apple_music_step(cx) {
                    Step::Code { sent, .. } if refusal.leaves_the_code_standing() => {
                        Step::Code { sent, asking: None }
                    }

                    Step::Code { .. } | Step::SigningIn | Step::Idle => Step::Idle,
                };

                self.empty_the_apple_music_field(AppleMusicField::Code, cx);
                self.stand_at_the_apple_music_step(standing, cx);
                self.report(refused(refusal), cx);
            }
        }
    }

    fn give_up_on_the_apple_music_code(&mut self, cx: &mut Context<Self>) {
        if let Some(apple) = cx.global::<ResonateApp>().signs_in_to_apple_music.clone() {
            apple.gave_up();
        }

        self.empty_the_apple_music_field(AppleMusicField::Code, cx);
        self.stand_at_the_apple_music_step(Step::Idle, cx);
    }

    fn hold_the_apple_music_session(&mut self, session: String, cx: &mut Context<Self>) {
        cx.update_global::<ResonateApp, _>(|global, _| {
            global.online.apple_music_session.clone_from(&session);
        });
        self.store(&Setting::AppleMusicSession(session), cx);
        self.the_sources_moved(cx);
        cx.notify();
    }

    pub(super) fn sign_out_of_apple_music(&mut self, cx: &mut Context<Self>) {
        let app = cx.global::<ResonateApp>();
        let leaving = app.online.apple_music_session.clone();
        let apple = app.signs_in_to_apple_music.clone();

        if leaving.trim().is_empty() {
            return;
        }

        self.hold_the_apple_music_session(String::new(), cx);

        let Some(apple) = apple else {
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let gone = cx
                .background_executor()
                .spawn({
                    let apple = Arc::clone(&apple);
                    async move { apple.signed_out(&leaving) }
                })
                .await;
            let said = if gone {
                Notice::Done(words::settings_apple_music::signed_out().to_owned())
            } else {
                Notice::Trouble(words::settings_apple_music::sign_out_failed().to_owned())
            };
            let told = this.update(cx, |this, cx| this.report(said, cx));
            let _ = told;
        });

        task.detach();
    }

    fn apple_music_row(&self, named: AppleMusicField, cx: &mut Context<Self>) -> Div {
        kit::field(
            named.label(),
            self.text_field(
                named.id(),
                &self.apple_music_field(named, cx),
                |this, window, cx| this.leave_the_account(window, cx),
                cx,
            ),
        )
    }

    fn apple_music_code_rows(
        &self,
        sent: &AppleMusicCode,
        asking: Option<Asking>,
        reachable: bool,
        cx: &mut Context<Self>,
    ) -> Rows {
        let busy = asking.is_some();
        let verifying = if asking == Some(Asking::Verifying) {
            words::settings_apple_music::verifying_label()
        } else {
            words::settings_apple_music::verify_label()
        };
        let texting = if asking == Some(Asking::Texting) {
            words::settings_apple_music::texting_label()
        } else {
            words::settings_apple_music::text_label()
        };

        kit::rows()
            .child(note(where_it_went(sent)))
            .child(self.apple_music_row(AppleMusicField::Code, cx))
            .child(
                kit::action_row()
                    .child(action(
                        "apple-music-verify",
                        verifying,
                        Icon::Link,
                        busy || !reachable,
                        |this, window, cx| this.verify_the_apple_music_code(window, cx),
                        self,
                        cx,
                    ))
                    .child(action(
                        "apple-music-text-a-code",
                        texting,
                        Icon::Link,
                        busy || !reachable,
                        |this, window, cx| this.have_the_apple_music_code_texted(window, cx),
                        self,
                        cx,
                    ))
                    .child(action(
                        "apple-music-cancel",
                        words::settings_apple_music::cancel(),
                        Icon::Close,
                        busy,
                        |this, _, cx| this.give_up_on_the_apple_music_code(cx),
                        self,
                        cx,
                    )),
            )
    }

    pub(super) fn apple_music_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let app = cx.global::<ResonateApp>();
        let reachable = app.signs_in_to_apple_music.is_some() && app.online.enabled;
        let signed_in = !app.online.apple_music_session.trim().is_empty();

        if signed_in {
            let body = kit::rows()
                .child(reading(
                    words::settings_apple_music::account(),
                    words::settings_apple_music::signed_in(),
                ))
                .child(kit::action_row().child(action(
                    "apple-music-sign-out",
                    words::settings_apple_music::sign_out_label(),
                    Icon::Close,
                    false,
                    |this, _, cx| this.sign_out_of_apple_music(cx),
                    self,
                    cx,
                )));

            return self
                .with_the_roles_of(Group::AppleMusic, body, cx)
                .note(words::settings_apple_music::account_note());
        }

        let step = self.apple_music_step(cx);

        if let Step::Code { sent, asking } = &step {
            return self.apple_music_code_rows(sent, *asking, reachable, cx);
        }

        let signing_in = step == Step::SigningIn;
        let label = if signing_in {
            words::settings_apple_music::signing_in_label()
        } else {
            words::settings_apple_music::sign_in_label()
        };

        let body = kit::rows()
            .child(self.apple_music_row(AppleMusicField::AppleId, cx))
            .child(self.apple_music_row(AppleMusicField::Password, cx))
            .child(kit::action_row().child(action(
                "apple-music-sign-in",
                label,
                Icon::Link,
                signing_in || !reachable,
                |this, window, cx| this.sign_in_to_apple_music(window, cx),
                self,
                cx,
            )));
        self.with_the_roles_of(Group::AppleMusic, body, cx)
            .note(words::settings_apple_music::account_note())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_six_digits_however_it_is_spaced() {
        assert_eq!(code_in(" 123 456 ").as_deref(), Some("123456"));
        assert_eq!(code_in("123-456").as_deref(), Some("123456"));
        assert_eq!(code_in("12345"), None);
        assert_eq!(code_in("12345a"), None);
        assert_eq!(code_in(""), None);
    }
}
