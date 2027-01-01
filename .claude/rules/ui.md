---
paths:
  - "crates/resonate-ui/**/*.rs"
---

# The window

`resonate-ui` is GPUI on Wayland, and the same window on Windows (`windows.md`) and macOS (`macos.md`). It
depends on the engine, library, lyrics and `resonate-listen`, never on `resonate-codec` or image decoding
(`image` only for the frame gpui's `RenderImage` is built of). A `Reference` arrives only as the trait object
the binary hands `run` in `Lookups`; the online crate is never named.

- **`LibraryModel` is one type over many files.** `models.rs` holds the fields and `new`; `models/` holds one
  `impl LibraryModel` per subject. A method another file calls is `pub(super)`.
- **Its state is grouped by subject** (`Keeps`, `Shelf`, `Browse`, `Detail`, `Passes`, `Enrichment`, ...). A new
  field joins its subject's group.
- **`RootView` is the same**: `views/root.rs` holds fields, panes and `Render`; `views/root/` has one
  `impl RootView` per subject. Fields are grouped (`WindowScrolls`, `Rooms`, `Typed`, `Shows`).

## The root holds no feature state

- **A feature's state goes into an entity of its own, never onto `RootView`.** The root keeps the drawing and
  the focus ring. `views/root/tests.rs` caps the root's field count (`ROOT_FIELDS_AT_MOST`) and the lines of
  `RootView::new` (`ROOT_MADE_IN_LINES_AT_MOST`). It fails on more and on fewer, so a move out lowers the
  number in the same commit.
- **The root keeps only**: handles to models and entities, the navigation (`pane`, `behind_queue`,
  `adding_songs_to`, `attention`), the focus ring, the window and its drawing, and the settings writer.
- **A pane's fields and subscriptions live beside the pane**, in an entity made in `RootView::new`. The root
  observes it, or subscribes to what it says.
- **An entity says what was done; the root acts.** Storing a setting, toasting, sending to the engine, moving
  focus or navigating stays a root method that updates the entity for its part. A task the root spawns is
  stored on the entity.
- **The root draws every pane itself** (`RootView::queue_pane`, ...). Every control goes into the root's focus
  ring (`Controls`, `in_the_pane_ring`), and a press that changes only pane state updates the entity. A `Field`
  an entity holds is still listed by `RootView::text_fields`, so `editing` sees it.
- **The root does not observe an entity it only reads while drawing** and whose every change is the root's own
  answer to a gesture. It observes one whose own task or notify must redraw.

The entities, and what is not obvious about each:

| Entity | Where | Note |
|---|---|---|
| `PartyPane`, `InspectorPane`, `ServicesPane` | `views/party.rs`, `inspector.rs`, `served.rs` | `ServerModel` stays the root's: `Pane::is_there` asks it |
| `QueuePane` | `views/queue.rs` | see below |
| `LyricsModel`, `AnalysisModel` | `lyrics.rs`, `analysis.rs` | sheet or study, lookup, scroll |
| `MissingPane`, `StatisticsPane`, `SuggestionsPane` | `views/` | Home draws all of `SuggestionsPane` |
| `SettingsFields` | `views/settings/fields.rs` | every settings `Field`; tells the root `Entered`/`Left` |
| `SettingsPane` | `views/settings/pane.rs` | `SettingsShown`, `Accounts`, `Remotely`; see below |
| `BrowsePanes` | `views/browsing.rs` | see below |
| `MatchSheet` | `views/matching.rs` | holds the library and the window's focus; tells asks apart by `Serial` |
| `DownloadsPanel` | `views/root/downloading.rs` | a press beside it on its own row must not reopen it (`DOWNLOADS_TOGGLE_PRESS`) |
| `ZoneSwitcher` | `views/zones.rs` | see below |
| `ContextMenu` | `views/menu/context.rs` | see below |
| `Sheets` | `views/sheets/asked.rs` | which sheet stands and what it asks about |
| `NowPlaying` | `views/now_playing.rs` | see below |
| `Footsteps` | `views/root/footsteps.rs` | way back and forward (`Wayback`; *A scope remembers where it was opened from*) |
| `Rails`, `CurveGrip` | `views/slider.rs`, `views/settings/grip.rs` | transport sliders; the equaliser curve's grip (`eq.md`), which shares only the drag surface |
| `TypedAhead`, `Searched` | `views/root/` | jump-typing and its lapse task; what the search began over |
| `Remembered` | `views/root/remembered.rs` | tab, window size (said after `WINDOW_SIZE_SETTLE`, also on leaving), category |
| `Announcer` | `views/announcing.rs` | observed only for its wake |
| `Gathering` | `views/root/gathering.rs` | see *Presses on the queue act in the order they were made* |
| `Dropping` | `views/dropping.rs` | drag weighing and copy; says `TookIn` |
| `Creep` | `views/reorder.rs` | a list creeping under a carried row |
| `Magnifier` | `views/root/magnifying.rs` | which cover is magnified |
| `Social` | `views/social.rs` | Wrapped deck, sharing sheet, offers; `Social::shared_as` marks playlists |

Their particulars:

- **`QueuePane`'s sort goes through the revision it keyed.** `queue_put_in_order` sends the order by
  `send_by_position_at`, so the engine refuses it if anything else moved the queue first. Showing another zone
  drops the names, removed rows and any sort still keyed (`QueuePane::another_zone_shown`), since the next
  zone's revision may match.
- **A queue reach follows its songs across a revision.** `set_reach` notes the queue it was set over
  (`QueueReachOver`); `RootView::follow_the_queue_reach` carries it by `QueueItem` id (`Reach::followed`), so
  Delete, move and Enter act on the songs reached. Where they all left, it stays on the row, as after Delete.
- **Every other reach is let go of when its arrangement changes** (`Arrangement`,
  `BrowsePanes::let_go_of_a_reach_the_rows_left`: selection, sorting, playlist order, search order), so it
  never names another song. Writing a kept order to the catalog stays the root's.
- **`ZoneSwitcher` redraws the window only when what it shows changes.** A zone's clock reaches the root as
  `ZoneMoved` and redraws only the parts that follow it. `ZoneNameGiven` renames the zone in the engine.
  `RootView::player` stays the shown zone's model.
- **A held-back `ContextMenu` opening** reads first (`ContextMenu::read_before_opening`), says `ReadForAMenu`,
  and the root builds the menu unless the window moved on. The root keeps the pointer last seen still
  (`under_the_pointer`) for the hints.
- **`Sheets` keeps the welcome tour, the sheet `Standing` and the list of keys too.** `adding_songs_to` is
  navigation, and the name fields stay in `Typed`. The lossy songs' read is spawned by the root so it is
  dropped where `attention` moved.
- **`NowPlaying` is the window's panel, not a zone's.** A zone switch hands it over like a skip. It is changed
  only while the root draws or a gesture reads `RootView::playing_now`, so nothing notifies it and it needs no
  `RefCell`. Resolving stays the root's.
- **`SettingsPane` owns its own feeds**: the watch of what other devices play (which skips reads with no
  remote songs listed, and backs off to `IDLE_READ_EVERY` with sync off) and the newer-release look. Arming a
  press is the pane's; the root's `arm`, `is_armed`, `lower`, `disarm` reach it.

## Presses on the queue act in the order they were made

- **Each zone has one line of presses**, a press being read or an addition with rows at hand. Lines of
  different zones never touch, and a press lands on the zone it was made on (`RootView::land_on`).
- **A play drops every older press of its zone**, plays and additions alike, whether read first or made at
  once (`Gathering::played_at_once`). The read's task is kept in the line, so a dropped press is a cancelled
  task.
- **An addition is never dropped by a later one.** It lands behind the older presses, so its rows are minted
  and `play` decided against the queue it lands on (`nothing_is_playing_or_about_to` stops a queue just told
  to start from being started again).
- **A drop at a drawn row that has to wait** is checked against the revision at the press, then put at that
  row.
- A read made while a press is landing goes ahead of what waits and drops none of it. A downloaded song
  arriving is no press and drops nothing. Rows gathered for the playlist picker keep *the last one wins*
  (`Gathering::picks`). Jumps and position edits act at once.

## What reads the library owns

- **A pane whose state the catalog reads takes it from `Landed`.** The one read pass (`take_the_shelves`,
  `take_the_listing`) leaves each pane's part there; the pane takes it on the library's notify, and once more
  as it is made, since the first read may land inside `LibraryModel::new`.
- **`MissingPane`, `StatisticsPane`, `SuggestionsPane` and `BrowsePanes` are made right after the library and
  before the root observes it**, so they hold the new read when the root lets go of a reach the rows left.
- **Inputs to a read stay the library's** (`Shelf`, `Browse`, `Detail`, the statistics window `read_over` and
  `statistics_shown`). Only what is drawn around the rows and on the record card is `BrowsePanes`'.
- **Asking stays the library's**, since the reference and the Online switch are:
  `LibraryModel::pressings_asked` and `releases_asked` hand the pane a task, and `take_pressing` says whether
  the edit was made.

## Chrome and input

### The window frame and leaving

- **The title names what plays** (`RootView::name_the_window`: *Slow Water — Example Band · Resonate*, else
  *Resonate*), written only when the text moves. The compositor is also told `APP_ID`, which matches
  `resonate.desktop`'s `StartupWMClass` (a test in `app.rs` holds it).
- **The window is its own titlebar** (`WindowDecorations::Client`). The header draws minimise, maximise and
  close, drags the window and opens the compositor's window menu. Under `Decorations::Server` neither renders,
  except where `chrome::THE_HEADER_STANDS_IN_THE_TITLE_BAR` (Windows: the caption is the window's own,
  `windows.md`; macOS: traffic lights). Who draws the controls and what moves the window are two questions
  (`chrome::the_window_controls_are_ours`, `chrome::the_header_moves_the_window`).
- **Everything clickable in the header stops the press**: `chrome::titlebar` puts `start_window_move` on the
  whole bar, so controls and the search field carry `on_mouse_down(Left, stop_propagation)`.
- **On macOS the traffic lights stand in the header** (`chrome::traffic_lights_placed`, mid-height of
  `theme::header_height()`; the welcome's wordmark keeps clear by `chrome::room_for_the_traffic_lights`, but not
  in full screen, where the system hides the lights). A press is noted and the first move calls
  `Window::start_window_move`; a double press is `Window::titlebar_double_click`. The place is set as the
  window opens, so a changed text size leaves the lights until the next start. gpui ignores client
  decorations there, so `chrome::frame` draws no border or shadow.
- **The sidebar is the window's spine and no bar crosses the top.** It runs from the top edge to the playback
  bar, naming nothing at its head (but for a drag strip `sidebar-crown` over the tabs on macOS). The header
  has no fill or line and lies over the pane alone (`Region::Header`), which pads its top by it, so a page's
  sleeve runs colour up behind the search.
- **The search field is centred on the window, not the pane**, until a narrow window leaves no room. The ear
  (`listen_button`) stands inside it. Where the sidebar leaves under `HEADING_NAMES_BESIDE_THE_SIDEBAR` of
  `theme::heading_name()` the ear is dropped (`ctrl-l` still listens) and the zone switcher yields its room to
  a search, so even the largest text leaves the window controls in reach.
- **`views/chrome.rs` owns the frame**: a `theme::RESIZE_BORDER` gutter outside the window for resize edges
  and shadow, rounded corners on untiled edges.
  - **The shadow is cast by a rim** (`shadow_rim`, four strips): gpui's whole-box shadow cost a quarter of a
    tracks frame's GPU time. The gutter repaints only where the resize edge under the pointer changes.
  - **gpui clips a child to its parent's rectangle, not its rounding**: children use `chrome::rounded` or
    `rounded_within_the_frame` for their corners.
  - **A held edge is not a resize edge.** `grabbed_edge` weighs only edges `held_edges` leaves free, none while
    maximised or fullscreen, else a press on a maximised playback bar's bottom became a resize that ate it.
- **Which of minimise and maximise draw** weighs what the compositor offers (`Window::window_controls`) and
  `ResonateApp::window_buttons`; a setting removes a button, never adds one. Close is not a setting.
  `window_min_size` is where the header's children stop clipping. All four marks are icons
  (`Icon::WindowMinimise`, ..., `theme::WINDOW_MARK`).
- **Closing removes the window; quitting follows.** Close, the quit key, *Quit* and the bus's `Quit` call
  `Window::remove_window`; `app.rs` quits when the last window closed (`App::quit` under a live window logs
  *window not found*).
- **On macOS closing hides the app and playing goes on** (`chrome::close_the_window`,
  `chrome::closed_by_the_system` refusing). The Dock, ⌘Tab or a second launch brings it back. gpui's test
  platform cannot hide, so `closing_on` alone decides.
- **What is done on leaving is done once**: `run` takes a `Leaving`, run from `cx.on_app_quit` or after
  `Application::run` returns (`LeftOnce`). On macOS `run` never returns, so code written after it never runs.
- **What the system opens** (`Application::on_open_urls`: a Finder file, a `resonate://` link) is handed over
  `Bus::opened` to the binary's `resonate-opened` thread, which waits for the window
  (`WHAT_IS_OPENED_WAITS_FOR_THE_WINDOW`) and queues it through `queued_in`. Only macOS sends any.

### The menu bar

