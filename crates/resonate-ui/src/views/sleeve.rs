use std::{num::NonZeroUsize, time::Instant};

use ahash::AHashSet;
use gpui::{
    AnyElement, Context, Corners, Div, ImageId, Img, ObjectFit, Pixels as Across, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, relative,
};
use resonate_core::Theme;
use resonate_library::Raster;
use smallvec::SmallVec;

use crate::{
    backdrop::Backdrop,
    drawing::Drawer,
    models::{Forget as _, Picture, picture_of},
    motion::{self, Handover},
    recent::Recent,
    sleeve::{self, Edge, Pixels, Tones},
    theme,
    views::{
        kit::{self, right_to_left},
        mosaic,
        root::RootView,
        transport::handed_over,
    },
};

const SLEEVES_KEPT: NonZeroUsize = NonZeroUsize::new(8).expect("eight is not zero");

const TINTS_KEPT: NonZeroUsize = NonZeroUsize::new(32).expect("thirty-two is not zero");

const SLEEVE: &str = stringify!(sleeve);

const HEADING_AROUND_ITS_PARTS: f32 = 52.0;

const BAR_TINTED_FOR: f32 = 0.5;

const TOWARD_THE_RIGHT: f32 = 90.0;

const TOWARD_THE_LEFT: f32 = 270.0;

