use std::mem;

use super::{LeftAt, Pane};

#[derive(Default)]
pub(crate) struct Searched {
    left_for_the_search: Option<(Pane, LeftAt)>,
    waiting_for_the_results: bool,
}

impl Searched {
    pub(super) const fn begun_over(&mut self, left: Option<(Pane, LeftAt)>) {
        self.left_for_the_search = left;
    }

    pub(super) const fn where_it_began(&mut self) -> Option<(Pane, LeftAt)> {
        self.left_for_the_search.take()
    }

    pub(super) const fn wait_for_the_results(&mut self) {
        self.waiting_for_the_results = true;
    }

    pub(super) const fn stop_waiting(&mut self) {
        self.waiting_for_the_results = false;
    }

    pub(super) const fn waited_for_the_results(&mut self) -> bool {
        mem::replace(&mut self.waiting_for_the_results, false)
    }
}
