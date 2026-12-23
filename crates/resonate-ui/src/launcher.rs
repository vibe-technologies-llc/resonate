use resonate_core::Appearance;
use resvg::{tiny_skia, usvg};

use crate::theme;

const PACKAGED: &str = include_str!("../../../packaging/resonate.svg");
const PACKAGED_STOPS: [&str; 2] = ["stop-color=\"#d3b8f9\"", "stop-color=\"#c09af7\""];
const PACKAGED_BLUE_TO_GREEN_STOPS: [&str; 2] =
    ["stop-color=\"#6ea8fe\"", "stop-color=\"#63d29b\""];
const OPENS: &str = "<svg ";
const OPENS_RECOLOURED: &str = "<svg id=\"resonate-in-the-accent\" ";
const OPENS_OVER_THE_PACKAGED: &str =
    "<svg id=\"resonate-in-the-accent\" data-written-over=\"the-packaged-icon\" ";
const LIFTED_TOWARD_WHITE: f32 = 0.3;

#[derive(Debug, thiserror::Error)]
pub enum IconUndrawn {
    #[error("the icon's drawing would not read")]
    Unreadable(#[source] usvg::Error),

    #[error("no canvas {side} pixels wide could be made for the icon")]
    NoCanvas { side: u32 },

    #[error("the icon would not encode as a picture")]
    Unencoded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppIcon(String);

impl AppIcon {
    pub fn of(appearance: Appearance) -> Self {
        let accent = theme::sample(appearance).accent;
        let [lit, deep] = PACKAGED_STOPS;

        Self(
            PACKAGED
                .replacen(OPENS, OPENS_RECOLOURED, 1)
                .replacen(lit, &stop(theme::lifted(accent, LIFTED_TOWARD_WHITE)), 1)
                .replacen(deep, &stop(accent), 1),
        )
    }

    pub fn drawing(&self) -> &str {
        &self.0
    }

    pub fn drawn_here(held: &[u8]) -> bool {
        held.starts_with(OPENS_RECOLOURED.as_bytes())
            || held.starts_with(OPENS_OVER_THE_PACKAGED.as_bytes())
    }

    pub fn is_the_packaged_copy(held: &[u8]) -> bool {
        held == PACKAGED.as_bytes() || held == packaged_blue_to_green().as_bytes()
    }

    pub fn png(&self, side: u32) -> Result<Vec<u8>, IconUndrawn> {
        let tree = usvg::Tree::from_str(
            &self.0,
            &usvg::Options::default(),
            &usvg::Resolvers::default(),
        )
        .map_err(IconUndrawn::Unreadable)?;
        let mut canvas =
            tiny_skia::Pixmap::new(side, side).ok_or(IconUndrawn::NoCanvas { side })?;
        let drawn = tree.size();
        let scale = side as f32 / drawn.width().max(drawn.height());

        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut canvas.as_mut(),
        );
        canvas.encode_png().map_err(|error| {
            tracing::debug!(%error, "the icon would not encode");
            IconUndrawn::Unencoded
        })
    }
}

fn packaged_blue_to_green() -> String {
    PACKAGED_STOPS
        .into_iter()
        .zip(PACKAGED_BLUE_TO_GREEN_STOPS)
        .fold(PACKAGED.to_owned(), |drawing, (now, before)| {
            drawing.replacen(now, before, 1)
        })
}

fn stop(colour: u32) -> String {
    format!("stop-color=\"#{colour:06x}\"")
}

pub trait Launcher: Send + Sync {
    fn show(&self, icon: AppIcon);
}

#[cfg(test)]
mod tests {
    use resonate_core::{Accent, Theme};

    use super::*;

    fn every_appearance() -> impl Iterator<Item = Appearance> {
        Theme::ALL.into_iter().flat_map(|theme| {
            [None]
                .into_iter()
                .chain(Accent::ALL.map(Some))
                .map(move |accent| Appearance {
                    theme,
                    accent,
                    ..Appearance::DEFAULT
                })
        })
    }

    fn marks(drawing: &str) -> Vec<&str> {
        drawing
            .split("<path d=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect()
    }

    #[test]
    fn the_packaged_icon_opens_and_is_graded_the_way_the_recolouring_expects() {
        assert!(PACKAGED.starts_with(OPENS));

        for packaged in PACKAGED_STOPS {
            assert_eq!(PACKAGED.matches(packaged).count(), 1, "{packaged}");
        }
    }

    #[test]
    fn every_appearance_wears_its_accent_on_the_icon_the_default_one_included() {
        for appearance in every_appearance() {
            let worn = theme::sample(appearance).accent;

            assert!(
                AppIcon::of(appearance).drawing().contains(&stop(worn)),
                "{appearance:?}"
            );
        }
    }

    #[test]
    fn a_recoloured_icon_is_the_packaged_mark_graded_in_the_accent_alone() {
        for appearance in every_appearance() {
            let icon = AppIcon::of(appearance);
            let drawn = icon.drawing();

            assert!(AppIcon::drawn_here(drawn.as_bytes()));
            assert_eq!(marks(drawn), marks(PACKAGED));
        }
    }

    #[test]
    fn the_packaged_icon_is_graded_in_the_mauve_a_fresh_install_wears() {
        let mauve = theme::sample(Appearance::DEFAULT).accent;

        assert_eq!(
            PACKAGED_STOPS.map(str::to_owned),
            [stop(theme::lifted(mauve, LIFTED_TOWARD_WHITE)), stop(mauve)]
        );
    }

    #[test]
    fn a_copy_of_the_blue_to_green_icon_packaged_before_is_known_as_ours() {
        let before = packaged_blue_to_green();

        assert_ne!(before, PACKAGED);
        assert!(AppIcon::is_the_packaged_copy(before.as_bytes()));
        assert!(!AppIcon::is_the_packaged_copy(b"<svg/>"));
    }

    #[test]
    fn the_packaged_icon_is_not_taken_for_one_drawn_here() {
        assert!(!AppIcon::drawn_here(PACKAGED.as_bytes()));
        assert!(!AppIcon::drawn_here(b""));
    }

    #[test]
    fn the_icon_is_drawn_as_a_square_picture_of_the_side_asked_for() {
        const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

        let icon = AppIcon::of(Appearance::DEFAULT);

        for side in [16_u32, 32, 64] {
            let picture = icon.png(side).expect("a picture");
            let width = u32::from_be_bytes(picture[16..20].try_into().expect("a width"));
            let height = u32::from_be_bytes(picture[20..24].try_into().expect("a height"));

            assert_eq!(picture[..8], PNG_SIGNATURE);
            assert_eq!((width, height), (side, side));
        }
    }
}
