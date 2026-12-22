use std::{cell::RefCell, iter, ops::Range, rc::Rc};

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, HighlightStyle,
    InspectorElementId, IntoElement, LayoutId, LineLayout, Pixels, Point, ShapedLine, SharedString,
    Size, Style, StyledText, TextAlign, TextRun, TextStyle, WhiteSpace, Window, point, size,
};
use icu_segmenter::{LineSegmenter, options::LineBreakOptions};
use unicode_bidi::{BidiClass, Direction};
use unicode_segmentation::UnicodeSegmentation;

use super::Side;

const LEFT_TO_RIGHT_MARK: char = '\u{200E}';

const RIGHT_TO_LEFT_MARK: char = '\u{200F}';

const LEFT_TO_RIGHT_ISOLATE: char = '\u{2066}';

const RIGHT_TO_LEFT_ISOLATE: char = '\u{2067}';

pub(crate) type Highlight = (Range<usize>, HighlightStyle);

pub(crate) fn paragraph(text: impl Into<SharedString>) -> AnyElement {
    let text = text.into();

    if reads_right_to_left_anywhere(&text) {
        Paragraph::of(text, Rc::from([])).into_any_element()
    } else {
        text.into_any_element()
    }
}

pub(crate) fn highlighted(
    text: impl Into<SharedString>,
    highlights: impl IntoIterator<Item = Highlight>,
) -> AnyElement {
    let text = text.into();
    let highlights: Rc<[Highlight]> = highlights.into_iter().collect();

    if reads_right_to_left_anywhere(&text) {
        Paragraph::of(text, highlights).into_any_element()
    } else {
        StyledText::new(text)
            .with_highlights(highlights.iter().cloned())
            .into_any_element()
    }
}

fn reads_right_to_left_anywhere(text: &str) -> bool {
    text.chars().any(|letter| {
        matches!(
            unicode_bidi::bidi_class(letter),
            BidiClass::R | BidiClass::AL | BidiClass::RLE | BidiClass::RLO | BidiClass::RLI
        )
    })
}

struct Paragraph {
    text: SharedString,
    highlights: Rc<[Highlight]>,
    whole: StyledText,
}

impl Paragraph {
    fn of(text: SharedString, highlights: Rc<[Highlight]>) -> Self {
        let whole = StyledText::new(text.clone());
        let whole = if highlights.is_empty() {
            whole
        } else {
            whole.with_highlights(highlights.iter().cloned())
        };

        Self {
            text,
            highlights,
            whole,
        }
    }
}

enum Drawing {
    Broken(Rc<Laying>),
    Whole,
}

fn is_cut_short(style: &TextStyle) -> bool {
    style.text_overflow.is_some() || style.line_clamp.is_some()
}

impl Element for Paragraph {
    type RequestLayoutState = Drawing;
    type PrepaintState = Option<Laid>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        if is_cut_short(&window.text_style()) {
            let (layout, ()) = self.whole.request_layout(id, inspector_id, window, cx);

            return (layout, Drawing::Whole);
        }

        let laying = Rc::new(Laying {
            text: self.text.clone(),
            highlights: Rc::clone(&self.highlights),
            look: Look::of(window),
            laid: RefCell::default(),
        });
        let measured = Rc::clone(&laying);

        let layout =
            window.request_measured_layout(Style::default(), move |known, available, window, _| {
                let offered = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
                });

                measured.laid(offered, window).size
            });

        (layout, Drawing::Broken(laying))
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        drawing: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        match drawing {
            Drawing::Broken(laying) => Some(laying.laid(Some(bounds.size.width), window)),

            Drawing::Whole => {
                self.whole
                    .prepaint(id, inspector_id, bounds, &mut (), window, cx);
                None
            }
        }
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        drawing: &mut Self::RequestLayoutState,
        laid: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (Drawing::Broken(laying), Some(laid)) = (&*drawing, laid.as_ref()) else {
            if let Drawing::Whole = drawing {
                self.whole
                    .paint(id, inspector_id, bounds, &mut (), &mut (), window, cx);
            }

            return;
        };

        let line_height = laying.look.line_height;
        let placed = laid.placed(bounds, window.text_style().text_align, line_height);

        for (line, origin) in laid.lines.iter().zip(&placed) {
            if let Err(error) =
                line.shaped
                    .paint(*origin, line_height, TextAlign::Left, None, window, cx)
            {
                tracing::warn!(%error, "a line of a paragraph could not be painted");
            }
        }

        #[cfg(all(test, not(target_os = "macos")))]
        drawn::keep(&self.text, bounds, laid, &placed, line_height);
    }
}