- **The menu bar is data, laid out everywhere and kept by macOS alone** (`app_menu::lay_out`, after keys are
  bound, since gpui shows the earliest binding of each item's action). `app_menu::say_the_menus` lays it out
  again on a language change. Words in `words/en/app_menu.ftl`.
- **A menu item fires whatever holds the caret**, since gpui's menu dispatch reads no key context. So *Undo*
  and *Redo* are the field's own `Undo`/`Redo`, which `RootView` otherwise answers as library undo, and a menu
  undo never walks back a library edit mid-typing. *Play or pause* is `TogglePlayPause` (⌘↩ on a Mac), never
  `PlayPauseUnlessTyping`'s `space`. No menu action is bound to a bare key.
- **Every item of Edit and Playback shows a key on a Mac.** *Keyboard shortcuts* fires
  `Pressed(KeyAction::Shortcuts)` for its bare `?`, and `ShowShortcuts` only where the listener gave
  `shortcuts` a Command or Control key.
- **gpui finds the window list under the literal name `Window`**, so a language that renames the menu loses it.
- **A group that says nothing on a system is not offered there** (`Group::is_offered`, which the pane and the
  settings search ask): *Graph rate* and *Bluetooth* are PipeWire's; *Window buttons* is hidden on macOS,
  where *Notifications* and *Metered connections* stay (`macos.md`). Sentences name the sound system by
  `system::sound_system!`. A test pressing such a group asks `is_offered` first.

### Layout, sidebar

- **A pane squeezed past heading and rows scrolls as a whole** (`RootView::pane_within`, at least
  `theme::pane_min_width()` by `theme::pane_min_height()`), only while short of room. At double size the
  actions alone could push every track below the bar. `Scrolls::pane` resets on a pane change.
- **The sidebar scrolls its middle and keeps its foot** (`RootView::sidebar`): the tabs scroll; download and
  enrichment status and *Settings* stay. The status rows are a tab row's height with `theme::pane_icon()`
  marks, so they line up.
- **Labels and icons are centred on capitals in device pixels** (`kit::level`, `Level` and `LevelMark`):
  gpui hints and rounds, so `items_center` put an icon a pixel off its label at 1.5x. `FontMetrics::descent`
  is negative, so the painter's baseline is not the one those metrics give.
- **The sidebar's edge is dragged** (`views/root/spine.rs`). The width is a `SidebarWidth` in unscaled pixels
  (`NARROWEST` to `WIDEST`, or compact), laid by `theme::lay_the_sidebar`. A width too wide for the window
  yields, never under `AS_BUILT`, and comes back (`fit_the_sidebar_beside_the_pane`). The edge's line lights
  from `on_hover` after `EDGE_LIGHTS_AFTER`, never `group_hover`, which gpui leaves standing once the pointer
  leaves the window. Settings are written once, on release. Dragged past halfway to compact it turns compact;
  a double press restores the built width.
- **A compact sidebar is its marks alone** (`kit::navigation_mark`, tooltip names); headings, counts, pinned
  playlists and the buttons beside *Settings* go. `sidebar_button` and *Compact sidebar* toggle it.

### Menus

- **A long menu nests what a row rarely needs, one level deep** (`Menu::nests`).
- **Every menu is the same groups in the same order, divided by lines**: what plays; what keeps; where to go;
  what leaves the window (share, copy, show file); what writes the file or catalog row (*Tags and file*,
  `Menu::rewrites_the_files`, including *Lyrics beside the file*, then *Identify*); what takes something away. Shared pieces (`Menu::holds`,
  `favours`, `shares`, ...) draw no line; the caller puts `apart()` first. `RootView::open_what_is_offered` is
  the one opening path. **A catalogued song has these groups wherever its row stands.** What plays, a served
  row, a song not held and a zone have groups of their own (*Remove this zone* stands apart).
- **A menu's *Play* does what a click on its cell does**: a track row's plays the listing from it
  (`RootView::play_the_row`), an album or artist cell's queues it whole (`whole_of`, no search text), a
  playlist's sends `plays_in_order` first.
- **Submenus open on rest or press**, beside the row on the side with room (`beside_its_row`). Resting on
  another row closes one only after `STAYS_OPEN_FOR_THE_POINTER_CROSSING`, so a diagonal to it survives.
  `right`/`enter` step in, `left`/escape step back. `Menu::labels` lists a nest's rows in place.
- **A menu never reads the catalog on the window's thread.** One needing the other copies
  (`Menu::awaiting_the_copies_of`), versions (`awaiting_the_variants_of`) or a playlist's sync ledger
  (`awaiting_what_is_synced_of`) is held back while the `ContextMenu` reads them in the background, then built
  unless the window moved on (`window_has_moved_on_from`). *Fetch* and *Keep its songs here* run in the
  background too.

### Find another version (the menu)

- **Find another version nests *Find a higher quality version* and the ratings the track is not**
  (`better::offered_for`, over the library's `VersionSought::offered_for`): `views/better.rs`, matching in
  `resonate-library`'s `versions.rs` (`library.md`).
- **Held copies come first** (`alternatives_of` where `Quality` is above, or for a rating the tracks named
  alike that `TheSong::held_as` it). Then every service that plays in place (`Serving::opened`, so Online off
  asks nothing) is searched in the background. A result must be the same song (folded title and artist, length
  within `LENGTHS_AGREE_WITHIN`); quality needs a lossless suffix (`resonate_library::codec_named`); Explicit
  must be marked, Clean may be unmarked only beside an explicit track.
- **Every lookup says what it does and what came of it**, including why nothing was found
  (`better::nothing_said`).
- **Nothing found is streamed in the song's place and nothing is deleted.** A held copy is played and chosen
  (`Library::choose_version`). A service's is downloaded beside the song (`LibraryModel::keep_as_a_version`,
  `KeptAs::Lossless` or `KeptAs::AsServed`) and chosen when it lands; only services the keep pass can fetch
  from are offered.
- **A song with versions nests *Versions*** (`LibraryModel::has_variants`, so a song with none asks nothing);
  a press sets which plays, and the song's own copy forgets the choice.
- **Every `Command::Load` and `Insert` passes `with_the_versions_chosen`** in `RootView::send`, so a chosen
  version plays wherever the song is played. It asks `Library::chosen_among` for the rows sent only, and only
  for songs in the `versions_chosen` set.

### Acting on rows that may have moved

- **A queue gesture acts on the revision its row was drawn at and does nothing if the list moved**
  (`PlayerModel::send_by_position_at`, `is_queued_at`, `entries_are`; a drag uses `RootView::shift_drawn`).
- **Every playlist edit by position carries what was drawn** (`LibraryModel::playlist_as_drawn`, taken at the
  press) to the library's `_as_drawn` edits, which refuse inside their transaction once rows moved
  (`library.md`), told as a `Trouble`. A drag's `Carried::over` holds the entries it lifted.
- **A playlist shown reads its own kept order** (`show_playlist` sets `keeping`, `row_order`, `row_reading`),
  so one playlist never inherits another's header press.
- **A typed or picked folder is looked at off the window's thread** (`looking_at_the_typed_root`,
  `Looked::at`), so `set_the_music_folder`, `name_the_vault` and `set_inbox` touch no disk.

### Search field and text input

- **The search field is a real text input.** `views/field.rs` owns `Field`, `edit.rs` the gpui-free `Edit`.
  The view is a custom `Element` with an `ElementInputHandler` (IME); a selection drag is followed from a
  `Window::on_mouse_event` registered in `paint`.
- **A preedit is held to what the field holds** (run through `one_line`, marked over what stayed).
- **Clicks snap to grapheme boundaries** (`Edit::snapped`). A selection is one quad per visual run
  (`spread_of`); the caret and `closest_index_for_x` are still left-to-right arithmetic.
- **An IME composing with no field focused starts a search** (`composition_watch` registers a `Composing`
  input handler on the root focus). Text with no preedit is ignored, since `typed` already heard the key.
  A ringed control holding the caret has no handler, so a dead key there composes nothing.
- **Undo steps are spans of edits, not keystrokes** (`edit.rs`, `UNDO_DEPTH`, content at most
  `LONGEST_CONTENT`): same `edit::Span` (`Typing`, `Removing`, `Composing`) and resuming from the last
  selection coalesce; paste, cut and clear are `Span::Discrete`; whitespace closes a typing run; a preedit
  starts a step and ends one. A field reused by another owner loads through `Edit::start_over`, so undo cannot
  reach the last use's text. An edit changing nothing is no step.
- **A secret is drawn as marks** (`Field::masked`, `Shown`): copy and cut give nothing, and the IME is told
  marks and counts marks, so neither letters nor word boundaries reach an IME or plugin (a double click
  selects all).
- **The caret blinks as the desktop says** (`CaretBlink`; the binary reads the portal via
  `resonate_mpris::caret_blinking`). No blink while the window is inactive.

### Key contexts and the keymap

- **The window names itself, or every `!Search` binding is dead.** The root carries
  `key_context(WINDOW_CONTEXT)`: gpui's `depth_of` returns `false` for an empty stack before the `Not` arm.
  `app.rs` tests pin the stacks.
- **Which predicate a key carries is structural**: each list of `app.rs` is a `Where` (`keymap.rs`:
  anywhere, away from a field, in a field, on a control, on a band or rail, ...), and `app::entries(system)`
  concatenates them. An entry is `Entry::fixed` or `Entry::of(KeyAction, ...)`. A new key goes in one list;
  tests hold that no chord stands twice under one predicate on any system.
- **An action fires before any `on_key_down`**, so a key with no predicate never reaches the query.
- **The keymap is the defaults merged with the listener's `[keys]`, and everything naming a key reads it**
  (`keymap.rs`).
  - `key_actions!` is the table, one line per `KeyAction`: its stored spelling (a stored key, never a word, so
    the file survives a language change), gpui action, `Where` and hint `chord!`. A new action is that line
    plus a default `Entry::of`.
  - `Rebinding` reads the file (`none`, empty or `[]` takes keys away; `secondary` is Command on a Mac).
    `Keymap::merged` drops the defaults of rebound actions. A chord the action already had keeps its entry (so
    `space` stays `PlayPauseUnlessTyping`). A new one with Control or Command fires the action itself, so the
    menus show it; any other answers only away from a field as `Pressed(KeyAction)`, which a Mac's menu never
    shows, so it never takes a typed letter.
  - **A chord two actions would answer to in one place is refused naming both** (`KeysCollide`, `KeyHolder`).
    A key with no predicate collides with everything, since gpui ranks it above every context.
  - `keymap::bind` is the one way keys reach gpui; `keymap::shown` and `keymap::hinted` answer the keycaps and
    tooltips from what is bound.
- **Every palette command is a key action bound to nothing as built** (seek steps apart from the arrows' fixed
  `SeekForward`/`SeekBackward`, loop ends and nudges, bookmark, clear queue, equaliser, theme and sleep modes,
  scan, each pane). They answer in `views/root/bound.rs` with the palette's own calls.
- **The *Keys* page rebinds a running window** (`views/settings/keys.rs`). It captures the next keystroke with
  `cx.intercept_keystrokes`, which runs before any action, so stopping propagation keeps every binding from
  firing. A lone modifier is passed over; escape stops listening; a keystroke after focus left ends it and goes
  through. A collision is a notice and nothing is written or bound. Else `Setting::KeysFor` is written, then
  bound, menus laid out and windows refreshed.
- **`?` lists every key in force** (`views/shortcuts.rs`, read from gpui's keymap, never a list of its own;
  a binding it cannot name is a defect). **It is never the only way in**: the palette, the *View* menu, the
  keyboard button beside *Settings* and the *Keys* page open it (`open_the_shortcuts` only opens; `?` and the
  menu toggle).

### The keys the window answers

- **`ctrl-tab` walks the sidebar** (`NextPane`/`PreviousPane`, `stepped_pane`, through `choose_pane`).
- **An opened album or artist stands under its category** (`RootView::in_front`). Pressing the category again
  leaves it; *Tracks* always lists every track.
- **Browse listings take the reach keys.** `Shift::Listing` names a `Listed`; a listing refuses what it has no
  order of its own to change (`Shift::is_edited`). `ctrl-shift-left`/`right` step the queue outside fields.
  - *Top results* is one run (`Listed::Top`, `search::TopRun`): a song is a line, a strip is one line, so
    `down` leaves a strip and `left`/`right` step its cells (they seek everywhere else).
  - Panes that are not `uniform_list` reach their rows through `kit::brought_into_view`.
- **A search remembers the scroll it began over** (`Searched`), handed to `landing_on` when the query empties;
  `land_where_it_was_left` holds it while the read is still drawing fewer rows.
- **A search is left for its results from the keyboard**: `down`/`tab` reach the first row; `enter` opens the
  reached or first result, or returns focus to the window if none. A pending read is hurried
  (`read_the_search_now`). `tab` binds under `SEARCH_CONTEXT` to outrank the window's; elsewhere it is
  `focus_next`.
- **Typing anywhere searches** (`RootView::type_where_typing_goes`). `space` at the window plays or pauses;
  `is_typing` makes it a space for `HELD_FOR` after a letter. The hardware play key keeps `TogglePlayPause`.
- **Steering keys are chords** (`ctrl-s`, `ctrl-h`, `ctrl-r`, `ctrl-m`, `ctrl-u`, `ctrl-up`/`down`), because
  bare letters fired on every letter of a search. `shift-left`/`right` seek `SEEK_FURTHER_SECONDS`.
- **Media keys are a fallback** for desktops that do not grab them (`xf86audioplay` etc, `back`, `forward`;
  `answering_to_the_keys_a_keyboard_carries`). An unreadable gpui keysym name binds nothing silently, so a
  test pins them. **None is bound on macOS**: gpui never sees them there (Now Playing does, `macos.md`).
- **Typing at a list no search narrows jumps through it** (the queue). `RootView::jumping` says which panes;
  a row starting with the letters is preferred and wraps; `typing.rs` is the gpui-free arithmetic; names fold
  through `resonate_library::folded_letters`.
  - **The names come off the render thread**: `QueueNames` holds titles against `NamedAt` (queue revision,
    `Library::names_stamp`, `Player::media_revision`), hands them out while they stand, and re-reads only rows
    brought or retitled (`Library::names_moved_since`). A key before they land still counts
    (`jump_where_typed`).
- **Backspace drops a typed letter before a reach, and never the row a jump landed on**
  (`stands_where_a_jump_landed`). A hand-made reach forgets it; `delete` takes a jumped-to row.
- **Escape away from a field is a chain** (`RootView::escaped`; a ringed control's `LeaveControl` first runs
  `close_what_stands_over_the_pane`, so a sheet's safe control still closes on escape). Order: delete sheet,
  lossy sheet, Listen sheet, magnified cover, picker, record card, Wrapped, sharing, keys list, Sort pop-up,
  menu, listening view, downloads panel, toast, type-ahead, then `dismiss_search`: close the naming row, clear
  the query, else `step_back`. A scoped search takes two presses, words then scope.
- **A focused field never reaches that match**: `editing` asks `RootView::text_fields`, the one list of every
  `Field`, and each field needs its own `dismiss_search` arm.
- **What stands over the pane holds the pane's keys back** (`something_stands_over_the_pane`, which includes
  the listening view; `something_stands_in_front` does not): reach, move, `enter`, `delete`, undo and typing
  answer nothing; a menu is stepped first. Arrow seek and hover hints ask `something_stands_in_front`, so they work in
  the listening view. Only escape is still heard.

### Words narrow the page they were typed on

- An album or artist opened while the box holds words typed elsewhere is drawn whole; the words stay for the
  search behind it (`typed_on_the_scope`, `page_narrowed_by`). Everything built on it follows: the artist's
  lacking songs and a whole-listing play (`listing_whole`). Otherwise a downloaded row the words do not match
  would vanish as it landed.
