use std::{borrow::Cow, cmp::Ordering, sync::LazyLock};

use gpui::{AssetSource, Result, SharedString, Svg, prelude::*, rgb, svg};
use resonate_core::Speed;

use crate::{theme, views::kit};

macro_rules! icons {
    ($mark:ident => packaged $named:literal, $($variant:ident => $drawn:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(crate) enum Icon {
            $mark,
            $($variant,)+
        }

        impl Icon {
            const ALL: &'static [Self] = &[Self::$mark, $(Self::$variant,)+];

            const fn path(self) -> &'static str {
                match self {
                    Self::$mark => concat!("icons/", $named, ".svg"),
                    $(Self::$variant => concat!("icons/", $drawn, ".svg"),)+
                }
            }

            const fn turned_path(self) -> &'static str {
                match self {
                    Self::$mark => concat!("icons/turned/", $named, ".svg"),
                    $(Self::$variant => concat!("icons/turned/", $drawn, ".svg"),)+
                }
            }

            fn drawing(self) -> &'static [u8] {
                match self {
                    Self::$mark => THE_MARK.as_bytes(),
                    $(Self::$variant => {
                        include_bytes!(concat!("../assets/icons/", $drawn, ".svg"))
                    })+
                }
            }
        }
    };
}

const PACKAGED: &str = include_str!("../../../packaging/resonate.svg");
const DRAWN_ON: &str = "0 0 24 24";
const WORN_BY_THE_LAUNCHER: &str = "url(#wave)";
const WORN_AS_A_MASK: &str = "#000";

const TURNED_ABOUT_THE_MIDDLE: &str = "<g transform=\"matrix(-1 0 0 1 24 0)\">";

static THE_MARK: LazyLock<String> = LazyLock::new(|| masked(PACKAGED));

static TURNED: LazyLock<Vec<(Icon, String)>> = LazyLock::new(|| {
    Icon::ALL
        .iter()
        .copied()
        .filter(|icon| icon.points_along_the_line())
        .map(|icon| (icon, turned(icon.drawing())))
        .collect()
});

fn turned(drawing: &[u8]) -> String {
    let drawing = String::from_utf8_lossy(drawing);
    let opened = drawing
        .find("<svg")
        .and_then(|at| Some(at + drawing[at..].find('>')? + 1));
    let closed = drawing.rfind("</svg>");

    match (opened, closed) {
        (Some(opened), Some(closed)) if opened <= closed => format!(
            "{}{TURNED_ABOUT_THE_MIDDLE}{}</g>{}",
            &drawing[..opened],
            &drawing[opened..closed],
            &drawing[closed..]
        ),
        _ => drawing.into_owned(),
    }
}

fn masked(packaged: &str) -> String {
    let Some(group) = packaged.find("<g ").and_then(|from| {
        let to = from + packaged[from..].find("</g>")? + "</g>".len();
        packaged.get(from..to)
    }) else {
        return String::new();
    };
    let placed = group.find(" transform=\"").and_then(|at| {
        let opened = at + " transform=\"".len();
        Some(at..opened + group[opened..].find('"')? + 1)
    });
    let unplaced = match placed {
        Some(placed) => format!("{}{}", &group[..placed.start], &group[placed.end..]),
        None => group.to_owned(),
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{DRAWN_ON}\">{}</svg>",
        unplaced.replace(WORN_BY_THE_LAUNCHER, WORN_AS_A_MASK)
    )
}

