---
paths:
  - "crates/resonate-ui/**/*.rs"
  - "ios/Sources/ResonateLogic/Motion.swift"
---

# Motion

Short and quiet: confirms a change without making the listener wait. `motion.rs` is the vocabulary;
views name no duration or curve outside it (own exceptions: the lyrics' glide, the toast, the
scrollbar thumb, the listening view's drifting backdrop).

## The vocabulary

- **Spans**: `ARRIVES_OVER` 150 ms (whatever appears), `FLIPS_OVER` 140 ms (control state change),
  `HANDS_OVER` 280 ms (song change), `GLIDES_OVER` 700 ms (the colour a cover throws behind the
  bar and a page, a wide soft field that reads as a blink at the pace of its words), `HINT_ARRIVES_OVER` 100 ms (hover hint: summoning it is
  already a wait).
- **Curves**: `settling` (cubic ease-out, snappy); `smooth` (smoothstep, for the song handover:
  neither end may jump); `overshooting` (the favourite star, the one motion allowed past its end).
- **`lifted_in`**: fade in + rise `LIFT` (4 px) via `relative().top`, so an `anchored` menu still
  measures and snaps to the window as at rest. **`risen_in`**: same for an absolute element placed
  by `bottom`. **`faded_in`**: opacity only (scrim, pane body, hint).
- **The welcome tour's own**: `slid_in` (a step arriving `SLIDES_BY`, 28 px, from the side it was
  turned toward, fading in over `STEPS_OVER`, 320 ms, on `settling`; keyed by the turn, so a redraw
  replays nothing), `staggered_in` (a card lifting in after `STAGGERED_BY`, 70 ms, a place) and
  `sketched` (a drawing handed its share over `SKETCHES_OVER`, 1100 ms, after its place's wait), each
  `waited` before it moves. All land and ask for no frames after; under reduced motion each is drawn
  at its end (`a_later_place_waits_its_turn_and_every_place_lands_whole`).
- **`Dissolve`**: a stack of opaque layers, each arriving over `GLIDES_OVER` on `smooth` over those
  beneath, which stay whole until it covers them. A `Handover`'s pair, one fading out as the other
  fades in, lets the ground through midway and dips; a change midway there also drops the leaving
  one. Here it lands on top of the layers still arriving
  (`a_change_midway_dissolves_in_over_the_layers_still_arriving`), `LAYERS_AT_MOST` of them. The
  sleeves behind a page take it, and the bar's tint takes `Glide` (`wash.rs`), one colour setting
  out from wherever the last had got to (`ui.md`;
  `a_skip_midway_glides_on_from_the_colour_drawn`,
  `a_wash_never_dips_below_both_songs_on_its_way_between_them`).
- **`raised_while`**: a picture drawn whole while a state holds and at `RESTS_AT` (0.92) of its
  size while it does not, moved between by a `Flip` over `HANDS_OVER` on `smooth`, the pace and
  curve a cover already changes at: a picture hundreds of pixels across snapped over `FLIPS_OVER`
  reads as a jump. The listening view's cover alone takes it (*The listening view*).

## What arrives

Lift in: menus, the sort pop-up, release and genre card, magnified cover, listen and delete sheets, playlist picker,
drop overlay, type-ahead and copying pills, downloads panel. A sheet's scrim fades separately, its
card lifts inside. Keys are fixed names: gpui keeps an animation's start under the element id and
drops state no frame reads, so a surface closed for a frame and reopened replays, one redrawn while
open does not. A hint is a new entity per show, so it fades in each time.

- **The Listen sheet's stage fades in**, keyed by the stage (each try and each song named a key of
  its own), so a recording turning into a name arrives rather than swaps; every stage is the same
  dial-over-words shape, so only its content changes, the cover landing where the dial stood. The
  dial's bars are data and grow without easing.
- **Pane body fades in**, keyed by the pane (tracks pane: the scope, plus whether search results
  stand in front); the clock's per-tick redraw keeps the key. Settings column: keyed by category and page,
  or *found* while narrowed.
- **Nothing waits on the way out**: a dismissed surface leaves that frame, so a closing animation
  never holds a backdrop after the listener moved on. The toast is excepted: nobody dismissed it.
  So is a download that landed: it leaves the panel on its own (`ui.md`), so its row fades through
  `faded_out` over `LEAVES_OVER` (220 ms, `smooth`) rather than vanish under a pointer on its way
  to it; one dismissed or cleared by hand still leaves that frame.
