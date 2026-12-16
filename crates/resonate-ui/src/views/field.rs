use std::{ops::Range, time::Duration};

use gpui::{
    App, Bounds, ClipboardKind, ContentMask, Context, CursorStyle, DispatchPhase, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, GlobalElementId, InputHandler, InspectorElementId, IntoElement, KeyBinding,
    LayoutId, LineLayout, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    OperatingSystem, PaintQuad, Pixels, Point, Render, Role, ShapedLine, SharedString, Style, Task,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, point,
    prelude::*, px, relative, rgb, rgba, size,
};

use crate::{
    ResonateApp,
    app::SEARCH_CONTEXT,
    clipboard,
    edit::{Anchor, Edit, Motion, Removal},
    theme,
    views::{
        kit::{Reading as _, Side},
        spoken::{self, Spoken, Typing},
    },
};

actions!(
    resonate_search,
    [
        CaretLeft,
        CaretRight,
        CaretWordLeft,
        CaretWordRight,
        CaretToStart,
        CaretToEnd,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectToStart,
        SelectToEnd,
        SelectEverything,
        DeleteBackward,
        DeleteForward,
        DeleteWordBackward,
        DeleteWordForward,
        CopySelection,
        CutSelection,
        PasteClipboard,
        Undo,
        Redo,
        Submit,
    ]
);

pub(crate) struct Submitted;

pub(crate) struct Blurred;

pub(crate) struct Caught(pub(crate) String);

const MASK: char = '•';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Plainly,
    Masked,
}

impl Shown {
    fn text(self, content: &str) -> String {
        match self {
            Self::Plainly => content.to_owned(),
            Self::Masked => MASK.to_string().repeat(content.chars().count()),
        }
    }

    fn drawn_at(self, content: &str, offset: usize) -> usize {
        match self {
            Self::Plainly => offset,

            Self::Masked => {
                content
                    .get(..offset)
                    .map_or(0, |before| before.chars().count())
                    * MASK.len_utf8()
            }
        }
    }

    fn motion(self, motion: Motion) -> Motion {
        match (self, motion) {
            (Self::Masked, Motion::WordLeft) => Motion::Start,
            (Self::Masked, Motion::WordRight) => Motion::End,
            _ => motion,
        }
    }

    fn offset_of(self, content: &str, utf16: usize) -> usize {
        match self {
            Self::Plainly => offset_of(content, utf16),
            Self::Masked => content
                .char_indices()
                .nth(utf16)
                .map_or(content.len(), |(at, _)| at),
        }
    }

    fn utf16_of(self, content: &str, offset: usize) -> usize {
        match self {
            Self::Plainly => utf16_of(content, offset),
            Self::Masked => content
                .get(..offset)
                .map_or_else(|| content.chars().count(), |before| before.chars().count()),
        }
    }

    fn content_at(self, content: &str, drawn: usize) -> usize {
        match self {
            Self::Plainly => drawn,
            Self::Masked => content
                .char_indices()
                .nth(drawn / MASK.len_utf8())
                .map_or(content.len(), |(at, _)| at),
        }
    }
}

pub(crate) fn bindings(system: OperatingSystem) -> Vec<KeyBinding> {
    let inside = Some(SEARCH_CONTEXT);

    let mut bindings = vec![
        KeyBinding::new("left", CaretLeft, inside),
        KeyBinding::new("right", CaretRight, inside),
        KeyBinding::new(chord!(word_left).on(system), CaretWordLeft, inside),
        KeyBinding::new(chord!(word_right).on(system), CaretWordRight, inside),
        KeyBinding::new("home", CaretToStart, inside),
        KeyBinding::new("end", CaretToEnd, inside),
        KeyBinding::new("shift-left", SelectLeft, inside),
        KeyBinding::new("shift-right", SelectRight, inside),
        KeyBinding::new(chord!(select_word_left).on(system), SelectWordLeft, inside),
        KeyBinding::new(
            chord!(select_word_right).on(system),
            SelectWordRight,
            inside,
        ),
        KeyBinding::new("shift-home", SelectToStart, inside),
        KeyBinding::new("shift-end", SelectToEnd, inside),
        KeyBinding::new(
            chord!(select_everything).on(system),
            SelectEverything,
            inside,
        ),
        KeyBinding::new("backspace", DeleteBackward, inside),
        KeyBinding::new("delete", DeleteForward, inside),
        KeyBinding::new(
            chord!(delete_word_back).on(system),
            DeleteWordBackward,
            inside,
        ),
        KeyBinding::new(
            chord!(delete_word_forward).on(system),
            DeleteWordForward,
            inside,
        ),
        KeyBinding::new(chord!(copy).on(system), CopySelection, inside),
        KeyBinding::new(chord!(cut).on(system), CutSelection, inside),
        KeyBinding::new(chord!(paste).on(system), PasteClipboard, inside),
        KeyBinding::new(chord!(undo).on(system), Undo, inside),
        KeyBinding::new(chord!(redo).on(system), Redo, inside),
        KeyBinding::new(chord!(redo_also).on(system), Redo, inside),
        KeyBinding::new("enter", Submit, inside),
    ];

    if system == OperatingSystem::Mac {
        bindings.extend(edited_as_a_mac_expects(inside));
    }
    bindings
}

