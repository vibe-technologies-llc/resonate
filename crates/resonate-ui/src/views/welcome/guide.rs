use gpui::{Div, div, prelude::*, px, relative, rgb};

use crate::{
    icons::{self, Icon},
    motion, theme,
    views::kit::Reading as _,
    words,
};

const TILES: usize = 10;

const TILES_ACROSS: usize = 5;

const TILE: f32 = 15.0;

const TILE_WASHES: [u8; 5] = [0xff, 0x9a, 0x66, 0xc4, 0x80];

const ROWS: [f32; 3] = [0.78, 0.6, 0.7];

const ROW: f32 = 6.0;

const RAIL: f32 = 4.0;

const LINK: f32 = 2.0;

const PLAYED_SO_FAR: f32 = 0.62;

const NODE: f32 = 22.0;

const NODE_MARK: f32 = 12.0;

const BANDS: [f32; 9] = [0.45, 0.7, 0.95, 0.6, 0.4, 0.55, 0.8, 0.65, 0.35];

const BAND: f32 = 5.0;

const BANDS_RISE_TO: f32 = 30.0;

const LINES: [f32; 4] = [0.66, 0.88, 0.54, 0.74];

const SUNG_LINE: usize = 1;

const SPECTRUM: [f32; 16] = [
    0.55, 0.8, 1.0, 0.9, 0.78, 0.7, 0.74, 0.62, 0.55, 0.5, 0.42, 0.36, 0.3, 0.22, 0.15, 0.1,
];

const SPECTRUM_RISES_TO: f32 = 34.0;

const SPECTRUM_BAR: f32 = 3.0;

const DEVICE: f32 = 30.0;

const DEVICE_MARK: f32 = 16.0;

const HOPS: usize = 5;

const HOP: f32 = 5.0;

const FAINT_WASH: u8 = 0x2a;

const MIDDLING_WASH: u8 = 0x55;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lesson {
    Browsing,
    Playing,
    Sound,
    Words,
    Together,
}

impl Lesson {
    pub(crate) const ALL: [Self; 5] = [
        Self::Browsing,
        Self::Playing,
        Self::Sound,
        Self::Words,
        Self::Together,
    ];

    pub(crate) fn heading(self) -> &'static str {
        match self {
            Self::Browsing => words::welcome::lesson_browsing(),
            Self::Playing => words::welcome::lesson_playing(),
            Self::Sound => words::welcome::lesson_sound(),
            Self::Words => words::welcome::lesson_words(),
            Self::Together => words::welcome::lesson_together(),
        }
    }

    pub(crate) fn about(self) -> &'static str {
        match self {
            Self::Browsing => words::welcome::lesson_browsing_about(),
            Self::Playing => words::welcome::lesson_playing_about(),
            Self::Sound => words::welcome::lesson_sound_about(),
            Self::Words => words::welcome::lesson_words_about(),
            Self::Together => words::welcome::lesson_together_about(),
        }
    }

    pub(crate) fn sketch(self, share: f32) -> Div {
        match self {
            Self::Browsing => browsing(share),
            Self::Playing => playing(share),
            Self::Sound => sound(share),
            Self::Words => lyrics_and_spectrum(share),
            Self::Together => together(share),
        }
    }
}

fn within(share: f32, begins: f32, ends: f32) -> f32 {
    ((share - begins) / (ends - begins).max(f32::EPSILON)).clamp(0.0, 1.0)
}

fn in_turn(share: f32, place: usize, of: usize) -> f32 {
    let step = 1.0 / (of as f32 + 1.0);
    let begins = step * place as f32;

    within(share, begins, begins + step * 2.0)
}

fn stage() -> Div {
    div()
        .flex()
        .flex_col()
        .justify_center()
        .gap_2()
        .size_full()
        .px_4()
}

fn bar(width: f32, height: f32, colour: gpui::Rgba) -> Div {
    div()
        .h(px(height))
        .w(relative(width))
        .rounded_full()
        .bg(colour)
}