- *Narrow by “…”* (`narrow_the_page`) beside the *Reads* chips applies them; *Show all of it* turns back.
- `set_query` leaves `selection` alone; callers meaning the whole library (`revise_search`, `search_instead`)
  call `show_everything` first.

### The command palette

- `views/command_palette/` (`CommandPalette`) opens on `chord!(command_palette)` (`ctrl-k`, ⌘K) and from a
  button beside *Settings*; a second press closes it. It owns its field, MRU, `Mode` (themes, accents,
  outputs, zones, equaliser, sleep) and a debounced, `Serial`-guarded library search.
- Its keys bind over `PALETTE_CONTEXT` (`answering_in_the_palette`) so they outrank `GoToTheResults`.
  `DeleteBackward` on an empty sub-mode query pops to `Mode::Root`; escape pops, then closes and restores
  focus. Prefixes `>` commands, `?` settings, `@` music, `#` playlists; settings hits open through
  `open_the_place`. Speed entries appear only where they move the speed and the zone does not hold it.

### Accounts, providers and searching (settings)

- **Every account group** writes the global `Online` as it writes the file, and `sources_moved` returns *No
  provider is set up* downloads to *Queued* and asks every unheld want; turning Online on does the same. A
  server address must be `http(s)://` with a host (`reads_as_a_server`). hifi-api and Monochrome addresses are
  optional overrides (`providers.md`).
- **TIDAL** is signed in by device code from its group, never by pasting a token (`SigningIn`, `SignsIn` seam);
  the token lands in field, global and file.
- **Jellyfin Quick Connect** (`views/settings/jellyfin.rs`, `SignsInToJellyfin`) keeps each waiting approval
  under its code, so a begin left from a changed address never answers for the one shown. Typing a password,
  changing the address or forgetting the account drops the session.
- **Apple Music** (`views/settings/apple_music.rs`, `SignsInToAppleMusic`): the password is masked, untrimmed,
  stored in no setting and emptied once Apple takes it. A refusal that `leaves_the_code_standing` keeps the
  code step. *Sign out* clears the setting and deletes the session file.
- **Spotify** (`views/settings/spotify.rs`, `SignsInToSpotify`) is offered only with a client ID of the
  listener's; greyed and silent without one or with Online off. Signed in, `Library::follow_profile` follows
  or moves the account; signing out drops its rows.