fn edited_as_a_mac_expects(inside: Option<&str>) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-left", CaretToStart, inside),
        KeyBinding::new("cmd-right", CaretToEnd, inside),
        KeyBinding::new("cmd-shift-left", SelectToStart, inside),
        KeyBinding::new("cmd-shift-right", SelectToEnd, inside),
        KeyBinding::new("ctrl-a", CaretToStart, inside),
        KeyBinding::new("ctrl-e", CaretToEnd, inside),
        KeyBinding::new("ctrl-b", CaretLeft, inside),
        KeyBinding::new("ctrl-f", CaretRight, inside),
        KeyBinding::new("ctrl-d", DeleteForward, inside),
        KeyBinding::new("ctrl-h", DeleteBackward, inside),
    ]
}

const STEADY_LOOKS_AGAIN_AFTER: Duration = Duration::from_secs(1);

struct Painted {
    line: ShapedLine,
    bounds: Bounds<Pixels>,
    drawn_from: Pixels,
}

pub(crate) struct Field {
    edit: Edit,
    marked: Option<Range<usize>>,
    placeholder: Box<dyn Fn() -> &'static str>,
    shown: Shown,
    typed_into: Role,
    focus: FocusHandle,
    painted: Option<Painted>,
    scrolled_by: Pixels,
    dragging: bool,
    holds_focus: bool,
    window_active: bool,
    lit: bool,
    blink: Task<()>,
    catches: Option<fn(&str) -> bool>,
    refused: bool,
}

impl Field {
    fn placeholder(&self) -> SharedString {
        SharedString::new_static((self.placeholder)())
    }