struct Look {
    style: TextStyle,
    font_size: Pixels,
    line_height: Pixels,
    wraps: bool,
}

impl Look {
    fn of(window: &Window) -> Self {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());

        let line_height = window.pixel_snap(
            style
                .line_height
                .to_pixels(font_size.into(), window.rem_size()),
        );

        Self {
            wraps: style.white_space == WhiteSpace::Normal,
            style,
            font_size,
            line_height,
        }
    }

    fn styled(&self, len: usize, highlights: &[Highlight]) -> Vec<Stretch> {
        let mut styled = Vec::with_capacity(highlights.len() * 2 + 1);
        let mut at = 0;

        for (range, highlight) in highlights {
            let lit = range.start.max(at)..range.end.min(len);

            if lit.is_empty() {
                continue;
            }

            if at < lit.start {
                styled.push(Stretch {
                    bytes: at..lit.start,
                    run: self.style.to_run(lit.start - at),
                });
            }

            styled.push(Stretch {
                run: self.style.clone().highlight(*highlight).to_run(lit.len()),
                bytes: lit.clone(),
            });
            at = lit.end;
        }

        if at < len {
            styled.push(Stretch {
                bytes: at..len,
                run: self.style.to_run(len - at),
            });
        }
        styled
    }

    fn runs_within(&self, styled: &[Stretch], bytes: Range<usize>, opened: usize) -> Vec<TextRun> {
        let mut runs = styled
            .iter()
            .filter_map(|styled| {
                let start = styled.bytes.start.max(bytes.start);
                let end = styled.bytes.end.min(bytes.end);

                (start < end).then(|| TextRun {
                    len: end - start,
                    ..styled.run.clone()
                })
            })
            .collect::<Vec<_>>();

        match runs.first_mut() {
            Some(first) => first.len += opened,
            None => runs.push(self.style.to_run(opened)),
        }
        runs
    }
}

struct Stretch {
    bytes: Range<usize>,
    run: TextRun,
}

struct Laying {
    text: SharedString,
    highlights: Rc<[Highlight]>,
    look: Look,
    laid: RefCell<Vec<Laid>>,
}

impl Laying {
    fn laid(&self, offered: Option<Pixels>, window: &Window) -> Laid {
        let within = offered.filter(|_| self.look.wraps);

        if let Some(laid) = self.laid.borrow().iter().find(|laid| laid.within == within) {
            return laid.clone();
        }

        let laid = self.lay(within, window);

        self.laid.borrow_mut().push(laid.clone());
        laid
    }

    fn lay(&self, within: Option<Pixels>, window: &Window) -> Laid {
        let mut lines = Vec::new();
        let styled = self.look.styled(self.text.len(), &self.highlights);
        let mut from = 0;

        for written in self.text.split('\n') {
            let shaped = window.text_system().layout_line(
                written,
                self.look.font_size,
                &self
                    .look
                    .runs_within(&styled, from..from + written.len(), 0),
                None,
            );
            let reaches = Reaches::of(&shaped, written.len());
            let broken = match within {
                Some(width) => broken_within(written, &reaches, width),
                None => iter::once(0..written.len()).collect(),
            };
            let laid_from = laid_from(written);

            for words in broken {
                let opening = opened(written, words.clone(), laid_from);
                let bytes = from + words.start..from + words.end;

                let runs = self.look.runs_within(&styled, bytes.clone(), opening.len());
                let said = opening.clone() + &written[words.clone()];

                let shaped = window.text_system().shape_line(
                    SharedString::from(said),
                    self.look.font_size,
                    &runs,
                    None,
                );

                lines.push(Line {
                    reach: reaches.across(words),
                    shaped,
                    #[cfg(all(test, not(target_os = "macos")))]
                    source: drawn::Source {
                        bytes,
                        opened: opening.len(),
                        runs,
                    },
                });
            }

            from += written.len() + 1;
        }

        let widest = lines
            .iter()
            .map(|line| line.reach.max(line.shaped.width))
            .fold(Pixels::ZERO, Pixels::max);

        Laid {
            within,
            size: size(widest.ceil(), self.look.line_height * lines.len() as f32),
            lines: Rc::from(lines),
        }
    }
}