- **Last.fm** is allowed on its own page; no password is typed in the window (`Scrobblers::lastfm_approval`).
- **Music services are ranked and set to stream, download, both or neither in one list**
  (`Group::Providers`): drag a row or use *Move up*/*Move down* (the keyboard's way). It writes
  `Setting::ProviderOrder` and `Setting::Roles`. A service with no account is still ranked.
- **Who a search asks is ranked in a second list** (`Group::Searching`, *Primary*, *Fallback*, *Off*,
  `Setting::SearchOrder`): who finds a song and who delivers it are two choices, and MusicBrainz is only the
  first. A service with no account or both roles off is passed over but keeps its place.
- Jellyfin with Quick Connect switched off is a note that keeps the password. Apple Music is greyed without
  `online` or with Online off, and the binary keeps its waiting sign-in by the same `leaves_the_code_standing`
  answer the pane uses.
- A provider or search-source row says *Not set up* where its service has no account, and the *Providers*
  group claims both keys so its put-back restores both. A search source dragged onto one not asked is left
  out, and an account given or let go asks the words typed again (`search_in_this_order`,
  `the_sources_moved`).

### The listening view

- **`ListeningView` gives the whole window to what plays** (`views/listening_view.rs`). It opens on
  `ToggleListeningView` (`ctrl-shift-l`, ⌘⇧L), the palette and the button on the now-playing title line;
  escape, choosing a pane, searching or quitting closes it. It **replaces** header, sidebar, pane and bar but
  keeps the drag surface, watches and overlays.
- **A way back stands on the view itself, playing or idle, shown as the pointer nears** (`listening_close`,
  `Icon::Shrink` since an X read as closing the app; end corner, so top left in Hebrew). A `CLOSE_REACH`
  square takes no press. It is a standing control, so tab reaches it.
- **The stage is the song with its controls and the lyrics beside it, on nothing but the backdrop.** No card
  behind either: it cut the window in two and hid the colour. **Controls are as wide as what they stand under**,
  not the window. `Stage::of` picks *Beside*, *Poster*, *Tall* or *Header* from viewport and whether there are
  lyrics (`STACKED_BELOW`). The cover is the whole picture, rounded by `COVER_ROUNDED_BY` on frame and faces.
- **The cover is as tall as words and controls let it be** (`Room::over_the_controls`,
  `tallest_cover_over`; `theme::listening_controls` is held to the drawn height by a test).
- **Words grow with the cover** (`grown_under`), the title twice as fast as the by-line. The words keep one
  height (`words_tall`) whatever the title. A long title is set smaller on two lines in the same room
  (`column_title_grown`, `poster_title_grown`) rather than cut early.
- **The controls are the bar's own functions at stage size** (`listening_controls`, `Within::TheStage`), so
  rail grabbing, `refuses_to_shuffle` and the spoken names are the bar's. The rail track is the stage's loud
  ink worn thin; the palette's edge vanished over cover colour.
- **Lyrics are the pane's own sheet** (`lyrics_on_stage`, `Presented::OnTheStage`): stage inks, each line from
  its reading side, no dissolving edges. While the next song's are sought, standing lyrics keep their place
  (`LyricsShown::of`); missing or refused take no room.
- **The backdrop is colour sampled from the cover** (`backdrop.rs`, `Backdrop::sampled`, once per cover off the
  thread, kept in a `Recent` of `BACKDROPS_KEPT`; no picture takes `Backdrop::of_the_accent`).
  - Colours are made `vivid` and the deep scrim is **folded into them** and topped with 1:1 blue-noise grain:
    gpui renders `BoxShadow` into 8-bit with no dithering, and a separate scrim quad compressed the quantised
    ramp a second time.
  - **Text over it takes inks chosen against it** (`Inks::legible_over`): walked toward black or white until
    4.5:1 (`LEGIBLE_AT_LEAST`) over every scrimmed colour. The bar passes `Inks::of_the_theme`.
- **It goes full screen and leaves only the full screen it entered** (`settle_the_screen`).
- **Two cached parts** (`Region::Backdrop`, `Region::Stage`, the backdrop drawn first so a song change reaches
  both in one frame): a clock tick redraws the stage only, the drift the backdrop only (`motion.md`).
- **An album plays through as one piece while the view is open.** If every row of the shown zone's queue
  (2 to 200) is in one `album_id` (`one_album`), `OnePiece::weigh` turns shuffle off, so gapless handovers are
  the album's own. Shuffle is then refused (`refuses_to_shuffle`) and re-turned off if set from elsewhere.
  It is given back when the view closes, the queue stops being one album or the zone changes. Repeat and the
  queue's rows are never touched.

### Sliders and volume

- **A slider is grabbed on the press and followed from a window-wide surface**, `drag_surface`, a *child* of
  the app element: `chrome::frame` stops propagation on the app's own move listener and one element's
  listeners run in reverse order. gpui reports motion only inside the window; `on_mouse_up_out` still hears
  release, and a move with no button held releases too.
- **A seek previews and commits one `Command::Seek` on release**, only if the pressed track still plays.
  `PlayerModel::seek` holds the requested position until its `Outcome`; only `shown_position` reads it.
- **Volume applies on every move**; `VOLUME_SETTLE` debounces the write, filed under the zone it was made in
  (`volume_unkept`). A right press or shift snaps to `VOLUME_STEP`.
- **Wheel**: a notch is `VOLUME_A_NOTCH` (gpui delivers one click as three lines, `LINES_A_WHEEL_NOTCH`);
  notches add to `volume_aimed`, since reading the published volume back lost all but one per poll. The rail is
  an even pixel width (`halves_on_whole_pixels`).
- **Mute is not a volume**: `toggle_mute` sends `Volume::MUTE` keeping the level in `muted_from`, stored
  nowhere; `muted_at` trusts it only while the engine publishes mute, so a volume set over the bus ends it.
  Where the device has the slider, it is `Command::SetDeviceMute` (`audio.md`).
- The wheel moves the volume only while `ResonateApp::scroll_volume` says so, and the seek rail ignores the
  right-press and shift snap.

### Zones in the window

- **The window shows one zone; the header switcher chooses it** (`views/zones.rs`, `Switcher` is the
  gpui-free model). A speaker mark alone with one zone, else the shown zone's name.
- **Switching never touches playback.** `show_zone` keeps a pending volume and drops the volume aim, mute
  memory, seek grab, queue reach and names.
- **A command lands on the zone it was asked on, not the one shown when an await ends.** `send` addresses
  `zone_acted_on`; every path that reads the catalog first takes it at the press and acts inside
  `act_on_the_zone`; a zone removed meanwhile is left alone. `send_to` addresses a zone held elsewhere (the
  listening test).
- **Zones after the first keep their own device and volume** (`settings::is_the_zones_own`). The output picker
  marks a device another zone holds.
- **Move playback** (`RootView::move_playback_to`) runs `Zones::hand_over` off the thread and shows the
  incoming zone at once; on failure it goes back only if still shown, and `zones::refusal` names why. Adding
  and removing run off the thread, since a player opens its own PipeWire client.
- **`PlayerModel::state` borrows the model.** Clone before anything taking `&mut Context`.
- A refused command is a toast naming the zone in the way (`zones::refusal`). Renaming swaps the switcher for
  a field: enter names, escape or a press outside leaves it.

## Right to left

gpui has no layout direction (taffy's default is left to right), so the window mirrors itself where drawn,
through `views/kit/reading.rs`, following `resonate_words::spoken`.

- **A row runs in reading order.** `kit::Reading` (on every `Styled`): `flex_in_reading_order`, logical sides
  (`start_padding`, `inset_at_the_end`, `text_at_the_start`, `justify_at_the_end`, ...). A reversed row's
  `justify_start` is its left, so a far-end cluster says `justify_at_the_end`, never `justify_end`.
- **What plays runs left to right** (as Android keeps it): seek bar, times, previous/play/next. Volume and
  speed rails run from the start (`Handle::runs_from`). Plots, charts, the equaliser graph and sideways
  strips stay left to right, since gpui's scroll reaches only what overflows right.
- **Arrows follow the reading**: `RootView::arrowed` asks `Arrow::onward` before stepping into a panel or
  turning a slide. Seeking stays physical (`right` later), and left-to-right strips step as drawn.
- **A pop-up opens from the start** (`opening_corner`, `beside_its_row`).
- **A line reads from its own first strong letter** (`Side::reading_from`, `unicode-bidi`). A field draws,
  counts its caret and hit-tests from there (`Painted::drawn_from`); two lyric voices stand on their own
  sides.
- **Wrapped text holding a right-to-left letter is broken here, never by gpui.** gpui's wrapper assumes each
  glyph lies right of the last, but cosmic-text gives right-to-left runs with x falling, so a Hebrew sentence
  broke after its first letter.
  - `kit::paragraph` gives left-to-right text to gpui unchanged; other text becomes a `Paragraph`: shaped once,
    broken at ICU break opportunities (`icu_segmenter`), each line shaped alone, with a direction mark or
    reopened isolate where needed. Truncated or clamped text goes to gpui whole.
  - **Every text that may wrap goes through it** (the kit's sentence helpers, sheets, toasts, hints, chat,
    lyric lines).
  - **Text lit by runs goes through `kit::highlighted`** (swept lyrics, search hits, palette matches), so a lit
    line breaks where the unlit does. Nothing selects or hit-tests across such text.
- **An icon that points along the line is drawn turned** (`Icon::points_along_the_line`, `turned_path`, as
  Compose's `AutoMirrored`). Media glyphs never turn.
- **gpui keeps** tooltip placement, and a field's `left`/`right` move through logical order.

## The design system

### Palette and scale

- **`theme.rs` is palette and scale; `views/kit.rs` is the vocabulary every pane is built from.** Worn
  flavour, accent and `TextSize` are `resonate_core::Appearance` (in core because the config reader, built
  without `ui`, needs it). A `None` accent is the palette's own, resolved only by `Flavour::accent`;
  `theme::wear` is the only setter.
- **Every colour and text-holding measure is read through its function** (`theme::accent()`,
  `theme::row_height()`, `theme::text_base()`), so a theme change is one write. Only compositor-owned values
  stay `const`.
- **Ink on an accent is chosen by contrast** (`theme::ink_over`, pitch or paper, takes a colour).
- **One colour, one meaning** in every palette: semantic colours (bit-perfect, lossless, dithered, failure,
  ...) come off the worn accents.
- **A palette is quoted or ramped.** Quoted: a published palette's hexes. Ramped: `ramp` over a `Recipe`
  through a fixed lightness ladder (`Ladder`). Hand-writing twenty is how one drifts. Seven accents
  (`Accent::ALL`) per theme, drawn deep on light grounds so accent text reaches contrast.
- **Contrast tests walk every theme by accent**: text 7:1 on `background`/`surface`, 4.5:1 on `raised`/`hover`;
  `muted` and `faint` 4.5:1 (faint is text); ink on accent 4.5:1; accent 3:1 on `background`. High Contrast
  themes hold 7:1 and drawn edges 4.5:1. Where a published step misses, faint is lifted (`Ladder::third_ink`).
- **Twenty themes** (`Theme::ALL`), the two light ones last. Where a published palette names no hue for an
  accent, its terminal mapping decides.
- **A theme has a `Ground` and a counterpart on the other** (`Theme::counterpart`, `Theme::on`, in core).
- **On a light ground nothing may assume dark**: a shadow is `theme::shadow(strength)`, a scrim is the
  palette's near-ground, hover steps down from raised. The launcher icon is recoloured from the accent.
- **Four dark themes (AMOLED, Resonate, Graphite, Charcoal) are neutral greys** lit by mauve alone, with one
  ground for header, sidebar, page and bar, parted by hairlines: a blue-grey ground muddied the bar's wash.
  Resonate is the default, and a fresh install wears the palette's own accent.

### Type

- **One reading face, tabular figures** (`theme::ui` carries `tnum`; `kit::figure`). JetBrains Mono
  (`theme::mono`) is drawn only by `kit::code`, for strings read character by character (pairing code, ids).
- **Neither face is embedded**: packages bring them (`packaging.md`), and macOS carries them
  (`fonts::bundled`). `fonts::settle` walks a ladder per face against the machine's fonts at start; ladders
  share no family. The About card reports what was drawn.
- `theme::text_xs()` to `text_title()` and `text_lyric()` are the whole type scale.

### The kit

- **Sheets and pop-ups are one surface each**: `kit::sheet` over `kit::over_a_scrim`, `kit::sheet_heading`,
  `kit::sheet_actions` (safe gesture first); a menu or pop-up is `kit::floating`. `kit::ledger` holds figures
  that belong together.
- **A shadow is one of three casts** (`kit::Casts`: Long, Short, Slight) through `theme::shadow`; no view
  builds its own (a test walks the views). `Casts::glowing` is the only coloured light, the listening
  backdrop's. Washes and veils have one name each (`kit::chosen_wash`, `mark_wash`, `cover_veil`, `cover_edge`,
  `field_lit`, `uncovered_mark`).
- **A control is a `kit::button` in one of four tones; nothing draws its own**: `Primary` (accent, the one
  gesture a heading leads with, as `kit::leading_button`), `Outlined`, `Destructive` (only for losing
  something for good), `Ghost`. Primary edges take `rgba(theme::UNMARKED)`, since the fill's alpha drew a
  black rim. `kit::badge` is a word in its colour, never a pill; `kit::format_badge` reads *24-bit / 96 kHz*.
- **Labels are sentence case everywhere**; codecs keep their spelling; nothing is uppercased at runtime.
- **A choice is drawn by what it is**: `kit::segmented` for a few short values; `kit::pick` (value and
  chevron, a menu) for long or open lists; `kit::tab_strip` to switch a pane between places of a kind;
  `kit::filter_strip` for narrowing a section (never a second underline); `kit::radio_row` inside sheets (a
  menu would close them); `kit::checkbox` for several; `kit::stepper` for steps. A segment or tab keeps the
  width of its semibold name (`as_wide_as_when_chosen`), so holding one moves no neighbour.
- **The Sort pop-up is small and anchored, not a sheet.** `order_sheet` is a `kit::floating` at
  `theme::order_width()` in an `anchored` layer closed by any outside press; its height is read off
  `Window::viewport_size` (a percentage resolved short). It holds orders (`kit::checked_row`, each icon
  distinct per listing) and direction rows worded for the order. Its keys are its own (`ORDER_CONTEXT`,
  bound after the window's lists, so they win): arrows step, left/right direction, letters jump, a key applies
  at once, enter closes.
- **Pressability is the builder's decision.** `kit::Press` is `Takes` or `Greyed` (`button_when`,
  `mark_when`). A greyed control has no hover, listener or focus ring, decided where built (gpui's `hover`
  asserts one hover style).
- **A pressable control gives under it** (`kit::GivesUnderAPress`, `theme::pressed()`). Rows and choices take
  none: their change of state answers, and a row's press may begin a drag.

### Folders, lookups and enrichment in the window

- **Adding and forgetting a folder wait rather than grey** (`roots_waiting`, `take_up_what_waited`, forgets
  first, adds in one scan). Forgetting is armed by a first press (`Armed::ForgetTheFolder`).
- **An enrichment is not a `Work`**: `Enrichment::running` is its own slot, so a scan can start under one. A
  running one greys *Look up*, *Refresh all* and missing covers (`held_back`); *Speed up once* hurries it.
- **A lookup the window begins on its own is quiet**: its sidebar row waits `A_QUIET_LOOKUP_SHOWS_AFTER` and
  it ends with no toast unless the reference stopped it. One asked for shows at once and reports.
- **The toast says why a pass ended early** (`Stopped`). A metered or Online-off stop is a plain note, never
  "MusicBrainz unreached".
- **The Library category's *What online knows* group** shows counts while running and after
  (`lookup_lines`, `lookup_ending`); they outlive the toast.
- **New songs always owe a lookup while automatic enrichment is on** (`enrich_new_songs`). Arrivals during a
  run set `Enrichment::owed` for one further pass; Stop clears it, and nothing retries after cancel or
  unreachable.
- ***Enrich this song* says what came of it** (`look_up_the_song`, `Breadth::TheSong`). It asks nothing and
  says why when Online is off or the metered gate shut; during another pass the song waits (`song_owed`,
  latest wins) without drawing progress or replacing the last summary.
- ***Clear and fetch again*** (`refresh_the_song`) refuses the same way and clears nothing then; else
  `Library::forget_what_was_fetched_for`, drops the decoded covers (`Recent::take_where`, handed to `Forget`
  so textures go) and looks the song up.
- **What the listener reaches for is looked up next** (`Sought`, `ask_about`): only reorders the pass
  (`library.md`).

### Pages and headings

- **An opened page wears its art** (`sleeve.rs`, `views/sleeve.rs`): albums, playlists and suggestions lie on
  a smoothed ground of their covers' colours (never a blur), fading to the background a little every row; an
  artist adds the picture itself at the end edge. Listings and tool panes stay plain.
  - The page says what it wears while its heading draws; `Region::Pane` lays `sleeves_beneath`. **A sleeve
    never goes at once** (`Sleeves::laid` is a `Dissolve`, outside the pane's fade), and the last one stays
    while the next is drawn or its cover decoded (`awaits_its_sleeve`). Drawn once per art, edge and palette
    on a `Drawer` thread.
  - **No cover costs a word its contrast** (`Tones::under`): colour and picture are let through only as far as
    the faintest ink keeps reading. A heading's small facts are therefore `muted`, never `faint`. High
    contrast themes wear none.
- **The player bar is tinted by the cover's leading colour** (`bar_tint`), gliding from one song to the next as
  one `Wash` in linear light. On a dark ground it is a quiet lift, never a slab, and never darkens the bar;
  on a grey bar it is the cover's own hue dimmed (mixing into grey drained it), on a coloured bar mixed into it.
- **Every pane opens with the same heading** (`kit::heading`, `heading_row`): an eyebrow only if it says what
  the title does not, title, subtitle, actions, then *Reads* chips. A body under it pads `p_6`. The name keeps
  `theme::heading_name()` and actions wrap under it.
- **A page inside a category opens with a hero**: `kit::way_back`, then `kit::hero` with `kit::hero_art` and
  words bottom-aligned. **The picture is one fixed square** (`kit::hero_side`), since gpui computes layout after
  the heading's height is set, so one sized to the words lagged a frame. The row's width is measured into
  `Rooms::hero_row` and the words take it less picture and gap (`hero_words_within`); until measured the title
  is one line. The action row (`kit::hero_actions`) wraps only once told its width.
  - The album hero shows release kind and one line of year, tracks and length (labels and services are on the
    record card); *Download album* when nothing is held. The artist hero's Play, with nothing held, asks the
    services that play in place (`play_from_the_services`).
- **Play plays in order**: every whole-list Play sends `SetShuffle(false)` (`plays_in_order`); Shuffle starts
  at a time-chosen row with shuffle on. A pressed row leaves shuffle and queues what Play would
  (`play_the_listing_from`). **With shuffle on, a row pressed in a whole-library search plays the whole library
  from it** (`play_from_the_whole_library`). `RootView::play` clears the playing-playlist mark.
- **A title that is a link is `kit::linked_title`** (`kit::title` over `opens` got no width), cut to the room its
  parent measures (`kit::cut_to_fit`, `Rooms::heading`); an artist line is `kit::linked_subtitle`.

### Track rows and listings

- **A track row is the same cells everywhere** (number, cover, title, artist, album, format, length;
  `listing::columns` and the `*_cell` functions), so no two disagree about a width. An album's page draws no
  cover or album (`Lists::OneAlbum`). Title, artist and album grow together in fixed shares, or a wide window
  left a hole in the middle.
- **No badges on a title and no button on the star.** A favourite mark (`kit::favourite_mark`) stands beside a
  favourite; favouring is the row menu's. The playing row gets `listing::playing_mark`, a neutral ground and a
  bold title (no accent, and semibold beside medium did not read).
- **`listing::ControlsRoom` reserves control room before the length**, so header and rows line up. Queueing,
  playlists and removal are menu items; moving is a drag or `alt-up`/`alt-down`.
- **Row controls are always drawn, dimmed until the row is hovered** (`ROW_CONTROLS_AT_REST`). Hiding until
  hover or focus broke: gpui's `in_focus` means an element inside the focused one, so they showed on every row
  while the window held the caret and vanished once a field did.
- **Format and Album are sort columns** on tracks and Favourites; the queue and playlists keep plain headers.
  `SortOrder::AlbumThenTrack` is by album id, distinct from `SortOrder::Album`.
- **A narrow listing drops Format, then Album** (`listing::Shown::within`, `Rooms::columns_fit`).
- **What a search matched is lit by one element** (`listing::matched`, `Search::lit` per `Column`,
  `library.md`), so a fold-reached name lights the spelling drawn.
- **The inspector reads the catalog only for *Heard*** (`LibraryModel::track_of`); no library row is said, not
  zero. It is the signal path (Source, Processing, Output) over parts of facts (`kit::facts`), each leaving out
  what the file does not declare.

### Queue take-back

- **Whatever a gesture takes out of the queue is kept** (`TakenOut`, written by `drop_rows`; *Clear* is the
  same call), told as a toast with *Put back*, which inserts at the row under the read revision. Kept as
  `QueueItem`s since ids would mint anew. A track queued more than once is taken in one `Command::RemoveAll`
  (`drop_queue_runs`).
- **Gestures are walked back one at a time** (`TakenBack`, `KEPT_GESTURES`) and forward again
  (*Take out again*). A step stands while none of its rows is back. On the queue pane the undo keys take the
  walk first (`put_the_queue_back`, `take_the_queue_out_again`).

### Strips, grids and empty panes

- **A sideways strip takes only a sideways gesture and the page only an upright one**
  (`restrict_scroll_to_axis`): gpui otherwise scrolled both. `Scrollbars::strip` also gives a hand that pulls
  it: mostly sideways past `HAND_TELLS_ITS_WAY_PAST` pulls, mostly upright lifts the cell, still opens it
  (`pulled_by_the_hand`, a canvas painted last, holding the move back or the cell lifts at 2 px).
- **Grids follow the window in the frame it moves**: cells grow to fill the width (`columns_across`,
  `side_across`), covers decoded once at `Drawn::InAGrid`. The width comes from `kit::GridWidth`: the canvas
  records how much narrower than the window the grid is. The list is not built until that is measured, or one
  column of full-width cells stacks.
- **An empty pane says what is missing and what to do** (`kit::empty`: bare icon, short headline, sentence
  naming the gesture; a second offer `Outlined`, never a second primary). A failure is `kit::trouble` in the
  failure colour. A search matching nothing offers the catalog's spelling as a press
  (`RootView::search_instead`, never run behind the listener's back), else *Sung in N tracks* (`sung_offer`).

## Drawing

### Plots and icons

- **A plot is quads, never a path** (`views/plot.rs`: `stroke`, `wash`, `between` over batched `paint_quad`).
  Vector paths still cost about half as much again on a desktop GPU and twice as much on a weak one;
  `PathBuilder` has no caller.
- **An icon is an embedded SVG reached by an `Icon` variant, never a text glyph.** `icons!` takes variant and
  file, so none can be missing from the `AssetSource` (`icons::Embedded`). gpui tints the alpha mask by
  `text_color`, so each call site gives the colour; `icons::lit_on_hover` follows its button. A two-tone mark
  is two `svg`s. `theme::Control::of` asserts in a `const` that a mark leaves `MARK_MARGIN_AT_LEAST` in its
  control.
- **`Icon::Resonate` is derived from `packaging/resonate.svg`** (`icons::masked`), so the mark is written once;
  tests hold it to the packaged paths and the desktop entry's `Icon=`.
- **Play and sidebar icons are drawn optically centred** in their 24-box (`the_play_triangle_weighs_on_the_middle_of_its_drawing`),
  never by a margin on one state. The play circle's mark stands on whole device pixels (`TRANSPORT_PLAY`), since
  gpui snaps edges and a half pixel read off centre.

### The launcher icon

- **It always wears the accent** (`launcher::AppIcon::of`), every appearance including the default. The packaged
  mark is graded in the fresh install's mauve, so nothing changes colour on first run. A change to its stops is
  made in `packaging/resonate.svg`, `ios/icons.py`, `ios/altstore.py`'s `TINT` and Android's
  `ic_launcher_foreground.xml`, and `.ico`, `.icns` and `Icon.png` are redrawn.
- **An icon nobody here drew is left alone** (`AppIcon::drawn_here`), unless byte-for-byte a packaged copy.
- **`resonate-ui` does no I/O**: it reaches the binary through the `Launcher` seam. Linux writes a staged copy
  into hicolor and flushes caches only if it changed (`SETTLES_AFTER` of quiet); Windows draws `AppIcon::png` at
  `BIG_SIDE` and `SMALL_SIDE` onto its windows (`windows.md`); macOS does nothing (`macos.md`).
- **The gradient is `userSpaceOnUse`**: under `objectBoundingBox` each stroke is a zero-width box that paints
  nothing.

### Covers and caches

- **The catalog is read while gpui starts** (`FirstRead`, `Asked::at_first`), so the first frame holds it.
- **`resonate-codec` decodes and scales art; gpui gets BGRA pixels** (`Drawing::no_larger_than`,
  `Drawing::squared`), never re-encoded as PNG. Over `LARGEST_COVER_SIDE` is refused; shrinking weighs by alpha
  in premultiplied linear light.
- **Decoding runs on `Drawer`'s own `DRAWING_THREADS`, not the background executor**: glibc gives each
  allocating thread an arena, and a big JPEG stayed in all sixteen (~110 MB).
- **Pictures live in a `Recent` keyed by source and drawn side** (a fresh `RenderImage` per frame is a new
  texture per frame). A file's picture is cached only once the engine settled it (`art_read`: `NotYet` is asked
  again by `media_revision`); a failure is retried after `A_FAILED_READ_IS_ASKED_AGAIN_AFTER` or
  `A_FAILED_FETCH_IS_ASKED_AGAIN_AFTER`. A miss is cached and forgotten on `reload`, so a fetched picture draws.
- **Every picture cache asks through one `Underway`** (`asking.rs`): at most so many at once, failures and when,
  and a reset whose earlier asks neither land nor free a key. A cell asking while full is not marked decoding,
  so it asks again next frame.
- **The tracks pane warms a screenful of row covers ahead** (`covers_ahead`, leaving
  `DECODES_KEPT_FOR_WHAT_IS_SHOWN`), and the albums grid warms once a run only while shown
  (`warm_the_covers`).
- **What a cache lets go of, gpui lets go of** (`Recent::insert` returns a `Leaving`, `Forget` drops the
  textures). **A byte budget never takes a picture still drawn** (`IN_USE_FOR`): Home's mosaics draw more than
  the budget, and a hard one made them flicker forever. Entry counts are the hard bound.
- **A cover is drawn at twice its device pixels below scale 2, at device pixels from 2 on** (`Drawn::side`,
  `Scale::texels_for`), since gpui samples bilinear without mipmaps. A new scale redraws. Scaling is
  `artwork::drawn_smaller`, bit-identical to the `image` crate's `resize` but walking memory in order (the
  crate's was two thirds of a decode).
- **The magnifier reads its picture when opened** (`whole_cover`, `whole_art`, at most `MAGNIFIED_AT_MOST`).
  Its scrim occludes, so the closing press closes only it (a menu's too).
- **A portrait is cut square and held apart** (`portraits`, `Drawn`'s square form).
- **A cover is drawn wherever a row names a track, from one cell** (`RootView::cover`, `Pictured`: album art,
  else `Player::art`).

### Text and hover

- **Text answering the pointer is lit when built; gpui cannot light it later**: gpui resolves `hover` at paint,
  after text is shaped with its colour. `views/pointed.rs` records the pointed id from `on_hover`, and the next
  build shapes lit (`lit_under_the_pointer`, `follows_the_pointer`). A set, since a pointer over a name under a
  cover is over both; emptied on pane change and on the pointer leaving the window (`pointer_watch`).

### Keys and hints

- **A hint names the bound key one way.** `keys.rs`: `chord!` (the Mac's chord and the others', as literals)
  and `key!` (as shown); `app::bindings(system)` binds `chord!(..).on(system)`. Wording is *what it does — ways*
  (`Louder — the wheel or ctrl-up`); a catalog hint takes keys as variables (`keys::keyed`). A test holds every
  named key to a binding.
- **A Mac steers with Command** (`secondary!`), keeping Control where Command is the system's (mute, shuffle,
  reach toggle, tabs). macOS alone binds the system's (`answering_as_a_mac_expects`: ⌘H, ⌘M, ⌘W, ⌘↩, ...);
  ⌘, is the settings filter (`secondary-,`, since gpui names the key `,`). Fields take Option for words,
  Command for ends and Emacs keys. Mac hints use Apple's marks (`keys::shown`). **Both spellings are literals,
  never `KeyBinding::load`**, which also remaps keys through the platform mapper and would move Windows's.
- **A control names itself through one seam**, `hint::Names`, using gpui's `tooltip`, never
  `hoverable_tooltip` (nothing takes that down). A scheduled hint outlives its builder, so `Hint::render` draws
  nothing while `asked()` says no (`hints_are_wanted`: not during drags, over sheets, off-window or the frame
  the content moved under a still pointer, `UnderThePointer::moved_since`).
- **gpui's `MouseExited` does not update the mouse position**, so `pointer_watch` registers window listeners
  from its paint.
- **A control reached by keyboard is captioned too** (`captioned_by_its_name`, `focused_control_named`,
  `hint::caption`), since gpui raises no tooltip after keyboard input.

### What a screen reader hears

- **gpui builds the AccessKit tree only while one listens**, publishing a node for each element with an `id`
  and a `role`; text children make none. `views/spoken.rs` is the one vocabulary, every builder a no-op while
  `spoken::listened_to` says no.
- **A control is named by its hint up to the keys** (`said_as`, `named_as`, `named_by`). The kit names its own
  roles: toggle, radio, combo box, check box, switch (the row, never the `kit::switch` mark).
- **What is spoken**: the bar is a *Playback* group with rails as sliders (a reader sets them through
  `set_by_a_reader`); sidebar tabs and pinned links; rows are list items named `spoken::song`, selected and
  placed; cells, cards, lyric lines, chart bars and Missing rows are named by what they draw; a menu is a menu
  of items; a toast an alert or status keyed by serial, so each is announced; fields expose text and a selection
  run unless masked (`read_as_typed`).
- **A plot is an image whose description carries the values the eye reads** (`pictured_as`). The visualiser
  says its mode only.
- **A deferred menu reached by key is handed the keyboard focus** (`hand_the_reader_the_menu`,
  `ContextMenu::focus`), since `aria_active_descendant` needs an ancestor on the a11y stack.
- **No two nodes share a global id** (gpui panics in debug). **The four `Part`s draw uncached while a reader
  listens** (a reused view replays hitboxes, not nodes).
- **A link drawn cut is named whole** (`Matched`, `kit::Cut`).
- Heard for real once over AT-SPI on a hosted KWin; no screen reader was run (`docs/BLOCKED.md`).
- A greyed control is spoken as disabled. Scan, enrichment and download progress and a search's result count
  are announced politely, at most once per `ANNOUNCED_AT_MOST_EVERY`; a toast's timer also waits while it is
  focused. Under reduced motion the visualiser draws one still frame and has a pause key.

### Focus, edges, contrast and motion

- **The focus ring is the keyboard's, hollow, inside the control.** Style through `focus_visible`
  (`focus::lit`), never `focus`. It is an inset shadow (an outset one paints a solid rectangle behind), and
  washes are laid by `focus::beneath_the_ring`. A field holding the caret lights its border by
  `Field::is_focused`, never gpui's `in_focus` (which lights what is *inside* the focused element).
- **`outline` is only for marks that are nothing but their edge** (switch track, radio ring). Everything else
  uses `border` or `theme::soft_edge()`.
- **Theme tests also hold** outline 3:1, the focus ring 3:1 (`focus_ring_over`), semantic colours on their own
  wash, the selection wash, and a thrown-off switch knob (`theme::switch_knob_off`).
- **Fixed heights are `scaled()` measures** (a test fails on a new literal). `TextSize::Largest` is the 200%
  step; a hit area under `TARGET_AT_LEAST` does not compile.
- **A sheet is a dialog with its own focus** (`views/sheets.rs`): it remembers the opener, lands on the safe
  control (Cancel; no key confirms a deletion), tabs inside, and hands focus back.
- **A click has a name and a tab stop**: `views/audit.rs` fails a new nameless `.on_click(`.
- **Announcements are rate-limited** (`ANNOUNCED_AT_MOST_EVERY`). A hovered or focused toast waits.
- **Motion, contrast, colour scheme and text scale follow the desktop until the listener says otherwise**
  (`resonate_mpris::desktop_preferences`, `watch_the_desktop`).
  - High Contrast and Reduce motion are seeded only where `theme` and `reduced-motion` are unstored.
  - `Appearance` is the *chosen* look with `follows: Following { scheme, text }`; `seen_by(look)` is the *worn*
    one (a following scheme wears `theme.on(ground)`, a following size the nearest of five). Cards mark the
    worn value.
  - Choosing a palette or size by hand turns its following off. A switch toggled keeps what is worn. A
    following switch is on by default where its choice is unstored.

### Rows of unscanned files, and what plays

- **A playlist row no scan has seen draws as a queued one does** (`Row`: `Track`, else `Player::media`, else
  stem).
- **Every clock is `elapsed::clock`**, so no surface reads `75:03` where another reads `1:15:03`.
  `elapsed::age` and `since` share the `REACHES` table.
- **A listing marks the playing track by the row it resolves to, never the queue's id** (a resumed queue mints
  new ids): `LibraryModel::track_of` by location and span. Rows it named are kept across `reload` and re-read in
  a background batch.
- **The row playing is the row a list is on, never a track id** (a file can be in twice): the queue draws
  `queue_position`, a playlist `loaded_position`, only while the queue holds what it loaded.
- **An answer that lands late acts only on the window it was asked from**: `RootView::attention` is a `Serial`
  moved by pane and search changes, menus and each lookup; `window_has_moved_on_from` drops the late one. The
  Match sheet and the served covers use serials of their own.

### Reads and edits

- **An edit never cancels the one before it**: each new edit takes the previous task out and awaits it
  (`edited_then`).
- **A read says how much it wants** (`Wanted`: `Everything`, `TheSearch`, `ThePage`, `ThePlaylists`; playlist
  edits need only the last). A read's parts run side by side on connections of their own.
- **A narrower read never cancels a wider one**: a read asked while one runs reads both (`Wanted::with`).
- **Opening an album or artist reads its page alone** (`open_the_page`, `PageRead`), since the listing behind it
  is unchanged. A page landing for a selection since left is dropped.
- **Heard counts are read only while Statistics is shown** (`Hearing::owed` makes showing it read everything
  once). `renewed` swaps a list's `Arc` only when it differs.
- **Only a typing read waits** (`SEARCH_SETTLE`), so keys struck together gather; the *Reads* row is live.

### Toasts

- **Every notice is a toast** (`toast.rs`, `Toaster` global, `toast::tell`). One pill at a time over the bar.
- **It lingers long enough to read** (`reading_time`); a `Trouble` longer; **none stands forever**. A new notice
  waits behind a standing one rather than withdrawing it. Failures the listener cannot act on are traced, not
  toasted. The line holds `WAITING_AT_MOST`, never the same words twice (a repeated trouble counts *(×3)*) and
  never drops a `Trouble`.
- **A toast may carry one `Offer`** (only `Offer::Wrapped`), in the tab order, lingering
  `AN_OFFER_LINGERS_AT_LEAST`.
- **The pill writes the `Toaster` only when its focus moved**: `default_global` notifies on every call, so a
  write per frame redrew forever.
- **Toasts speak plainly; no error `Display` reaches the pill.** The engine names failures
  (`resonate_engine::Cause`); `toast::would_not_play`, `would_not_do`, `could_not` word them. A notice is a label
  with no full stop.
- **A finished pass is a toast, never a line left standing** (groups show counts only while running; previews
  keep their summary). A pass the window started itself is told only if it brought something.
- A click or escape takes a toast early. A press that reads the catalog before it plays or queues toasts a
  failed read, and so does a settings write whose writer died. `EqualiserModel` holds no `cx`, so it leaves
  its notice in an outbox the root drains (`take_notice`). The Library card's refusal of a typed layout field
  is the one line that stays in place.

### Redraws and polling

- **Thin root over cached regions: a moving clock redraws only the playback bar.** A `Part` per region
  (`views/part.rs`) is a cached `AnyView` rendering `RootView::region` through a weak handle; each observes the
  root. A cached view is laid out from a style, so `Region::laid_out` declares sizes.
  - A pane's `Pulse` beat emits `pulse::Beat` and the root moves the pane alone (`Parts::the_pane_moved`).
  - **The Windows header is never cached**: gpui replays hitboxes but drops window-control hitboxes (loses drag,
    minimise, close).
  - **The pane is held in flex columns with its root the one item** (`Region::holding`): a root fills height by
    `size_full` or `kit::pane()` (which has `min_h(0)`; without it settings and lyrics had nothing to scroll). A
    one-cell grid broke every cut name.
  - `PlayerModel::refresh` reports `Moved::Clock` (bar, plus panes where `Pane::follows_the_clock`) or `More`.
  - **`Grain`** says how often the clock moves: every poll for the visualiser, synced lyrics in the listening
    view and a held thumb, else a device pixel of the seek rail, never coarser than `CLOCK_STEP` (so
    `Listening` never sees a step near a seek).
- **The poll is paced by what it saw** (`pace.rs`: `Poll::Moving`, `Playing`, `Quiet`; rests then sleeps;
  `UNSEEN_POLL_INTERVAL` for an unseen window). **A press wakes it** (`Presses`), and the engine wakes it again
  once the answer stands (`Player::stirs`). A ring with nobody waiting is owed to the next wait.

### The playback bar

- **Three columns, transport in the middle.** Sides are equal `flex_1` (at least `SIDE_AT_LEAST`); the centre
  takes `CENTRE_SHARE` up to `theme::transport_centre()`, since taking it all first cut titles to a few letters.
- **What does not fit is left out whole, never clipped** (`views/gives_way.rs`): status drops in order, never
  the queue button or speaker; the signal path gives up depth and rate, never the codec.
- **No device name in the bar** (it pushed the album title off); the inspector names it.
- **The total clock toggles time left** (`Shows::time_left`, whole seconds so the two add up).
- **The seek rail names the time under the pointer** (`Rails::seek_pointed`, not a tooltip) and draws the
  zone's A-B loop (`LoopDrawn`). A right press opens `seek_rail_menu` (loop ends, move, clear, bookmark); every
  edit is one `Command::Loop`.
- **What plays lists bookmarks beside chapters** (read off the thread, `Awaited::Marks`); a bookmark is named in
  the header's own field (`Sheets::naming_a_bookmark`, `Library::rename_bookmark`).
- **Shuffle opens its styles on a right or shift press** (`shuffle_menu`); every choice goes through
  `RootView::shuffle_as`, as the Playback group does.
- **The now-playing panel**: cover, title, artist, album, signal path (codec, depth, rate; pressing opens the
  inspector; no output mode, which the inspector spells out). The path is as wide as what it says.
- **A skip never blanks the panel**: while the next row opens, the last resolved song, cover
  (`COVER_HELD_FOR`) and signal path are held. Only a song resolved before is held
  (`RootView::shows_nothing`), so a first song arrives as from idle. The held cover goes at once if the next is
  known to have none (`is_pictureless`).
- **Title, artist and album are three elements** opening their pages (`RootView::opens`); an unscanned row draws
  them plain. A scope whose album or artist is gone becomes `Selection::Everything`.
- The status cluster drops the volume reading, playback options, repeat, shuffle, then the volume rail until
  it fits (`status_kept`). A row still opening (`Buffering`) draws and acts as *Pause*.

### Lyrics pane

- **The lookup starts with the track, whatever pane is in front** (`look_for_lyrics` on the model observer); a
  redraw compares `lyrics::Asked`, and `asks_again` gates building `Wanted`. The pane resets only when the track
  moved.
- **Sing along is a switch beside the lines** (`sing_along_switch`, the zone's; `Command::SetSingAlong`). Where
  `SingAlongState::refused` names why, it is faint and says so.
- **The whole sheet is always drawn; a reading is only how far the light reaches** (`Falloff::Around` or
  `Across`), so lines slide. A hand scroll opens it for `HANDS_OFF`.
- **The sung line brightens and does not grow**: gpui floors glyph origins and hints every size, so a size in
  motion shimmers. A second voice takes the far edge.
- **Motion is three `Turn`s on `TURN` and a `Glide` on a cubic**, not a spring (a spring's last pixel lands
  late). The glide is at rest at both ends, never overshoots, and a new landing mid-flight carries its pace.
  Lines lag by distance (`LAG_PER_LINE`). A gap holds the line read; an unsynced sheet is left where the reader
  put it. A look under `LOOKS_QUIETLY_FOR` does not flash *Looking for lyrics*.
- **The sheet grows with its pane and moves on whole device pixels** (`Growth`, `Measures`, `Scale::snapped`):
  rounding lines and sheet apart made them tick.
- **Lines far from the pane are held at their measured height, not laid out** (`resting_height`, only once two
  frames measured alike, `steady`).
- **A pane draws nothing until placed** (spacers are a frame behind). **Each row takes an absolute width**
  (`column_width`): taffy fixed a flex item's height before a percentage width resolved, so wrapped lines were
  one row tall (the settings body likewise). The pane asks its own frames.
- **A listener moves a sheet's timing per track** (`lyric_timing`, `LyricsAhead`; the reading is minus sooner,
  plus later, opposite to `LyricsAhead`'s sense), written through `kept`. A line press seeks to
  `ahead.back(moment)`.
- **The pane keeps its own wall clock** (`keep_time`), steered to published positions (which step by blocks),
  never back; a seek, new track or drift past `DRIFTS_AT_MOST` takes the position as is.
- **A gap breathes** (`Lyrics::waiting_at`, three dots). **The dots never change layout**: their room
  (`Measures::breath`) is reserved over lines a wait counts to (`breathes_before`).

### Names that open and names that end

- **A name the window can open is an `opens`** (`RootView::opens`, `Some` link, `None` plain), used for every
  pressed name; the listener stops the press. `Row::artist_id` is `None` for unscanned rows.
- **A name past its room ends in an ellipsis through `kit::EndsInAnEllipsis`.** gpui's wrapped path measures
  without kerning, so a name that fit became *AVAT…*. No `truncate` stands alone except two in `views/search.rs`.
  **A content-sized box does not wrap** (`keeps_its_width`) and is cut with `kit::cut_to_fit`.

## Driven by tests

- **A pane is pressed, dragged and scrolled under gpui's test platform** (`driven.rs`, gpui `test-support`).
  `Driven::open` opens a real `RootView` over an `Unplugged` backend, in-memory library and `Ephemeral`
  settings, finding elements by `debug_selector` (`kit::Found::found_as`, rows and menu entries name
  themselves).
- **A press outside what is shown is refused by name** (`reach::pressed_at`). **Every scrolling pane that tracks
  a `ScrollHandle` is listed in `driven/containers.rs`** (`known`), with a `debug_selector` and a test
  `scrolling()` accessor, since gpui records no clipping ancestor. Nudging tells whose content a point is. A
  test scrolls into reach first (`scrolled_to`).
- **A pane that once kept its offset by element state is rewound by hand** (welcome, Wrapped, sharing,
  shortcuts, microphones, earlier hearings), where the element would have been rebuilt.
- **`Driven::until` waits on a state that stays**: a pass can start and end inside one settle, so wait on the
  notice or what was written, and dismiss a standing toast before waiting on the same words.
- **`theme::WORN` is one per process**: a `Driven` holds `theme::WEARING` shared; a theme test or
  `wearing_alone` holds it alone; reading a colour or measure without either panics in test builds
  (`theme::alongside`, `theme::alone`).
- **Frames are delivered, never implied** (`run_until_parked_with_frame`). A dropped `Driven` closes its window
  and leaves globals standing.
- `hearing_of` plants microphones, `recognising` a fake printer, `reaching` the reference and providers,
  `hearing` sinks. gpui cannot build `ExternalPaths` in a test, so `dragged_over` and `dropped` are called
  directly; real drags are the `drive-a-drag` skill on a hosted KWin (`crates/resonate/tests/dragging.rs`,
  `RESONATE_DRAG_TESTS`).
- **Every settings page is opened and a setting changed** (`views/settings/pages.rs`), held to what it writes
  (`SettingChange`s), not to state. A switch is pressed by its `-track` mark.

## Panes

### The sidebar and what each pane is

- **The sidebar runs Home, the library, the collection (Favourites, Playlists, Missing) and what is playing.**
  The enrichment status opens Library's *Rescan, refresh and retag* page. Accounts holds sign-ins, server keys
  and scrobbling; Online keeps network policy.
- **A pane is six edits**: a variant, a place in `Pane::BROWSE`, arms in `label`/`about`/`section`/`icon`, an
  arm in `RootView::content`, a sidebar count and a `mod` line.
- **The queue is reached from the bar (or `ctrl-u`), not the sidebar**; `behind_queue` remembers the pane it
  covered.
- **A tab switched off** (`Pane::is_shown`) is skipped by sidebar and keys; a hidden or missing pane falls back
  to Home or Tracks.

### Home and suggestions

- **Home is the first row, opened at launch and the fallback pane** (`views/home.rs`), following the phones'
  Home (`ios.md`). It took in the *Suggestions* pane, the party and Services rows. From the top: the lead (what
  plays or was left off, else the last album), *Jump back in*, *New releases*, suggestion shelves, *Listen
  together*. An empty library draws only *Start your library*. `suggestions-tab` hides the shelves alone; an
  older `suggestions` tab or key reads as Home. Driven tests start on Tracks (`begins_on_the_tracks`).
- **New releases come before the suggestions** (`library.md`'s *New releases*): not-held cells with want and
  dismiss (`dismiss_new_release`).
- **Suggestion shelves by kind (`SuggestionKind::ALL`), cards as cover cells**, never boxed cards with buttons:
  marks show on hover over the art. Opening reads the search's first `PREVIEWED_AT_MOST` rows off the thread and
  grows (`preview_further`). *Save* is `Library::save_query`; a card a playlist already fills greys. *Shuffle*
  starts at a clock-picked row (no random crate).
- **Mosaics are assembled when drawn** (`views/mosaic.rs`); missing tiles are neutral, never a gradient (the
  phones pair colours through `resonate_core::Accent::named_pair`). A lone frame draws its hairline as a child
  laid last, since `border_1` squared three corners.
- **The lead's cover is magnified by a press, not a way into the listening view.** Pressing Home while it is
  in front closes the opened suggestion or leaves the party (`Landing::TheWholeOfHome`). The party pane stands
  under Home (`in_front_of`) and its way back returns there. A suggestion the catalog stops offering returns
  the opened pane to the shelves.

### Explore on Home

- A generated *Explore playlists* shelf sits below *Made for you*, none with Online off or no streaming service
  (`PlaylistsPage::has_nowhere_to_look`). Each opens as a playlist with Play, Shuffle, Queue, Download all and
  Refresh. A local mix offers *Include suggestions* (`mix_explore_button`, `weave_suggestion_tracks`, then
  `play_mixed`/`queue_mixed`).
- `ServerModel` keeps each `ExploreOffer`'s metadata and covers, so queue and bar show *Suggested* badges and
  a download (`download_explored`, `LibraryModel::is_explored_queued`), and the queue heading offers
  `mix_suggestions_into_queue`. Turning the setting off hides all of it.
- **Every surface reads one `explore_sources`** (`views/suggestions/explore.rs`), so a changed algorithm or
  service role makes each re-read. A song that may not be downloaded (`ExploreOffer::keeps`) draws no Download
  and *Download all* skips it (`explore_can_download`). Retained artwork is read off the thread before the
  service is asked.

### Favourites, and ratings and sharing

- **A favourite is a star, filled in the accent** (`kit::star`, `favourite_mark`). The heart
  (`Icon::Want`/`Wanted`) is only the gesture of wanting; missing is `Icon::Missing`. A grid cell's mark waits
  for hover unless favourite, and inside Favourites no song row wears one (`StarSeen`). Whatever fades must be
  inside what fades.
- **The star answers from the press.** `LibraryModel::favour` records in `favoured` until its write is read,
  and `favours` is what every star asks (bar, queue and playlist rows through `named` by the queue's id). A
  failed write restores the old row. `listing::scanned` takes that answer, not `Track::favourite`.
- **Favourites stacks artist shelf, album shelf, songs**, with its own sort (`Sorting::favourites`,
  *Favourited* newest first). *Play* turns shuffle off, *Shuffle* turns it on.
- **Rated explicit** by the file's advisory, the provider's rating or a title qualifier; a clean advisory
  outranks the title, unmarked is never assumed clean. No row draws it. Clean or explicit version searches
  change no files.
- **A song row shares to song.link or uploads to 0x0.st (public)**, off the thread, whole local files only, so a
  cue span never exposes its backing file.
- The sidebar's favourites count is artists, albums and songs together. *Play*, *Shuffle* and *Sort* stand in
  the heading only while it lists songs.

### Wrapped and the welcome

- **Resonate Wrapped is a sheet over the Statistics pane** (`views/wrapped.rs`, `Social::wrapped`). Arrows turn
  slides (a sheet holds them back from seeking), no auto-advance, one stage height
  (`theme::wrapped_stage()`) so card and controls stay put. *Copy* takes `YearReview::summary`; *Save card*
  writes a hand-made SVG (`wrapped_card.rs`) through `resvg`.
- **It is recalled once in December as a toast** (`views/wrapped_reminder.rs`). `wrapped::reminder_due` decides
  whether to read at all; after `REMINDED_AFTER` it waits for a quiet moment, then writes `wrapped-reminded`
  before telling, so it never repeats. No switch; a driven window recalls nothing on its own.
- **A new listener is welcomed once by a tour in place of the window** (`views/welcome.rs`), reopened from
  About and the menu. State is a `WelcomeTour` entity in `Sheets`. It is `Sheet::Welcome`, so escape leaves it
  and the root draws none of the window beneath.
  - Steps (`Step::offered`): Greeting, Look, Library, Accounts, Guide, Done. Look and Library draw the
    settings' own groups (`groups_drawn`), so choices are the pane's.
  - Accounts offers only what this build and settings can sign in to (`Account::offered_in`), and opens the
    account's own settings groups.
  - **The service listened on most leads the search**: it lays `search-order` (that service, then linked ones,
    then MusicBrainz, `SearchOrder::led_by`), follows accounts linked later (`follow_the_main_service`), and
    never orders `provider-order`.
  - The guide's lessons are drawn from the window's surfaces, not pictured. Leaving by any way writes
    `Setting::Welcomed(true)` once; quitting midway writes nothing.
- Escape closes the Wrapped deck. *Save card* draws in the worn palette off the thread. The reminder's quiet
  moment is the window in front with no toast and no sheet standing, so it never lands on another notice.
- In the welcome the arrows turn steps in reading order even with a button focused, each step is read as *Step
  n of m: name*, and focus lands back on *Next* after a turn unless *Back* or *Next* held it. An account card
  reads whether it is set up from the settings each frame, so a sign-in landing turns it at once.

### Statistics

- **It reads top down from one figure to the rankings** (`views/statistics.rs`), on the pane's ground without
  cards. Empty states and the line under the title name the window the counts were read over (`CountedOver`),
  not the one just pressed.
- **One colour, one meaning**: every bar and meter is the accent; no hue per genre. Two columns stand only from
  `statistics_two_columns()` on measured width.
- **Whatever it ranks is pressed as anywhere else** (`pressed_as_ranked`), its songs read whole in the
  background so no press reads the catalog on the window's thread. A genre searches `songs_of_the_genre`.
- **The chart is `div`s, not a canvas**, so bars carry hints. The scale tops at a round ceiling
  (`a_round_ceiling_over`); long runs fold days into bars past `BARS_AT_MOST`; days are dated in the
  listener's calendar (`Calendar::local`, `format::opening_figures`).
- The three rankings are one reach run (`heard_rows`), each row opening the menu its kind has in the browse
  panes. A genre no search phrase can hold takes no press.

### Playlists

- **The playlists pane is an index and one opened playlist, not a `Selection`.** The opened one is
  `LibraryModel::opened`, its entries in the same `Loaded` snapshot.
- **The index is a grid or a list** (`PlaylistsDrawn`), kept for the run. Pictures come with the listing
  (`Library::playlist_pictures`), never per frame. Pinned playlists stand in the sidebar
  (`PINNED_IN_THE_SIDEBAR`). A right press on a control opens the row's menu and fires nothing.
- **A playlist pressed from the index is read off the thread** (`with_playlist_entries`), unless it is the
  opened, unnarrowed one; shuffle is set once rows are in hand.
- **Rows enter a playlist through the picker** (`hold_for_a_playlist`) or a track-adding mode. One `Field`
  names every playlist (`RootView::name`, `name_given` by which heading opened it).
- **A saved search** is a query, order and row cap; *Edit search* is `revise_search`. Song sorts offer
  `SortOrder::InTune` (`library.md`). A saved order a later build added draws as *Best match* and keeps its
  code unless changed.
- **Undo and Redo show in playlist headings only.** A narrowed playlist says what a gesture reaches: Play and
  Add to queue take the rows shown; Sort, Tidy, Export take the whole.
- **A settings field's Enter stores, leaving stores changed text, escape restores** (`Field::hold`,
  `field::Blurred`).
- **An empty opened playlist says why and offers the way out**: *Add songs* for a list, *Edit search* for a
  saved query matching nothing; a narrowed one says the search matched nothing in it. A saved search takes no
  dropped rows.

### Queue

- **The queue is drawn in the engine's four parts** (`QueueParts::of`: history, now playing, playing next,
  continue playing), headings being list rows; gestures speak queue rows (`line_of`).
- **It follows the row that started playing only while in front** (`Following`); a row moved by an edit is
  recorded, not scrolled to. `lift_the_playing_row` scrolls strictly, and `room_below` pads the end.
- **Sorting the queue is a gesture**: one `Command::Order` reseating the cursor, no stream reopened.
- **Play next is `Placement::Next`, Add to queue is `Placement::Queued`** (`words::menu::play_next`,
  `add_to_queue`). Queued-next rows are marked and counted.
- Opening the queue forgets the row last shown, and a row that moved while another pane was in front is not
  recorded. A queue length with unscanned rows reads *at least*.
- **The playback options leave speed out where it would not be heard** (a party, an audition, a DoP stream;
  `SpeedState::held`).

### Sort and sorting state

- **Every major listing is ordered from the Sort pop-up or its column header** (`LibraryModel::sorting`, kept
  for the run; tracks start newest added first). `views/sorting.rs`'s `Ordering` trait covers each order enum;
  `Ordered` says what is sorted. A playlist's rows add *Keep this order*. Sort sits at the right of each header's
  actions.

### The scope, the search box and counts

- **The *Reads* row reads back the search box and claims nothing about a listing** (`listing::reads`). The
  grammar reaches albums, artists, tracks and opened playlist rows; the playlists index narrows on words only.
  A failed read for a new query empties the lists and says so (`unreadable`); a failed refresh keeps rows.
- **A scope belongs to the tracks pane; the sidebar counts the library.** `LibraryModel::tracks` is the
  catalog's, `listing` what the tracks pane draws and plays.
- **A count is what the query matches, not what the window holds** (`albums_counted`, `artists_counted`,
  `measured`).
- **A gesture over every listed track reads the whole listing first** (`with_everything_listed`).
- **A browse pane holds a prefix but is as long as the match.** `reach` starts at `PAGE`; drawing within
  `LOOK_AHEAD` grows it. A page is read from the last row held by key (`Reached`), and read whole again if the
  list moved, so no row repeats or skips. Held rows are chunks appended without copying (`held::Rows`).
- **A pane hands rows out by reference count**, and walks a whole list only where a press asks.
- **The playing row is indexed and resolved once** (`queued_row`, `Resolving`, re-weighed by
  `scanned_playing_stamp`).
- **A playlist edit re-reads playlists only; a scan and a counted play re-read the opened one too.**
- **Another process's writes are seen once they settle** (`watch_for_writes_elsewhere`,
  `Library::written_elsewhere`: `data_version` moved and unchanged one tick). Every such reload first takes what a
  model offered (`take_what_a_model_offered`), so MCP edits join Undo and say *made by a model*.
- **A queued row's name is weighed against the row, not only its id** (the engine mints ids afresh).
  `queue_heading`'s total and a sort's keys are computed off the render thread.
- **A row is keyed by what it holds, not where it stands** (gpui keeps tooltip, hover and drag by id path), and a
  row gesture reads the row the pane drew.
- **An empty listing says which kind of empty it is**: *No albums match* under a search, *No albums yet*
  without one, *The library couldn't be read* (with a toast) where the last read failed, checked first
  (`LibraryModel::unreadable`).

### Keeping state across runs

- **Every zone's queue is kept for the next run** (`audio.md`) under its `ZoneId`, and its device and volume. Off
  (`resume`) also forgets what was kept. Each write awaits the last.
- **Tab, window size and settings category each have a memory switch** (`remember-*`). Size is written after
  `WINDOW_SIZE_SETTLE`, or on leaving.
- **A newer release is told once and offered in About** (`Updates` seam, looked for every
  `LOOKED_AT_AGAIN_EVERY`; *Dismiss* writes `update-dismissed`).
- **The window is handed its lookups and owns none** (`Lookups`, held as globals in `ResonateApp`). A finished
  scan runs `enrich(false)` where `can_enrich`.
- A remembered tab that is now hidden is ignored on the next open; switching a memory off removes the saved
  value. Turning Online off keeps the reference and only stops `enrich` starting; the shared client hears the
  switch at once.

### Files that change while the window runs

- **A change under a root is followed on its own; a removal is forgotten at once, not scanned for**
  (`resonate_library::RootsWatch` via `notify`; `Overheard` weighs events).
  - Removed paths are handed out after `GONE_QUIET_FOR`, never while changes are settling, so a move is scanned
    (`moves::follow_the_moved`) rather than forgotten and recounted, across roots too.
  - Windows and macOS report a move as two sides; FSEvents names neither, so a rename is weighed against the
    disc.
  - Changed roots are handed out after `ROOTS_QUIET_FOR`, at most `DEFERRED_AT_MOST` late. An overflowed queue
    notes every root. A vault inside a root is stepped past.
  - The window looks often while seen and rarely while not (`LibraryModel::window_seen`). Roots are re-read
    every `ROOTS_READ_EVERY`.
  - **A watch laid after the first owes every root one look**, since changes while unwatched were heard by
    nothing. Uncovered roots are retried (`cover_again`), ever more slowly after `ENOSPC`.
  - `forget_the_gone` spares vaulted and delivered rows and absent volumes; a refused forget is retried.
  - The first look after opening scans every root; a missing root is watched once it appears.
- **Library roots are the one setting outside the `Settings` seam**: they live in the catalog. Added by the
  portal folder picker or typed (`~` read as home); dropping one forgets its tracks (`remove_root`).
- A watch that cannot be made is only a warning, and a replaced watch is dropped before the new one is laid,
  so two never hold inotify watches at once. A non-UTF-8 path is passed over rather than failing its batch.

### Albums, artists and their pages

- **Album rows are the catalog's merged with the release's missing ones** (`album_rows`, `ListedRow`), in
  disc and seat order unless another sort is chosen. **What plays is what is drawn** (`played_from`,
  `AsDrawn::ordered`).
  - A missing row is a download press (`Beside::AnAlbum`); *Get the rest* is `want_missing_tracks`. One mark,
    want or wanted; a want says how it goes where pressed. With no provider a toast says so. A right press
    offers *Download and play*, *Download*, or *Stop wanting* without pressing.
  - What an album is short of is said once (rows, sidebar, artist heading, Missing), not on a grid caption
    or scoped heading.
- **The record card** opens from the info mark: release facts and service links. It offers *Other pressings*
  (`take_pressing`), *Find the record* for an unmatched album, and *Not this record* (two presses,
  `forget_the_match`). A track is placed on a release from its menu (`place_on`).
- **Artists are a grid or a list** (`resonate_core::ArtistsDrawn`, persisted).
- **An artist page has Overview, Discography and Tracks tabs**, defaulting to Overview
  (`views/browser/artist_overview.rs`); typing a page filter moves to Tracks. Play and Shuffle read the whole
  listing on every tab. The hero keeps unheld releases behind the info mark and *N releases not held* opens
  Missing.
- **What the library lacks of an artist is on their page, greyed** (`albums_not_held_by`,
  `songs_not_held_by`). Selecting them also learns unheld releases' songs (`learn_the_songs_of`), dropped when
  another opens. Pressing an unheld album lands it (`Library::open_album_uncovered`) so its songs can be wanted.
- The record card closes on escape (after a magnified cover, before a toast) and on leaving the album, and its
  scrim occludes. Closing it any way lowers the *Not this record* arming. A service link opens the exact URL
  it was named from and its press stops there.
- On the artist hero, *Read the rest* (`read_the_rest_of`) appears where releases are unread and lookups can
  run. Opening an artist resets to Overview and clears the discography filter. An unheld album cell says
  *Opening…* while it lands, and its want state is the album's summed state (`told_album`), never one song's.

### Missing pane

- **It lists what the catalog is short of, a half at a time** (*Tracks*, *Releases*; `missing_tracks` and
  `unheld_releases` under `MISSING_AT_MOST`, saying when cut short). Runs are cards drawn a row at a time, since
  every `uniform_list` row is one height (`Place`). A row dismisses with ✕; *Bring back N dismissed* restores.
- **The box narrows its halves differently**: a missing track by the album it is short from (catalog grammar),
  an unheld release by its own title, kind, date or artist (`library.md`).
- The sidebar count is hidden at zero. The artist heading's *N releases not held* opens on *Releases*, and
  switching halves hands over to one holding something (`MissingShows::within`). Narrowed to nothing it says
  *Nothing missing matches* and offers no lookup.

### Radio, services and Downloads from them

- **Radio has a sidebar row** where a service `Serves::has_a_radio` (`radio_row`), the Services pane at
  `Place::Radio`. Shelves by *Stations*, *Live*, *Shows*, lossless first, each badged, since live was taken for
  lossless. A station opens as a hero page (`station_heading`) and asks for more songs near its end
  (`SONGS_LEFT_BEFORE_MORE`).
- **A live channel is stopped, not paused** and shows *Live* in place of the seek bar (`is_on_the_air`,
  `PlayKey::Stop`).
- **The server pane (*Services*) has no sidebar row and is there only while a service is set** (`Pane::is_there`,
  `ServerModel::is_open`), reached by the palette or `show-services`. A remembered tab never lands on it, since
  its first page reads the account.
  - Services come through the `Serving` seam; `Serves` is gpui-free vocabulary (`served.rs`), so the window
    names no provider types. `ServerModel` (`serving.rs`) keeps a trail of `Place`s and reads off the thread.
    A changed service set restarts at the artists and forgets covers.
  - Several services show a tab strip, or a `pick` past `SEGMENTS_AT_MOST`. The first page is the service's own
    (`Serves::first_page`). Mixes and stations are sections of their own.
  - The star favours in the service (`keeps_favourites`), noted at once and undone on refusal.
  - Media servers are one more service (`lists_the_network`), read only once shown since the first page is a
    multicast. Folders nest (`albums_within`). An unreached server offers *Search again*, not the accounts'
    advice (`Failure::advises`).
  - A served song's cover is the service's wherever drawn (`ServerModel::names`), fetched
    `FETCHES_FROM_ONE_SERVER_AT_ONCE` at a time.
- **YouTube Music is a group in Accounts; what it holds is kept, not played** (`providers.md`). It signs in
  through `resonate-signin` (`SignsInToYoutubeMusic`, offered only if installed; *Sign out* only beside the
  window's own jar). A `keeps_songs` service draws *Keep* and, where `plays_songs` is false, no Play.
- Radio cards are reached by Tab. Only a station has a queue mark, since a broadcast never ends. A station is
  not kept over a restart; *Start a station* on a song's or artist's menu begins one.
- In the server pane choosing another service clears the search; a service let go lands the window on Home; a
  service listing nothing unasked opens on *Search to begin*. A `Failure` is one of account turned away,
  server not reached or answer unreadable, each saying what to check. A failed cover is asked again after a
  minute.
- The YouTube Music group carries the terms in one sentence and *Check connection*. A sign-in window closed
  keeps nothing and leaves the setting. Keeping with no music folder toasts to choose one.

### Search page and what is found beyond the library

- **A search is a page of its own** (`views/search.rs`, `search_in_front`): *Top results*, *Songs*, *Albums*,
  *Artists* tabs, the last three being the panes themselves, keeping reach, sort and scroll. It always begins
  on *Top results* (`open_the_search`). Tabs count held and found together.
- **What was found beyond the library is listed under what is held, never in a tab of its own**
  (`ListedRow::NotHeld`, `Found`, `Offered`). Context menus match across held and unheld. The held grid stops
  growing above a strip (`held_to_its_rows`). An artist named by the search but credited on no song is a cell
  too (`unheld_artists_among`). Album titles and artists on found rows are links.
- **Held songs of releases not held at all are listed** (`songs_kept_for`); rows a held album is short of stay
  in Missing and on the artist page.
- **A found cover outlives the run** (`found_cover`, `keep_found_cover`, `library.md`), fetched
  `FETCHES_AT_ONCE` at a time.
- **A found song's whole row is the press** (`fetch_and_play`): it wants the song and plays it if it lands
  within `PLAYED_IF_LANDED_WITHIN`, on the zone pressed (`play_once_landed`, `Arrival`, latest press wins). The
  heart and the menu's *Download* only want.
- **A download that is a stream plays from its first bytes** (`models/arriving.rs`, `views/root/streamed.rs`;
  `providers.md`): `Streamed::Began` loads the arriving location on that zone; `Kept` sends `Command::Relocate`
  to every zone, playing on with no gap; `Stopped` removes the row and says so once. An arriving row is not
  resumed after a restart.
- **A service's offer is a row of its own kind, never turned into a MusicBrainz one** (`views/offered.rs`,
  `Offers`, ranked by `search-order`). Pressed it plays where the service streams, else downloads.
- **MusicBrainz is asked as seldom as it can**, one request a second:
  - the listener's ranked sources (`library.md`), answers kept per spelling (`answers`, keyed by
    `songs_asked`);
  - one ask in flight, latest text winning, after `ASKED_ELSEWHERE_AFTER`, songs then albums then artists,
    each drawn as it lands, later halves dropped for typed-past text; only whole answers are remembered;
  - kept answers narrow while asking (`still_answering`), a refusal says so with *Try again*;
  - what the catalog knows comes first (`songs_kept_for`), but a kept song no code names gives way to
    MusicBrainz's coded take, since providers search by code first.
- **A search scoped to an album or artist asks MusicBrainz nothing**, and a found song whose want holds a
  drawn track is listed once, as the held one (`restate_what_was_found`, `is_listed_as_held`).
- **A held track's words are offered as `lyrics:` search** (*Sung in N tracks*). **A search read as a guess
  says so** (`Meant`: *Read as …*, *Search the words as typed*).
- **A pasted song or album link is downloaded, an artist link opens the artist; neither is searched**
  (`is_a_followed_link`, `follow_link`). A playlist link fills a playlist of what is held and wants the rest; a
  Deezer profile is followed whole (`follow_profile`). A linked playlist says its source, can be kept in step
  and refreshed, and `keep_the_linked_in_step` re-reads due ones (`online.md`, `library.md`).
- MusicBrainz is asked only with Online on and a reference present; enter skips the settle. With nothing
  matched the pane names the source asked (*Asking…*, or *could not be reached*). A found row takes no press
  while it is being asked for, and covers kept from an earlier run are read even with Online off.
- A download cancelled under a song being heard removes the row silently; a failure that stops it says so in
  one toast, not the engine's *couldn't find*. A file delivery, or a song landing after the window, plays once
  landed.
- A link pasted with Online off toasts to turn it on, an unnamed link toasts, and the box is left as it was. A
  private or empty Deezer profile is a `Trouble`; where nothing is held no playlist is made. A refresh that
  moved a playlist is toasted, a quiet one is not.

### Downloads

- **A song asked for is followed in the sidebar, never told in a toast** (`downloads.rs`). A `Download` per
  found song; `want_found` foresees the providers while the release is read.
- **It says which step it is on** (reading release, waiting, searching, starting, downloading, not found with
  next try time, unreached, downloaded, gave up). Never an attempt count.
- **Providers that keep refusing are asked less often** (`unheard_in_a_row`), a press still asking at once.
  Standings are re-read while the poll runs, at once where a press waits.
- **A landed download leaves on its own after `LANDED_STAYS_FOR`; a failed one stays**, the one ending with
  something to do. The list outlives the window (`Downloads::restored`).
- The panel (`downloads_over_the_app`) offers play, retry, cancel (`unwant`, cancelling the poll for it) and
  *Clear finished*; it is not modal.
- A poll ending with a provider refusing or late sets `providers_unheard`, and a waiting download then reads
  *Can't reach the providers · trying again*. A self-started poll tells no toast while the list holds
  anything.
- Only a download not yet landing can be stopped (`can_be_cancelled`): it withdraws the want and cancels a
  poll asking for it. The panel closes on a press outside, the sidebar row's own click right after is ignored
  (`DOWNLOADS_TOGGLE_PRESS`), and escape closes it after a menu and before a toast. A downloaded row plays or
  opens its album; only wants still underway are restored after a restart.

### Rows: drag, reach, choose

- **A run of rows is dragged where it goes; the keyboard reaches one before moving it** (`views/reorder.rs`).
  `Step::landing` is the one arithmetic behind drop and keys; a drop is the keys' `Command::Move`, never a swap.
  `RootView::acting_on` answers the reach if the pressed row is in it, else that row.
- **A carried run moves only over the list it was lifted from** (`CarriedOver`: playlist entries or queue
  revision).
- **Catalog listings choose rows apart** (`Shift::chooses_apart`; not the queue, Missing, or mixed shelves):
  ctrl-click, shift-click, ctrl-space, ctrl-shift-arrows hop (ctrl-arrows are volume). A `Reach` is a run plus
  `apart: Chosen`. **Every action on a chosen row acts on all of the choice** (`acting_on_chosen`), menus
  included (hide, delete, paths, reveal once per folder, share each). Top results chooses songs only
  (`choosable`). An opened playlist edits the choice whole as one undo step (`drop_chosen`, `shift_chosen`).
  Favourites shelves each choose along one strip and join the pane's reach (`Shelved`).
- **A track or album is dragged into the queue or a playlist** (`reorder::Lifted`, runs sharing the page's
  `Arc`, never copies; `takes_a_lift`). A drop on a queue row carries its drawn revision.
- **A drag near an edge creeps the list one row a step** (`follows_a_drag`, `Creep`), measured by
  `last_item_size`, since a `uniform_list` records no child bounds.
- A reach over anything but the queue is let go once the rows under it are arranged another way
  (`Arrangement`), and saved queries draw no reach. Backspace on a reached row drops it and leaves the query
  alone unless a type-ahead jump put the reach there. The ghost's title is worked out only when a drag begins;
  an album dropped is read in album order off the thread.
- The queue's row menu offers *Take out of the queue*, and a track menu elsewhere does where `is_in_the_queue`
  finds the same location and span.

### The settings pane

- **A rail of categories beside a column of boxed groups, described by one table** (`views/settings/`,
  `find.rs`'s `Group::described`: category, page, title, hint, aliases, `ConfigKey`s). Nothing else
  enumerates groups; tests hold the table.
- **A group is a title over a card of rows** (`kit::group`, `rows`, `row`, `stacked_row`, `field`, `nav_row`,
  `switch_row`, `choice_row`, `action_row`). One inset, one label style; a pressable row bleeds to the cell
  edges. **`kit::segmented` answers the trough itself**: wrap it and the next segment lands beside it.
- **Every field is `framed_field`**; `text_field` focuses and calls `leave` on a press outside.
- **A heavy tool is a page** (`kit::nav_row`), left by the way back or escape.
- **Every group says what it does**, a choice says what the chosen option does (`Choice::meaning`), and a value
  off a choice's table is said (*is in force, which is none of these*). A remembered category reads every
  spelling a build has written (`SPELT_BY_EARLIER_BUILDS`).
- **A setting off its default says so and is put back by its mark** (`defaults.rs`), removing the key from the
  file (`SettingChange::Forget`) so a changed default is followed. *Reset everything* is armed.
- **A poll held by a metered connection is said in the Metered group** (`Library::is_waiting_on_the_meter`).
- **Settings are written off the render thread, a run being one write** (`SettingsWriter`).
- **A setting is found by typing** (`ctrl-,`, `Narrowing`), groups from every category ranked by how they
  answered, drawn working under a link to where they live.
- **One press is armed at a time** (`SettingsShown::armed`); leaving or the pointer leaving the body lowers it.
- **Passes run through `Work`**, so scan, forget, organise and tag write never overlap (one `Walk` guard). A
  rewriting pass is armed by its preview: *Preview*, then *Apply* with two presses.
- **A preview is taken down once the catalog moved** (`Planned`, `Library::plans_stamp`).

Groups and pages with rules of their own:

- **Appearance, Window**: nothing behind them but the window; worn via `theme::wear` or a `ResonateApp` field.
- **Music folders** (`Group::Folders`): each root a row, one the primary `music-folder` (a radio). With none,
  Tracks offers to set one.
- **Filters**: music extensions as checkboxes, minimum length (unknown lengths excluded when positive), and
  *Hidden* songs with *Show again* (no setting, so nothing to put back).
- **Devices** are `kit::choice_row`s reading how the sink is reached and what it takes; the node name is the
  hint, since the file stores it. Rows wear `DEFAULT`, `UNPLUGGED`, `IN USE`, `TAKES … AS IS` or `CONVERTS`.
- **DoP is a hardware claim the pane says** (off by default; a DAC not decoding it plays full-scale noise).
- **Metered** (`Group::Metered`): `enrich-on-metered`, `download-on-metered`, applied live.
- **Renderers**: `FlacRenderers` (`flac_above_96k_for`, listing renderers gone too) and `LearntFormats`, which
  learns what a renderer plays off the thread (`Renderers::learn`) and stores it (`FormatsLearntFor`).
- **Resonate server key** is its own group but shares the TIDAL fields' path (`providers.md`).
- **Discord**: each control changes `ResonateApp::presence`, stores, and hands the whole `Presence` to
  `Present::follow`.
- **Filing dropped songs**: `organise-new-songs` hands each scan's arrivals to `file_once_scanned`.
- **Updates, About**: About reports version, faces, sink count, reference and the settings and catalog paths.
- **Rescan, refresh and retag** (`Page::Enrichment`): *The files*, *What online knows* (*Look for missing
  covers* runs with studies and lyrics off, so it never starts the decode pool) and *The tags in the files*.
- **Identical songs** (`Page::Identical`): `Library::identical_copies` and `fold_copies`, as `resonate dedupe`,
  previewed, then folded on two presses (`library.md` says which file is kept).
- **Manage storage** (`Page::Storage`): largest files, paged by key never offset. *Re-compress every FLAC*
  (armed, `recompress-to` ceiling) runs only when no other `Work` does. Deleting from every device is offered
  even with sync off; it is queued and the sheet says so.
- Moving category or page resets the scroll (gpui keys the offset by element id). Enter in the settings search
  opens the first match. A keyless group offers no put-back mark. A device the file names but the graph lacks
  marks no row and the group says so.
- **Filters** keeps a refused minimum length in the field and toasts. Forgetting a root that held the primary
  clears the primary; a typed root that is no directory is refused in the pane's notice, and a desktop with no
  portal is pointed at the typed field.
- A blank Discord id or icon clears the key; unreadable text is a `Trouble` and stores nothing.

### Deleting, matching, replacing, dropping in

- **A song leaves the disk only through a dialogue saying where it goes** (`ask_to_delete`,
  `deletion_sheet`): trash and library, a cut taking the whole file. No key confirms. *Delete from every
  device…* appears while sync runs (`Reach::EveryDevice`, `sync.md`).
- **A want with no recording MBID is not listed in Downloads**, the panel being keyed by recording.
- **Identify › Match to a recording** (`views/matching.rs`) searches by name (`recordings_like`) or takes an
  ISRC (`give_an_isrc`).
- **A playlist's higher quality versions come from a sheet** (`views/replacing.rs`, `library.md`): rows that can
  be had arrive ticked; *Check availability* asks the services; kept versions sit beside the song and nothing is
  deleted; a playing queue is not relocated. Wants go to the Downloads panel marked *replacing a lossy copy*,
  and cancelling keeps the lossy copy. Sheet rows are `flex_none`, or a long list drew blank.
- **Files dragged in are weighed over the window, copied on drop** (`views/dropping.rs`). **Nothing on a drag or
  frame touches the disk on the render thread** (`weigh_the_drag`). `verdict` is the one decision overlay and
  drop share. The copy is `.resonate-part` until renamed whole, and is cancelled and waited for on exit.
- The delete toast is trouble where a file stayed or a sidecar would not go to the trash. The matching sheet
  says when Online is off, and a refused ISRC keeps it open. The replacing sheet greys *Keep* at none, closing
  it stops the availability pass, and the toast says how many songs need a music folder.
- The drop overlay refuses with a reason (no music folder, which opens Settings on Library; folder gone;
  nothing to take; busy). The folder's standing is read off the thread and again before the drop lands.

### Inspector, visualiser, analysis

- **The inspector draws the engine's `StreamDigest`, never a second read** (`audio.md`), following the playing
  file only. The bitrate graph is drawn only where the rate varies (`A_LINE_WORTH_DRAWING_VARIES_BY`),
  condensed per digest not per frame (`condensed`). A digest that only grew is `Moved::Clock`.
- **The visualiser draws the tap, its arithmetic gpui-free** (`spectrum.rs`, `stereo.rs`): *Spectrum*, *Scope*,
  *Stereo*. Tilt, floor, bands and fall rate are the listener's (`Spectral`). It asks frames only while playing
  with a tap; a DoP stream says it carries markers.
- **Analysis draws the whole playing track and says whether it is what it claims** (`analysis_plot.rs`,
  `analysis.md`): verdict word, findings, waveform (press seeks), spectrogram with cutoff, spectrum, and a
  recognition card led to the top where the audio is not the song named.
- The visualiser says so when nothing plays or the stream is DoP. The AcoustID key is read from the next
  start.

### Listen sheet

- **It is a sheet over any pane** (`ctrl-l`, the header ear): it records at once, and closing stops the
  recording. `listening.rs` is the model. A miss is retried `TRIES_ON_A_MISS` times; *Keep listening* records
  every `FOLLOWED_EVERY` and tells only new songs. Online off records nothing.
- **Every stage is one shape and every ending one `Ending`** (`ending_of`). The dial's bars are the clip as
  heard, so they show whether sound arrives at all. A missing microphone is said.
- **A typed ListenBrainz token is checked at once**; *Send earlier plays* is armed (`TellTheEarlierPlays`).
- Online off records nothing; Online on with no recogniser says one comes at the next start. The source cannot
  be changed while recording. The sheet is never taller than the window (the dial gives way first, then what
  is under the buttons scrolls). The stage is a live region, an alert for trouble, and a microphone list read
  empty says none is connected and greys *Listen*. The AudD token is read at the next start; the ListenBrainz
  one is not.

### Playback options

- **Speed and sleep timer share one control** (`playback_options_button`): a speed rail previewing until release
  (so a drag reaches the engine once), presets, pitch choice and sleep choices. Where `SpeedState::held`, speed
  is left out and the hint says why. A zone's speed is its own; the first's is stored. The sleep timer is
  deliberately not a setting.

### Party, sharing and sync

- **Party and sharing read through the `Together` seam**, absent without sync, so neither sees the sync crate.
  The sharing sheet never reads as it draws (`reading_the_shares`, off the thread), and asks twice for what
  cannot be undone (`party.md`, `shared-playlists.md`).
- **Sync is a category** (`views/settings/sync.rs`, `sync.md`). The pairing code is covered until shown and
  covers again on leaving; the QR code is drawn black on white since a scanner wants that; *New code* is armed.
  A reset never forgets the code. The `Syncing` seam (absent without the feature) offers *Fetch N missing
  songs*, *Keep its songs here* and *Continue from*.
- **Other devices playing appear as cards at the sidebar foot** (`views/remote.rs`), only for an accepted mirror.
  A device read quiet keeps its cards greyed for `QUIET_READS_HELD` reads; a live refusal removes them at once.
  Only the listener folds the heading (`other-devices-folded`). The open cards give way to the categories above
  down to one card (`leave_the_categories_their_room`).
- The party pane redraws on a timer from memory only, and `Pulse` beats only while each frame draws it. The
  *Shared* and *Followed* marks are refreshed off the thread on catalog changes and after each sharing action,
  never per render.
- Sync's *Connection* chooses Resonate's server, your own, or this network only (`sync-nearby-only`).
  `sync-deletions-from-others` lets other devices delete songs here, on by default. `SyncStanding::Waiting` is
  the service not yet running. The queue heading's *Continue from* and a playlist's menu come from the
  `Syncing` seam.
- A remote card whose recording this library does not hold draws a disc and no album.

### Controls, menus and keyboard reach

- **A right press answers with a menu** (`views/menu.rs`): a pane says what a press offers, not how a menu
  draws. Not built on `tooltip`; no key context. `on_click` never fires for a right press.
  - A row's destination is read when the entry is pressed (`standing_of`), since a scan may move it.
  - The row whose menu is open stays lit (`menu::lit_by_its_menu`), or its controls vanish under the scrim.
  - *Show in the file manager* is gpui's `reveal_path`. Sidebar rows, settings controls and missing rows carry
    none.
- **The reached row's menu opens from the keyboard** (`menu`, `shift-f10`; `opens_a_reachable_menu`,
  `ReachedMenu`), only while the reach still names it.
- **Every control is keyboard-reachable through gpui's ring** (`views/focus.rs`).
  - `ringed` controls use `CONTROL_CONTEXT`, and every window binding carries `!Search && !Control`.
  - **A press by key is the action's alone**: gpui also makes a `ClickEvent::Keyboard`, so each `on_click`
    beside a `PressControl` answers only `focus::by_the_pointer`.
  - **A tab stop is the handle's** (gpui ignores an element's `tab_stop` on a handle it did not make).
  - Controls a virtualised row draws keep their handle (`Controls::opening`); rows' controls are no tab stop.
  - Rails are tab stops of their own context. Standing controls are never pruned and take no caret on click.
  - A lyric line is a tab stop: enter opens its menu, a click seeks without taking the caret (a focused line
    stayed lit), tab brings it into view and holds the glide off.
- **Copies go over `ext-data-control`, not gpui** (`clipboard::copy`): gpui set the selection under the last key
  press's serial, so a pointer copy left KWin's old clipboard (a newer gpui takes either press, not yet tried
  here). The UI thread never waits; one `Claim` decides compositor or fallback, and a later copy wins
  (`Copies`, `Issued::handing_over`).

### Scrollbars, windows and the bus

- **gpui draws no scrollbar, so `views/scrollbar.rs` does** (`Scrollbars::of`, thumb
  `theme::scrollbar_thumb`). Nothing a bar knows survives a render, so it weighs the mouse in paint and takes
  the grab where dragging starts. Auto-hidden shows on a moved offset (kept in element state). The lyrics bar
  shows only when the sheet is moved by hand.
- **A scope remembers where it was opened from** (`Wayback`, `Footsteps`), every scoping going through
  `RootView::opened`. **The page's way back keeps to the tab pressed** (`way_back_within`); a link is followed
  back across; mouse back and forward walk the full stack. Lists land on the row and fraction left
  (`LeftAt`).
- **`Raise` activates the window, `Quit` closes it**; nothing from the bus is polled
  (`bus_heard::Heard` blocks on a `Select` and passes a `Told`).
- `Raise` can be refused by the compositor without an activation token, and a windowless run answers
  `can_raise` false.