    pub(crate) fn new(
        placeholder: impl Fn() -> &'static str + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle().tab_stop(true);

        cx.on_focus(&focus, window, |this, _, cx| this.take_the_caret(cx))
            .detach();
        cx.on_blur(&focus, window, |this, _, cx| this.drop_the_caret(cx))
            .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            this.window_active = window.is_window_active();

            if this.holds_focus {
                this.touched(cx);
            }
        })
        .detach();

        Self {
            edit: Edit::default(),
            marked: None,
            placeholder: Box::new(placeholder),
            shown: Shown::Plainly,
            typed_into: Role::TextInput,
            focus,
            painted: None,
            scrolled_by: px(0.0),
            dragging: false,
            holds_focus: false,
            window_active: window.is_window_active(),
            lit: false,
            blink: Task::ready(()),
            catches: None,
            refused: false,
        }
    }

    pub(crate) const fn catching(mut self, catches: fn(&str) -> bool) -> Self {
        self.catches = Some(catches);
        self
    }

    pub(crate) const fn masked(mut self) -> Self {
        self.shown = Shown::Masked;
        self.typed_into = Role::PasswordInput;
        self
    }

    #[cfg(test)]
    pub(crate) fn is_masked(&self) -> bool {
        self.shown == Shown::Masked
    }

    pub(crate) const fn searching(mut self) -> Self {
        self.typed_into = Role::SearchInput;
        self
    }

    fn spoken_value(&self) -> Option<SharedString> {
        match self.shown {
            Shown::Plainly if spoken::listening() => {
                Some(SharedString::from(self.text().to_owned()))
            }

            Shown::Plainly | Shown::Masked => None,
        }
    }

    fn typing(&self, text: SharedString) -> Typing {
        Typing {
            text,
            anchor: self.edit.anchor(),
            focus: self.edit.cursor(),
            refused: self.refused,
        }
    }

    pub(crate) fn refusing(&mut self, refused: bool, cx: &mut Context<Self>) {
        if self.refused != refused {
            self.refused = refused;
            cx.notify();
        }
    }

    pub(crate) const fn caret_is_lit(&self) -> bool {
        self.lit
    }

    fn take_the_caret(&mut self, cx: &mut Context<Self>) {
        self.holds_focus = true;
        self.touched(cx);
    }

    fn drop_the_caret(&mut self, cx: &mut Context<Self>) {
        self.holds_focus = false;
        self.lit = false;
        self.blink = Task::ready(());
        cx.emit(Blurred);
        cx.notify();
    }

    fn touched(&mut self, cx: &mut Context<Self>) {
        self.lit = true;
        self.blink = Task::ready(());

        if self.holds_focus && self.window_active {
            self.blink = cx.spawn(async move |this, cx| {
                loop {
                    let half = cx.update(|cx| cx.global::<ResonateApp>().caret.half());

                    cx.background_executor()
                        .timer(half.unwrap_or(STEADY_LOOKS_AGAIN_AFTER))
                        .await;

                    let shown = this.update(cx, |this, cx| {
                        let lit = half.is_none() || !this.lit;

                        if lit != this.lit {
                            this.lit = lit;
                            cx.notify();
                        }
                    });

                    if shown.is_err() {
                        return;
                    }
                }
            });
        }

        cx.notify();
    }

    #[cfg(test)]
    pub(crate) const fn holds_a_preedit(&self) -> bool {
        self.marked.is_some()
    }

    pub(crate) fn text(&self) -> &str {
        self.edit.content()
    }

    pub(crate) fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    pub(crate) fn take_focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub(crate) fn take_focus_and_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.edit.select_all();
        self.touched(cx);
    }

    pub(crate) fn copies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.put_on_clipboard(cx);
    }

    pub(crate) fn cuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.cut_selection(&CutSelection, window, cx);
    }

    pub(crate) fn pastes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.paste_clipboard(&PasteClipboard, window, cx);
    }

    pub(crate) fn selects_everything(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus_and_select(window, cx);
    }

    pub(crate) fn holds_a_selection(&self) -> bool {
        !self.edit.selection().is_empty()
    }

    pub(crate) fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.edit.set_content(text);
        self.edit.select_all();
        self.marked = None;
        self.touched(cx);
    }

    pub(crate) fn hold(&mut self, text: String, cx: &mut Context<Self>) {
        self.edit.set_content(text);
        self.marked = None;
        self.touched(cx);
    }

    pub(crate) fn open_with(&mut self, text: String, cx: &mut Context<Self>) {
        self.edit.start_over(text);
        self.marked = None;
        self.touched(cx);
    }

    pub(crate) fn clear(&mut self, cx: &mut Context<Self>) {
        self.edit.set_content(String::new());
        self.marked = None;
        self.touched(cx);
    }

    pub(crate) fn append(&mut self, text: &str, cx: &mut Context<Self>) {
        self.edit.go(Motion::End, Anchor::Collapse);
        self.edit.insert(text);
        self.touched(cx);
    }

    pub(crate) fn drop_last(&mut self, cx: &mut Context<Self>) {
        self.edit.go(Motion::End, Anchor::Collapse);
        self.edit.remove(Removal::Backward);
        self.touched(cx);
    }

    fn go(&mut self, motion: Motion, anchor: Anchor, cx: &mut Context<Self>) {
        self.edit.go(self.shown.motion(motion), anchor);
        self.touched(cx);
    }

    fn remove(&mut self, removal: Removal, cx: &mut Context<Self>) {
        match (self.shown, removal) {
            (Shown::Masked, Removal::WordBackward | Removal::WordForward) => {
                if self.edit.selection().is_empty() {
                    let toward = match removal {
                        Removal::WordBackward => Motion::Start,
                        _ => Motion::End,
                    };

                    self.edit.go(toward, Anchor::Extend);
                }

                self.edit.remove(Removal::Backward);
            }

            _ => self.edit.remove(removal),
        }

        self.marked = None;
        self.touched(cx);
    }

    fn select_everything(&mut self, _: &SelectEverything, _: &mut Window, cx: &mut Context<Self>) {
        self.edit.select_all();
        self.touched(cx);
    }

    fn copy_selection(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        self.put_on_clipboard(cx);
    }

    fn cut_selection(&mut self, _: &CutSelection, _: &mut Window, cx: &mut Context<Self>) {
        if !self.put_on_clipboard(cx) {
            return;
        }

        self.edit.delete_selection();
        self.touched(cx);
    }

    fn paste_clipboard(&mut self, _: &PasteClipboard, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx
            .read_clipboard(ClipboardKind::Standard)
            .and_then(|item| item.text())
        else {
            return;
        };

        if self.catches.is_some_and(|catches| catches(&text)) {
            cx.emit(Caught(text.trim().to_owned()));
            return;
        }

        self.edit.paste(&one_line(&text));
        self.marked = None;
        self.touched(cx);
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(Submitted);
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.edit.undo() {
            self.marked = None;
            self.touched(cx);
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.edit.redo() {
            self.marked = None;
            self.touched(cx);
        }
    }

    fn put_on_clipboard(&self, cx: &mut Context<Self>) -> bool {
        let selected = self.edit.selected();

        if selected.is_empty() || self.shown == Shown::Masked {
            return false;
        }

        clipboard::copy(selected.to_owned(), cx);
        true
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);

        let at = self.index_at(event.position);

        match event.click_count {
            0 | 1 if event.modifiers.shift => self.edit.select_to(at),
            0 | 1 => self.edit.move_to(at),
            2 => self.edit.select(self.word_selected_at(at)),
            _ => self.edit.select_all(),
        }

        self.dragging = true;
        self.touched(cx);
    }

    fn drag(&mut self, at: Point<Pixels>, held: Option<MouseButton>, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }

        if held != Some(MouseButton::Left) {
            self.dragging = false;
            return;
        }

        let to = self.index_at(at);

        if to == self.edit.cursor() {
            return;
        }

        self.edit.select_to(to);
        self.touched(cx);
    }

    fn release(&mut self) {
        self.dragging = false;
    }

    fn index_at(&self, position: Point<Pixels>) -> usize {
        if self.edit.content().is_empty() {
            return 0;
        }

        let Some(painted) = self.painted.as_ref() else {
            return 0;
        };
        let x = position.x - painted.bounds.left() - painted.drawn_from;
        self.shown
            .content_at(self.edit.content(), painted.line.closest_index_for_x(x))
    }

    fn word_selected_at(&self, at: usize) -> Range<usize> {
        match self.shown {
            Shown::Plainly => self.edit.word_at(at),
            Shown::Masked => 0..self.edit.content().len(),
        }
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let content = self.edit.content();
        self.shown.offset_of(content, range.start)..self.shown.offset_of(content, range.end)
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let content = self.edit.content();
        self.shown.utf16_of(content, range.start)..self.shown.utf16_of(content, range.end)
    }

    fn target_of(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|range| self.range_from_utf16(&range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.edit.selection())
    }
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