- **Hover is not animated**: gpui resolves `hover`/`group_hover` in paint; a transition would mean
  tracking the pointer per row of every list. A press is not either: `kit::GivesUnderAPress` is
  gpui's `active`, resolved in the same paint, there for as long as the button is held. The listening
  view's button back is the exception: one control on a bare stage, fading in and out by
  `shown_while` as the pointer nears and leaves its corner (`ui.md`'s *The listening view*).

## What flips

gpui's `with_animation` plays on first render too, so a state-keyed switch animated on opening
Settings. **`Flip`** keeps the last drawn value in element state and moves only on change, from
`Flipping::towards`; a change back before landing runs home from where it stood
(`a_flip_turned_back_midway_runs_home_from_where_it_stood`). `turned` reads a boolean pair as a
share; `blended` lerps two colours.

- `kit::switch`: knob thrown between two growing spacers, animation on a child so the track stays
  the `Stateful<Div>` `in_the_ring` takes.
- `kit::segment` fades its wash in under the label (`shown_while`), a child so callers keep
  building on the control. `kit::navigation_tab` does the same on the sidebar and the Settings
  rail, its ground fading in. The bar's shuffle, repeat and queue toggles fade their accent dot the same way.
- `kit::radio` grows its dot; `kit::checked_row` (the Sort pop-up's orders) fades its trailing check by
  `shown_while`, and `kit::direction_row` fades its elevated ground and trailing check the same way, so the held choice hands them over as an arrow moves it. Play/pause, repeat glyph, mute mark `popped` on change.
- `kit::star` (`motion::starred`): a newly favoured star scales past its size and back, keyed by the
  `which` it marks, not the row id (a row redrawn over another track after a sort must not pop).

## The song change

A skip hands the panel over, not redraws it. `Handover` keeps shown and leaving, with a serial
bumped per change for animation keys; drops the leaving once `HANDS_OVER` is out
(`a_skip_keeps_the_last_song_beneath_until_the_handover_is_out`,
`a_skip_hands_the_panel_over_from_the_song_left_and_lets_it_go_once_the_handover_is_out`). What the
panel keeps between frames is the `NowPlaying` entity's (`ui.md`).

- **One pace**: words and cover share `HANDS_OVER`; `arriving_opacity` is `smooth`,
  `leaving_opacity` its mirror (`the_leaving_song_goes_at_the_pace_the_arriving_one_comes`), since a
  staggered text pair beside an eased cover read as two changes.
- **Words**: keyed by title, artist, album. Leaving song beneath, same place, own id, fades out;
  arriving on top, keeps the presses, fades in. Nothing slides. The leaving copy is drawn with its
  buttons, so `a_shield_over_the_presses` lies over it and blocks every press and hover but the
  scroll: both copies stand in one place and gpui hands a press to every hitbox under it, so without
  it a press in the handover's span would reach both, the listening view's button opening and
  closing the view at once (`a_press_during_a_song_change_reaches_the_arriving_song_alone`).
- **Cover**: keyed by what it pictures. Leaving face stays opaque beneath, arriving fades in over
  it: a true crossfade because a cover is opaque.
- **A zone switch is a song change**: the panel hands over from the shown zone's song to the other's
  as a skip does; nothing else moves
  (`a_zone_switch_hands_the_panel_over_and_titles_the_window_by_the_zone_shown`).
- **Signal path held between songs**: the engine publishes no current track while the next row
  opens; dropping the path then made the centred title and by-line fall half a line and rise again.
- **The first song arrives from idle**: with no song resolved before (a first queue, or one after a
  stop) the opening row draws the idle panel, so the song hands over from the idle words rather than
  from *Nothing playing* drawn as a song with its button and colour
  (`a_queues_first_song_opening_leaves_the_panel_idle_and_arrives_as_from_idle`).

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

The cover, the words and the backdrop hand over between songs as the panel's do (*The song
change*), through `Handover` and `handed_over` at `HANDS_OVER`: the leaving cover opaque beneath, the
leaving backdrop opaque beneath the arriving one fading in (each backdrop is an opaque ground under
its glows, so it is a true crossfade), keyed by the cover the colours were sampled from; a cover
still being sampled keeps the backdrop shown, so the colours change once, when they are known. The
controls stay: nothing fades them but the button back, which waits for the pointer. The lyrics move as the lyrics pane does (`LyricsModel`'s
glide, rise and colour turns), being the same sheet.

**The stage arrives, and arrives again when it is arranged anew.** As the view opens the backdrop
fades in over the window's ground (`faded_in`, a fixed key) and the stage, the song, the lyrics
and the controls as one, lifts in (`lifted_in`): one pace, since the cover, the words and the lyrics arriving each in
its turn read as three changes. The stage's key is its arrangement (`Arrangement::arrives_as`:
nothing playing, a poster, a tall one, beside the lyrics, heading them), so the same lift plays when a song
with lyrics follows one without or the other way and when the window's shape stacks the stage.
The song and the lyrics change places in one frame, as nothing here slides and nothing waits on
the way out, and the lift is what says they did; before, the cover jumped half the window with
nothing to mark it. A redraw under the same arrangement replays nothing, gpui keeping the start
under the key (*What arrives*); the view closed and opened again arrives again
(`each_arrangement_of_the_stage_arrives_under_a_key_of_its_own`). *Looking for lyrics…* fades in
in the room that waited empty for it.

