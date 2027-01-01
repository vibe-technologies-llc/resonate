---
name: ui-lab
description: Open Resonate's desktop window on a fixed lab scene with live switches for pane, opened page, theme, accent, text size, language and region, or shoot a scene to a PNG in a hosted virtual KWin without touching the live session, or check every screen against the committed reference shots and record new ones. Use whenever a screen of the window needs to be seen, compared before and after a change, checked for a regression after touching `resonate-ui`, or reached in a given state (a language, a theme, a pane) faster than by driving the real app.
---

# The UI lab

`ui-lab` (`crates/resonate-ui-lab`, `lab.md`) opens the real window over one of `resonate-lab`'s
scenes: made-up songs synthesised on the read, a queue resumed at a fixed moment, lyrics, a party,
no disk and no network. It reaches a state faster, not a build: the lab links `resonate-ui` like the
binary does, so a change there costs the same relink.

```bash
cargo ui-lab list
```

names every scene and every value each switch takes.

## Shooting a scene, with no live session

```bash
cargo ui-lab shoot playing-with-lyrics --pane lyrics --out shots/lyrics.png
cargo ui-lab shoot hebrew-rtl --theme resonate-light --text-size large --out shots/rtl.png
cargo ui-lab shoot huge-library --page artist --theme nord --out shots/artist.png
cargo ui-lab shoot playing-with-lyrics --view listening --size 1920x1080 --out shots/listening.png
cargo ui-lab shoot party-guest --pane party --language fr --region de-DE --out shots/party.png
```

`shoot` re-runs itself under `dbus-run-session` with a bus of its own (a config naming no service, so
a screenshot activates no portal), hosts `kwin_wayland --virtual` on a socket of its own
(`resonate-ui-lab-<pid>`) at `--size` (1280x820 by default, the window's own opening size), runs the lab's window maximised in
it with every scratch `XDG_*` folder under the temp folder, waits for the window to report that all
covers are decoded and drawn and no motion runs (up to `--settle-within` seconds, 30 by default,
failing with what never settled if it expires), and has `spectacle --background --nonotify
--fullscreen` write the screen. Then it ends the window and the compositor by their pids (TERM, then
KILL after 3 s) and removes its scratch folder; on a failure the scratch is kept and named, with
each tool's log (`kwin.log`, `window.log`, `spectacle.log`). A shot takes about three to four
seconds once built.

A shot starts from the switches as built (`--fresh`: the Resonate theme, its own accent, medium
text, the scene's language, en-US), never from what the switchboard last showed, so one command
gives one picture: two shots of `playing-with-lyrics` came out byte for byte the same. Compare a
change by shooting before and after and diffing (`PIL.ImageChops.difference(a, b).getbbox()`).

It needs `kwin_wayland`, `spectacle` and `dbus-run-session` (KDE Plasma's), a GPU with a Vulkan
driver, and `XDG_RUNTIME_DIR` (or `/run/user/<uid>`); it plays through no sound server, since the
scene's backend is `Unplugged`.

## Checking the screens against the references

```bash
cargo ui-lab check
cargo ui-lab check hebrew-rtl.pane-albums errors
cargo ui-lab record
cargo ui-lab record playing-with-lyrics.pane-lyrics
```

`crates/resonate-ui-lab/references/` keeps one PNG a reference: every scene as built, plus
`playing-with-lyrics.pane-lyrics`, `hebrew-rtl.pane-albums`,
`huge-library.pane-home`, `hebrew-rtl.pane-home`,
`long-titles.theme-resonate-light.text-size-large`, `huge-library.page-artist`,
`huge-library.page-playlist`, `hebrew-rtl.page-artist` and
`long-titles.page-album.theme-resonate-light` (`ui-lab list` names them on its `reference:`
line). `check` shoots each once (about a minute for all seventeen, longer under load) and compares it pixel by pixel with its picture; it prints `same`, `changed`, `resized`,
`unrecorded` or `stale` a line, and on a change keeps the fresh shot and `<name>.difference.png`
(the reference dimmed to grey, every changed pixel red) in the scratch folder it names, exiting 1.
Look at the marked copy first: a change you meant is accepted by `cargo ui-lab record <name>` (or a
bare `record`, which also removes any file no reference names), and the new PNGs are committed with
the change that drew them. A change you did not mean is the regression the check is for.

The comparison is exact by default, since shots here are the same to the pixel from run to run and
across rebuilds. On a machine whose GPU anti-aliases differently, loosen it with
`--channel-tolerance LEVELS` (how far a channel may stray) and `--pixels-tolerated N` (how many
strayed pixels pass), or record there before working. A reference is added to `REFERENCES` in
`src/references.rs` and recorded with `record <name>`; the unit tests fail until its PNG is in the
folder. `RESONATE_UI_LAB_REFERENCE_TESTS=1 cargo nextest run -p resonate-ui-lab --features window`
runs the same check from the test suite.

## A window to work in

```bash
cargo ui-lab hebrew-rtl --pane lyrics
cargo ui-lab
```

opens the scene's window and a second small window, the switchboard (`ui-lab`), with a `‹` and `›`
on each switch: pane, page (the listing, or the first album, artist or playlist opened, or the radio and its first station), view (the window, or the listening view), theme, accent, text size, language and region, each applied at once through
the same calls the settings pane makes (`RootView::speak`, `RootView::settle_the_region`, the theme's
`wear`, `choose_pane`). Every change is written to `$XDG_STATE_HOME/resonate-ui-lab/last-shown`
(`~/.local/state/…` without it), so a bare `cargo ui-lab` after a rebuild reopens the scene and every
switch as they were last shown; a flag overrides the one it names, `--fresh` starts from the
switches as built. Closing either window ends the lab.

This needs a Wayland session. The live desktop is the user's: prefer a shot, and for driving the
switchboard by pointer host a compositor as the `drive-a-drag` skill does (scratch `XDG_*` folders, a
bus of its own, `fakein` for clicks, `place.js` to put the two windows where the clicks land; the
switchboard's buttons sit in a column at its right edge, a row of 34 px a switch, under the scene's
name).

## What it cannot show

A scene is a state reached without the app's history: anything behind a click inside the window
(a menu, a sheet, a search) is still reached by the `drive-a-drag` recipe or by `Driven` in a test.
The engine plays nothing audible and the online client never reaches, so a pane that waits on a
lookup shows its waiting state.