type Art = SmallVec<[Picture; mosaic::TILES]>;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Led {
    ByTheGround,
    ByThePicture(Edge),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Wanted {
    art: SmallVec<[ImageId; mosaic::TILES]>,
    led: Led,
    tones: Tones,
}

#[derive(Clone)]
struct Sleeve {
    ground: Picture,
    picture: Option<Picture>,
}

impl Sleeve {
    fn drawn_from(art: &Art, wanted: &Wanted) -> Option<Self> {
        let pixels: SmallVec<[Pixels<'_>; mosaic::TILES]> =
            art.iter().map(pixels_of).collect::<Option<_>>()?;
        let ground = raster(
            sleeve::ACROSS,
            sleeve::DOWN,
            sleeve::ground_bgra(&pixels, wanted.tones)?,
        )?;
        let picture = match (wanted.led, pixels.first()) {
            (Led::ByThePicture(edge), Some(first)) => {
                sleeve::picture_bgra(*first, wanted.tones, edge)
                    .and_then(|bgra| raster(first.width, first.height, bgra))
            }

            (Led::ByThePicture(_), None) | (Led::ByTheGround, _) => None,
        };

        Some(Self { ground, picture })
    }

    fn forget(self, cx: &mut Context<RootView>) {
        self.ground.forget(cx);
        self.picture.forget(cx);
    }
}

fn pixels_of(picture: &Picture) -> Option<Pixels<'_>> {
    let size = picture.size(0);

    Some(Pixels {
        width: usize::try_from(size.width.0).ok()?,
        height: usize::try_from(size.height.0).ok()?,
        bgra: picture.as_bytes(0)?,
    })
}

fn raster(width: usize, height: usize, bgra: Vec<u8>) -> Option<Picture> {
    picture_of(Raster {
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
        bgra,
    })
}

struct Worn {
    art: Art,
    led: Led,
}

#[derive(Clone)]
struct Laid {
    sleeve: Sleeve,
    led: Led,
}

pub(crate) struct Sleeves {
    worn: Option<Worn>,
    laid: Handover<Option<Wanted>, Option<Laid>>,
    kept: Recent<Wanted, Option<Sleeve>>,
    drawing: AHashSet<Wanted>,
}

impl Default for Sleeves {
    fn default() -> Self {
        Self {
            worn: None,
            laid: Handover::default(),
            kept: Recent::new(SLEEVES_KEPT),
            drawing: AHashSet::new(),
        }
    }
}

impl Sleeves {
    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_drawing(&self) -> bool {
        !self.drawing.is_empty()
    }

    #[cfg(test)]
    fn is_handing_over(&self) -> bool {
        self.laid.leaving().is_some()
    }
}

pub(crate) struct BarTint {
    sampled: Recent<ImageId, Option<u32>>,
    sampling: AHashSet<ImageId>,
    shown: Handover<Option<u32>, Option<u32>>,
}

impl Default for BarTint {
    fn default() -> Self {
        Self {
            sampled: Recent::new(TINTS_KEPT),
            sampling: AHashSet::new(),
            shown: Handover::default(),
        }
    }
}

impl BarTint {
    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_sampling(&self) -> bool {
        !self.sampling.is_empty()
    }

    #[cfg(any(test, feature = "lab"))]
    pub(crate) fn is_handing_over(&self) -> bool {
        self.shown.leaving().is_some()
    }
}

fn is_plain() -> bool {
    matches!(
        theme::worn().theme,
        Theme::HighContrast | Theme::HighContrastLight
    )
}

fn sleeve_height() -> f32 {
    let heading = theme::header_height()
        + theme::way_back_height()
        + kit::hero_side()
        + HEADING_AROUND_ITS_PARTS;

    heading / sleeve::HEADING_TAKES
}

impl RootView {
    pub(crate) fn wears_the_ground_of(
        &self,
        art: impl IntoIterator<Item = Picture>,
        cx: &mut Context<Self>,
    ) {
        self.wears_a_sleeve(art, Led::ByTheGround, cx);
    }

    pub(crate) fn wears_the_picture(&self, art: Option<Picture>, cx: &mut Context<Self>) {
        let edge = if right_to_left() {
            Edge::Left
        } else {
            Edge::Right
        };

        self.wears_a_sleeve(art, Led::ByThePicture(edge), cx);
    }

    fn wears_a_sleeve(
        &self,
        art: impl IntoIterator<Item = Picture>,
        led: Led,
        cx: &mut Context<Self>,
    ) {
        let art: Art = art.into_iter().take(mosaic::TILES).collect();

        if art.is_empty() || is_plain() {
            return;
        }

        self.browsing
            .update(cx, |panes, _| panes.sleeves.worn = Some(Worn { art, led }));
    }

    pub(crate) fn sleeve_taken_off(&self, cx: &mut Context<Self>) {
        self.browsing
            .update(cx, |panes, _| panes.sleeves.worn = None);
    }

    pub(crate) fn sleeves_beneath(
        &self,
        corners: Corners<Across>,
        cx: &mut Context<Self>,
    ) -> SmallVec<[AnyElement; 2]> {
        let worn = self
            .browsing
            .update(cx, |panes, _| panes.sleeves.worn.take());

        match worn {
            None => self.lay_the_sleeve(None, None, cx),
            Some(worn) => self.lay_what_is_worn(worn, cx),
        }

        let laid = &self.browsing.read(cx).sleeves.laid;
        let serial = laid.serial();
        let handing = laid.leaving().is_some();
        let left = laid.leaving().and_then(|leaving| leaving.what.clone());
        let shown = laid.shown().cloned().flatten();

        let leaving = left.map(|laid| {
            handed_over(
                sleeve_drawn(laid, corners),
                ("sleeve-leaving", serial),
                true,
                motion::leaving_opacity,
            )
            .into_any_element()
        });
        let arriving = shown.map(|laid| {
            handed_over(
                sleeve_drawn(laid, corners),
                ("sleeve", serial),
                handing,
                motion::arriving_opacity,
            )
            .into_any_element()
        });

        leaving.into_iter().chain(arriving).collect()
    }

    fn lay_the_sleeve(&self, wanted: Option<Wanted>, laid: Option<Laid>, cx: &mut Context<Self>) {
        self.browsing.update(cx, |panes, _| {
            panes.sleeves.laid.show(wanted, laid, Instant::now());
        });
    }

    fn lay_what_is_worn(&self, Worn { art, led }: Worn, cx: &mut Context<Self>) {
        let wanted = Wanted {
            art: art.iter().map(|picture| picture.id).collect(),
            led,
            tones: Tones::of_the_theme(),
        };
        let kept = self
            .browsing
            .update(cx, |panes, _| panes.sleeves.kept.get(&wanted).cloned());

        let Some(kept) = kept else {
            self.draw_the_sleeve(art, wanted, cx);

            if self.browsing.read(cx).sleeves.laid.shown().is_none() {
                self.lay_the_sleeve(None, None, cx);
            }

            return;
        };

        self.lay_the_sleeve(Some(wanted), kept.map(|sleeve| Laid { sleeve, led }), cx);
    }

    fn draw_the_sleeve(&self, art: Art, wanted: Wanted, cx: &mut Context<Self>) {
        let begun = self
            .browsing
            .update(cx, |panes, _| panes.sleeves.drawing.insert(wanted.clone()));

        if !begun {
            return;
        }

        let asked = wanted.clone();
        let drawing = cx
            .global::<Drawer>()
            .draw(move || Sleeve::drawn_from(&art, &asked));

        cx.spawn(async move |this, cx| {
            let sleeve = drawing.await.flatten();
            let landed = this.update(cx, |this, cx| {
                let left = this.browsing.update(cx, |panes, _| {
                    let sleeves = &mut panes.sleeves;

                    sleeves.drawing.remove(&wanted);
                    sleeves.kept.insert(wanted, sleeve)
                });

                for sleeve in left.into_iter().flatten() {
                    sleeve.forget(cx);
                }

                cx.notify();
            });
            let _ = landed;
        })
        .detach();
    }

    pub(crate) fn bar_tint(
        &self,
        art: Option<&Picture>,
        corners: Corners<Across>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let colour = match art {
            Some(art) if !is_plain() => self.colour_of(art, cx)?,
            Some(_) | None => None,
        };
        let now = Instant::now();

        let (serial, left) = self.now_playing.update(cx, |now_playing, _| {
            let shown = &mut now_playing.tint.shown;

            shown.show(colour, colour, now);
            (shown.serial(), shown.leaving().map(|leaving| leaving.what))
        });
        let handing = left.is_some();

        Some(
            div()
                .absolute()
                .inset_0()
                .children(left.flatten().map(|colour| {
                    handed_over(
                        tinted_bar(colour, corners),
                        ("bar-tint-leaving", serial),
                        true,
                        motion::leaving_opacity,
                    )
                }))
                .children(colour.map(|colour| {
                    handed_over(
                        tinted_bar(colour, corners),
                        ("bar-tint", serial),
                        handing,
                        motion::arriving_opacity,
                    )
                })),
        )
    }

    fn colour_of(&self, art: &Picture, cx: &mut Context<Self>) -> Option<Option<u32>> {
        let id = art.id;
        let (kept, begun) = self.now_playing.update(cx, |now_playing, _| {
            let tint = &mut now_playing.tint;

            let kept = tint.sampled.get(&id).copied();
            let begun = kept.is_none() && tint.sampling.insert(id);

            (kept, begun)
        });

        if begun {
            let art = art.clone();
            let sampling = cx.global::<Drawer>().draw(move || {
                let Pixels {
                    width,
                    height,
                    bgra,
                } = pixels_of(&art)?;

                Backdrop::sampled(width, height, bgra).map(|backdrop| backdrop.glows[0])
            });

            cx.spawn(async move |this, cx| {
                let colour = sampling.await.flatten();
                let landed = this.update(cx, |this, cx| {
                    this.now_playing.update(cx, |now_playing, _| {
                        now_playing.tint.sampling.remove(&id);

                        let _evicted = now_playing.tint.sampled.insert(id, colour);
                    });
                    cx.notify();
                });
                let _ = landed;
            })
            .detach();
        }

        kept.or_else(|| self.now_playing.read(cx).tint.shown.shown().copied())
    }
}

fn sleeve_drawn(laid: Laid, corners: Corners<Across>) -> Div {
    let Laid {
        sleeve: Sleeve { ground, picture },
        led,
    } = laid;
    let height = px(sleeve_height());
    let rounded = |drawn: Img| match right_to_left() {
        true => drawn.rounded_tl(corners.top_left),
        false => drawn.rounded_tr(corners.top_right),
    };

    div()
        .debug_selector(|| SLEEVE.to_owned())
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(height)
        .overflow_hidden()
        .child(
            rounded(img(ground))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .object_fit(ObjectFit::Fill),
        )
        .when_some(picture, |sleeve, picture| {
            let drawn = rounded(img(picture))
                .absolute()
                .top_0()
                .size(height)
                .object_fit(ObjectFit::Cover);

            sleeve.child(match led {
                Led::ByThePicture(Edge::Left) => drawn.left_0(),
                Led::ByThePicture(Edge::Right) | Led::ByTheGround => drawn.right_0(),
            })
        })
}

fn tinted_bar(colour: u32, corners: Corners<Across>) -> Div {
    let shade = sleeve::tint(colour, Tones::of_the_bar());
    let bar = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(relative(BAR_TINTED_FOR));
    let (bar, angle) = if right_to_left() {
        (
            bar.right_0().rounded_br(corners.bottom_right),
            TOWARD_THE_LEFT,
        )
    } else {
        (
            bar.left_0().rounded_bl(corners.bottom_left),
            TOWARD_THE_RIGHT,
        )
    };

    bar.bg(linear_gradient(
        angle,
        linear_color_stop(theme::tinted(shade, u8::MAX), 0.0),
        linear_color_stop(theme::tinted(shade, 0), 1.0),
    ))
}

#[cfg(test)]
mod tests {
    use std::thread;

    use gpui::TestAppContext;
    use resonate_core::Appearance;
    use resonate_lab::SceneName;

    use super::*;
    use crate::{Pane, Selection, driven::Driven};

    fn drawn_once_settled(driven: &mut Driven) -> bool {
        driven.settle();
        driven.until(|root, cx| !root.browsing.read(cx).sleeves.is_drawing());
        handed_over_whole(driven);

        driven.cx.debug_bounds(SLEEVE).is_some()
    }

    fn handed_over_whole(driven: &mut Driven) {
        let began = Instant::now();

        while driven.read(|root, cx| root.browsing.read(cx).sleeves.is_handing_over()) {
            assert!(began.elapsed() < motion::HANDS_OVER * 20);

            thread::sleep(motion::HANDS_OVER / 4);
            driven.root.update(&mut driven.cx, |_, cx| cx.notify());
            driven.settle();
        }
    }

    fn first_album(driven: &mut Driven) -> Selection {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Albums, cx);
        });
        driven.settle();

        driven
            .read(|root, cx| root.library.read(cx).albums().first().map(|album| album.id))
            .map(Selection::Album)
            .expect("an album held")
    }

    fn first_artist(driven: &mut Driven) -> Selection {
        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Artists, cx);
        });
        driven.settle();

        driven
            .read(|root, cx| {
                root.library
                    .read(cx)
                    .artists()
                    .first()
                    .map(|artist| artist.id)
            })
            .map(Selection::Artist)
            .expect("an artist held")
    }

    #[gpui::test]
    fn an_opened_album_or_artist_wears_a_sleeve_and_a_listing_wears_none(cx: &mut TestAppContext) {
        let (mut driven, _staged) = Driven::staged(cx, SceneName::HugeLibrary);

        assert!(!drawn_once_settled(&mut driven));

        for first in [first_album, first_artist] {
            let opened = first(&mut driven);

            assert!(!drawn_once_settled(&mut driven));

            driven
                .root
                .update(&mut driven.cx, |root, cx| root.opened(opened, cx));

            assert!(drawn_once_settled(&mut driven), "{opened:?}");
        }
    }

    #[gpui::test]
    fn a_sleeve_left_for_a_listing_fades_out_beneath_it(cx: &mut TestAppContext) {
        let (mut driven, _staged) = Driven::staged(cx, SceneName::HugeLibrary);

        let opened = first_album(&mut driven);

        driven
            .root
            .update(&mut driven.cx, |root, cx| root.opened(opened, cx));

        assert!(drawn_once_settled(&mut driven));

        driven.root.update(&mut driven.cx, |root, cx| {
            root.set_pane(Pane::Statistics, cx);
        });
        driven.settle();

        assert!(driven.read(|root, cx| root.browsing.read(cx).sleeves.is_handing_over()));
        assert!(driven.cx.debug_bounds(SLEEVE).is_some());

        handed_over_whole(&mut driven);

        assert!(driven.cx.debug_bounds(SLEEVE).is_none());
    }

    #[gpui::test]
    fn a_high_contrast_theme_wears_no_sleeve(cx: &mut TestAppContext) {
        let (mut driven, _staged) = Driven::staged(cx, SceneName::HugeLibrary);

        driven.wearing_alone();

        let opened = first_album(&mut driven);
        let worn = theme::worn();

        theme::wear(Appearance {
            theme: Theme::HighContrast,
            ..worn
        });
        driven
            .root
            .update(&mut driven.cx, |root, cx| root.opened(opened, cx));

        let drawn = drawn_once_settled(&mut driven);

        theme::wear(worn);

        assert!(!drawn);
    }
}
