---
paths:
  - "crates/resonate-ui/**/*.rs"
  - "ios/Sources/ResonateLogic/Motion.swift"
---

# Motion

Short and quiet: confirms a change without making the listener wait. `motion.rs` is the vocabulary;
views name no duration or curve outside it (own exceptions: the lyrics' glide, the toast, the
scrollbar thumb, the listening view's transport).

## The vocabulary

- **Spans**: `ARRIVES_OVER` 150 ms (whatever appears), `FLIPS_OVER` 140 ms (control state change),
  `HANDS_OVER` 280 ms (song change), `HINT_ARRIVES_OVER` 100 ms (hover hint: summoning it is
  already a wait).
- **Curves**: `settling` (cubic ease-out, snappy); `smooth` (smoothstep, for the song handover:
  neither end may jump); `overshooting` (the favourite star, the one motion allowed past its end).
- **`lifted_in`**: fade in + rise `LIFT` (4 px) via `relative().top`, so an `anchored` menu still
  measures and snaps to the window as at rest. **`risen_in`**: same for an absolute element placed
  by `bottom`. **`faded_in`**: opacity only (scrim, pane body, hint).

## What arrives

Lift in: menus, the sort pop-up, release and genre card, magnified cover, listen and delete sheets, playlist picker,
drop overlay, type-ahead and copying pills, downloads panel. A sheet's scrim fades separately, its
card lifts inside. Keys are fixed names: gpui keeps an animation's start under the element id and
drops state no frame reads, so a surface closed for a frame and reopened replays, one redrawn while
open does not. A hint is a new entity per show, so it fades in each time.

- **The Listen sheet's stage fades in**, keyed by the stage (each try and each song named a key of
  its own), so a recording turning into a name arrives rather than swaps; every stage is the same
  tile-and-words shape, so only its content changes, the cover landing where the mark stood. The
  progress rail is data and moves without easing.
- **Pane body fades in**, keyed by the pane (tracks pane: the scope, plus whether search results
  stand in front); the clock's per-tick redraw keeps the key. Settings column: keyed by category and page,
  or *found* while narrowed.
- **Nothing waits on the way out**: a dismissed surface leaves that frame, so a closing animation
  never holds a backdrop after the listener moved on. The toast and the listening view's transport
  are excepted: nobody dismissed either.
- **Hover is not animated**: gpui resolves `hover`/`group_hover` in paint; a transition would mean
  tracking the pointer per row of every list. A press is not either: `kit::GivesUnderAPress` is
  gpui's `active`, resolved in the same paint, there for as long as the button is held.

## What flips

gpui's `with_animation` plays on first render too, so a state-keyed switch animated on opening
Settings. **`Flip`** keeps the last drawn value in element state and moves only on change, from
`Flipping::towards`; a change back before landing runs home from where it stood
(`a_flip_turned_back_midway_runs_home_from_where_it_stood`). `turned` reads a boolean pair as a
share; `blended` lerps two colours.

- `kit::switch`: knob thrown between two growing spacers, animation on a child so the track stays
  the `Stateful<Div>` `in_the_ring` takes.
- `kit::segment`, settings rail: ground layer fades in under the label (`shown_while`), a child so
  callers keep building on the control. Sidebar chosen row likewise, accent bar growing from its
  middle. The bar's shuffle, repeat and queue toggles fade their accent dot the same way.