icons! {
    Resonate => packaged "resonate",
    Play => "play",
    Pause => "pause",
    Previous => "previous",
    Next => "next",
    Shuffle => "shuffle",
    Repeat => "repeat",
    RepeatTrack => "repeat-track",
    Sleep => "sleep",
    Speed => "speed",
    SpeedSlower => "speed-slower",
    SpeedFaster => "speed-faster",
    Equaliser => "equaliser",
    Albums => "albums",
    Artists => "artists",
    Tracks => "tracks",
    Statistics => "statistics",
    Home => "home",
    Radio => "radio",
    Suggestions => "suggestions",
    Queue => "queue",
    QueueNext => "queue-next",
    QueueLast => "queue-last",
    Playlists => "playlists",
    Lyrics => "lyrics",
    Inspector => "inspector",
    Visualiser => "visualiser",
    Analysis => "analysis",
    Settings => "settings",
    Search => "search",
    Rename => "rename",
    Info => "info",
    Alert => "alert",
    Check => "check",
    Folder => "folder",
    Plus => "plus",
    Minus => "minus",
    Discard => "discard",
    Delete => "delete",
    Download => "download",
    Stop => "stop",
    Import => "import",
    Export => "export",
    Tidy => "tidy",
    Fold => "fold",
    Compress => "compress",
    Sort => "sort",
    Alphabet => "alphabet",
    ArrowUp => "arrow-up",
    ArrowDown => "arrow-down",
    Calendar => "calendar",
    Clock => "clock",
    History => "history",
    Timer => "timer",
    Trending => "trending",
    Undo => "undo",
    Redo => "redo",
    Volume => "volume",
    Muted => "muted",
    Back => "back",
    Close => "close",
    ChevronUp => "chevron-up",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    Disc => "disc",
    Missing => "missing",
    Link => "link",
    Appearance => "appearance",
    Globe => "globe",
    Want => "want",
    Wanted => "wanted",
    Favourite => "favourite",
    Favourited => "favourited",
    Pin => "pin",
    Pinned => "pinned",
    Share => "share",
    Party => "party",
    Window => "window",
    Sidebar => "sidebar",
    Keyboard => "keyboard",
    Palette => "palette",
    WindowClose => "window-close",
    WindowMinimise => "window-minimise",
    WindowMaximise => "window-maximise",
    WindowRestore => "window-restore",
    Listen => "listen",
    More => "more",
    Grip => "grip",
    Sync => "sync",
    Computer => "computer",
    Phone => "phone",
    Server => "server",
    Reveal => "reveal",
    Conceal => "conceal",
    Spinner => "spinner",
    Expand => "expand",
    Shrink => "shrink",
}

impl Icon {
    pub(crate) fn for_speed(speed: Speed) -> Self {
        match speed.cmp(&Speed::NORMAL) {
            Ordering::Less => Self::SpeedSlower,
            Ordering::Equal => Self::Speed,
            Ordering::Greater => Self::SpeedFaster,
        }
    }

    const fn points_along_the_line(self) -> bool {
        matches!(
            self,
            Self::Back
                | Self::ChevronRight
                | Self::Queue
                | Self::QueueNext
                | Self::QueueLast
                | Self::Playlists
                | Self::Lyrics
                | Self::Sort
                | Self::Volume
                | Self::Muted
                | Self::Undo
                | Self::Redo
                | Self::Sidebar
        )
    }

    pub(crate) fn drawn_path(self) -> &'static str {
        if self.points_along_the_line() && kit::right_to_left() {
            self.turned_path()
        } else {
            self.path()
        }
    }
}

pub(crate) struct Embedded;

impl AssetSource for Embedded {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, drawing)) = TURNED.iter().find(|(icon, _)| icon.turned_path() == path) {
            return Ok(Some(Cow::Borrowed(drawing.as_bytes())));
        }
        Ok(Icon::ALL
            .iter()
            .copied()
            .find(|icon| icon.path() == path)
            .map(|icon| Cow::Borrowed(icon.drawing())))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Icon::ALL
            .iter()
            .copied()
            .map(|icon| SharedString::new_static(icon.path()))
            .chain(
                TURNED
                    .iter()
                    .map(|(icon, _)| SharedString::new_static(icon.turned_path())),
            )
            .collect())
    }
}

pub(crate) fn icon(icon: Icon, size: f32, colour: u32) -> Svg {
    svg()
        .flex_none()
        .size(theme::width(size))
        .text_color(rgb(colour))
        .path(icon.drawn_path())
}

pub(crate) fn lit_on_hover(icon: Svg, group: &'static str) -> Svg {
    icon.group_hover(group, |icon| icon.text_color(rgb(theme::text())))
}

#[cfg(test)]
mod tests {
    use resvg::usvg;

    use super::*;
    use crate::Pane;

    #[test]
    fn every_icon_of_the_sidebar_is_drawn_about_the_middle_its_label_stands_on() {
        const MIDDLE: f32 = 12.0;
        const OFF_THE_MIDDLE_AT_MOST: f32 = 0.25;

        for pane in Pane::ALL {
            let icon = pane.icon();

            let drawing = usvg::Tree::from_data(
                icon.drawing(),
                &usvg::Options::default(),
                &usvg::Resolvers::default(),
            )
            .expect("an icon is a drawing");
            let ink = drawing
                .root()
                .abs_stroke_bounding_box()
                .expect("an icon has ink");
            let across = f32::midpoint(ink.left(), ink.right()) - MIDDLE;
            let down = f32::midpoint(ink.top(), ink.bottom()) - MIDDLE;

            assert!(
                across.abs() <= OFF_THE_MIDDLE_AT_MOST && down.abs() <= OFF_THE_MIDDLE_AT_MOST,
                "{icon:?} is drawn {across} across and {down} down from its middle"
            );
        }
    }

