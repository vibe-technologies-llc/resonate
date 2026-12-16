use gpui::{
    AbsoluteLength, AlignSelf, Anchor, Bounds, DefiniteLength, FlexDirection, Length, Pixels,
    Point, Styled, TextAlign,
};
use unicode_bidi::Direction;

pub(crate) fn right_to_left() -> bool {
    resonate_words::spoken().is_right_to_left()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}

impl Side {
    pub(crate) fn start() -> Self {
        if right_to_left() {
            Self::Right
        } else {
            Self::Left
        }
    }

    pub(crate) fn end() -> Self {
        Self::start().across()
    }

    pub(crate) fn reading_from(text: &str) -> Self {
        match unicode_bidi::get_base_direction(text) {
            Direction::Ltr => Self::Left,
            Direction::Rtl => Self::Right,
            Direction::Mixed => Self::start(),
        }
    }

    pub(crate) const fn across(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

pub(crate) fn opening_corner() -> Anchor {
    match Side::start() {
        Side::Left => Anchor::TopLeft,
        Side::Right => Anchor::TopRight,
    }
}

pub(crate) fn foot_at_the_start(bounds: Bounds<Pixels>) -> Point<Pixels> {
    match Side::start() {
        Side::Left => bounds.bottom_left(),
        Side::Right => bounds.bottom_right(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrow {
    Left,
    Right,
}

impl Arrow {
    pub(crate) fn onward(self) -> bool {
        (self == Self::Right) != right_to_left()
    }

    pub(crate) fn step(self) -> i32 {
        if self.onward() { 1 } else { -1 }
    }
}

pub(crate) trait Reading: Styled + Sized {
    fn flex_in_reading_order(self) -> Self {
        self.flex().in_reading_order()
    }

    fn in_reading_order(mut self) -> Self {
        let direction = &mut self.style().flex_direction;

        if right_to_left() && matches!(direction, None | Some(FlexDirection::Row)) {
            *direction = Some(FlexDirection::RowReverse);
        }
        self
    }

    fn justify_at_the_end(self) -> Self {
        self.justify_on(Side::end())
    }

    fn justify_on(self, side: Side) -> Self {
        match side {
            Side::Left => self.justify_start(),
            Side::Right => self.justify_end(),
        }
    }

    fn items_at_the_start(self) -> Self {
        self.items_on(Side::start())
    }

    fn items_on(self, side: Side) -> Self {
        match side {
            Side::Left => self.items_start(),
            Side::Right => self.items_end(),
        }
    }

    fn self_at_the_start(mut self) -> Self {
        self.style().align_self = Some(match Side::start() {
            Side::Left => AlignSelf::FlexStart,
            Side::Right => AlignSelf::FlexEnd,
        });
        self
    }

    fn start_padding(self, length: impl Into<DefiniteLength>) -> Self {
        self.padding_on(Side::start(), length)
    }

    fn end_padding(self, length: impl Into<DefiniteLength>) -> Self {
        self.padding_on(Side::end(), length)
    }

    fn padding_on(self, side: Side, length: impl Into<DefiniteLength>) -> Self {
        let length: DefiniteLength = length.into();

        match side {
            Side::Left => self.pl(length),
            Side::Right => self.pr(length),
        }
    }

    fn start_margin(self, length: impl Into<Length>) -> Self {
        self.margin_on(Side::start(), length)
    }

    fn margin_on(self, side: Side, length: impl Into<Length>) -> Self {
        let length: Length = length.into();

        match side {
            Side::Left => self.ml(length),
            Side::Right => self.mr(length),
        }
    }

    fn inset_at_the_start(self, length: impl Into<Length>) -> Self {
        self.inset_on(Side::start(), length)
    }

    fn inset_at_the_end(self, length: impl Into<Length>) -> Self {
        self.inset_on(Side::end(), length)
    }

    fn inset_on(self, side: Side, length: impl Into<Length>) -> Self {
        let length: Length = length.into();

        match side {
            Side::Left => self.left(length),
            Side::Right => self.right(length),
        }
    }

    fn start_border(self, width: impl Into<AbsoluteLength>) -> Self {
        self.border_on(Side::start(), width)
    }

    fn end_border(self, width: impl Into<AbsoluteLength>) -> Self {
        self.border_on(Side::end(), width)
    }

    fn border_on(mut self, side: Side, width: impl Into<AbsoluteLength>) -> Self {
        let width = Some(width.into());
        let widths = &mut self.style().border_widths;

        match side {
            Side::Left => widths.left = width,
            Side::Right => widths.right = width,
        }
        self
    }

    fn text_at_the_start(self) -> Self {
        self.text_on(Side::start())
    }

    fn text_at_the_end(self) -> Self {
        self.text_on(Side::end())
    }

    fn text_on(self, side: Side) -> Self {
        self.text_align(match side {
            Side::Left => TextAlign::Left,
            Side::Right => TextAlign::Right,
        })
    }
}

impl<E: Styled> Reading for E {}

#[cfg(test)]
mod tests {
    use gpui::{Div, div, px};
    use resonate_words::Language;

    use super::*;

    fn direction_of(mut row: Div) -> Option<FlexDirection> {
        row.style().flex_direction
    }

    #[test]
    fn a_row_runs_from_the_right_when_the_language_spoken_reads_right_to_left() {
        resonate_words::speak(Language::English);

        let english = direction_of(div().flex_in_reading_order());

        resonate_words::speak(Language::Hebrew);

        let hebrew = direction_of(div().flex_in_reading_order());
        let column = direction_of(div().flex_col().flex_in_reading_order());
        let turned_later = direction_of(div().flex_in_reading_order().flex_col());

        assert_eq!(english, None);
        assert_eq!(hebrew, Some(FlexDirection::RowReverse));
        assert_eq!(column, Some(FlexDirection::Column));
        assert_eq!(turned_later, Some(FlexDirection::Column));
    }

    #[test]
    fn the_start_is_the_left_in_english_and_the_right_in_hebrew() {
        resonate_words::speak(Language::English);

        let mut english = div().start_padding(px(4.0)).inset_at_the_end(px(2.0));
        let english_side = Side::start();
        let english_arrow = Arrow::Right.onward();

        resonate_words::speak(Language::Hebrew);

        let mut hebrew = div().start_padding(px(4.0)).inset_at_the_end(px(2.0));
        let hebrew_side = Side::start();
        let hebrew_arrow = Arrow::Right.onward();

        assert_eq!(english_side, Side::Left);
        assert_eq!(hebrew_side, Side::Right);
        assert!(english_arrow);
        assert!(!hebrew_arrow);
        assert!(english.style().padding.left.is_some());
        assert!(english.style().inset.right.is_some());
        assert!(hebrew.style().padding.right.is_some());
        assert!(hebrew.style().inset.left.is_some());
    }

    #[test]
    fn a_line_reads_from_the_side_its_first_strong_letter_reads_from() {
        resonate_words::speak(Language::English);

        let unlettered_in_english = Side::reading_from("1 2 3");

        resonate_words::speak(Language::Hebrew);

        let latin = Side::reading_from("Live at תל אביב");
        let hebrew = Side::reading_from("שיר השירים by Noa");
        let unlettered_in_hebrew = Side::reading_from("1 2 3");

        assert_eq!(latin, Side::Left);
        assert_eq!(hebrew, Side::Right);
        assert_eq!(unlettered_in_english, Side::Left);
        assert_eq!(unlettered_in_hebrew, Side::Right);
    }
}
