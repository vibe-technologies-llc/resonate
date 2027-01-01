---
paths:
  - "crates/resonate-ui/**/*.rs"
  - "ios/Sources/ResonateLogic/Motion.swift"
---

# Motion

Short and quiet: confirms a change without making the listener wait. `motion.rs` is the vocabulary; views name
no duration or curve outside it (own exceptions: the lyrics' glide, the toast, the scrollbar thumb, the
listening view's drifting backdrop).

## The vocabulary

- **Spans**: `ARRIVES_OVER` (whatever appears), `FLIPS_OVER` (control state), `HANDS_OVER` (song change),
  `GLIDES_OVER` (a cover's colour behind bar and page, slow because a wide soft field reads as a blink at the
  pace of words), `HINT_ARRIVES_OVER` (a summoned hint is already a wait).
- **Curves**: `settling` (ease-out, snappy), `smooth` (smoothstep, for the handover: neither end may jump),
  `overshooting` (the favourite star alone).
- **`lifted_in`** fades and rises `LIFT` by `relative().top`, so an `anchored` menu still measures and snaps as
  at rest. **`risen_in`** is the same for an absolute element placed by `bottom`. **`faded_in`** is opacity only.
- **The welcome tour's**: `slid_in` (a step from the side turned toward, `SLIDES_BY` over `STEPS_OVER`, keyed by
  the turn), `staggered_in` (`STAGGERED_BY` a place) and `sketched` (`SKETCHES_OVER`). All land.
- **`Dissolve`** stacks opaque layers, each arriving over the ones beneath, which stay whole until covered. A
  `Handover` pair would let the ground through midway and dip. A change midway lands on top
  (`LAYERS_AT_MOST`). Page sleeves use it; the bar tint uses `Glide` (`wash.rs`), one colour setting out from
  where the last had got to.
- **`raised_while`** draws a picture whole while a state holds and at `RESTS_AT` of its size otherwise, over
  `HANDS_OVER` on `smooth`: a picture hundreds of pixels across snapped over `FLIPS_OVER` reads as a jump. The
  listening view's cover alone takes it.

## What arrives

- **Lift in**: menus, the sort pop-up, record card, magnified cover, sheets, playlist picker, drop overlay,
  pills, downloads panel. A sheet's scrim fades apart from its card.
- **Keys are fixed names**: gpui keeps an animation's start under the element id and drops state no frame
  reads, so a surface reopened replays and one redrawn does not. A hint is a new entity each show.
- **The Listen sheet's stage fades in, keyed by the stage**; only the content changes, so a cover lands where
  the dial stood. The dial's bars are data and grow without easing.
- **The pane body fades in, keyed by the pane** (for tracks, the scope and whether search results stand in
  front); the settings column by category and page, or *found*.
- **Nothing waits on the way out**, so no closing animation holds a backdrop after the listener moved on.
  Excepted: the toast, and a download that landed, which leaves through `faded_out` over `LEAVES_OVER` rather
  than vanish under a pointer heading for it.
- **Hover and press are not animated**: gpui resolves them in paint. The listening view's close button is the
  exception, fading by `shown_while` (`ui.md`'s *The listening view*).

## What flips

- **Use `Flip`, not a state-keyed `with_animation`**: gpui plays that on first render too, so a switch animated
  on opening Settings. `Flip` keeps the last drawn value in element state and moves only on change
  (`Flipping::towards`); a change back runs home from where it stood. `turned` reads a boolean as a share,
  `blended` lerps colours.
- `kit::switch`'s knob, segment and tab washes, toggle dots, radio dot, Sort rows' check and ground
  (`shown_while`), and play/pause, repeat and mute glyphs (`popped`) flip. The switch animates a child so the
  track stays the `Stateful<Div>` `in_the_ring` takes.
- **`starred`** pops a newly favoured star, keyed by what it marks, not the row, so a re-sorted row does not
  pop.

## The song change

- **A skip hands the panel over, not redraws it.** `Handover` keeps shown and leaving with a serial for
  animation keys, dropping the leaving once `HANDS_OVER` is out. The panel's state is `NowPlaying`'s (`ui.md`).
- **One pace** for words and cover (`arriving_opacity`, mirrored `leaving_opacity`); staggered text beside an
  eased cover read as two changes.
- **Words** cross-fade in place, keyed by title, artist and album; nothing slides. **A shield lies over the
  leaving copy's buttons** (`a_shield_over_the_presses`): gpui hands a press to every hitbox under it, so a
  press mid-handover would reach both (the expand button opening and closing at once).
- **Cover**: the leaving face stays opaque beneath the arriving one, a true crossfade.
- **A zone switch is a song change.** The signal path is held between songs, or the centred title fell half a
  line and rose. **A first song arrives from idle**, not from *Nothing playing* drawn as a song.

## The phones

The iOS Now Playing takes the vocabulary and the song change as they are (`ios.md`'s *A song change*): `MotionSpan` and `MotionCurve` are proved equal to these curves. Reduce Motion is
`MotionRendering`: handover, flips and progress land at once; an arrival keeps its fade.

## Scrollbars

The auto-hidden thumb fades in over `THUMB_ARRIVES_OVER` and out over the last `THUMB_LEAVES_OVER` of
`SCROLLED_LINGERS`, read in paint (`Scrolled::since`). Frames are asked only mid-fade.

## The listening view

- **Cover, words and backdrop hand over as the panel's do** (`handed_over` at `HANDS_OVER`), keyed by the
  sampled cover; one still being sampled keeps the shown backdrop. Controls stay. Lyrics move as the pane's.
- **The stage arrives, and again when arranged anew**: the backdrop fades in and the stage lifts in as one
  (three turns read as three changes), keyed by `Arrangement::arrives_as`. Without it a cover jumping half the
  window on a layout change had nothing to mark it.
- **The cover rests smaller while nothing sounds** (`raised_while` on `sounds`, in the same room). Buffering
  counts as sounding, so a skip does not rest it.
- **The backdrop flows**: each glow follows `backdrop::glow`'s slow loop with a faster eddy, seen to move and
  never jumping. Position is a function of time since first opened. `drift_later` wakes the backdrop part alone
  every `DRIFTS_EVERY` with the stage cached (waking the root cost about three times the CPU). The timer ends on
  close or reduced motion.

## Reduced motion

`reduced-motion` is `ResonateApp::reduced_motion` and gpui's `App::reduce_motion` (`RootView::reduce_motion`).
gpui draws every `with_animation` at its end with no frames. What does not go through it asks itself:

- `Flip` reads `cx.reduce_motion()` and lands at once (switches, segments, glyphs, star, resting cover).
- The scrollbar thumb is whole, then gone (`Scrolled::presence`).
- The listening backdrop holds still (`drifted_for`), colours changing at once.
- The lyrics pane keeps still (`LyricsModel::keep_still`): no glide or rise. Line colour turns and the sung
  spread stay, being timing, not movement.
- The spectrum and visualiser are data and keep moving.

## Frames

An animation asks frames for its own view, and the window is cached `Part`s, so a flipping switch redraws the
pane alone. Nothing asks for frames once landed.

**Two motions never land**: `spinning` (`Icon::Spinner`, `TURNS_OVER`, while a found song is underway) and
`swept` (the Listen dial's light while services are asked, `SWEEPS_OVER`). Their frames end with the work.