#[derive(Clone)]
struct Laid {
    within: Option<Pixels>,
    size: Size<Pixels>,
    lines: Rc<[Line]>,
}

impl Laid {
    fn placed(
        &self,
        bounds: Bounds<Pixels>,
        align: TextAlign,
        line_height: Pixels,
    ) -> Vec<Point<Pixels>> {
        self.lines
            .iter()
            .enumerate()
            .map(|(below, line)| {
                let width = line.shaped.width;
                let left = match align {
                    TextAlign::Left => bounds.left(),
                    TextAlign::Center => bounds.left() + (bounds.size.width - width) / 2.0,
                    TextAlign::Right => bounds.right() - width,
                };

                point(left, bounds.top() + line_height * below as f32)
            })
            .collect()
    }
}

struct Line {
    reach: Pixels,
    shaped: ShapedLine,
    #[cfg(all(test, not(target_os = "macos")))]
    source: drawn::Source,
}

struct Reaches {
    before: Vec<Pixels>,
}

impl Reaches {
    fn of(shaped: &LineLayout, len: usize) -> Self {
        let mut glyphs = shaped
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .map(|glyph| (glyph.position.x, glyph.index))
            .collect::<Vec<_>>();

        glyphs.sort_by(|(left, _), (right, _)| f32::from(*left).total_cmp(&f32::from(*right)));

        let mut owned = vec![Pixels::ZERO; len + 1];

        for (at, (x, index)) in glyphs.iter().enumerate() {
            let next = glyphs.get(at + 1).map_or(shaped.width, |(next, _)| *next);

            owned[(*index).min(len)] += next - *x;
        }

        let before = iter::once(Pixels::ZERO)
            .chain(
                owned
                    .into_iter()
                    .take(len)
                    .scan(Pixels::ZERO, |sum, owned| {
                        *sum += owned;
                        Some(*sum)
                    }),
            )
            .collect();

        Self { before }
    }

    fn across(&self, words: Range<usize>) -> Pixels {
        self.before[words.end] - self.before[words.start]
    }
}

fn broken_within(written: &str, reaches: &Reaches, width: Pixels) -> Vec<Range<usize>> {
    let segmenter = LineSegmenter::new_for_non_complex_scripts(LineBreakOptions::default());

    let mut lines = Vec::new();
    let mut start = 0;
    let mut fitted = None;
    let mut opportunities = segmenter
        .segment_str(written)
        .filter(|at| *at > 0)
        .peekable();

    while let Some(&at) = opportunities.peek() {
        let words = start..trimmed(written, start, at);

        if reaches.across(words.clone()) <= width {
            fitted = Some(at);
            opportunities.next();
        } else if let Some(fit) = fitted.take() {
            lines.push(start..trimmed(written, start, fit));
            start = fit;
        } else {
            let cut = cut_within(written, words, reaches, width);

            lines.push(start..cut);
            start = cut;
        }
    }

    let rest = start..trimmed(written, start, written.len());

    if !rest.is_empty() || lines.is_empty() {
        lines.push(rest);
    }
    lines
}

fn trimmed(written: &str, start: usize, end: usize) -> usize {
    start + written[start..end].trim_end().len()
}