fn offset_of(text: &str, utf16: usize) -> usize {
    let mut counted = 0;
    let mut at = 0;

    for character in text.chars() {
        if counted >= utf16 {
            break;
        }

        counted += character.len_utf16();
        at += character.len_utf8();
    }
    at
}

fn utf16_of(text: &str, offset: usize) -> usize {
    let mut counted = 0;
    let mut at = 0;

    for character in text.chars() {
        if counted >= offset {
            break;
        }

        counted += character.len_utf8();
        at += character.len_utf16();
    }
    at
}

impl EventEmitter<Submitted> for Field {}

impl EventEmitter<Blurred> for Field {}

impl EventEmitter<Caught> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Field {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let placeholder = self.placeholder();

        div()
            .id("field")
            .named_as(self.typed_into, &placeholder, "")
            .when_some(self.spoken_value(), |field, value| {
                field
                    .aria_value(value.clone())
                    .aria_placeholder(placeholder.clone())
                    .read_as_typed(|| self.typing(value))
            })
            .track_focus(&self.focus)
            .key_context(SEARCH_CONTEXT)
            .flex_in_reading_order()
            .flex_1()
            .min_w(px(0.0))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|this, _: &CaretLeft, _, cx| {
                this.go(Motion::Left, Anchor::Collapse, cx);
            }))
            .on_action(cx.listener(|this, _: &CaretRight, _, cx| {
                this.go(Motion::Right, Anchor::Collapse, cx);
            }))
            .on_action(cx.listener(|this, _: &CaretWordLeft, _, cx| {
                this.go(Motion::WordLeft, Anchor::Collapse, cx);
            }))
            .on_action(cx.listener(|this, _: &CaretWordRight, _, cx| {
                this.go(Motion::WordRight, Anchor::Collapse, cx);
            }))
            .on_action(cx.listener(|this, _: &CaretToStart, _, cx| {
                this.go(Motion::Start, Anchor::Collapse, cx);
            }))
            .on_action(cx.listener(|this, _: &CaretToEnd, _, cx| {
                this.go(Motion::End, Anchor::Collapse, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                this.go(Motion::Left, Anchor::Extend, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                this.go(Motion::Right, Anchor::Extend, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectWordLeft, _, cx| {
                this.go(Motion::WordLeft, Anchor::Extend, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectWordRight, _, cx| {
                this.go(Motion::WordRight, Anchor::Extend, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectToStart, _, cx| {
                this.go(Motion::Start, Anchor::Extend, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectToEnd, _, cx| {
                this.go(Motion::End, Anchor::Extend, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteBackward, _, cx| {
                this.remove(Removal::Backward, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteForward, _, cx| {
                this.remove(Removal::Forward, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteWordBackward, _, cx| {
                this.remove(Removal::WordBackward, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteWordForward, _, cx| {
                this.remove(Removal::WordForward, cx);
            }))
            .on_action(cx.listener(Self::select_everything))
            .on_action(cx.listener(Self::copy_selection))
            .on_action(cx.listener(Self::cut_selection))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::submit))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .child(Line { field: cx.entity() })
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);

        adjusted.replace(self.range_to_utf16(&range));
        self.edit
            .content()
            .get(range)
            .map(|shown| self.shown.text(shown))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.edit.selection()),
            reversed: self.edit.is_reversed(),
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|marked| self.range_to_utf16(marked))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.target_of(range);
        let text = one_line(text);

        if self.marked.is_some() {
            self.edit.replace(target, &text);
            self.edit.end_the_composing();
        } else {
            self.edit.type_over(target, &text);
        }

        self.marked = None;
        self.touched(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.target_of(range);
        let text = one_line(text);

        if self.marked.is_none() {
            self.edit.end_the_composing();
        }

        let placed = self.edit.replace(target, &text);

        self.marked = (!placed.is_empty()).then(|| placed.clone());

        if let Some(selected) = selected {
            let within = |utf16| (placed.start + offset_of(&text, utf16)).min(placed.end);

            self.edit
                .select(within(selected.start)..within(selected.end));
        }

        self.touched(cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let painted = self.painted.as_ref()?;
        let range = self.range_from_utf16(&range);
        let left = element_bounds.left() + painted.drawn_from;
        let drawn = |offset| {
            painted
                .line
                .x_for_index(self.shown.drawn_at(self.edit.content(), offset))
        };

        Some(Bounds::from_corners(
            point(left + drawn(range.start), element_bounds.top()),
            point(left + drawn(range.end), element_bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let painted = self.painted.as_ref()?;

        painted.bounds.contains(&point).then_some(())?;
        Some(
            self.shown
                .utf16_of(self.edit.content(), self.index_at(point)),
        )
    }
}

pub(crate) struct Composing {
    search: Entity<Field>,
    welcomed: bool,
}

impl Composing {
    pub(crate) const fn at_the_window(search: Entity<Field>, welcomed: bool) -> Self {
        Self { search, welcomed }
    }

    fn is_composing(&self, cx: &App) -> bool {
        self.search.read(cx).marked.is_some()
    }
}

impl InputHandler for Composing {
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.search.update(cx, |field, cx| {
            field.selected_text_range(ignore_disabled_input, window, cx)
        })
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.search
            .update(cx, |field, cx| field.marked_text_range(window, cx))
    }

    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.search.update(cx, |field, cx| {
            field.text_for_range(range_utf16, adjusted_range, window, cx)
        })
    }

    fn replace_text_in_range(
        &mut self,
        replacement_range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.is_composing(cx) {
            return;
        }

        self.search.update(cx, |field, cx| {
            field.take_focus(window, cx);
            field.replace_text_in_range(replacement_range, text, window, cx);
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.welcomed && !self.is_composing(cx) {
            return;
        }

        self.search.update(cx, |field, cx| {
            field.take_focus(window, cx);

            if field.marked.is_none() {
                field.edit.go(Motion::End, Anchor::Collapse);
            }

            field.replace_and_mark_text_in_range(
                range_utf16,
                new_text,
                new_selected_range,
                window,
                cx,
            );
        });
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.search
            .update(cx, |field, cx| field.unmark_text(window, cx));
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let bounds = self.search.read(cx).painted.as_ref()?.bounds;
        self.search.update(cx, |field, cx| {
            field.bounds_for_range(range_utf16, bounds, window, cx)
        })
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        self.search.update(cx, |field, cx| {
            field.character_index_for_point(point, window, cx)
        })
    }
}

struct Line {
    field: Entity<Field>,
}

struct Drawing {
    line: ShapedLine,
    origin: Point<Pixels>,
    selection: Vec<PaintQuad>,
    caret: Option<PaintQuad>,
    scrolled_by: Pixels,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Option<Drawing>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();

        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());

        let field = self.field.read(cx);
        let focused = field.focus.is_focused(window);
        let lit = field.caret_is_lit();
        let content = field.edit.content();

        let drawn = |offset| field.shown.drawn_at(content, offset);
        let selection = drawn(field.edit.selection().start)..drawn(field.edit.selection().end);
        let cursor = drawn(field.edit.cursor());
        let marked = field
            .marked
            .as_ref()
            .map(|marked| drawn(marked.start)..drawn(marked.end));
        let empty = content.is_empty();
        let held = field.scrolled_by;

        let (text, colour) = if empty && !focused {
            (field.placeholder(), rgb(theme::faint()).into())
        } else {
            (SharedString::from(field.shown.text(content)), style.color)
        };

        let reads_from = if empty {
            Side::start()
        } else {
            Side::reading_from(&text)
        };
        let runs = runs_for(&text, colour, marked.as_ref(), &style.font());

        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let caret_at = line.x_for_index(cursor);
        let scrolled_by = scrolled_to_show(caret_at, line.width, bounds.size.width, held);
        let room = (bounds.size.width - line.width).max(px(0.0));

        let inset = match reads_from {
            Side::Left => px(0.0),
            Side::Right => room,
        };
        let origin = point(bounds.left() + inset - scrolled_by, bounds.top());

        let caret = fill(
            Bounds::new(
                point(
                    origin.x + caret_at,
                    bounds.center().y - theme::width(theme::caret_height() / 2.0),
                ),
                size(
                    theme::width(theme::CARET_WIDTH),
                    theme::width(theme::caret_height()),
                ),
            ),
            rgb(theme::accent()),
        );
        let highlight = spread_of(glyph_cells(&line), line.width, selection)
            .into_iter()
            .map(|span| {
                fill(
                    Bounds::from_corners(
                        point(origin.x + span.start, bounds.top()),
                        point(origin.x + span.end, bounds.bottom()),
                    ),
                    rgba(theme::selection()),
                )
            })
            .collect();

        Some(Drawing {
            line,
            origin,
            selection: highlight,
            caret: lit.then_some(caret),
            scrolled_by,
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        drawing: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus.clone();

        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        self.follow_the_pointer(window);

        let Some(drawing) = drawing.take() else {
            return;
        };
        let focused = focus.is_focused(window);
        let line_height = window.line_height();

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for selection in drawing.selection {
                window.paint_quad(selection);
            }

            if let Err(error) = drawing.line.paint(
                drawing.origin,
                line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            ) {
                tracing::warn!(%error, "the search field's text could not be painted");
            }

            if let Some(caret) = drawing.caret.filter(|_| focused) {
                window.paint_quad(caret);
            }
        });

        self.field.update(cx, |field, _| {
            field.scrolled_by = drawing.scrolled_by;
            field.painted = Some(Painted {
                line: drawing.line,
                bounds,
                drawn_from: drawing.origin.x - bounds.left(),
            });
        });
    }
}

impl Line {
    fn follow_the_pointer(&self, window: &mut Window) {
        let moved = self.field.clone();

        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                moved.update(cx, |field, cx| {
                    field.drag(event.position, event.pressed_button, cx);
                });
            }
        });

        let released = self.field.clone();

        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble {
                released.update(cx, |field, _| field.release());
            }
        });
    }
}

fn runs_for(
    text: &str,
    colour: gpui::Hsla,
    marked: Option<&Range<usize>>,
    font: &gpui::Font,
) -> Vec<TextRun> {
    if text.is_empty() {
        return Vec::new();
    }

    let whole = TextRun {
        len: text.len(),
        font: font.clone(),
        color: colour,
        background_color: None,
        underline: None,
        strikethrough: None,
    };

    let Some(marked) = marked.filter(|marked| marked.end <= text.len()) else {
        return vec![whole];
    };

    [
        TextRun {
            len: marked.start,
            ..whole.clone()
        },
        TextRun {
            len: marked.end - marked.start,
            underline: Some(UnderlineStyle {
                color: Some(colour),
                thickness: px(1.0),
                wavy: false,
            }),
            ..whole.clone()
        },
        TextRun {
            len: text.len() - marked.end,
            ..whole
        },
    ]
    .into_iter()
    .filter(|run| run.len > 0)
    .collect()
}

fn glyph_cells(line: &LineLayout) -> Vec<(Pixels, usize)> {
    line.runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .map(|glyph| (glyph.position.x, glyph.index))
        .collect()
}

fn spread_of(
    mut cells: Vec<(Pixels, usize)>,
    width: Pixels,
    selection: Range<usize>,
) -> Vec<Range<Pixels>> {
    cells.sort_by(|left, right| f32::from(left.0).total_cmp(&f32::from(right.0)));

    let mut spans: Vec<Range<Pixels>> = Vec::new();

    for (place, &(start, index)) in cells.iter().enumerate() {
        if !selection.contains(&index) {
            continue;
        }

        let end = cells.get(place + 1).map_or(width, |next| next.0);
        match spans.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => spans.push(start..end),
        }
    }
    spans
}

fn scrolled_to_show(caret: Pixels, line: Pixels, visible: Pixels, held: Pixels) -> Pixels {
    let overflow = (line - visible).max(px(0.0));
    let caret_width = theme::width(theme::CARET_WIDTH);
    let trailing = (caret + caret_width - visible).max(px(0.0));

    held.min(caret).max(trailing).clamp(px(0.0), overflow)
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui::TestAppContext;

    use super::*;

    fn cells(places: &[(f32, usize)]) -> Vec<(Pixels, usize)> {
        places.iter().map(|&(x, index)| (px(x), index)).collect()
    }

    #[test]
    fn a_selection_in_one_direction_is_one_span_from_its_first_glyph_to_the_next() {
        let line = cells(&[(0.0, 0), (10.0, 1), (20.0, 2), (30.0, 3)]);

        assert_eq!(
            spread_of(line.clone(), px(40.0), 1..3),
            vec![px(10.0)..px(30.0)]
        );
        assert_eq!(
            spread_of(line.clone(), px(40.0), 2..9),
            vec![px(20.0)..px(40.0)]
        );
        assert!(spread_of(line, px(40.0), 2..2).is_empty());
    }

    #[test]
    fn a_selection_across_a_right_to_left_run_is_a_span_for_each_run_it_touches() {
        let mixed = cells(&[(0.0, 0), (10.0, 1), (20.0, 4), (30.0, 2), (40.0, 6)]);

        assert_eq!(
            spread_of(mixed.clone(), px(50.0), 1..3),
            vec![px(10.0)..px(20.0), px(30.0)..px(40.0)]
        );
        assert_eq!(
            spread_of(mixed.clone(), px(50.0), 1..5),
            vec![px(10.0)..px(40.0)]
        );
        assert_eq!(spread_of(mixed, px(50.0), 2..5), vec![px(20.0)..px(40.0)]);
    }

    #[test]
    fn a_masked_field_draws_a_mark_a_letter_and_maps_every_offset_both_ways() {
        let content = "añb€";
        let masked = Shown::Masked;

        assert_eq!(masked.text(content), "••••");
        assert_eq!(masked.text(""), "");

        for (letter, (offset, _)) in content.char_indices().enumerate() {
            let drawn = letter * MASK.len_utf8();

            assert_eq!(masked.drawn_at(content, offset), drawn);
            assert_eq!(masked.content_at(content, drawn), offset);
        }

        assert_eq!(masked.drawn_at(content, content.len()), 4 * MASK.len_utf8());
        assert_eq!(
            masked.content_at(content, 4 * MASK.len_utf8()),
            content.len()
        );

        assert_eq!(Shown::Plainly.text(content), content);
        assert_eq!(Shown::Plainly.drawn_at(content, 3), 3);
        assert_eq!(Shown::Plainly.content_at(content, 3), 3);
    }

    fn asked_text(
        field: &mut Field,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Field>,
    ) -> (Option<String>, Option<Range<usize>>) {
        let mut adjusted = None;

        let text = field.text_for_range(range, &mut adjusted, window, cx);
        (text, adjusted)
    }

    #[gpui::test]
    fn a_masked_field_tells_the_input_method_marks_in_the_offsets_it_counts_them_by(
        cx: &mut TestAppContext,
    ) {
        let _worn = crate::theme::alongside();
        let secret = "pa😀s sé";
        let field = cx.add_window(|window, cx| Field::new(|| "Token", window, cx).masked());

        let (whole, middle, selection) = field
            .update(cx, |field, window, cx| {
                field.hold(secret.to_owned(), cx);
                field.edit.select_all();
                (
                    asked_text(field, 0..100, window, cx),
                    asked_text(field, 2..4, window, cx),
                    field.selected_text_range(false, window, cx),
                )
            })
            .unwrap();

        assert_eq!(whole, (Some("•••••••".to_owned()), Some(0..7)));
        assert_eq!(middle, (Some("••".to_owned()), Some(2..4)));
        assert_eq!(selection.map(|selection| selection.range), Some(0..7));
        assert!(
            !whole
                .0
                .unwrap()
                .chars()
                .any(|letter| secret.contains(letter))
        );
    }

    #[gpui::test]
    fn a_masked_field_replaces_the_range_the_input_method_counted_in_marks(
        cx: &mut TestAppContext,
    ) {
        let _worn = crate::theme::alongside();
        let field = cx.add_window(|window, cx| Field::new(|| "Token", window, cx).masked());

        let text = field
            .update(cx, |field, window, cx| {
                field.hold("a😀bc".to_owned(), cx);
                field.replace_text_in_range(Some(1..3), "-", window, cx);
                field.text().to_owned()
            })
            .unwrap();

        assert_eq!(text, "a-c");
    }

    #[gpui::test]
    fn a_plain_field_still_answers_the_input_method_with_its_text(cx: &mut TestAppContext) {
        let _worn = crate::theme::alongside();
        let field = cx.add_window(|window, cx| Field::new(|| "Search", window, cx));

        let (whole, tail) = field
            .update(cx, |field, window, cx| {
                field.hold("a😀bc".to_owned(), cx);
                (
                    asked_text(field, 0..100, window, cx),
                    asked_text(field, 3..4, window, cx),
                )
            })
            .unwrap();

        assert_eq!(whole, (Some("a😀bc".to_owned()), Some(0..5)));
        assert_eq!(tail, (Some("b".to_owned()), Some(3..4)));
    }

    #[gpui::test]
    fn a_masked_field_is_one_word_whatever_its_text_and_a_plain_one_is_not(
        cx: &mut TestAppContext,
    ) {
        let _worn = crate::theme::alongside();
        let secret = "one two three";
        let masked = cx.add_window(|window, cx| Field::new(|| "Token", window, cx).masked());
        let plain = cx.add_window(|window, cx| Field::new(|| "Search", window, cx));

        let (picked, jumped, removed) = masked
            .update(cx, |field, _, cx| {
                field.hold(secret.to_owned(), cx);

                let picked = field.word_selected_at(5);

                field.edit.move_to(5);
                field.go(Motion::WordRight, Anchor::Collapse, cx);

                let jumped = field.edit.cursor();

                field.edit.move_to(5);
                field.remove(Removal::WordBackward, cx);
                (picked, jumped, field.text().to_owned())
            })
            .unwrap();
        let word = plain
            .update(cx, |field, _, cx| {
                field.hold(secret.to_owned(), cx);
                field.word_selected_at(5)
            })
            .unwrap();

        assert_eq!(picked, 0..secret.len());
        assert_eq!(jumped, secret.len());
        assert_eq!(removed, &secret[5..]);
        assert_eq!(word, 4..7);
    }

    #[gpui::test]
    fn a_placeholder_is_asked_for_each_time_it_is_drawn_so_a_new_language_reaches_it(
        cx: &mut TestAppContext,
    ) {
        let _worn = crate::theme::alongside();
        let asked = Rc::new(Cell::new(0));
        let counting = asked.clone();
        let field = cx.add_window(|window, cx| {
            Field::new(
                move || {
                    counting.set(counting.get() + 1);
                    "Search"
                },
                window,
                cx,
            )
        });

        let before = asked.get();
        let first = field.update(cx, |field, _, _| field.placeholder());
        let after_one = asked.get();
        let second = field.update(cx, |field, _, _| field.placeholder());

        assert_eq!(first.ok().as_deref(), Some("Search"));
        assert_eq!(second.ok().as_deref(), Some("Search"));
        assert_eq!(after_one, before + 1);
        assert_eq!(asked.get(), before + 2);
    }
}
