use std::cell::Cell;

use gpui::{
    A11ySubtreeBuilder, Role, SharedString, StatefulInteractiveElement, Toggled,
    accesskit::{ActionData, Invalid, Live, Node, NodeId, TextPosition, TextSelection},
};

use crate::words;

const THE_KEYS_FOLLOW: &str = " — ";

const THE_PARTS_JOIN: &str = ", ";

const THE_RUN: &str = "the-run";

const PERCENT: f64 = 100.0;

thread_local! {
    static LISTENED_TO: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn listened_to(heard: bool) {
    LISTENED_TO.set(heard);
}

pub(crate) fn listening() -> bool {
    LISTENED_TO.get()
}

pub(crate) fn named_by(saying: &str) -> &str {
    saying
        .split_once(THE_KEYS_FOLLOW)
        .map_or(saying, |(named, _)| named)
}

pub(crate) fn song(title: &str, artist: Option<&str>) -> SharedString {
    match artist.filter(|artist| !artist.is_empty()) {
        Some(artist) => SharedString::from(format!("{title}, {artist}")),
        None => SharedString::from(title.to_owned()),
    }
}

pub(crate) fn artist(name: &str, albums: usize, tracks: usize) -> SharedString {
    SharedString::from(
        words::spoken::Artist {
            albums,
            name,
            tracks,
        }
        .said(),
    )
}

pub(crate) fn joined<'a>(parts: impl IntoIterator<Item = &'a str>) -> SharedString {
    SharedString::from(
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(THE_PARTS_JOIN),
    )
}

pub(crate) fn share_asked(asked: Option<&ActionData>) -> Option<f32> {
    match asked? {
        ActionData::NumericValue(value) => Some((value / PERCENT).clamp(0.0, 1.0) as f32),
        _ => None,
    }
}

const fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

pub(crate) trait Spelt {
    fn spelt(&self) -> SharedString;
}

impl Spelt for SharedString {
    fn spelt(&self) -> SharedString {
        self.clone()
    }
}

impl Spelt for &'static str {
    fn spelt(&self) -> SharedString {
        SharedString::new_static(self)
    }
}

