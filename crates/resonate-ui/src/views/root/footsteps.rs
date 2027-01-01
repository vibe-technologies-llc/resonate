use gpui::SharedString;

use super::{LeftAt, Pane, in_front_of};
use crate::{Selection, views::search::SearchShows};

const WAYS_BACK: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wayback {
    pub(super) pane: Pane,
    pub(super) selection: Selection,
    pub(super) shows: SearchShows,
    pub(super) at: LeftAt,
    pub(super) named: SharedString,
    pub(super) left_by: Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaving {
    ByALink,
    ByATab,
}

#[derive(Default)]
pub(crate) struct Footsteps {
    came_from: Vec<Wayback>,
    goes_forward: Vec<Wayback>,
}

fn kept(steps: &mut Vec<Wayback>, wayback: Wayback) {
    if steps.len() == WAYS_BACK {
        steps.remove(0);
    }

    steps.push(wayback);
}

impl Footsteps {
    pub(super) fn stepped_from(&mut self, leaving: Wayback) {
        kept(&mut self.came_from, leaving);
        self.goes_forward.clear();
    }

    pub(super) fn forget(&mut self) {
        self.came_from.clear();
        self.goes_forward.clear();
    }

    pub(super) fn forget_the_way_forward(&mut self) {
        self.goes_forward.clear();
    }

    pub(super) fn can_go_back(&self) -> bool {
        !self.came_from.is_empty()
    }

    pub(super) fn can_go_forward(&self) -> bool {
        !self.goes_forward.is_empty()
    }

    pub(super) fn back(&mut self, current: Wayback) -> Option<Wayback> {
        let back = self.came_from.pop()?;

        kept(&mut self.goes_forward, current);
        Some(back)
    }

    pub(super) fn forward(&mut self, current: Wayback) -> Option<Wayback> {
        let forward = self.goes_forward.pop()?;

        kept(&mut self.came_from, current);
        Some(forward)
    }

    pub(super) fn back_to(&mut self, at: usize, current: Wayback) -> Wayback {
        let back = self.came_from.remove(at);

        kept(&mut self.goes_forward, current);
        back
    }

    pub(super) fn step(&self, at: usize) -> &Wayback {
        &self.came_from[at]
    }

    pub(super) fn way_back_within(&self, standing: (Pane, Selection)) -> Option<usize> {
        let category = in_front_of(standing.0, standing.1);
        let mut crossed_a_tab = false;

        for (at, back) in self.came_from.iter().enumerate().rev() {
            if (back.pane, back.selection) == standing {
                continue;
            }

            let under_it = in_front_of(back.pane, back.selection) == category;

            if under_it || (!crossed_a_tab && back.left_by == Leaving::ByALink) {
                return Some(at);
            }

            crossed_a_tab |= back.left_by == Leaving::ByATab;
        }
        None
    }
}