    #[test]
    fn the_speed_gauge_leans_left_when_slower_and_right_when_faster() {
        assert_eq!(Icon::for_speed(Speed::SLOWEST), Icon::SpeedSlower);
        assert_eq!(Icon::for_speed(Speed::NORMAL.slower()), Icon::SpeedSlower);
        assert_eq!(Icon::for_speed(Speed::NORMAL), Icon::Speed);
        assert_eq!(Icon::for_speed(Speed::NORMAL.faster()), Icon::SpeedFaster);
        assert_eq!(Icon::for_speed(Speed::FASTEST), Icon::SpeedFaster);
    }

    #[test]
    fn the_play_triangle_weighs_on_the_middle_of_its_drawing() {
        const MIDDLE: f32 = 12.0;
        const OFF_THE_MIDDLE_AT_MOST: f32 = 0.5;

        let drawing = String::from_utf8_lossy(Icon::Play.drawing()).into_owned();
        let path = drawing
            .split("d=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .expect("the play icon draws one path");
        let figures: Vec<f32> = path
            .split(|letter: char| letter.is_ascii_alphabetic() || letter.is_whitespace())
            .filter(|figure| !figure.is_empty())
            .map(|figure| figure.parse().expect("the play path holds only figures"))
            .collect();

        assert_eq!(
            figures.len(),
            6,
            "the play icon is not one triangle: {path}"
        );

        let corners = figures.chunks(2);
        let centroid_x = corners.clone().map(|corner| corner[0]).sum::<f32>() / 3.0;
        let centroid_y = corners.map(|corner| corner[1]).sum::<f32>() / 3.0;

        assert!(
            (centroid_x - MIDDLE).abs() <= OFF_THE_MIDDLE_AT_MOST,
            "the triangle's weight stands at {centroid_x}, so it reads off the middle of a circle"
        );
        assert_eq!(centroid_y, MIDDLE);
    }

    #[test]
    fn every_icon_is_embedded_under_the_path_it_is_drawn_from() {
        for icon in Icon::ALL.iter().copied() {
            let loaded = Embedded
                .load(icon.path())
                .expect("the embedded source cannot fail")
                .unwrap_or_else(|| panic!("{icon:?} is not embedded under {}", icon.path()));

            assert!(loaded.starts_with(b"<svg"), "{icon:?} is not an SVG");
        }
    }

    #[test]
    fn the_app_mark_the_window_draws_is_drawn_from_the_one_the_desktop_entry_installs() {
        let entry = include_str!("../../../packaging/resonate.desktop");
        let named = entry
            .lines()
            .find_map(|line| line.strip_prefix("Icon="))
            .expect("the desktop entry names an icon");

        assert_eq!(Icon::Resonate.path(), format!("icons/{named}.svg"));

        let mark = String::from_utf8_lossy(Icon::Resonate.drawing()).into_owned();

        assert!(mark.starts_with("<svg"), "the mark is not an SVG: {mark}");
        assert!(mark.contains("viewBox=\"0 0 24 24\""));
        assert!(
            !mark.contains("transform"),
            "the launcher's placing rode along"
        );
        assert!(!mark.contains("<rect"), "the launcher's ground rode along");
        assert!(!mark.contains("url("), "the launcher's gradient rode along");
        assert_eq!(
            marks(mark.as_bytes()),
            marks(PACKAGED.as_bytes()),
            "the mark lost a stroke on its way out of the packaged icon"
        );
        assert_eq!(marks(mark.as_bytes()).len(), 5);
    }

    fn marks(drawing: &[u8]) -> Vec<String> {
        String::from_utf8_lossy(drawing)
            .split("<path d=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next().map(str::to_owned))
            .collect()
    }

    #[test]
    fn an_icon_that_points_is_drawn_turned_about_its_middle_in_a_right_to_left_language() {
        resonate_words::speak(resonate_words::Language::English);

        let english = Icon::Back.drawn_path();
        let still = Icon::Next.drawn_path();

        resonate_words::speak(resonate_words::Language::Hebrew);

        let hebrew = Icon::Back.drawn_path();
        let media = Icon::Next.drawn_path();
        let loaded = Embedded
            .load(hebrew)
            .expect("the embedded source cannot fail")
            .expect("the turned drawing is embedded");
        let drawn = String::from_utf8_lossy(&loaded);

        assert_eq!(english, Icon::Back.path());
        assert_eq!(hebrew, Icon::Back.turned_path());
        assert_eq!(still, media);
        assert!(drawn.starts_with("<svg"));
        assert!(drawn.contains(TURNED_ABOUT_THE_MIDDLE));
        assert_eq!(marks(&loaded), marks(Icon::Back.drawing()));
    }

    #[test]
    fn a_path_no_icon_claims_loads_nothing() {
        let loaded = Embedded
            .load("icons/nothing.svg")
            .expect("the embedded source cannot fail");

        assert!(loaded.is_none());
    }
}
