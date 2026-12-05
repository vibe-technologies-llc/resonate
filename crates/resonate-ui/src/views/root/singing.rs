use gpui::Context;
use resonate_engine::Command;

use super::RootView;
use crate::Setting;

impl RootView {
    pub(crate) fn set_sing_along(&mut self, on: bool, cx: &mut Context<Self>) {
        let zone = self.zone_acted_on(cx);

        self.send(Command::SetSingAlong(on), cx);
        self.store_for(zone, &Setting::SingAlong(on), cx);
    }
}