- `kit::radio` grows its dot; `kit::checked_row` (the Sort pop-up's orders) fades its trailing check by
  `shown_while`, and `kit::direction_row` fades its elevated ground and trailing check the same way, so the held choice hands them over as an arrow moves it. Play/pause, repeat glyph, mute mark `popped` on change.
- `kit::star` (`motion::starred`): a newly favoured star scales past its size and back, keyed by the
  `which` it marks, not the row id (a row redrawn over another track after a sort must not pop).

## The song change

A skip hands the panel over, not redraws it. `Handover` keeps shown and leaving, with a serial
bumped per change for animation keys; drops the leaving once `HANDS_OVER` is out
(`a_skip_keeps_the_last_song_beneath_until_the_handover_is_out`).

- **One pace**: words and cover share `HANDS_OVER`; `arriving_opacity` is `smooth`,
  `leaving_opacity` its mirror (`the_leaving_song_goes_at_the_pace_the_arriving_one_comes`), since a
  staggered text pair beside an eased cover read as two changes.
- **Words**: keyed by title, artist, album. Leaving song beneath, same place, own id, fades out;
  arriving on top, keeps the presses, fades in. Nothing slides.
- **Cover**: keyed by what it pictures. Leaving face stays opaque beneath, arriving fades in over
  it: a true crossfade because a cover is opaque.
- **A zone switch is a song change**: the panel hands over from the shown zone's song to the other's
  as a skip does; nothing else moves.
- **Signal path held between songs**: the engine publishes no current track while the next row
  opens; dropping the path then made the centred title and by-line fall half a line and rise again.

## The phones

The iOS Now Playing takes the vocabulary and the song change as they are (`ios.md`'s *A song change
hands the cover and the words over*): `MotionSpan` and `MotionCurve` in `ResonateLogic` carry the
spans and the `settling` and `smooth` curves, proved equal to the closed forms here. The handover is
as undirected as the desktop's. Reduce Motion is `MotionRendering`: the handover, flips and progress
land at once and an arrival keeps its fade.

## Scrollbars

`AutoHidden` thumb fades in over `THUMB_ARRIVES_OVER`, out over the last `THUMB_LEAVES_OVER` of
`SCROLLED_LINGERS`, read in paint from when the scrolling run began (`Scrolled::since`) and when it
last moved. Paint asks for frames only while the thumb is part way; the scroll's one timer wakes the
window as the fade-out begins.

## The listening view

The transport over the listening view comes and goes as the scrollbar thumb does, at the
vocabulary's pace: `Stirred` keeps when the pointer began moving (`since`) and when it last moved
(`at`); `Stirred::presence` is `settling` of the lesser of how far it has arrived (over
`ARRIVES_OVER` from `since`) and how far it has left (over `LEAVES_OVER`, 300 ms, once
`STIRRED_LINGERS`, 2.5 s, is out since `at`). A pointer moving on while it lingers moves `at`
alone, so a bar already whole is not faded in again
(`a_pointer_moving_on_keeps_the_transport_and_does_not_fade_it_in_again`). The view asks for frames
only while the bar is part way, and one timer (`rest_the_transport_later`) wakes the window as the
fade begins. The cover and the words hand over between songs as the panel's do (*The song change*),
through the same `Handover` and `handed_over`, the leaving cover opaque beneath; each lit line fades
in over `ARRIVES_OVER` (`faded_in`, keyed by the line).

## Reduced motion

`reduced-motion` (Appearance, *Motion*; default off) is `ResonateApp::reduced_motion` and gpui's own
`App::reduce_motion`, set at start and by `RootView::reduce_motion`. gpui renders every
`with_animation` (the lift, rise and fade helpers, the hint, the toast, the song handover) at its end
state and asks for no frames, so a surface arrives at once. What does not go through
`with_animation` asks itself:

- `Flip` reads `cx.reduce_motion()` and `Flipping::moves_to` lands at once
  (`a_flip_under_reduced_motion_lands_at_once_and_asks_for_no_frames`): switches, segments, popped
  glyphs, the star.
- The scrollbar thumb is whole while the scroll lingers and gone when it would have begun to fade
  (`Scrolled::presence`); the listening view's transport likewise (`Stirred::presence`,
  `under_reduced_motion_the_transport_is_whole_until_it_would_leave_then_gone`).
- The lyrics pane keeps still (`LyricsModel::keep_still`, set each frame): `glide_to` sets the offset,
  lines do not rise on arrival (`rise`, `is_arriving`). The colour turns of a lit line and the
  sung-word spread stay, being timing information and not movement.
- The live spectrum and the visualiser are data, not decoration, and keep moving.

## Frames

An animation asks for the next frame of its own view; the window is four cached `Part`s, so a
flipping switch redraws the pane, not the transport. Nothing asks for frames once landed.

**The one motion that never lands is `spinning`**: `Icon::Spinner` turned a whole turn every
`TURNS_OVER` (900 ms) on a repeating animation, drawn only while a found song is underway or the
Listen sheet asks who a clip is, so its frames end with the download or the answer. Under reduced motion gpui draws its end state, the arc at rest.