impl Spelt for String {
    fn spelt(&self) -> SharedString {
        SharedString::from(self.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Typing {
    pub(crate) text: SharedString,
    pub(crate) anchor: usize,
    pub(crate) focus: usize,
    pub(crate) refused: bool,
}

impl Typing {
    fn run(&self) -> Node {
        let lengths: Vec<u8> = self
            .text
            .chars()
            .map(|letter| letter.len_utf8() as u8)
            .collect();
        let mut run = Node::new(Role::TextRun);

        run.set_value(self.text.to_string());
        run.set_character_lengths(lengths);
        run
    }

    fn letters_before(&self, offset: usize) -> usize {
        self.text
            .char_indices()
            .take_while(|(at, _)| *at < offset)
            .count()
    }

    fn position(&self, run: NodeId, offset: usize) -> TextPosition {
        TextPosition {
            node: run,
            character_index: self.letters_before(offset),
        }
    }

    fn selection(&self, run: NodeId) -> TextSelection {
        TextSelection {
            anchor: self.position(run, self.anchor),
            focus: self.position(run, self.focus),
        }
    }

    fn describe(&self, run: NodeId, parent: &mut Node) {
        parent.set_text_selection(self.selection(run));

        if self.refused {
            parent.set_invalid(Invalid::True);
        }
    }

    fn write(&self, built: &mut A11ySubtreeBuilder) {
        let run = built.synthetic_node_id(THE_RUN);

        built.push_child(run, self.run());
        self.describe(run, built.parent_node());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) at: usize,
    pub(crate) of: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Urgency {
    Told,
    Warned,
}

impl Urgency {
    const fn role(self) -> Role {
        match self {
            Self::Told => Role::Status,
            Self::Warned => Role::Alert,
        }
    }

    const fn live(self) -> Live {
        match self {
            Self::Told => Live::Polite,
            Self::Warned => Live::Assertive,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub(crate) share: f32,
    pub(crate) said: SharedString,
}

pub(crate) trait Spoken: StatefulInteractiveElement + Sized {
    fn spoken_as(self, role: Role) -> Self {
        if !listening() {
            return self;
        }
        self.role(role)
    }

    fn keyed(self, keys: Option<SharedString>) -> Self {
        match keys {
            Some(keys) if listening() => self.aria_keyshortcuts(keys),
            Some(_) | None => self,
        }
    }

    fn said_as(self, role: Role, saying: &str) -> Self {
        if !listening() {
            return self;
        }

        let named = named_by(saying);
        let spoken = self
            .role(role)
            .aria_label(SharedString::from(named.to_owned()));
        match named.len() == saying.len() {
            true => spoken,
            false => spoken.aria_description(SharedString::from(saying.to_owned())),
        }
    }

    fn named_as(self, role: Role, label: &str, saying: &str) -> Self {
        if !listening() {
            return self;
        }

        if label.is_empty() {
            return self.said_as(role, saying);
        }

        let spoken = self
            .role(role)
            .aria_label(SharedString::from(label.to_owned()));
        match saying.is_empty() || saying == label {
            true => spoken,
            false => spoken.aria_description(SharedString::from(saying.to_owned())),
        }
    }

    fn thrown(self, on: bool) -> Self {
        if !listening() {
            return self;
        }
        self.aria_toggled(toggled(on))
    }

    fn chosen(self, chosen: bool) -> Self {
        if !listening() {
            return self;
        }
        self.aria_selected(chosen)
    }

    fn greyed_for_a_reader(self) -> Self {
        if !listening() {
            return self;
        }
        self.a11y_synthetic_children(|built| built.parent_node().set_disabled())
    }

    fn listed_as(self, label: impl FnOnce() -> SharedString) -> Self {
        if !listening() {
            return self;
        }
        self.role(Role::ListItem).aria_label(label())
    }

    fn placed(self, placed: Placed) -> Self {
        if !listening() {
            return self;
        }
        self.aria_position_in_set(placed.at + 1)
            .aria_size_of_set(placed.of)
    }

    fn told(self, said: impl Into<SharedString>, urgency: Urgency) -> Self {
        if !listening() {
            return self;
        }

        let live = urgency.live();
        self.role(urgency.role())
            .aria_label(said)
            .a11y_synthetic_children(move |built| built.parent_node().set_live(live))
    }

    fn headed(self, level: usize, label: &str) -> Self {
        if !listening() {
            return self;
        }
        self.role(Role::Heading)
            .aria_label(SharedString::from(label.to_owned()))
            .aria_level(level)
    }

    fn read_plainly(self, label: &str) -> Self {
        if !listening() {
            return self;
        }
        self.role(Role::Label)
            .aria_label(SharedString::from(label.to_owned()))
    }

    fn read_plainly_as(self, label: impl FnOnce() -> SharedString) -> Self {
        if !listening() {
            return self;
        }
        self.role(Role::Label).aria_label(label())
    }

    fn regioned(self, label: &str) -> Self {
        if !listening() {
            return self;
        }
        self.role(Role::Region)
            .aria_label(SharedString::from(label.to_owned()))
    }

    fn dialog(self, label: &str) -> Self {
        if !listening() {
            return self;
        }
        self.role(Role::Dialog)
            .aria_label(SharedString::from(label.to_owned()))
            .a11y_synthetic_children(|built| built.parent_node().set_modal())
    }

    fn pictured_as(self, label: &str, saying: impl FnOnce() -> String) -> Self {
        if !listening() {
            return self;
        }

        let described = saying();
        self.named_as(Role::Image, label, &described)
    }

    fn chosen_among(self, label: &str, saying: impl FnOnce() -> String, chosen: bool) -> Self {
        if !listening() {
            return self;
        }

        let described = saying();
        self.named_as(Role::RadioButton, label, &described)
            .thrown(chosen)
    }

    fn focused_while(self, reached: bool) -> Self {
        match reached && listening() {
            true => self.aria_active_descendant(),
            false => self,
        }
    }

    fn read_as_typed(self, typing: impl FnOnce() -> Typing) -> Self {
        if !listening() {
            return self;
        }

        let typing = typing();
        self.a11y_synthetic_children(move |built| typing.write(built))
    }

    fn linked_as(self, name: &impl Spelt, saying: &str) -> Self {
        if !listening() {
            return self;
        }
        self.named_as(Role::Link, &name.spelt(), saying)
    }

    fn read_as(self, label: &'static str, reading: Reading) -> Self {
        if !listening() {
            return self;
        }
        self.role(Role::Slider)
            .aria_label(label)
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(PERCENT)
            .aria_numeric_value(f64::from(reading.share.clamp(0.0, 1.0)) * PERCENT)
            .aria_value(reading.said)
    }
}

impl<E: StatefulInteractiveElement> Spoken for E {}

#[cfg(test)]
pub(crate) fn node_of(element: &impl gpui::Element) -> Option<gpui::accesskit::Node> {
    let mut node = gpui::accesskit::Node::new(element.a11y_role()?);

    element.write_a11y_info(&mut node);
    Some(node)
}

#[cfg(test)]
mod tests {
    use gpui::{div, prelude::*};

    use super::*;

    #[test]
    fn nothing_is_spoken_while_no_reader_listens() {
        listened_to(false);

        let unheard = div().id("unheard").said_as(Role::Button, "Play — space");

        assert!(node_of(&unheard).is_none());
    }

    #[test]
    fn a_control_is_named_by_its_hint_and_described_by_the_rest() {
        listened_to(true);

        let play = node_of(&div().id("play").said_as(Role::Button, "Play — space"))
            .expect("a heard control is a node");
        let cover = node_of(
            &div()
                .id("cover")
                .said_as(Role::Button, "See the cover full size"),
        )
        .expect("a heard control is a node");

        assert_eq!(play.role(), Role::Button);
        assert_eq!(play.label(), Some("Play"));
        assert_eq!(play.description(), Some("Play — space"));
        assert_eq!(cover.label(), Some("See the cover full size"));
        assert_eq!(
            cover.description(),
            None,
            "a hint saying no more describes nothing"
        );
    }

    #[test]
    fn a_rail_reads_as_a_slider_with_what_it_says() {
        listened_to(true);

        let rail = node_of(&div().id("seek").read_as(
            "Position",
            Reading {
                share: 0.25,
                said: SharedString::new_static("1:00 of 4:00"),
            },
        ))
        .expect("a heard rail is a node");

        assert_eq!(rail.role(), Role::Slider);
        assert_eq!(rail.label(), Some("Position"));
        assert_eq!(rail.numeric_value(), Some(25.0));
        assert_eq!(rail.max_numeric_value(), Some(PERCENT));
        assert_eq!(rail.value(), Some("1:00 of 4:00"));
    }

    #[test]
    fn a_listed_row_says_its_song_where_it_stands_and_whether_it_is_chosen() {
        listened_to(true);

        let row = node_of(
            &div()
                .id("row")
                .listed_as(|| song("Slow Water", Some("Example Band")))
                .placed(Placed { at: 2, of: 9 })
                .chosen(true),
        )
        .expect("a heard row is a node");

        assert_eq!(row.role(), Role::ListItem);
        assert_eq!(row.label(), Some("Slow Water, Example Band"));
        assert_eq!(row.position_in_set(), Some(2));
        assert_eq!(row.size_of_set(), Some(9));
        assert_eq!(row.is_selected(), Some(true));
    }

    #[test]
    fn parts_are_joined_by_commas_and_an_empty_part_says_nothing() {
        assert_eq!(
            joined(["Slow Water", "", "Example Band", "3 missing"]),
            "Slow Water, Example Band, 3 missing"
        );
        assert_eq!(joined(["", ""]), "");
    }

    #[test]
    fn a_notice_is_spoken_by_how_urgent_it_is() {
        listened_to(true);

        let trouble = node_of(
            &div()
                .id("trouble")
                .told("Couldn't play that song", Urgency::Warned),
        )
        .expect("a heard notice is a node");
        let done = node_of(&div().id("done").told("Queued", Urgency::Told))
            .expect("a heard notice is a node");

        assert_eq!(trouble.role(), Role::Alert);
        assert_eq!(trouble.label(), Some("Couldn't play that song"));
        assert_eq!(done.role(), Role::Status);
    }

    #[test]
    fn a_hint_names_its_control_by_what_comes_before_the_keys() {
        assert_eq!(named_by("Play — space"), "Play");
        assert_eq!(
            named_by("Mute — click or ctrl-m. Louder — ctrl-up"),
            "Mute",
            "a hint of several sentences is named by its first"
        );
        assert_eq!(
            named_by("See the cover full size"),
            "See the cover full size"
        );
    }

    #[test]
    fn a_reader_sets_a_rail_by_the_percentage_it_reads() {
        assert_eq!(
            share_asked(Some(&ActionData::NumericValue(40.0))),
            Some(0.4)
        );
        assert_eq!(
            share_asked(Some(&ActionData::NumericValue(140.0))),
            Some(1.0)
        );
        assert_eq!(share_asked(None), None);
    }

    #[test]
    fn a_link_is_named_by_the_words_it_draws_and_described_by_where_it_goes() {
        listened_to(true);

        let link = node_of(&div().id("artist").linked_as(
            &SharedString::new_static("Example Band"),
            "Open this artist",
        ))
        .expect("a heard link is a node");

        assert_eq!(link.role(), Role::Link);
        assert_eq!(link.label(), Some("Example Band"));
        assert_eq!(link.description(), Some("Open this artist"));
    }

    #[test]
    fn a_plot_is_an_image_that_says_what_it_shows() {
        listened_to(true);

        let plot = node_of(
            &div()
                .id("plot")
                .pictured_as("Waveform", || "Loud in the middle".to_owned()),
        )
        .expect("a heard plot is a node");

        assert_eq!(plot.role(), Role::Image);
        assert_eq!(plot.label(), Some("Waveform"));
        assert_eq!(plot.description(), Some("Loud in the middle"));
    }

    #[test]
    fn a_choice_is_a_radio_button_that_is_on_where_chosen() {
        listened_to(true);

        let chosen = node_of(&div().id("a").chosen_among("Mauve", String::new, true))
            .expect("a heard choice is a node");
        let passed = node_of(
            &div()
                .id("b")
                .chosen_among("Blue", || "Cool".to_owned(), false),
        )
        .expect("a heard choice is a node");

        assert_eq!(chosen.role(), Role::RadioButton);
        assert_eq!(chosen.label(), Some("Mauve"));
        assert_eq!(chosen.toggled(), Some(Toggled::True));
        assert_eq!(passed.toggled(), Some(Toggled::False));
        assert_eq!(passed.description(), Some("Cool"));
    }

    #[test]
    fn nothing_new_is_spoken_while_no_reader_listens() {
        listened_to(false);

        let link = div().id("artist").linked_as(
            &SharedString::new_static("Example Band"),
            "Open this artist",
        );
        let plot = div()
            .id("plot")
            .pictured_as("Waveform", || unreachable!("no reader asked"));
        let choice =
            div()
                .id("choice")
                .chosen_among("Mauve", || unreachable!("no reader asked"), true);
        let typed = div()
            .id("field")
            .read_as_typed(|| unreachable!("no reader asked"));

        assert!(node_of(&link).is_none());
        assert!(node_of(&plot).is_none());
        assert!(node_of(&choice).is_none());
        assert!(node_of(&typed).is_none());
    }

    #[test]
    fn a_caret_and_a_selection_are_places_between_letters_of_the_run() {
        let caret = Typing {
            text: SharedString::new_static("dark side"),
            anchor: 4,
            focus: 4,
            refused: false,
        };
        let selected = Typing {
            text: SharedString::new_static("dark side"),
            anchor: 9,
            focus: 5,
            refused: false,
        };
        let run = NodeId(7);

        assert_eq!(caret.selection(run).anchor, caret.selection(run).focus);
        assert_eq!(caret.selection(run).focus.character_index, 4);
        assert_eq!(selected.selection(run).anchor.character_index, 9);
        assert_eq!(selected.selection(run).focus.character_index, 5);
        assert_eq!(selected.selection(run).focus.node, run);
    }

    #[test]
    fn a_position_counts_letters_not_bytes() {
        let typing = Typing {
            text: SharedString::new_static("café au lait"),
            anchor: 6,
            focus: 6,
            refused: false,
        };
        let run = typing.run();

        assert_eq!(typing.selection(NodeId(1)).focus.character_index, 5);
        assert_eq!(run.role(), Role::TextRun);
        assert_eq!(run.value(), Some("café au lait"));
        assert_eq!(
            run.character_lengths().len(),
            "café au lait".chars().count()
        );
        assert_eq!(
            run.character_lengths()
                .iter()
                .map(|&len| usize::from(len))
                .sum::<usize>(),
            "café au lait".len()
        );
    }

    #[test]
    fn a_heading_is_a_heading_of_its_level_named_by_its_words() {
        listened_to(true);

        let heading =
            node_of(&div().id("title").headed(1, "Albums")).expect("a heard heading is a node");

        assert_eq!(heading.role(), Role::Heading);
        assert_eq!(heading.label(), Some("Albums"));
        assert_eq!(heading.level(), Some(1));
    }

    #[test]
    fn plain_text_is_a_label_and_a_region_is_named() {
        listened_to(true);

        let text = node_of(&div().id("note").read_plainly("Nothing is playing"))
            .expect("heard text is a node");
        let joined = node_of(
            &div()
                .id("reading")
                .read_plainly_as(|| joined(["Rate", "96 kHz"])),
        )
        .expect("heard text is a node");
        let region =
            node_of(&div().id("pane").regioned("Albums")).expect("a heard region is a node");

        assert_eq!(text.role(), Role::Label);
        assert_eq!(text.label(), Some("Nothing is playing"));
        assert_eq!(joined.label(), Some("Rate, 96 kHz"));
        assert_eq!(region.role(), Role::Region);
        assert_eq!(region.label(), Some("Albums"));
    }

    #[test]
    fn a_dialog_is_named_and_asks_the_reader_to_stay_inside_it() {
        listened_to(true);

        let dialog = div().id("sheet").dialog("Delete this song?");
        let node = node_of(&dialog).expect("a heard dialog is a node");

        assert_eq!(node.role(), Role::Dialog);
        assert_eq!(node.label(), Some("Delete this song?"));
    }

    #[test]
    fn nothing_of_this_is_built_while_no_reader_listens() {
        listened_to(false);

        assert!(node_of(&div().id("a").headed(1, "Albums")).is_none());
        assert!(node_of(&div().id("b").read_plainly("Note")).is_none());
        assert!(
            node_of(
                &div()
                    .id("c")
                    .read_plainly_as(|| unreachable!("no reader asked"))
            )
            .is_none()
        );
        assert!(node_of(&div().id("d").regioned("Albums")).is_none());
        assert!(node_of(&div().id("e").dialog("Sheet")).is_none());
    }

    #[test]
    fn a_refused_field_is_invalid_beside_its_caret() {
        let refused = Typing {
            text: SharedString::new_static("{nope"),
            anchor: 0,
            focus: 0,
            refused: true,
        };
        let mut node = Node::new(Role::TextInput);

        refused.describe(NodeId(1), &mut node);

        assert_eq!(node.invalid(), Some(Invalid::True));
    }

    #[test]
    fn an_artist_is_spoken_by_its_name_and_what_it_holds() {
        assert_eq!(
            artist("Example Band", 15, 1),
            "Example Band, 15 albums, 1 track"
        );
    }

    #[test]
    fn a_song_is_spoken_as_its_title_then_its_artist() {
        assert_eq!(
            song("Slow Water", Some("Example Band")),
            "Slow Water, Example Band"
        );
        assert_eq!(song("Slow Water", Some("")), "Slow Water");
        assert_eq!(song("Slow Water", None), "Slow Water");
    }
}
