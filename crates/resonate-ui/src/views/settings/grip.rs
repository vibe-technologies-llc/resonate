use std::{cell::Cell, rc::Rc};

use gpui::Task;

use crate::views::settings::curve::{HeldBand, Plotted};

pub(crate) struct CurveGrip {
    held_band: Option<HeldBand>,
    plotted: Rc<Cell<Plotted>>,
    retuning: Task<()>,
    untold: Option<bool>,
}

impl Default for CurveGrip {
    fn default() -> Self {
        Self {
            held_band: None,
            plotted: Rc::default(),
            retuning: Task::ready(()),
            untold: None,
        }
    }
}

impl CurveGrip {
    pub(crate) const fn held(&self) -> Option<HeldBand> {
        self.held_band
    }

    pub(super) const fn hold(&mut self, held: HeldBand) {
        self.held_band = Some(held);
    }

    pub(super) const fn let_go(&mut self) -> bool {
        self.held_band.take().is_some()
    }

    pub(crate) fn plotted(&self) -> Plotted {
        self.plotted.get()
    }

    pub(super) fn plotted_as(&self) -> Rc<Cell<Plotted>> {
        Rc::clone(&self.plotted)
    }

    pub(super) const fn held_back_while_paced(&mut self) -> bool {
        match self.untold.as_mut() {
            Some(untold) => {
                *untold = true;
                true
            }

            None => false,
        }
    }

    pub(super) fn paced_by(&mut self, retuning: Task<()>) {
        self.untold = Some(false);
        self.retuning = retuning;
    }

    pub(super) const fn pace_ended_with_a_move_untold(&mut self) -> bool {
        matches!(self.untold.take(), Some(true))
    }
}