fn browsing(share: f32) -> Div {
    let accent = theme::accent();
    let searched = within(share, 0.0, 0.5);

    let pill = div()
        .flex_in_reading_order()
        .items_center()
        .gap_1p5()
        .h(px(TILE - 2.0))
        .w(relative(motion::between(0.3, 0.85, searched)))
        .px_1p5()
        .rounded_full()
        .bg(rgb(theme::surface()))
        .border_1()
        .border_color(rgb(theme::soft_edge()))
        .child(div().size(px(ROW)).rounded_full().bg(rgb(accent)))
        .child(bar(
            motion::between(0.0, 0.5, searched),
            3.0,
            theme::tinted(theme::muted(), MIDDLING_WASH),
        ));

    let mut grid = div().flex().flex_col().gap_1();

    for row in 0..TILES / TILES_ACROSS {
        let mut line = div().flex_in_reading_order().gap_1();

        for across in 0..TILES_ACROSS {
            let place = row * TILES_ACROSS + across;
            let arrived = in_turn(within(share, 0.25, 1.0), place, TILES);
            let wash = TILE_WASHES[place % TILE_WASHES.len()];

            line = line.child(
                div()
                    .size(px(TILE * motion::between(0.6, 1.0, arrived)))
                    .rounded_sm()
                    .opacity(arrived)
                    .bg(theme::tinted(accent, wash)),
            );
        }

        grid = grid.child(div().h(px(TILE)).flex().items_center().child(line));
    }

    stage().child(pill).child(grid)
}

fn playing(share: f32) -> Div {
    let accent = theme::accent();
    let mut rows = div().flex().flex_col().gap_1p5();

    for (place, width) in ROWS.into_iter().enumerate() {
        let arrived = in_turn(within(share, 0.0, 0.7), place, ROWS.len());
        let playing = place == 0;
        let mark = if playing {
            rgb(accent)
        } else {
            theme::tinted(theme::muted(), MIDDLING_WASH)
        };
        let words = if playing {
            theme::tinted(theme::text(), 0xcc)
        } else {
            theme::tinted(theme::muted(), MIDDLING_WASH)
        };

        rows = rows.child(
            div()
                .flex_in_reading_order()
                .items_center()
                .gap_1p5()
                .opacity(arrived)
                .child(div().flex_none().size(px(ROW)).rounded_full().bg(mark))
                .child(bar(width * arrived, ROW, words)),
        );
    }

    let rail = div()
        .flex_in_reading_order()
        .h(px(RAIL))
        .w_full()
        .rounded_full()
        .bg(theme::tinted(theme::soft_edge(), 0xff))
        .child(bar(
            PLAYED_SO_FAR * within(share, 0.35, 1.0),
            RAIL,
            rgb(accent),
        ));

    stage()
        .child(
            div()
                .flex_in_reading_order()
                .items_center()
                .gap_2()
                .child(icons::icon(Icon::Play, NODE_MARK, accent))
                .child(div().flex_1().child(rail)),
        )
        .child(rows)
}

fn node(icon: Icon, lit: f32) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(NODE))
        .rounded_md()
        .bg(rgb(theme::surface()))
        .border_1()
        .border_color(rgb(theme::soft_edge()))
        .opacity(motion::between(0.4, 1.0, lit))
        .child(icons::icon(icon, NODE_MARK, theme::accent()))
}

fn link(drawn: f32) -> Div {
    div()
        .flex_in_reading_order()
        .flex_1()
        .h(px(LINK))
        .rounded_full()
        .bg(rgb(theme::soft_edge()))
        .child(bar(drawn, LINK, rgb(theme::accent())))
}

fn sound(share: f32) -> Div {
    let path = within(share, 0.0, 0.6);

    let chain = div()
        .flex_in_reading_order()
        .items_center()
        .gap_1()
        .child(node(Icon::Tracks, 1.0))
        .child(link(within(path, 0.0, 0.5)))
        .child(node(Icon::Equaliser, within(path, 0.4, 0.6)))
        .child(link(within(path, 0.5, 1.0)))
        .child(node(Icon::Volume, within(path, 0.9, 1.0)));

    let mut bands = div()
        .flex_in_reading_order()
        .items_end()
        .justify_center()
        .gap_1()
        .h(px(BANDS_RISE_TO));

    for (place, height) in BANDS.into_iter().enumerate() {
        let risen = in_turn(within(share, 0.3, 1.0), place, BANDS.len());

        bands = bands.child(
            div()
                .w(px(BAND))
                .h(px(BANDS_RISE_TO * height * motion::settling(risen)))
                .rounded_sm()
                .bg(theme::tinted(
                    theme::accent(),
                    motion::between(96.0, 255.0, height) as u8,
                )),
        );
    }

    stage().child(chain).child(bands)
}