fn cut_within(written: &str, words: Range<usize>, reaches: &Reaches, width: Pixels) -> usize {
    let ends = written[words.clone()]
        .grapheme_indices(true)
        .map(|(at, grapheme)| words.start + at + grapheme.len());

    let mut cut = None;

    for end in ends {
        if cut.is_some() && reaches.across(words.start..end) > width {
            break;
        }

        cut = Some(end);
    }
    cut.unwrap_or(words.end)
}

fn laid_from(text: &str) -> Side {
    match unicode_bidi::get_base_direction(text) {
        Direction::Rtl => Side::Right,
        Direction::Ltr | Direction::Mixed => Side::Left,
    }
}

fn opened(written: &str, words: Range<usize>, paragraph: Side) -> String {
    let isolates = open_isolates(written, words.start)
        .into_iter()
        .map(|side| match side {
            Side::Left => LEFT_TO_RIGHT_ISOLATE,
            Side::Right => RIGHT_TO_LEFT_ISOLATE,
        })
        .collect::<String>();

    if laid_from(&(isolates.clone() + &written[words])) == paragraph {
        isolates
    } else {
        let mark = match paragraph {
            Side::Left => LEFT_TO_RIGHT_MARK,
            Side::Right => RIGHT_TO_LEFT_MARK,
        };

        String::from(mark) + &isolates
    }
}

fn open_isolates(written: &str, start: usize) -> Vec<Side> {
    let mut open = Vec::new();

    for (at, letter) in written[..start].char_indices() {
        match unicode_bidi::bidi_class(letter) {
            BidiClass::LRI => open.push(Side::Left),
            BidiClass::RLI => open.push(Side::Right),
            BidiClass::FSI => open.push(isolated_from(&written[at + letter.len_utf8()..])),

            BidiClass::PDI => {
                open.pop();
            }

            _ => {}
        }
    }
    open
}

fn isolated_from(within: &str) -> Side {
    let mut depth = 0_usize;

    for letter in within.chars() {
        match unicode_bidi::bidi_class(letter) {
            BidiClass::LRI | BidiClass::RLI | BidiClass::FSI => depth += 1,
            BidiClass::PDI if depth == 0 => break,
            BidiClass::PDI => depth -= 1,
            BidiClass::L if depth == 0 => return Side::Left,
            BidiClass::R | BidiClass::AL if depth == 0 => return Side::Right,
            _ => {}
        }
    }
    Side::Left
}

#[cfg(all(test, not(target_os = "macos")))]
pub(crate) mod drawn {
    use std::{cell::RefCell, ops::Range};

    use gpui::{
        AnyElement, Bounds, Context, Pixels, Point, Render, ShapedLine, SharedString,
        TestAppContext, TextAlign, TextRun, Window, div, prelude::*, px, size,
    };

    use super::{
        LEFT_TO_RIGHT_ISOLATE, LEFT_TO_RIGHT_MARK, Laid, RIGHT_TO_LEFT_ISOLATE, RIGHT_TO_LEFT_MARK,
    };
    use crate::views::kit::Reading as _;

    const ROUNDING: Pixels = px(1.0);

    #[derive(Clone)]
    pub(crate) struct Drawn {
        pub(crate) within: Bounds<Pixels>,
        pub(crate) lines: Vec<DrawnLine>,
    }

    #[derive(Clone)]
    pub(crate) struct DrawnLine {
        pub(crate) shaped: ShapedLine,
        pub(crate) bounds: Bounds<Pixels>,
        pub(crate) source: Source,
    }

    #[derive(Clone)]
    pub(crate) struct Source {
        pub(crate) bytes: Range<usize>,
        pub(crate) opened: usize,
        pub(crate) runs: Vec<TextRun>,
    }

    impl Drawn {
        pub(crate) fn stays_within_its_box(&self) -> bool {
            self.lines.iter().all(|line| {
                line.bounds.left() >= self.within.left() - ROUNDING
                    && line.bounds.right() <= self.within.right() + ROUNDING
            })
        }

        pub(crate) fn stands_as(&self, align: TextAlign) -> bool {
            let edge = |bounds: Bounds<Pixels>| match align {
                TextAlign::Left => bounds.left(),
                TextAlign::Center => bounds.center().x,
                TextAlign::Right => bounds.right(),
            };

            self.lines
                .iter()
                .all(|line| (edge(line.bounds) - edge(self.within)).abs() <= ROUNDING)
        }

