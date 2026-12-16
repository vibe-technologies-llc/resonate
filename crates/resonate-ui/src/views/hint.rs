use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use ahash::AHashMap;
use gpui::{
    AnyView, App, Context, Div, ElementId, IntoElement, MouseButton, Render, SharedString,
    Stateful, StatefulInteractiveElement, Window, div, prelude::*, px, rgb,
};

use crate::{
    icons::{self, Icon},
    motion, theme,
    views::kit::{self, Casts as _, Reading as _},
};

const HINT_GROUP: &str = "hint";

pub(crate) const HINT_PLATE: &str = "hint-plate";

const NAMED_AT_MOST: usize = 256;

const CAPTION_FROM_THE_EDGE: f32 = 12.0;

pub(crate) type Wording = Rc<dyn Fn() -> SharedString>;

thread_local! {
    static ASKED: Cell<bool> = const { Cell::new(true) };
    static NAMED: RefCell<AHashMap<ElementId, Wording>> = RefCell::default();
}

fn remember(id: Option<ElementId>, wording: Wording) {
    let Some(id) = id else {
        return;
    };

    NAMED.with_borrow_mut(|named| {
        if named.len() >= NAMED_AT_MOST && !named.contains_key(&id) {
            named.clear();
        }

        named.insert(id, wording);
    });
}

pub(crate) fn wording_of(id: &ElementId) -> Option<Wording> {
    NAMED.with_borrow(|named| named.get(id).cloned())
}

pub(crate) fn asking(can: bool) {
    ASKED.set(can);
}

pub(crate) fn asked() -> bool {
    ASKED.get()
}

pub(crate) trait Names: StatefulInteractiveElement {
    fn names(mut self, itself: impl Into<SharedString>) -> Self {
        let itself = itself.into();
        let spoken = itself.clone();

        remember(
            self.interactivity().element_id.clone(),
            Rc::new(move || spoken.clone()),
        );

        if !asked() {
            return self;
        }

        self.tooltip(saying(itself))
    }

    fn names_when_raised(mut self, itself: impl Fn() -> SharedString + 'static) -> Self {
        let itself = Rc::new(itself);

        remember(self.interactivity().element_id.clone(), itself.clone());

        if !asked() {
            return self;
        }

        self.tooltip(written(move || itself()))
    }
}

impl<E: StatefulInteractiveElement> Names for E {}

pub(crate) struct Hint {
    text: SharedString,
}

fn plate(text: SharedString) -> Div {
    div()
        .max_w(px(theme::hint_width()))
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(theme::raised()))
        .border_1()
        .border_color(rgb(theme::soft_edge()))
        .casting(kit::Cast::Slight)
        .font_family(theme::ui_face())
        .text_size(px(theme::text_sm()))
        .line_height(px(theme::text_sm() * 1.45))
        .text_color(rgb(theme::text()))
        .text_at_the_start()
        .debug_selector(|| HINT_PLATE.to_owned())
        .child(kit::paragraph(text))
}

impl Render for Hint {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        if !asked() {
            return div().into_any_element();
        }
        motion::faded_in(plate(self.text.clone()), "hint", motion::HINT_ARRIVES_OVER)
            .into_any_element()
    }
}

pub(crate) fn caption(text: SharedString) -> impl IntoElement {
    motion::faded_in(
        div()
            .absolute()
            .inset_at_the_start(px(CAPTION_FROM_THE_EDGE))
            .bottom(px(theme::transport_height() + CAPTION_FROM_THE_EDGE))
            .child(plate(text)),
        "focus-caption",
        motion::HINT_ARRIVES_OVER,
    )
}

pub(crate) fn explains(about: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(SharedString::new_static(about))
        .group(HINT_GROUP)
        .flex_in_reading_order()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(theme::hint_control()))
        .rounded_full()
        .cursor_default()
        .hover(|mark| mark.bg(rgb(theme::hover())))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(icons::lit_on_hover(
            icons::icon(Icon::Info, theme::hint_icon(), theme::faint()),
            HINT_GROUP,
        ))
        .names(text)
}

fn saying(text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| Hint { text: text.clone() }).into()
}

fn written(
    text: impl Fn() -> SharedString + 'static,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| Hint { text: text() }).into()
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::*;

    #[test]
    fn a_control_named_is_worded_by_its_element_id_for_the_ring_to_caption() {
        let _ = div().id("next-song").names("Next — right or n");

        let wording = wording_of(&ElementId::from("next-song")).expect("the name was remembered");

        assert_eq!(wording(), SharedString::from("Next — right or n"));
        assert!(wording_of(&ElementId::from("never-named")).is_none());
    }

    #[test]
    fn a_name_raised_late_is_asked_for_each_time_it_is_wanted() {
        let _ = div()
            .id("late")
            .names_when_raised(|| SharedString::from("Raised"));

        let wording = wording_of(&ElementId::from("late")).expect("the name was remembered");

        assert_eq!(wording(), SharedString::from("Raised"));
    }

    #[test]
    fn the_names_remembered_never_outgrow_their_bound() {
        for nth in 0..NAMED_AT_MOST * 3 {
            let _ = div().id(("row", nth)).names("A row");
        }

        let held = NAMED.with_borrow(|named| named.len());

        assert!(held <= NAMED_AT_MOST, "{held} names are held");
    }

    const SEAM: &str = "hint.rs";
    const ATTACHED: &str = concat!("tooltip", "(");
    const THE_HOVERABLE_ONE: &str = concat!("hoverable_", "tooltip");

    fn sources() -> Vec<(String, String)> {
        let mut read = Vec::new();

        walk(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src").as_path(),
            &mut read,
        );

        assert!(
            read.len() > 10,
            "the walk found {} source files, so it is not reading the crate at all",
            read.len()
        );
        read
    }

    fn walk(folder: &Path, read: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(folder).expect("the crate's own source folder is readable") {
            let path = entry.expect("a readable directory entry").path();
            if path.is_dir() {
                walk(&path, read);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let name = path
                    .file_name()
                    .expect("a file has a name")
                    .to_string_lossy()
                    .into_owned();

                read.push((
                    name,
                    fs::read_to_string(&path).expect("a readable source file"),
                ));
            }
        }
    }

    #[test]
    fn no_control_raises_the_hint_gpui_takes_down_neither_on_a_press_nor_on_a_scroll() {
        for (name, source) in sources() {
            assert!(
                !source.contains(THE_HOVERABLE_ONE),
                "{name} raises a hoverable hint, which gpui takes down neither on a press nor on a \
                 scroll, so it is the one that stays painted after the pointer has gone"
            );
        }
    }

    #[test]
    fn a_control_names_itself_through_this_seam_and_nowhere_else() {
        for (name, source) in sources() {
            if name == SEAM {
                continue;
            }

            assert!(
                !source.contains(ATTACHED),
                "{name} attaches a hint of its own rather than through hint::names, so it is not \
                 held back while an overlay is up or the pointer has left the window"
            );
        }
    }
}