fn lyrics_and_spectrum(share: f32) -> Div {
    let accent = theme::accent();
    let sung = within(share, 0.35, 0.7);

    let mut lines = div().flex().flex_col().gap_1p5().flex_1();

    for (place, width) in LINES.into_iter().enumerate() {
        let arrived = in_turn(within(share, 0.0, 0.5), place, LINES.len());
        let colour = if place == SUNG_LINE {
            rgb(motion::blended(theme::soft_edge(), accent, sung))
        } else {
            rgb(theme::soft_edge())
        };

        lines = lines.child(div().flex_in_reading_order().opacity(arrived).child(bar(
            width,
            if place == SUNG_LINE { 7.0 } else { 5.0 },
            colour,
        )));
    }

    let mut spectrum = div()
        .flex_in_reading_order()
        .flex_none()
        .items_end()
        .gap(px(1.5))
        .h(px(SPECTRUM_RISES_TO));

    for (place, height) in SPECTRUM.into_iter().enumerate() {
        let risen = in_turn(within(share, 0.4, 1.0), place, SPECTRUM.len());

        spectrum = spectrum.child(
            div()
                .w(px(SPECTRUM_BAR))
                .h(px(SPECTRUM_RISES_TO * height * motion::settling(risen)))
                .rounded_sm()
                .bg(theme::tinted(
                    accent,
                    motion::between(64.0, 230.0, height) as u8,
                )),
        );
    }

    stage().child(
        div()
            .flex_in_reading_order()
            .items_center()
            .gap_4()
            .child(lines)
            .child(spectrum),
    )
}

fn device(icon: Icon, arrived: f32) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(DEVICE))
        .rounded_lg()
        .bg(theme::tinted(theme::accent(), FAINT_WASH))
        .border_1()
        .border_color(theme::tinted(theme::accent(), MIDDLING_WASH))
        .opacity(motion::between(0.3, 1.0, arrived))
        .child(icons::icon(icon, DEVICE_MARK, theme::accent()))
}

fn together(share: f32) -> Div {
    let mut hops = div()
        .flex_in_reading_order()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_1p5();

    for place in 0..HOPS {
        let lit = in_turn(within(share, 0.25, 0.85), place, HOPS);

        hops = hops.child(
            div()
                .size(px(HOP * motion::between(0.5, 1.0, lit)))
                .rounded_full()
                .bg(rgb(motion::blended(
                    theme::soft_edge(),
                    theme::accent(),
                    lit,
                ))),
        );
    }

    let joined = within(share, 0.8, 1.0);

    stage()
        .items_center()
        .child(
            div()
                .flex_in_reading_order()
                .w_full()
                .items_center()
                .gap_2()
                .child(device(Icon::Computer, within(share, 0.0, 0.3)))
                .child(hops)
                .child(device(Icon::Phone, joined)),
        )
        .child(
            div()
                .flex_in_reading_order()
                .items_center()
                .gap_1()
                .opacity(joined)
                .child(icons::icon(Icon::Party, NODE_MARK, theme::accent()))
                .child(icons::icon(Icon::Share, NODE_MARK, theme::muted()))
                .child(icons::icon(Icon::Sync, NODE_MARK, theme::muted())),
        )
}

pub(crate) fn sketch_ground() -> Div {
    div()
        .flex_none()
        .h(px(theme::guide_sketch()))
        .w_full()
        .rounded_lg()
        .overflow_hidden()
        .bg(rgb(theme::raised()))
        .border_1()
        .border_color(rgb(theme::border()))
}