        pub(crate) fn goes_down_a_line_at_a_time(&self) -> bool {
            self.lines.windows(2).all(|pair| {
                pair[0].bounds.bottom() == pair[1].bounds.top()
                    && pair[0].bounds.top() < pair[1].bounds.top()
            })
        }

        pub(crate) fn says(&self, text: &str) -> bool {
            let letters = |said: &str| {
                said.chars()
                    .filter(|letter| !letter.is_whitespace())
                    .collect::<String>()
            };

            letters(&self.words().concat()) == letters(text)
        }

        pub(crate) fn words(&self) -> Vec<String> {
            self.lines.iter().map(DrawnLine::words).collect()
        }
    }

    impl DrawnLine {
        pub(crate) fn words(&self) -> String {
            self.shaped
                .text
                .chars()
                .filter(|letter| !is_a_mark(*letter))
                .collect()
        }

        pub(crate) fn reads_from_the_right(&self) -> bool {
            let said = self.shaped.text.as_ref();
            let first = said
                .char_indices()
                .find(|(_, letter)| !is_a_mark(*letter))
                .map_or(0, |(at, _)| at);

            let last = said.rfind(' ').map_or(first, |space| space + 1);

            last == first || self.shaped.x_for_index(first) > self.shaped.x_for_index(last)
        }

        pub(crate) fn holds(&self, at: usize) -> bool {
            self.source.bytes.contains(&at)
        }

        fn said_at(&self, at: usize) -> usize {
            at - self.source.bytes.start + self.source.opened
        }

        pub(crate) fn run_at(&self, at: usize) -> Option<&TextRun> {
            let said = self.said_at(at);
            let mut end = 0;

            self.source.runs.iter().find(|run| {
                end += run.len;
                said < end
            })
        }

        pub(crate) fn x_of(&self, at: usize) -> Pixels {
            self.bounds.left() + self.shaped.x_for_index(self.said_at(at))
        }
    }

    fn is_a_mark(letter: char) -> bool {
        [
            LEFT_TO_RIGHT_MARK,
            RIGHT_TO_LEFT_MARK,
            LEFT_TO_RIGHT_ISOLATE,
            RIGHT_TO_LEFT_ISOLATE,
        ]
        .contains(&letter)
    }

    pub(crate) fn shaped_as_on_screen(cx: &TestAppContext) -> TestAppContext {
        TestAppContext::builder()
            .with_scheduler(cx.scheduler().clone())
            .with_text_system(gpui_platform::current_platform(true).text_system())
            .build()
    }

    struct Boxed {
        width: Pixels,
        draw: Box<dyn Fn() -> AnyElement>,
    }

