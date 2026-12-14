use gpui::{Bounds, Pixels, Point, ScrollHandle, point, px, size};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scrolling {
    pub(crate) viewport: Bounds<Pixels>,
    pub(crate) content: Bounds<Pixels>,
}

impl Scrolling {
    pub(crate) fn of(handle: &ScrollHandle) -> Self {
        let viewport = handle.bounds();
        let offset = handle.offset();
        let furthest = handle.max_offset();

        Self {
            viewport,
            content: Bounds::new(
                point(viewport.origin.x + offset.x, viewport.origin.y + offset.y),
                size(
                    viewport.size.width + furthest.x.abs(),
                    viewport.size.height + furthest.y.abs(),
                ),
            ),
        }
    }

    pub(crate) fn hides(&self, at: Point<Pixels>) -> bool {
        self.content.contains(&at) && !self.viewport.contains(&at)
    }

    pub(crate) fn nudge_towards(&self, at: Point<Pixels>) -> Point<Pixels> {
        let step = |at: Pixels, from: Pixels, to: Pixels| {
            if at > to {
                px(-1.0)
            } else if at < from {
                px(1.0)
            } else {
                px(0.0)
            }
        };

        point(
            step(at.x, self.viewport.left(), self.viewport.right()),
            step(at.y, self.viewport.top(), self.viewport.bottom()),
        )
    }
}

#[derive(Debug, PartialEq, Error)]
pub(crate) enum OutOfReach {
    #[error(
        "{selector} is drawn at {bounds:?} and would be pressed at {at:?}, outside the window {window:?}"
    )]
    OutsideTheWindow {
        selector: &'static str,
        bounds: Bounds<Pixels>,
        at: Point<Pixels>,
        window: Bounds<Pixels>,
    },
    #[error(
        "{selector} is drawn at {bounds:?} and would be pressed at {at:?}, outside the {viewport:?} a scrolling container shows of its {content:?}; scroll it into reach first"
    )]
    ScrolledOut {
        selector: &'static str,
        bounds: Bounds<Pixels>,
        at: Point<Pixels>,
        viewport: Bounds<Pixels>,
        content: Bounds<Pixels>,
    },
}

pub(crate) fn pressed_at(
    selector: &'static str,
    bounds: Bounds<Pixels>,
    window: Bounds<Pixels>,
    scrolling: &[Scrolling],
) -> Result<Point<Pixels>, OutOfReach> {
    let at = bounds.center();

    if !window.contains(&at) {
        return Err(OutOfReach::OutsideTheWindow {
            selector,
            bounds,
            at,
            window,
        });
    }

    match scrolling.iter().find(|held| held.hides(at)) {
        Some(held) => Err(OutOfReach::ScrolledOut {
            selector,
            bounds,
            at,
            viewport: held.viewport,
            content: held.content,
        }),
        None => Ok(at),
    }
}

#[cfg(test)]
mod tests {
    use gpui::px;

    use super::*;

    fn rectangle(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    fn window() -> Bounds<Pixels> {
        rectangle(0.0, 0.0, 1_000.0, 800.0)
    }

    fn pane_scrolled_by(offset: f32) -> Scrolling {
        Scrolling {
            viewport: rectangle(200.0, 100.0, 600.0, 500.0),
            content: rectangle(200.0, 100.0 - offset, 600.0, 1_500.0),
        }
    }

    #[test]
    fn a_press_inside_the_window_and_the_pane_lands_on_the_centre() {
        let bounds = rectangle(300.0, 200.0, 100.0, 40.0);

        assert_eq!(
            pressed_at("switch", bounds, window(), &[pane_scrolled_by(0.0)]),
            Ok(bounds.center())
        );
    }

    #[test]
    fn a_press_beyond_the_window_is_refused_naming_the_selector_and_both_rectangles() {
        let bounds = rectangle(300.0, 900.0, 100.0, 40.0);

        let refused = pressed_at("switch", bounds, window(), &[]).unwrap_err();

        assert_eq!(
            refused,
            OutOfReach::OutsideTheWindow {
                selector: "switch",
                bounds,
                at: bounds.center(),
                window: window(),
            }
        );

        let said = refused.to_string();

        assert!(said.contains("switch"));
        assert!(said.contains("1000"));
        assert!(said.contains("900"));
    }

    #[test]
    fn a_press_below_what_a_pane_shows_of_its_content_is_refused_naming_the_selector_and_both_rectangles()
     {
        let pane = pane_scrolled_by(0.0);
        let bounds = rectangle(300.0, 650.0, 100.0, 40.0);

        let refused = pressed_at("switch", bounds, window(), &[pane]).unwrap_err();

        assert_eq!(
            refused,
            OutOfReach::ScrolledOut {
                selector: "switch",
                bounds,
                at: bounds.center(),
                viewport: pane.viewport,
                content: pane.content,
            }
        );
        assert!(refused.to_string().contains("switch"));
    }

    #[test]
    fn a_press_above_what_a_pane_shows_after_scrolling_is_refused() {
        let pane = pane_scrolled_by(400.0);
        let bounds = rectangle(300.0, 20.0, 100.0, 40.0);

        assert!(matches!(
            pressed_at("switch", bounds, window(), &[pane]),
            Err(OutOfReach::ScrolledOut { .. })
        ));
    }

    #[test]
    fn a_press_beside_the_pane_on_a_bar_beneath_it_is_not_taken_for_scrolled_out_content() {
        let bar = rectangle(300.0, 700.0, 100.0, 40.0);
        let pane = Scrolling {
            viewport: rectangle(200.0, 100.0, 600.0, 500.0),
            content: rectangle(200.0, 100.0, 600.0, 550.0),
        };

        assert_eq!(pressed_at("play", bar, window(), &[pane]), Ok(bar.center()));
    }

    #[test]
    fn a_nudge_goes_the_way_the_pane_must_scroll_to_bring_the_point_in() {
        let pane = pane_scrolled_by(0.0);

        assert_eq!(
            pane.nudge_towards(point(px(300.0), px(650.0))),
            point(px(0.0), px(-1.0))
        );
        assert_eq!(
            pane.nudge_towards(point(px(300.0), px(50.0))),
            point(px(0.0), px(1.0))
        );
        assert_eq!(
            pane.nudge_towards(point(px(900.0), px(300.0))),
            point(px(-1.0), px(0.0))
        );
        assert_eq!(
            pane.nudge_towards(point(px(300.0), px(300.0))),
            point(px(0.0), px(0.0))
        );
    }

    #[test]
    fn a_pane_scrolled_to_the_end_reaches_what_was_below() {
        let pane = Scrolling {
            viewport: rectangle(200.0, 100.0, 600.0, 500.0),
            content: rectangle(200.0, -900.0, 600.0, 1_500.0),
        };
        let bounds = rectangle(300.0, 540.0, 100.0, 40.0);

        assert_eq!(
            pressed_at("switch", bounds, window(), &[pane]),
            Ok(bounds.center())
        );
    }
}
