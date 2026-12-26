use std::{sync::Arc, time::Duration};

use gpui::{AnyElement, App, Context, MouseButton, Pixels, Point, Window, prelude::*, px};
use resonate_core::{Frames, SampleRate, TrackId};
use resonate_engine::{Command, LoopEdit, LoopEnd, Nudged, Placement, QueueItem, TrackState};
use resonate_library::{Bookmark, BookmarkId, Library, Track};

use crate::{
    Notice, format,
    icons::Icon,
    toast::{self},
    views::{
        kit, menu::Menu, root::RootView, slider::Handle, transport::along,
        zones::NAMING_FIELD_WIDTH,
    },
    words,
};

#[derive(Clone, Debug, Default)]
pub(crate) struct Marks {
    bookmarks: Vec<Bookmark>,
    parts: Vec<Track>,
}

impl Marks {
    pub(crate) fn read(library: &Library, track: TrackId) -> Self {
        let bookmarks = library.bookmarks_of(track).unwrap_or_else(|error| {
            tracing::warn!(%error, "the bookmarks of a track could not be read");
            Vec::new()
        });
        let parts = library.parts_of_the_file(track).unwrap_or_else(|error| {
            tracing::warn!(%error, "the parts of a file could not be read");
            Vec::new()
        });

        Self { bookmarks, parts }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LoopDrawn {
    pub(crate) from: f32,
    pub(crate) to: Option<f32>,
}

impl LoopDrawn {
    pub(crate) fn of(track: &TrackState) -> Option<Self> {
        let looped = track.looped?;
        let duration = track.duration?;

        Some(Self {
            from: format::progress(looped.a, Some(duration)),
            to: looped.b.map(|b| format::progress(b, Some(duration))),
        })
    }
}

enum Place {
    Part(Box<Track>),
    Kept(Bookmark),
}

impl Place {
    fn in_the_file(&self, row_starts: Frames, rate: SampleRate) -> Frames {
        match self {
            Self::Part(part) => part.span.map_or(Frames::ZERO, |span| span.start()),
            Self::Kept(mark) => row_starts.saturating_add(Frames::from_duration(mark.at, rate)),
        }
    }
}

fn named_at(at: Duration, name: Option<&str>) -> String {
    let at = format::spanned(at);

    match name {
        Some(name) => words::looping::PlaceNamed { at, name }.said(),
        None => at,
    }
}

impl RootView {
    pub(crate) fn edit_the_loop(&self, edit: LoopEdit, cx: &mut Context<Self>) {
        self.send(Command::Loop(edit), cx);
    }

    pub(crate) fn heard_now(&self, cx: &mut Context<Self>) -> Option<(TrackState, Frames)> {
        let model = self.player.read(cx);
        let track = model.state().current?;

        Some((track, model.shown_position().unwrap_or(track.position)))
    }

    pub(crate) fn loop_from_now(&self, cx: &mut Context<Self>) {
        if let Some((_, at)) = self.heard_now(cx) {
            self.edit_the_loop(LoopEdit::StartAt(at), cx);
        }
    }

    pub(crate) fn loop_to_now(&self, cx: &mut Context<Self>) {
        if let Some((_, at)) = self.heard_now(cx) {
            self.edit_the_loop(LoopEdit::EndAt(at), cx);
        }
    }

    pub(crate) fn bookmark_now(&self, cx: &mut Context<Self>) {
        let Some(track) = self.playing_now(cx).track else {
            return;
        };

        if let Some((state, at)) = self.heard_now(cx) {
            self.keep_a_bookmark(track, at.to_duration(state.source.rate), cx);
        }
    }

    pub(crate) fn keep_a_bookmark(&self, track: TrackId, at: Duration, cx: &mut Context<Self>) {
        let library = self.library.read(cx).catalog();
        let kept = cx
            .background_executor()
            .spawn(async move { library.add_bookmark(track, at, None) });

        cx.spawn(async move |_, cx| {
            let kept = kept.await;

            cx.update(|cx| match kept {
                Ok(Some(_)) => toast::tell(
                    Notice::Done(words::looping::bookmarked_at(format::spanned(at))),
                    cx,
                ),

                Ok(None) => {
                    tracing::debug!(%track, "a bookmark was asked of a row the catalog no longer holds");
                }

                Err(error) => {
                    tracing::error!(%error, "a bookmark could not be kept");
                    toast::tell(
                        toast::could_not(words::looping::keep_that_bookmark(), &error),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn forget_a_bookmark(&self, id: BookmarkId, at: Duration, cx: &mut Context<Self>) {
        let library = self.library.read(cx).catalog();
        let forgotten = cx
            .background_executor()
            .spawn(async move { library.forget_bookmark(id) });

        cx.spawn(async move |_, cx| {
            let forgotten = forgotten.await;

            cx.update(|cx| match forgotten {
                Ok(true) => toast::tell(
                    Notice::Done(words::looping::bookmark_forgotten(format::spanned(at))),
                    cx,
                ),
                Ok(false) => {}

                Err(error) => {
                    tracing::error!(%error, "a bookmark could not be forgotten");
                    toast::tell(
                        toast::could_not(words::looping::forget_that_bookmark(), &error),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(crate) fn name_a_bookmark(
        &mut self,
        id: BookmarkId,
        held: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_naming_the_zone(window, cx);
        self.sheets
            .update(cx, |sheets, cx| sheets.name_a_bookmark(id, cx));
        self.typed.bookmark_name.update(cx, |field, cx| {
            field.set_text(held.unwrap_or_default(), cx);
            field.take_focus_and_select(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn bookmark_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.sheets.read(cx).naming_a_bookmark() else {
            return;
        };
        let name = self.typed.bookmark_name.read(cx).text().trim().to_owned();
        let library = self.library.read(cx).catalog();

        self.stop_naming_a_bookmark(window, cx);

        let renamed = cx
            .background_executor()
            .spawn(async move { library.rename_bookmark(id, Some(&name)) });

        cx.spawn(async move |_, cx| {
            let renamed = renamed.await;

            cx.update(|cx| {
                if let Err(error) = renamed {
                    tracing::error!(%error, "a bookmark could not be named");
                    toast::tell(
                        toast::could_not(words::looping::name_that_bookmark(), &error),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub(crate) fn stop_naming_a_bookmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .sheets
            .update(cx, |sheets, cx| sheets.stop_naming_a_bookmark(cx))
        {
            return;
        }

        self.typed
            .bookmark_name
            .update(cx, |field, cx| field.clear(cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn bookmark_naming_field(&self, cx: &mut Context<Self>) -> AnyElement {
        kit::framed_field("bookmark-naming", true)
            .w(px(NAMING_FIELD_WIDTH))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.stop_naming_a_bookmark(window, cx);
            }))
            .child(self.typed.bookmark_name.clone())
            .into_any_element()
    }

    fn jump_to_a_part(&mut self, part: &Track, cx: &mut Context<Self>) {
        let queued = self.player.read(cx).queue();

        if let Some(row) = queued.iter().position(|item| item.id == part.id) {
            self.send_by_position(Command::JumpTo(row), cx);
            return;
        }

        self.library.update(cx, |library, _| {
            library.remember(std::slice::from_ref(part))
        });
        self.send(
            Command::Insert {
                items: vec![QueueItem {
                    id: part.id,
                    location: part.location.clone(),
                    span: part.span,
                }],
                at: Placement::Next,
                play: false,
            },
            cx,
        );
        self.send(Command::Next, cx);
    }

    pub(crate) fn marks_held(&self, track: TrackId, cx: &App) -> Option<Arc<Marks>> {
        self.menu.read(cx).marks_of(track)
    }

    pub(crate) fn seek_rail_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> Menu {
        let menu = Menu::at(at);
        let Some((state, _)) = self.heard_now(cx) else {
            return menu;
        };
        let Some(duration) = state.duration else {
            return menu;
        };
        let Some(fraction) = self.rails.read(cx).rail(Handle::Seek).fraction_at(at) else {
            return menu;
        };

        let here = along(duration, fraction);
        let track = self.playing_now(cx).track;
        let looped = state.looped;
        let rate = state.source.rate;

        menu.does(
            Icon::Repeat,
            words::looping::loop_from_here(),
            move |this, _, cx| {
                this.edit_the_loop(LoopEdit::StartAt(here), cx);
            },
        )
        .does(
            Icon::Repeat,
            words::looping::loop_to_here(),
            move |this, _, cx| {
                this.edit_the_loop(LoopEdit::EndAt(here), cx);
            },
        )
        .when_some(looped, |menu, looped| {
            menu.nests(Icon::Speed, words::looping::move_the_loop(), |menu| {
                nudges(menu, looped.b.is_some())
            })
            .does(
                Icon::Discard,
                words::looping::clear_the_loop(),
                |this, _, cx| {
                    this.edit_the_loop(LoopEdit::Clear, cx);
                },
            )
        })
        .when_some(track, |menu, track| {
            menu.apart().does(
                Icon::Pin,
                words::looping::bookmark_here(),
                move |this, _, cx| {
                    this.keep_a_bookmark(track, here.to_duration(rate), cx);
                },
            )
        })
    }
}

fn nudging(
    end: LoopEnd,
    nudged: Nudged,
) -> impl Fn(&mut RootView, &mut Window, &mut Context<RootView>) + 'static {
    move |this, _, cx| this.edit_the_loop(LoopEdit::Nudge(end, nudged), cx)
}

fn nudges(menu: Menu, closed: bool) -> Menu {
    let menu = menu
        .does(
            Icon::Previous,
            words::looping::start_earlier(),
            nudging(LoopEnd::A, Nudged::Earlier),
        )
        .does(
            Icon::Next,
            words::looping::start_later(),
            nudging(LoopEnd::A, Nudged::Later),
        );

    if !closed {
        return menu;
    }
    menu.does(
        Icon::Previous,
        words::looping::end_earlier(),
        nudging(LoopEnd::B, Nudged::Earlier),
    )
    .does(
        Icon::Next,
        words::looping::end_later(),
        nudging(LoopEnd::B, Nudged::Later),
    )
}

impl Menu {
    pub(crate) fn marks(self, track: TrackId, marks: &Marks, row: &TrackState) -> Self {
        let rate = row.source.rate;
        let row_starts = marks
            .parts
            .iter()
            .find(|part| part.id == track)
            .and_then(|part| part.span)
            .map_or(Frames::ZERO, |span| span.start());
        let mut places: Vec<Place> = marks
            .parts
            .iter()
            .cloned()
            .map(|part| Place::Part(Box::new(part)))
            .chain(marks.bookmarks.iter().cloned().map(Place::Kept))
            .collect();

        places.sort_by_key(|place| place.in_the_file(row_starts, rate));

        let kept = marks.bookmarks.clone();
        let namable = marks.bookmarks.clone();

        self.does(
            Icon::Pin,
            words::looping::bookmark_this_moment(),
            move |this, _, cx| this.bookmark_now(cx),
        )
        .nests(
            Icon::Clock,
            words::looping::bookmarks_and_chapters(),
            move |mut menu| {
                for place in places {
                    menu = match place {
                        Place::Part(part) => {
                            let title = part.title.clone();

                            menu.does(Icon::Tracks, title, move |this, _, cx| {
                                this.jump_to_a_part(&part, cx);
                            })
                        }

                        Place::Kept(mark) => {
                            let at = mark.at;

                            menu.does(
                                Icon::Pin,
                                named_at(at, mark.name.as_deref()),
                                move |this, _, cx| this.seek_to_moment(at, cx),
                            )
                        }
                    };
                }
                menu
            },
        )
        .nests(
            Icon::Rename,
            words::looping::name_a_bookmark(),
            move |mut menu| {
                for mark in namable {
                    let (id, at, held) = (mark.id, mark.at, mark.name);

                    menu = menu.does(
                        Icon::Pin,
                        named_at(at, held.as_deref()),
                        move |this, window, cx| this.name_a_bookmark(id, held.clone(), window, cx),
                    );
                }
                menu
            },
        )
        .nests(
            Icon::Discard,
            words::looping::forget_a_bookmark(),
            move |mut menu| {
                for mark in kept {
                    let (id, at) = (mark.id, mark.at);

                    menu = menu.does(
                        Icon::Pin,
                        named_at(at, mark.name.as_deref()),
                        move |this, _, cx| this.forget_a_bookmark(id, at, cx),
                    );
                }
                menu
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use resonate_library::TrackQuery;

    use super::*;
    use crate::{
        driven::{Driven, Folder},
        views::{Pane, menu::Offered},
    };

    fn offered(driven: &mut Driven) -> Vec<String> {
        driven.read(|root, cx| {
            root.menu
                .read(cx)
                .opened()
                .map(Menu::labels)
                .unwrap_or_default()
        })
    }

    fn named(prefix: &str, id: usize) -> &'static str {
        Box::leak(format!("{prefix}-{id}").into_boxed_str())
    }

    fn pressed(driven: &mut Driven, offered: Option<Offered>) {
        match offered {
            Some(Offered::Here(at)) => driven.click(named("menu-entry", at)),

            Some(Offered::Beneath(at, under)) => {
                driven.click(named("menu-entry", at));
                driven.click(named(&format!("menu-beneath-{at}"), under));
            }

            None => panic!("the menu offers no such entry"),
        }
    }

    fn press(driven: &mut Driven, label: &str) {
        let offered = driven.read(|root, cx| root.menu.read(cx).opened()?.offering(label));

        pressed(driven, offered);
    }

    fn press_under(driven: &mut Driven, nest: &str, label: &str) {
        let offered =
            driven.read(|root, cx| root.menu.read(cx).opened()?.offering_under(nest, label));

        pressed(driven, offered);
    }

    fn looped(driven: &mut Driven) -> Option<resonate_engine::Loop> {
        driven.read(|root, cx| root.player.read(cx).state().current?.looped)
    }

    #[gpui::test]
    fn the_seek_rail_sets_a_loop_where_it_is_pressed_moves_it_and_clears_it(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let song = folder.tone("song.wav", 10);
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&[song]);
        driven.right_click("seek");
        press(&mut driven, words::looping::loop_to_here());
        driven.until(|root, cx| {
            root.player
                .read(cx)
                .state()
                .current
                .is_some_and(|track| track.looped.is_some())
        });

        let set = looped(&mut driven).expect("a loop");
        let drawn = driven.read(|root, cx| {
            root.player
                .read(cx)
                .state()
                .current
                .as_ref()
                .and_then(LoopDrawn::of)
        });

        driven.right_click("seek");

        let offered_on_a_loop = offered(&mut driven);

        press(&mut driven, words::looping::clear_the_loop());
        driven.until(|root, cx| {
            root.player
                .read(cx)
                .state()
                .current
                .is_some_and(|track| track.looped.is_none())
        });

        assert_eq!(set.a, Frames::ZERO);
        assert!(set.b.is_some_and(|b| b > Frames::ZERO));
        assert!(drawn.is_some_and(
            |drawn| drawn.from == 0.0 && drawn.to.is_some_and(|to| to > 0.25 && to < 0.75)
        ));
        assert!(offered_on_a_loop.contains(&words::looping::end_later().to_owned()));
        assert!(offered_on_a_loop.contains(&words::looping::clear_the_loop().to_owned()));
    }

    #[gpui::test]
    fn a_bookmark_kept_from_what_plays_is_listed_beside_it_and_forgotten_from_there(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let song = folder.tone("song.wav", 10);
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&TrackQuery::default())
            .expect("the catalog reads")
            .remove(0)
            .id;
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.play(&[song]);
        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press(&mut driven, words::looping::bookmark_this_moment());
        driven.until(|_, _| {
            library
                .bookmarks_of(track)
                .is_ok_and(|kept| !kept.is_empty())
        });

        let kept = library.bookmarks_of(track).expect("the bookmarks read");
        let label = named_at(kept[0].at, None);

        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));

        let listed = offered(&mut driven);

        press_under(
            &mut driven,
            words::looping::bookmarks_and_chapters(),
            &label,
        );
        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press_under(&mut driven, words::looping::forget_a_bookmark(), &label);
        driven.until(|_, _| {
            library
                .bookmarks_of(track)
                .is_ok_and(|kept| kept.is_empty())
        });

        assert_eq!(kept.len(), 1);
        assert_eq!(
            listed.iter().filter(|offered| **offered == label).count(),
            3
        );
    }

    fn name_it(driven: &mut Driven, label: &str, typed: &str) {
        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press_under(driven, words::looping::name_a_bookmark(), label);
        driven.until(a_bookmark_being_named);

        match typed.is_empty() {
            true => driven.cx.simulate_keystrokes("backspace"),
            false => driven.cx.simulate_input(typed),
        }

        driven.cx.simulate_keystrokes("enter");
        driven.until(|root, cx| !a_bookmark_being_named(root, cx));
    }

    fn a_bookmark_being_named(root: &RootView, cx: &gpui::App) -> bool {
        root.sheets.read(cx).naming_a_bookmark().is_some()
    }

    #[gpui::test]
    fn what_plays_is_kept_timed_shown_and_taken_out_from_its_own_menu(cx: &mut TestAppContext) {
        let folder = Folder::new();
        let song = folder.tone("song.wav", 10);
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let mut driven = Driven::opened_in(cx, library, &folder);

        driven.play(&[song]);
        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));

        let labels = offered(&mut driven);

        press_under(
            &mut driven,
            words::transport::sleep_timer(),
            words::transport::end_of_track(),
        );
        driven.until(|root, cx| root.player.read(cx).state().sleeping.is_some());

        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press_under(
            &mut driven,
            words::transport::sleep_timer(),
            words::transport::sleep_off(),
        );
        driven.until(|root, cx| root.player.read(cx).state().sleeping.is_none());

        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press_under(&mut driven, words::menu::go_to(), Pane::Lyrics.label());

        let shown = driven.read(|root, _| root.pane);

        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press(&mut driven, words::menu::take_out());
        driven.until(|root, cx| root.player.read(cx).queue().is_empty());

        for label in [
            words::menu::add_to_playlist(),
            words::menu::favour(),
            words::menu::lyrics_into_the_tags(),
            words::menu::copy_title(),
        ] {
            assert!(labels.iter().any(|offered| offered == label), "{label}");
        }

        assert_eq!(shown, Pane::Lyrics);
    }

    fn held_name(library: &Library, track: TrackId) -> Option<String> {
        library.bookmarks_of(track).expect("the bookmarks read")[0]
            .name
            .clone()
    }

    #[gpui::test]
    fn a_bookmark_is_named_from_what_plays_listed_by_the_name_renamed_and_cleared(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let song = folder.tone("song.wav", 10);
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&TrackQuery::default())
            .expect("the catalog reads")
            .remove(0)
            .id;
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.play(&[song]);
        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press(&mut driven, words::looping::bookmark_this_moment());
        driven.until(|_, _| {
            library
                .bookmarks_of(track)
                .is_ok_and(|kept| !kept.is_empty())
        });

        let at = library.bookmarks_of(track).expect("the bookmarks read")[0].at;
        let plain = named_at(at, None);
        let chorus = named_at(at, Some("Chorus"));
        let bridge = named_at(at, Some("Bridge"));

        name_it(&mut driven, &plain, "Chorus");

        let first = held_name(&library, track);

        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));

        let listed_named = offered(&mut driven);

        driven.cx.simulate_keystrokes("escape");
        name_it(&mut driven, &chorus, "Bridge");

        let renamed = held_name(&library, track);

        name_it(&mut driven, &bridge, "   ");

        let blank = held_name(&library, track);

        name_it(&mut driven, &plain, "Verse");
        name_it(&mut driven, &named_at(at, Some("Verse")), "");

        let cleared = held_name(&library, track);

        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));

        let listed_cleared = offered(&mut driven);

        assert_eq!(first.as_deref(), Some("Chorus"));
        assert_eq!(
            listed_named
                .iter()
                .filter(|offered| **offered == chorus)
                .count(),
            3
        );
        assert_eq!(renamed.as_deref(), Some("Bridge"));
        assert_eq!(blank, None);
        assert_eq!(cleared, None);
        assert_eq!(
            listed_cleared
                .iter()
                .filter(|offered| **offered == plain)
                .count(),
            3
        );
    }

    #[gpui::test]
    fn escape_stops_naming_a_bookmark_keeping_no_name_and_gives_the_switcher_back(
        cx: &mut TestAppContext,
    ) {
        let folder = Folder::new();
        let song = folder.tone("song.wav", 10);
        let library = Arc::new(Library::open_in_memory().expect("a catalog in memory"));

        Driven::scanned(&library, &folder);

        let track = library
            .tracks(&TrackQuery::default())
            .expect("the catalog reads")
            .remove(0)
            .id;
        let mut driven = Driven::opened_in(cx, Arc::clone(&library), &folder);

        driven.play(&[song]);
        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press(&mut driven, words::looping::bookmark_this_moment());
        driven.until(|_, _| {
            library
                .bookmarks_of(track)
                .is_ok_and(|kept| !kept.is_empty())
        });

        let plain = named_at(
            library.bookmarks_of(track).expect("the bookmarks read")[0].at,
            None,
        );

        driven.right_click("playing-title");
        driven.until(|root, cx| root.menu_is_open(cx));
        press_under(&mut driven, words::looping::name_a_bookmark(), &plain);
        driven.until(a_bookmark_being_named);

        let field_drawn = driven.cx.debug_bounds("bookmark-naming").is_some();

        driven.cx.simulate_input("Chorus");
        driven.cx.simulate_keystrokes("escape");
        driven.until(|root, cx| !a_bookmark_being_named(root, cx));

        let switcher_back = driven.cx.debug_bounds("zones").is_some();
        let typed = driven.read(|root, cx| root.typed.bookmark_name.read(cx).text().to_owned());

        assert!(field_drawn, "the bookmark's name was asked for nowhere");
        assert!(switcher_back, "the zone switcher did not come back");
        assert_eq!(typed, "");
        assert_eq!(held_name(&library, track), None, "escape kept the name");
    }
}