    impl Render for Boxed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .items_start()
                .font_family("sans-serif")
                .text_size(px(14.0))
                .text_at_the_start()
                .child(div().w(self.width).child((self.draw)()))
        }
    }

    pub(crate) fn in_a_box(
        cx: &mut TestAppContext,
        width: Pixels,
        draw: impl Fn() -> AnyElement + 'static,
    ) {
        let (_, window) = cx.add_window_view(|_, _| Boxed {
            width,
            draw: Box::new(draw),
        });

        window.run_until_parked();
    }

    thread_local! {
        static DRAWN: RefCell<Vec<(SharedString, Drawn)>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn keep(
        text: &SharedString,
        within: Bounds<Pixels>,
        laid: &Laid,
        placed: &[Point<Pixels>],
        line_height: Pixels,
    ) {
        let lines = laid
            .lines
            .iter()
            .zip(placed)
            .map(|(line, origin)| DrawnLine {
                shaped: line.shaped.clone(),
                bounds: Bounds::new(*origin, size(line.shaped.width, line_height)),
                source: line.source.clone(),
            })
            .collect();
        let drawn = Drawn { within, lines };

        DRAWN.with_borrow_mut(|kept| {
            kept.retain(|(kept, _)| kept != text);
            kept.push((text.clone(), drawn));
        });
    }

    pub(crate) fn last(text: &str) -> Option<Drawn> {
        DRAWN.with_borrow(|kept| {
            kept.iter()
                .find(|(kept, _)| kept.as_ref() == text)
                .map(|(_, drawn)| drawn.clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui::px;

    use super::*;

    const LETTER: f32 = 10.0;

    const SENTENCE: &str = "אחת שתיים שלוש ארבע חמש";

    const ENGLISH: &str = "Choose the folder your music is kept in so the library fills with songs";

    fn evenly(written: &str) -> Reaches {
        let mut before = vec![Pixels::ZERO; written.len() + 1];
        let mut reach = Pixels::ZERO;

        for (at, letter) in written.char_indices() {
            before[at] = reach;
            reach += px(LETTER);
            before[at + 1..at + letter.len_utf8()].fill(reach);
        }

        before[written.len()] = reach;

        Reaches { before }
    }

    fn lines_of(written: &str, letters: f32) -> Vec<&str> {
        broken_within(written, &evenly(written), px(LETTER * letters))
            .into_iter()
            .map(|line| &written[line])
            .collect()
    }

    #[test]
    fn a_paragraph_is_broken_between_words_in_the_order_it_is_written() {
        assert_eq!(lines_of(SENTENCE, 10.0), ["אחת שתיים", "שלוש ארבע", "חמש"]);
        assert_eq!(lines_of(SENTENCE, 40.0), [SENTENCE]);
        assert_eq!(lines_of("אחת    שתיים", 6.0), ["אחת", "שתיים"]);
    }

    #[test]
    fn a_word_wider_than_its_line_is_cut_between_letters_one_at_least_a_line() {
        assert_eq!(lines_of("abcdefghij", 3.5), ["abc", "def", "ghi", "j"]);
        assert_eq!(lines_of("abc", 0.5), ["a", "b", "c"]);
        assert_eq!(lines_of("", 3.0), [""]);
    }

    #[test]
    fn a_line_opening_on_the_other_direction_is_marked_with_its_paragraphs() {
        let hebrew = "שלום Resonate עולם";
        let english = "Resonate שלום world";
        let resonate = hebrew.find('R').expect("the name is there");
        let shalom = english.find('ש').expect("the word is there");

        assert_eq!(opened(hebrew, 0..hebrew.len(), Side::Right), "");
        assert_eq!(
            opened(hebrew, resonate..hebrew.len(), Side::Right),
            RIGHT_TO_LEFT_MARK.to_string()
        );
        assert_eq!(
            opened(english, shalom..english.len(), Side::Left),
            LEFT_TO_RIGHT_MARK.to_string()
        );
    }

    #[test]
    fn a_line_opening_inside_an_isolate_opens_it_again_in_the_direction_it_resolved_to() {
        let written = "שמור \u{2068}Abbey Road\u{2069} עכשיו";
        let road = written.find("Road").expect("the title is there");
        let closed = written.find('\u{2069}').expect("the isolate closes");

        assert_eq!(laid_from(written), Side::Right);
        assert_eq!(
            opened(written, road..written.len(), Side::Right),
            LEFT_TO_RIGHT_ISOLATE.to_string()
        );
        assert_eq!(
            opened(written, road..closed, Side::Right),
            format!("{RIGHT_TO_LEFT_MARK}{LEFT_TO_RIGHT_ISOLATE}")
        );
    }

    #[test]
    fn only_a_text_with_a_right_to_left_letter_is_broken_here() {
        assert!(reads_right_to_left_anywhere(SENTENCE));
        assert!(reads_right_to_left_anywhere("Abbey Road שלום"));
        assert!(!reads_right_to_left_anywhere(ENGLISH));
        assert!(!reads_right_to_left_anywhere("123 · 96 kHz"));
    }

    #[test]
    fn a_highlight_is_split_at_a_break_and_carries_the_mark_opening_its_line() {
        let look = Look {
            style: TextStyle::default(),
            font_size: px(14.0),
            line_height: px(20.0),
            wraps: true,
        };
        let lit = HighlightStyle {
            color: Some(gpui::red()),
            ..HighlightStyle::default()
        };

        let styled = look.styled(10, &[(2..6, lit)]);
        let opening = look.runs_within(&styled, 0..4, 0);
        let marked = look.runs_within(&styled, 4..10, RIGHT_TO_LEFT_MARK.len_utf8());

        let lens = |runs: &[TextRun]| runs.iter().map(|run| run.len).collect::<Vec<_>>();
        let colours = |runs: &[TextRun]| runs.iter().map(|run| run.color).collect::<Vec<_>>();
        let plain = TextStyle::default().color;

        assert_eq!(lens(&opening), [2, 2]);
        assert_eq!(colours(&opening), [plain, gpui::red()]);
        assert_eq!(lens(&marked), [RIGHT_TO_LEFT_MARK.len_utf8() + 2, 4]);
        assert_eq!(colours(&marked), [gpui::red(), plain]);
        assert_eq!(lens(&look.runs_within(&styled, 3..3, 0)), [0]);
    }

    #[cfg(not(target_os = "macos"))]
    mod drawn_text {
        use gpui::{
            Context, Render, SharedString, TestAppContext, VisualTestContext, div, prelude::*, px,
        };
        use resonate_words::Language;

        use super::*;
        use crate::views::kit::Reading as _;

        const BOX: f32 = 120.0;

        const LONG: &str = "יש לבחור את התיקייה שבה נשמרת המוזיקה שלך כדי שהספרייה תתמלא בשירים";

        struct Boxed {
            text: SharedString,
        }

        impl Render for Boxed {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let boxed = |selector: &'static str| {
                    div().debug_selector(|| selector.to_owned()).w(px(BOX))
                };

                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .font_family("sans-serif")
                    .text_size(px(14.0))
                    .text_at_the_start()
                    .child(boxed("broken").child(paragraph(self.text.clone())))
                    .child(boxed("whole").child(self.text.clone()))
                    .child(boxed("one-line").child("A"))
            }
        }

        fn boxed(cx: &mut TestAppContext, text: &'static str) -> VisualTestContext {
            let (_, window) = cx.add_window_view(|_, _| Boxed {
                text: SharedString::new_static(text),
            });

            window.run_until_parked_with_frame();
            window
        }

        #[gpui::test]
        fn a_hebrew_sentence_wider_than_its_box_is_drawn_line_by_line_each_from_the_right(
            cx: &mut TestAppContext,
        ) {
            let mut shaped = drawn::shaped_as_on_screen(cx);

            resonate_words::speak(Language::Hebrew);
            boxed(&mut shaped, LONG);
            resonate_words::speak(Language::English);

            let drawn = drawn::last(LONG).expect("the sentence was drawn here");

            assert!(drawn.lines.len() > 2, "{:?}", drawn.words());
            assert!(drawn.stays_within_its_box(), "{:?}", drawn.words());
            assert!(drawn.stands_as(TextAlign::Right));
            assert!(drawn.goes_down_a_line_at_a_time());
            assert!(
                drawn
                    .lines
                    .iter()
                    .all(drawn::DrawnLine::reads_from_the_right)
            );
            assert_eq!(drawn.words().join(" "), LONG);
            assert!(drawn.says(LONG));
            assert_eq!(drawn.within.size.width, px(BOX));
        }

        #[gpui::test]
        fn an_english_sentence_is_left_to_gpui_and_wraps_as_it_always_did(cx: &mut TestAppContext) {
            let mut shaped = drawn::shaped_as_on_screen(cx);

            let mut window = boxed(&mut shaped, ENGLISH);

            let broken = window.debug_bounds("broken").expect("the box was drawn");
            let whole = window.debug_bounds("whole").expect("the box was drawn");
            let one_line = window.debug_bounds("one-line").expect("the box was drawn");

            assert!(drawn::last(ENGLISH).is_none());
            assert_eq!(broken.size, whole.size);
            assert!(broken.size.height > one_line.size.height * 2.0);
        }
    }
}
