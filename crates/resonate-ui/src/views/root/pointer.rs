use std::hash::{Hash as _, Hasher as _};

use ahash::AHasher;
use gpui::{
    App, Canvas, Context, Div, ElementId, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
    SharedString, Stateful, Window, canvas, div, prelude::*, px, rgb,
};
use resonate_library::ArtistFound;

use super::{Pane, Pointer, RootView, UnderThePointer};
use crate::{
    ResonateApp, Selection,
    serial::Serial,
    serving::Place,
    theme,
    views::{
        browser::{ArtistShows, DiscographyFilter},
        field::Composing,
        hint::Names,
        kit::EndsInAnEllipsis,
        pointed::{self, LitUnderThePointer},
        sheets::Sheet,
        spoken::{Spelt, Spoken},
    },
};

impl RootView {
    pub(super) fn let_the_control_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.disarm(cx);

        let let_go = self.controls.lets_go(window, cx) | self.standing_controls.lets_go(window, cx);
        let remotely_held = self
            .settings_pane
            .read(cx)
            .remotely
            .controls
            .holds_the_caret(window);

        if remotely_held {
            window.blur(cx);
        }

        let let_go = let_go | remotely_held;

        if let_go {
            cx.notify();
        }
    }

    pub(super) fn laid_out(&self, cx: &App) -> u64 {
        let library = self.library.read(cx);
        let shown = &self.settings_pane.read(cx).shown;
        let mut stamp = AHasher::default();

        self.pane.hash(&mut stamp);
        shown.category.hash(&mut stamp);
        shown.page.hash(&mut stamp);
        self.player.read(cx).queued().revision.hash(&mut stamp);
        library.albums().identity().hash(&mut stamp);
        library.artists().identity().hash(&mut stamp);
        library.tracks().identity().hash(&mut stamp);
        library.playlists().len().hash(&mut stamp);

        if self.pane.lands_where_it_was_left() {
            let offset = self
                .scroll_of(self.pane, cx)
                .0
                .borrow()
                .base_handle
                .offset();

            f32::from(offset.y).to_bits().hash(&mut stamp);
        }
        stamp.finish()
    }

    pub(super) fn moved_under_a_still_pointer(&mut self, window: &Window, cx: &App) -> bool {
        let under = UnderThePointer {
            at: window.mouse_position(),
            laid_out: self.laid_out(cx),
        };
        let moved = under.moved_since(self.under_the_pointer);

        self.under_the_pointer = Some(under);
        moved
    }

    pub(crate) fn focused_control_named(&self, window: &Window, cx: &App) -> Option<SharedString> {
        if !window.last_input_was_keyboard() {
            return None;
        }

        self.controls
            .caption_of_the_focused(window)
            .or_else(|| self.standing_controls.caption_of_the_focused(window))
            .or_else(|| {
                self.settings_pane
                    .read(cx)
                    .remotely
                    .controls
                    .caption_of_the_focused(window)
            })
    }

    pub(super) fn hints_are_wanted(&self, cx: &App) -> bool {
        self.pointer_inside
            && !self.rails.read(cx).is_held()
            && self.curve_grip.read(cx).held().is_none()
            && !self.something_stands_over_the_pane(cx)
            && !cx.has_active_drag()
    }

    pub(super) fn pointer_watch(&self, cx: &mut Context<Self>) -> Canvas<()> {
        let watching = cx.entity();

        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let left = watching.clone();

                window.on_mouse_event(move |_: &MouseExitEvent, _, window, cx| {
                    pointed::let_go(window);
                    left.update(cx, |this, cx| this.pointer_moved_to(Pointer::Gone, cx));
                });

                let came_back = watching.clone();

                window.on_mouse_event(move |_: &MouseMoveEvent, _, _, cx| {
                    came_back.update(cx, |this, cx| {
                        this.pointer_moved_to(Pointer::InTheWindow, cx)
                    });
                });

                let pressed = watching.clone();

                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    if !phase.bubble() {
                        return;
                    }

                    pressed.update(cx, |this, cx| {
                        this.stop_typing(cx);
                    });
                });
            },
        )
        .absolute()
        .size(px(0.0))
    }

    pub(super) fn composition_watch(&self, cx: &App) -> Canvas<()> {
        let search = self.typed.search.clone();
        let focus = self.focus.clone();
        let welcomed = !self.something_stands_over_the_pane(cx);
        canvas(
            |_, _, _| (),
            move |_, (), window, cx| {
                window.handle_input(
                    &focus,
                    Composing::at_the_window(search.clone(), welcomed),
                    cx,
                );
            },
        )
        .absolute()
        .size(px(0.0))
    }

    pub(super) fn pointer_moved_to(&mut self, pointer: Pointer, cx: &mut Context<Self>) {
        let inside = pointer == Pointer::InTheWindow;

        if self.pointer_inside == inside {
            return;
        }

        self.pointer_inside = inside;

        if !inside {
            self.lyrics.update(cx, |model, _| model.open_out(false));
            self.rails
                .update(cx, |rails, _| rails.forget_the_seek_pointed());
            self.pointer_neared_the_close(false, cx);
        }

        cx.notify();
    }

    pub(crate) fn opens(
        &self,
        id: impl Into<ElementId>,
        label: impl IntoElement + Spelt,
        saying: &'static str,
        selection: Option<Selection>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let press = selection.map(|selection| {
            move |this: &mut Self, cx: &mut Context<Self>| this.opened(selection, cx)
        });

        self.pressed_to(id, label, saying, press, cx)
    }

    pub(crate) fn pressed_to(
        &self,
        id: impl Into<ElementId>,
        label: impl IntoElement + Spelt,
        saying: &'static str,
        press: Option<impl Fn(&mut Self, &mut Context<Self>) + 'static>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();

        div()
            .id(id.clone())
            .min_w(px(0.0))
            .truncate()
            .ends_in_an_ellipsis()
            .when(press.is_some(), |named| named.linked_as(&label, saying))
            .child(label)
            .when_some(press, |named, press| {
                named
                    .cursor_pointer()
                    .lit_under_the_pointer(id, |named| {
                        named
                            .text_color(rgb(theme::accent()))
                            .text_decoration_1()
                            .text_decoration_color(rgb(theme::accent()))
                    })
                    .names(saying)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        press(this, cx);
                    }))
            })
    }

    pub(crate) fn press_a_lookup(&mut self) -> Serial {
        self.attention.moved()
    }

    pub(crate) fn window_has_moved_on_from(&self, pressed: Serial, cx: &App) -> bool {
        self.attention != pressed
            || self
                .sheet_in_front(cx)
                .is_some_and(|sheet| sheet != Sheet::Menu)
    }

    pub(crate) fn open_artist_found(&mut self, found: ArtistFound, cx: &mut Context<Self>) {
        let pressed = self.press_a_lookup();
        let landed = self
            .library
            .update(cx, |library, cx| library.land_artist_found(found, cx));

        cx.spawn(async move |this, cx| {
            let Some(artist) = landed.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if !this.window_has_moved_on_from(pressed, cx) {
                    this.opened(Selection::Artist(artist), cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_beyond_the_search(&mut self, place: Place, cx: &mut Context<Self>) {
        if !Pane::Server.is_there(
            cx.global::<ResonateApp>().tabs,
            self.server.read(cx).is_open(),
        ) {
            return;
        }

        let leaving = self.here_now(cx);

        self.footsteps
            .update(cx, |footsteps, _| footsteps.stepped_from(leaving));
        self.server
            .update(cx, |server, cx| server.open_from_beyond(place, cx));
        self.set_pane(Pane::Server, cx);
    }

    pub(crate) fn opened(&mut self, selection: Selection, cx: &mut Context<Self>) {
        let leaving = self.here_now(cx);

        if leaving.selection == selection && leaving.pane == Pane::Tracks {
            return;
        }

        self.footsteps
            .update(cx, |footsteps, _| footsteps.stepped_from(leaving));

        if matches!(selection, Selection::Artist(_)) {
            self.shows.artist = ArtistShows::default();
            self.shows.discography = DiscographyFilter::default();
            self.shows.artist_top_expanded = false;
            self.change_the_orders(cx, |orders| orders.ordering = None);
        }

        self.library
            .update(cx, |library, cx| library.select(selection, cx));
        self.set_pane(Pane::Tracks, cx);
    }
}
