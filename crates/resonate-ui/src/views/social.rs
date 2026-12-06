use gpui::Task;
use resonate_core::PlaylistId;

use crate::{
    settings::ListOffered,
    views::{sharing::Sharing, wrapped::Deck},
};

#[derive(Default)]
pub(crate) struct Social {
    pub(crate) wrapped: Option<Deck>,
    pub(crate) reading_wrapped: Option<Task<()>>,
    pub(crate) reminding: Option<Task<()>>,
    pub(crate) sharing: Option<Sharing>,
    pub(crate) shared_lists: Vec<(PlaylistId, bool)>,
    pub(crate) reading_the_shares: Option<Task<()>>,
    pub(crate) party_offered: Option<String>,
    pub(crate) list_offered: Option<ListOffered>,
}

impl Social {
    pub(crate) fn shared_as(&self, playlist: PlaylistId) -> Option<bool> {
        self.shared_lists
            .iter()
            .find(|(shared, _)| *shared == playlist)
            .map(|(_, editable)| *editable)
    }
}
