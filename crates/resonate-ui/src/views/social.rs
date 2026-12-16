use gpui::{ScrollHandle, Task, point, px};
use resonate_core::PlaylistId;

use crate::{
    settings::ListOffered,
    views::{sharing::Sharing, wrapped::Deck},
};

#[derive(Default)]
pub(crate) struct Social {
    pub(crate) wrapped: Option<Deck>,
    pub(crate) slide_scroll: ScrollHandle,
    pub(crate) reading_wrapped: Option<Task<()>>,
    pub(crate) reminding: Option<Task<()>>,
    pub(crate) sharing: Option<Sharing>,
    pub(crate) sharing_scroll: ScrollHandle,
    pub(crate) shared_lists: Vec<(PlaylistId, bool)>,
    pub(crate) reading_the_shares: Option<Task<()>>,
    pub(crate) party_offered: Option<String>,
    pub(crate) list_offered: Option<ListOffered>,
}

impl Social {
    pub(crate) fn show_the_deck(&mut self, deck: Deck) {
        self.rewind_the_slide();
        self.wrapped = Some(deck);
    }

    pub(crate) fn put_the_deck_away(&mut self) {
        self.rewind_the_slide();
        self.wrapped = None;
        self.reading_wrapped = None;
    }

    pub(crate) fn rewind_the_slide(&self) {
        rewind(&self.slide_scroll);
    }

    pub(crate) fn show_the_sharing(&mut self, sharing: Sharing) {
        rewind(&self.sharing_scroll);
        self.sharing = Some(sharing);
    }

    pub(crate) fn put_the_sharing_away(&mut self) {
        rewind(&self.sharing_scroll);
        self.sharing = None;
        self.reading_the_shares = None;
    }

    #[cfg(test)]
    pub(crate) fn scrolling(&self) -> Vec<(&'static str, ScrollHandle)> {
        vec![
            ("wrapped-slide-body", self.slide_scroll.clone()),
            ("sharing-sheet", self.sharing_scroll.clone()),
        ]
    }

    pub(crate) fn shared_as(&self, playlist: PlaylistId) -> Option<bool> {
        self.shared_lists
            .iter()
            .find(|(shared, _)| *shared == playlist)
            .map(|(_, editable)| *editable)
    }
}

fn rewind(scroll: &ScrollHandle) {
    scroll.set_offset(point(px(0.0), px(0.0)));
}