**The cover rests while nothing sounds.** `raised_while` draws it whole while the song plays or
buffers (`sounds`) and at `RESTS_AT` of its side while it is paused, in the room it keeps
(`listening-cover-room`, the stage's side), so nothing beside it moves and the view says at a
glance whether it plays, which the small play key alone said before. Being a `Flip` it stands as
it is on first draw (a view opened over a paused song shows the cover at rest, unmoved), runs
home from where it stood when the key is pressed again midway, and asks for no frames once landed
(`a_cover_rests_smaller_while_paused_and_stands_whole_while_playing`,
`a_song_that_does_not_sound_rests_its_cover_in_the_room_it_keeps`). Between songs the engine
reads as buffering, so a skip does not rest it.

**The backdrop flows.** Each glow follows `backdrop::glow`'s path, a loop about a third of the
stage wide over 23 to 37 seconds with a faster eddy (`EDDIES_BY` of the stage, `EDDIES_FASTER_BY`
times the loop's pace) wound through it, swelling by `SWELLS_BY`, so it is seen to move, crossing
the stage more than once a minute (`every_glow_crosses_the_stage_more_than_once_a_minute`), yet never
jumps more than a twelfth of the stage in a second
(`every_glow_flows_without_jumping_and_stays_over_the_stage`). The position is a function
of the time since the view first opened, read in render; nothing is stepped. While the view is open
`drift_later` wakes the backdrop's part every `DRIFTS_EVERY` (50 ms) to draw it
(`Parts::the_backdrop_drifted`), the stage's part kept cached (`ui.md`'s *The listening view*): a
glow moves a few pixels a step, which a blur hundreds of pixels wide does not show as a step, and a
paused view redraws twenty times a second rather than at the display's rate. When the drift woke the
root, which drew the whole stage, the open view took about 5.5 % of one core paused on a Ryzen 7 7700
at 1600×900; with the stage cached it takes about 1.7 % paused at 1600×1000 (0.1 % with motion
reduced). The timer ends when the view closes or motion is reduced.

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
  (`Scrolled::presence`).
- The listening view's backdrop holds still at its glows' resting places (`drifted_for` answers
  nought) and asks for no frames; a song change still changes its colours, at once, as gpui draws
  the handover's end. Its stage and backdrop arrive at once, being `with_animation`s, and its
  cover is raised or rested at once, being a `Flip`
  (`a_cover_told_to_keep_still_is_raised_or_rested_at_once`).
- The lyrics pane keeps still (`LyricsModel::keep_still`, set each frame): `glide_to` sets the offset,
  lines do not rise on arrival (`rise`, `is_arriving`). The colour turns of a lit line and the
  sung-word spread stay, being timing information and not movement.
- The live spectrum and the visualiser are data, not decoration, and keep moving.

## Frames

An animation asks for the next frame of its own view; the window is four cached `Part`s, so a
flipping switch redraws the pane, not the transport. Nothing asks for frames once landed.

**Two motions never land.** `spinning`: `Icon::Spinner` turned a whole turn every `TURNS_OVER`
(900 ms) on a repeating animation, drawn only while a found song is underway. `swept`: a drawing
handed a share that runs round every `SWEEPS_OVER` (1600 ms), the light on the Listen sheet's dial
while the services are asked who a clip is. Their frames end with the download or the answer. Under
reduced motion gpui draws the end state, the arc and the light at rest.
