use gpui::{App, Context, Entity, ParentElement as _, UpdateGlobal as _, Window};

use crate::{
    Notice, ResonateApp, Setting,
    views::{field::Field, kit, root::RootView, settings::Rows},
    words,
};

impl RootView {
    fn torbox_field(&self, cx: &App) -> Entity<Field> {
        self.settings_fields.read(cx).torbox.clone()
    }

    fn keep_the_torbox_key(&mut self, given: String, cx: &mut Context<Self>) {
        self.torbox_field(cx)
            .update(cx, |field, cx| field.hold(given.clone(), cx));
        ResonateApp::update_global(cx, |global, _| global.online.torbox_key = given.clone());

        self.store(&Setting::TorboxKey(given), cx);
        self.the_sources_moved(cx);
    }

    pub(crate) fn torbox_key_given(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let given = self.torbox_field(cx).read(cx).text().trim().to_owned();
        let said = if given.is_empty() {
            words::settings_torbox::no_longer_asked()
        } else {
            words::settings_torbox::asked_from_now_on()
        };

        self.keep_the_torbox_key(given, cx);
        self.report(Notice::Done(said.to_owned()), cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn give_what_is_typed_of_the_torbox_key(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let field = self.torbox_field(cx);
        let field = field.read(cx);
        let typed_apart = field.is_focused(window)
            && field.text().trim() != cx.global::<ResonateApp>().online.torbox_key;

        if typed_apart {
            self.torbox_key_given(window, cx);
        }
        typed_apart
    }

    pub(super) fn put_back_the_torbox_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = cx.global::<ResonateApp>().online.torbox_key.clone();
        let field = self.torbox_field(cx);

        if field.read(cx).is_focused(window) {
            field.update(cx, |field, cx| field.hold(stored, cx));
        }
    }

    pub(crate) fn forget_the_torbox_key(&mut self, cx: &mut Context<Self>) {
        self.keep_the_torbox_key(String::new(), cx);
    }

    pub(super) fn torbox_group(&mut self, cx: &mut Context<Self>) -> Rows {
        kit::rows()
            .child(kit::field(
                words::settings_torbox::api_key(),
                self.text_field(
                    "torbox-key",
                    &self.torbox_field(cx),
                    |this, window, cx| this.leave_the_account(window, cx),
                    cx,
                ),
            ))
            .note(words::settings_torbox::torbox_note())
    }
}
