package org.resonate.android.lab

import android.content.Context
import android.content.res.Configuration
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.os.LocaleList
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalProvidableLocaleList
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.text.intl.LocaleList as ScriptLocales
import androidx.compose.ui.unit.LayoutDirection
import java.time.ZoneOffset
import java.util.Locale
import kotlin.coroutines.EmptyCoroutineContext
import org.resonate.android.Accent
import org.resonate.android.Appearance
import org.resonate.android.AudioOutput
import org.resonate.android.OutputRoute
import org.resonate.android.RoomView
import org.resonate.android.ThemeMode
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.AutoEqDevice
import org.resonate.android.nativecore.Bookmark
import org.resonate.android.nativecore.ChannelFold
import org.resonate.android.nativecore.CollectionOrder
import org.resonate.android.nativecore.CrossfeedLevel
import org.resonate.android.nativecore.EqualiserCurve
import org.resonate.android.nativecore.EqualiserPreset
import org.resonate.android.nativecore.GainMode
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.LoopNudge
import org.resonate.android.nativecore.LoopSide
import org.resonate.android.nativecore.LossyRestoration
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.NewReleaseFound
import org.resonate.android.nativecore.OutputEncoding
import org.resonate.android.nativecore.OutputFormat
import org.resonate.android.nativecore.OutputPath
import org.resonate.android.nativecore.OutputSetupsHeld
import org.resonate.android.nativecore.OutputStream
import org.resonate.android.nativecore.PartyReactionKind
import org.resonate.android.nativecore.ReleaseNotHeld
import org.resonate.android.nativecore.ResamplingPhase
import org.resonate.android.nativecore.ResamplingQuality
import org.resonate.android.nativecore.RoomCorrection
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.ShuffleStyle
import org.resonate.android.nativecore.SuggestedList
import org.resonate.android.nativecore.SyncedDevice
import org.resonate.android.nativecore.TestArm
import org.resonate.android.nativecore.TestHear
import org.resonate.android.nativecore.TestLevels
import org.resonate.android.nativecore.TestStanding
import org.resonate.android.nativecore.TestedSetting
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.TrackFilter
import org.resonate.android.nativecore.TrackOrder
import org.resonate.android.nativecore.Transport
import org.resonate.android.outputKind
import org.resonate.android.outputName
import org.resonate.android.outputRouteOf
import org.resonate.android.served
import org.resonate.android.ui.AppShell
import org.resonate.android.ui.Repeat
import org.resonate.android.ui.components.BannerStack
import org.resonate.android.ui.components.BannersPresses
import org.resonate.android.ui.components.BannersState
import org.resonate.android.ui.components.LocalHeldCovers
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.SelectionRemoval
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.equaliser.Calibration
import org.resonate.android.ui.equaliser.CorrectionPresses
import org.resonate.android.ui.equaliser.CorrectionState
import org.resonate.android.ui.equaliser.CurrentCurve
import org.resonate.android.ui.equaliser.EqualiserBounds
import org.resonate.android.ui.equaliser.EqualiserInfo
import org.resonate.android.ui.equaliser.EqualiserPage
import org.resonate.android.ui.equaliser.EqualiserPresses
import org.resonate.android.ui.equaliser.EqualiserState
import org.resonate.android.ui.equaliser.HeadphoneCorrectionPage
import org.resonate.android.ui.equaliser.ListeningPageState
import org.resonate.android.ui.equaliser.ListeningPresses
import org.resonate.android.ui.equaliser.ListeningTestPage
import org.resonate.android.ui.equaliser.MeasurementPage
import org.resonate.android.ui.equaliser.MeasurementPresses
import org.resonate.android.ui.equaliser.MeasurementView
import org.resonate.android.ui.equaliser.OutputCurvesPage
import org.resonate.android.ui.equaliser.OutputCurvesPresses
import org.resonate.android.ui.equaliser.OutputCurvesState
import org.resonate.android.ui.equaliser.RoomCorrectionPage
import org.resonate.android.ui.equaliser.RoomCorrectionPageState
import org.resonate.android.ui.equaliser.RoomCorrectionPresses
import org.resonate.android.ui.equaliser.RunningTest
import org.resonate.android.ui.equaliser.Testing
import org.resonate.android.ui.home.HomePage
import org.resonate.android.ui.home.HomePresses
import org.resonate.android.ui.home.HomeState
import org.resonate.android.ui.library.AlbumPresses
import org.resonate.android.ui.library.AlbumScreen
import org.resonate.android.ui.library.AlbumsPresses
import org.resonate.android.ui.library.AlbumsShelf
import org.resonate.android.ui.library.AlbumsState
import org.resonate.android.ui.library.ArtistPresses
import org.resonate.android.ui.library.ArtistScreen
import org.resonate.android.ui.library.ArtistsPresses
import org.resonate.android.ui.library.ArtistsShelf
import org.resonate.android.ui.library.ArtistsState
import org.resonate.android.ui.library.LibraryOpening
import org.resonate.android.ui.library.LibraryPage
import org.resonate.android.ui.library.LibraryPresses
import org.resonate.android.ui.library.LibraryShelf
import org.resonate.android.ui.library.LibraryState
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.library.PlaylistPresses
import org.resonate.android.ui.library.PlaylistScreen
import org.resonate.android.ui.library.PlaylistsPresses
import org.resonate.android.ui.library.PlaylistsShelf
import org.resonate.android.ui.library.PlaylistsState
import org.resonate.android.ui.library.SongsPresses
import org.resonate.android.ui.library.SongsShelf
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.navigation.rememberNavigator
import org.resonate.android.ui.player.MarksContent
import org.resonate.android.ui.player.MarksPresses
import org.resonate.android.ui.player.MarksState
import org.resonate.android.ui.player.MiniPlayerCapsule
import org.resonate.android.ui.player.MiniPlayerPresses
import org.resonate.android.ui.player.MiniPlayerState
import org.resonate.android.ui.player.NowPlayingScreen
import org.resonate.android.ui.player.NowPlayingState
import org.resonate.android.ui.player.PlayerExpansion
import org.resonate.android.ui.player.PlayerPresses
import org.resonate.android.ui.player.Playing
import org.resonate.android.ui.player.QueueContent
import org.resonate.android.ui.player.QueuePresses
import org.resonate.android.ui.player.QueueView
import org.resonate.android.ui.player.SignalPathContent
import org.resonate.android.ui.player.SignalPathState
import org.resonate.android.ui.player.SpeedContent
import org.resonate.android.ui.player.SpeedPresses
import org.resonate.android.ui.player.ZonesContent
import org.resonate.android.ui.player.ZonesPresses
import org.resonate.android.ui.player.ZonesState
import org.resonate.android.ui.search.LibraryScope
import org.resonate.android.ui.search.LibraryShown
import org.resonate.android.ui.search.OnlineView
import org.resonate.android.ui.search.SearchPage
import org.resonate.android.ui.search.SearchPresses
import org.resonate.android.ui.search.SearchState
import org.resonate.android.ui.settings.AppearancePage
import org.resonate.android.ui.settings.AppearancePresses
import org.resonate.android.ui.settings.OutputPage
import org.resonate.android.ui.settings.OutputPresses
import org.resonate.android.ui.settings.OutputState
import org.resonate.android.ui.settings.PlaybackPage
import org.resonate.android.ui.settings.PlaybackPresses
import org.resonate.android.ui.settings.ProcessingPage
import org.resonate.android.ui.settings.ProcessingPresses
import org.resonate.android.ui.settings.SettingsPage
import org.resonate.android.ui.settings.SettingsPresses
import org.resonate.android.ui.settings.SettingsState
import org.resonate.android.ui.theme.LocalDarkTheme
import org.resonate.android.ui.theme.LocalSchemeWork
import org.resonate.android.ui.theme.ResonateTheme
import org.resonate.android.ui.together.PartyPage
import org.resonate.android.ui.together.PartyPresses
import org.resonate.android.ui.tools.LyricsPane
import org.resonate.android.ui.tools.LyricsPresses
import org.resonate.android.ui.tools.SingingAlong
import org.resonate.android.words

@Composable
fun Staged(scene: LabScene, dark: Boolean, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val spoken = remember(context, scene.language) { context.speaking(scene.language) }
    CompositionLocalProvider(
        LocalContext provides spoken,
        LocalConfiguration provides spoken.resources.configuration,
        LocalResources provides spoken.resources,
        LocalProvidableLocaleList provides ScriptLocales(scene.language),
        LocalLayoutDirection provides
            if (scene.rightToLeft) LayoutDirection.Rtl else LayoutDirection.Ltr,
        LocalHeldCovers provides scene.covers,
        LocalSchemeWork provides EmptyCoroutineContext,
        LocalSheets provides remember { Sheets(SnackbarHostState()) },
        LocalNavigator provides rememberNavigator(),
    ) {
        ResonateTheme(
            Appearance(mode = if (dark) ThemeMode.DARK else ThemeMode.LIGHT, accent = Accent.MAUVE),
            content,
        )
    }
}

private fun Context.speaking(language: String): Context {
    val locale = Locale.forLanguageTag(language)
    val configuration =
        Configuration(resources.configuration).apply {
            setLocales(LocaleList(locale))
            setLayoutDirection(locale)
        }
    return createConfigurationContext(configuration)
}

@Composable
fun NowPlayingOnStage(scene: LabScene, showLyrics: Boolean = false) {
    val queue = scene.queue
    val track = queue?.current
    val scope = rememberCoroutineScope()
    val expansion = remember(scope) { PlayerExpansion(scope, opened = true) }
    val position = remember(queue) { mutableLongStateOf(queue?.positionMs ?: 0L) }
    NowPlayingScreen(
        NowPlayingState(
            playing = queue?.let { playingOf(it, track) },
            next = queue?.next,
            appearance = Appearance(),
            sleepRemainingMs = null,
            zoneShown = null,
            favouriteAllowed = track != null,
        ),
        position = position,
        presses = Unpressed,
        expansion = expansion,
        lyrics = { _, slot ->
            scene.lyrics?.let { LyricsPane(it, SingingAlong(chosen = false, refused = null), Unpressed, slot) }
        },
        servedDownload = {},
        showLyricsInitially = showLyrics,
        sheetsOver = {},
    )
}

@Composable
fun MiniPlayerOnStage(scene: LabScene) {
    Box(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface),
        contentAlignment = Alignment.BottomCenter,
    ) {
        StagedMiniPlayer(scene)
    }
}

@Composable
private fun StagedMiniPlayer(scene: LabScene) {
    val queue = requireNotNull(scene.queue)
    val track = requireNotNull(queue.current)
    val position = remember(queue) { mutableLongStateOf(queue.positionMs) }
    MiniPlayerCapsule(
        MiniPlayerState(track, queue.playing, track.durationMs.toLong(), showProgress = true),
        position,
        Unpressed,
    )
}

@Composable
fun BannersOnStage(scene: LabScene) =
    AppShell(
        root = Screen.Library,
        select = {},
        footer = {
            BannerStack(
                BannersState(
                    scanning = false,
                    activity = null,
                    noticeShown = true,
                    notice = scene.failure,
                ),
                Unpressed,
            )
            StagedMiniPlayer(scene)
        },
    ) {
        LibraryOnStage(scene)
    }

@Composable
fun PartyOnStage(scene: LabScene) = PartyPage(scene.party, Unpressed, invitation = {})

private fun playingOf(queue: LabQueue, track: Track?) =
    Playing(
        track = track,
        transport = if (queue.playing) Transport.PLAYING else Transport.PAUSED,
        durationMs = track?.durationMs?.toLong() ?: 0L,
        volume = 1f,
        shuffle = false,
        repeat = Repeat.OFF,
        sleep = null,
        queueIndex = queue.row,
    )

@Composable
fun LibraryOnStage(scene: LabScene, shelf: LibraryShelf = LibraryShelf.SONGS) {
    val pager = rememberPagerState(initialPage = shelf.ordinal) { LibraryShelf.entries.size }
    val selection = rememberSelection<ULong>()
    val playing = scene.queue?.current?.id
    LibraryPage(
        LibraryState(ready = true, empty = scene.library.isEmpty(), unread = false),
        pager,
        Unpressed,
        selectionBar = null,
    ) { shown, padding ->
        when (shown) {
            LibraryShelf.SONGS ->
                SongsShelf(scene.library, UNFILTERED, playing, padding, selection, Unpressed, scene.songs)
            LibraryShelf.ALBUMS ->
                AlbumsShelf(
                    AlbumsState(Loaded.Ready(scene.albums), CollectionOrder.ALPHABETICAL, scene.albumCount),
                    padding,
                    Unpressed,
                )
            LibraryShelf.ARTISTS ->
                ArtistsShelf(
                    ArtistsState(Loaded.Ready(scene.artists), CollectionOrder.ALPHABETICAL, scene.artistCount),
                    padding,
                    Unpressed,
                )
            LibraryShelf.PLAYLISTS ->
                PlaylistsShelf(
                    PlaylistsState(
                        playlists = scene.playlists,
                        favourites = scene.favourites,
                        sharedLists = emptyList(),
                        party = null,
                    ),
                    padding,
                    Unpressed,
                )
        }
    }
}

@Composable
fun AlbumsOnStage(scene: LabScene) = LibraryOnStage(scene, LibraryShelf.ALBUMS)

@Composable
fun ArtistsOnStage(scene: LabScene) = LibraryOnStage(scene, LibraryShelf.ARTISTS)

@Composable
fun PlaylistsOnStage(scene: LabScene) = LibraryOnStage(scene, LibraryShelf.PLAYLISTS)

@Composable
fun AlbumOnStage(scene: LabScene) = AlbumScreen(requireNotNull(scene.collectionPages).album, Unpressed)

@Composable
fun ArtistOnStage(scene: LabScene) = ArtistScreen(requireNotNull(scene.collectionPages).artist, Unpressed)

@Composable
fun PlaylistOnStage(scene: LabScene) = PlaylistScreen(requireNotNull(scene.collectionPages).playlist, Unpressed)

val COLLECTION_PAGE_SCENES = listOf("hebrew-rtl", "long-titles", "huge-library")

val SETTINGS_SCENES = listOf("hebrew-rtl", "offline")

val BANNER_SCENES = listOf("errors", "offline")

val PARTY_SCENES = listOf("party-guest", "empty")

private const val STAGED_VERSION = "1.0.0"
private const val STAGED_ROOM_RESPONSE = "Living room.wav"
private const val STAGED_CALIBRATION = "Desk microphone.txt"
private const val STAGED_HEADPHONE_SEARCH = "Aurora"

private val stagedMeasuredHeadphones =
    listOf("Aurora 600", "Aurora 660 S", "Aurora Open").map {
        AutoEqDevice(id = it, name = "$it — Lab Measurer")
    }

private val stagedStanding =
    TestStanding(
        planned = 16u,
        answered = 5u,
        right = 4u,
        finished = false,
        chancePercent = 18.75,
        significant = false,
        verdicts = listOf(true, true, false, true, true),
        levels = TestLevels.Alike,
        heard = TestArm.A,
    )

@Composable
fun SettingsOnStage(scene: LabScene) =
    SettingsPage(
        SettingsState(
            online = scene.online,
            explore = true,
            appearance = stagedAppearance(),
            serving = false,
            preferences = scene.preferences,
            route = stagedDac().route,
            bound = emptyList(),
            checksForUpdates = true,
            asksForUpdates = true,
            newerRelease = null,
            notifications = false,
            version = STAGED_VERSION,
        ),
        Unpressed,
    )

@Composable
fun AppearanceOnStage() = AppearancePage(stagedAppearance(), Unpressed)

@Composable
fun PlaybackOnStage(scene: LabScene) = PlaybackPage(scene.preferences, Unpressed)

@Composable
fun ProcessingOnStage(scene: LabScene) = ProcessingPage(scene.preferences, Unpressed)

@Composable
fun OutputOnStage(scene: LabScene) {
    val dac = stagedDac()
    OutputPage(
        OutputState(
            outputs = listOf(stagedSpeaker(), dac, stagedHeadphones()),
            selected = dac.id,
            actual = dac.id,
            clamped = 0uL,
            stream = stagedStream(scene),
            followsSongRate = true,
            catalogShared = false,
            catalogName = "Resonate",
            route = dac.route,
            setups = OutputSetupsHeld(listOf("Late night"), "Late night"),
            preferences = scene.preferences,
        ),
        Unpressed,
    )
}

@Composable
fun EqualiserOnStage(scene: LabScene) {
    val dac = requireNotNull(stagedDac().route)
    val headphones = requireNotNull(stagedHeadphones().route)
    val equaliser = scene.equaliser
    EqualiserPage(
        EqualiserState(
            info =
                EqualiserInfo(
                    EqualiserBounds.of(equaliser.limits),
                    equaliser.frequencies,
                    equaliser.presets,
                ),
            curve = equaliser.shown.curve,
            enabled = true,
            response = equaliser.response,
            route = dac,
            bound = listOf(dac, headphones),
            room = stagedRoom(scene),
        ),
        Unpressed,
    )
}

@Composable
fun HeadphoneCorrectionOnStage(scene: LabScene) =
    HeadphoneCorrectionPage(
        CorrectionState(
            query = if (scene.online) STAGED_HEADPHONE_SEARCH else "",
            results = if (scene.online) stagedMeasuredHeadphones else emptyList(),
            busy = false,
            online = scene.online,
            searched = scene.online,
            current = CurrentCurve(scene.equaliser.shown.curve.name, enabled = true),
            profileName = "",
            profileText = "",
        ),
        Unpressed,
    )

@Composable
fun OutputCurvesOnStage() {
    val dac = requireNotNull(stagedDac().route)
    val others = listOf(stagedHeadphones(), stagedSpeaker()).map { requireNotNull(it.route) }
    OutputCurvesPage(OutputCurvesState(route = dac, bound = listOf(dac) + others), Unpressed)
}

@Composable
fun ListeningTestOnStage(scene: LabScene) = ListeningOnStage(scene, run = null)

@Composable
fun ListeningRunOnStage(scene: LabScene) =
    ListeningOnStage(scene, run = RunningTest(stagedStanding, Testing.Resampling))

@Composable
private fun ListeningOnStage(scene: LabScene, run: RunningTest?) =
    ListeningTestPage(
        ListeningPageState(
            lengths = scene.listeningTest.lengths,
            run = run,
            beginning = false,
            testing = Testing.Resampling,
            against = scene.listeningTest.resampling,
        ),
        Unpressed,
    )

@Composable
fun MeasurementOnStage(scene: LabScene) =
    MeasurementPage(
        MeasurementView.of(scene.measurementOffers)
            .calibratedBy(Calibration(STAGED_CALIBRATION, ByteArray(0))),
        Unpressed,
    )

@Composable
fun RoomCorrectionOnStage(scene: LabScene) =
    RoomCorrectionPage(
        RoomCorrectionPageState(stagedRoom(scene), scene.speakerLimits),
        Unpressed,
    )

private fun stagedRoom(scene: LabScene) =
    RoomView(
        on = true,
        name = STAGED_ROOM_RESPONSE,
        kept = RoomCorrection(channels = 2u, rate = 48_000u, lengthMs = 400uL),
        reading = false,
        angle = scene.speakerLimits.angleStandardDegrees.toInt(),
        elevation = 0,
        yaw = 0,
    )

@Composable
private fun stagedAppearance() =
    Appearance(
        mode = if (LocalDarkTheme.current) ThemeMode.DARK else ThemeMode.LIGHT,
        accent = Accent.MAUVE,
    )

private fun stagedStream(scene: LabScene) =
    OutputStream(
        OutputFormat(
            scene.queue?.current?.rate ?: 44_100u,
            OutputEncoding.PCM32,
            2u,
        ),
        OutputPath.BIT_PERFECT,
    )

@Composable
private fun stagedSpeaker() =
    stagedOutput(
        id = 2,
        type = AudioDeviceInfo.TYPE_BUILTIN_SPEAKER,
        name = "Lab Phone",
        rates = listOf(48_000),
        encodings = listOf(AudioFormat.ENCODING_PCM_16BIT),
    )

@Composable
private fun stagedDac() =
    stagedOutput(
        id = 7,
        type = AudioDeviceInfo.TYPE_USB_DEVICE,
        name = "Desk DAC",
        rates = listOf(44_100, 48_000, 96_000, 192_000),
        encodings =
            listOf(
                AudioFormat.ENCODING_PCM_16BIT,
                AudioFormat.ENCODING_PCM_24BIT_PACKED,
                AudioFormat.ENCODING_PCM_32BIT,
            ),
    )

@Composable
private fun stagedHeadphones() =
    stagedOutput(
        id = 9,
        type = AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
        name = "Kitchen Headphones",
        rates = listOf(44_100, 48_000),
        encodings = listOf(AudioFormat.ENCODING_PCM_16BIT),
    )

@Composable
private fun stagedOutput(
    id: Int,
    type: Int,
    name: String,
    rates: List<Int>,
    encodings: List<Int>,
): AudioOutput {
    val kind = outputKind(words(), type)
    return AudioOutput(
        id,
        name,
        kind,
        rates,
        listOf(2),
        encodings,
        outputRouteOf(type, "", name, outputName(type, kind, name)),
        type,
    )
}

@Composable
private fun SheetStage(content: @Composable () -> Unit) {
    Surface(
        modifier = Modifier.fillMaxSize(),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                BottomSheetDefaults.DragHandle()
            }
            content()
        }
    }
}

private fun queueViewOf(queue: LabQueue?): QueueView {
    if (queue == null) return QueueView(emptyList(), null, emptyList(), emptyList())
    val row = queue.row.coerceIn(0, queue.tracks.size)
    return QueueView(
        history = queue.tracks.subList(0, row),
        current = queue.tracks.getOrNull(row),
        upNext = if (row + 1 < queue.tracks.size) queue.tracks.subList(row + 1, queue.tracks.size) else emptyList(),
        handoffs = emptyList(),
        first = 0,
        total = queue.tracks.size,
    )
}

@Composable
fun QueueOnStage(scene: LabScene) {
    SheetStage { QueueContent(queueViewOf(scene.queue), Unpressed, Modifier.fillMaxSize()) }
}

@Composable
fun ZonesOnStage(scene: LabScene) {
    SheetStage {
        ZonesContent(
            ZonesState(zones = scene.zones, outputs = listOf(stagedDac()), hasQueue = scene.queue != null),
            Unpressed,
            Modifier.fillMaxSize(),
        )
    }
}

@Composable
fun SpeedOnStage(scene: LabScene) {
    SheetStage { SpeedContent(scene.speed, Unpressed, Modifier.fillMaxSize()) }
}

@Composable
fun MarksOnStage(scene: LabScene) {
    val track = scene.queue?.current
    SheetStage {
        MarksContent(
            MarksState(
                hasTrack = track != null,
                mayBookmark = track != null && !track.served,
                looped = scene.looped,
                bookmarks = scene.bookmarks,
            ),
            Unpressed,
            Modifier.fillMaxSize(),
        )
    }
}

@Composable
fun SignalPathOnStage(scene: LabScene) {
    SheetStage { SignalPathContent(SignalPathState(scene.signalPath), Modifier.fillMaxSize()) }
}

@Composable
fun HomeOnStage(scene: LabScene) {
    HomePage(
        HomeState(
            ready = true,
            empty = scene.library.isEmpty(),
            unread = false,
            refreshing = false,
            hour = STAGED_HOUR,
            played = scene.home.played,
            anyFavourite = scene.favourites > 0,
            mixes = scene.home.mixes,
            recent = scene.home.recent,
            artists = scene.home.artists,
            playlists = scene.playlists,
            heard = scene.home.heard,
            day = scene.home.day,
            zone = ZoneOffset.UTC,
        ),
        Unpressed,
    )
}

@Composable
fun SearchOnStage(scene: LabScene) {
    val answer = scene.search
    val query = answer?.query.orEmpty()
    val field = remember(query) { TextFieldState(query) }
    val listState = rememberLazyListState()
    val selection = rememberSelection<ULong>()
    SearchPage(
        SearchState(
            typed = query,
            library =
                if (answer == null) LibraryShown.Idle
                else LibraryShown.Answered(answer, asking = false),
            scope = LibraryScope.TOP,
            playing = scene.queue?.current?.id,
            recent = emptyList(),
            online = scene.online,
        ),
        field = field,
        listState = listState,
        selection = selection,
        presses = Unpressed,
    )
}

private const val STAGED_HOUR = 10

val UNFILTERED =
    TrackFilter(
        text = "",
        genre = "",
        artist = "",
        album = "",
        minimumRate = 0u,
        minimumBits = 0u,
        favourites = false,
        unplayed = false,
        played = false,
        order = TrackOrder.TITLE,
        descending = false,
    )

object Unpressed :
    PlayerPresses,
    MiniPlayerPresses,
    LyricsPresses,
    LibraryPresses,
    SongsPresses,
    AlbumsPresses,
    ArtistsPresses,
    PlaylistsPresses,
    AlbumPresses,
    ArtistPresses,
    PlaylistPresses,
    SettingsPresses,
    AppearancePresses,
    PlaybackPresses,
    ProcessingPresses,
    OutputPresses,
    QueuePresses,
    ZonesPresses,
    SpeedPresses,
    MarksPresses,
    HomePresses,
    SearchPresses,
    BannersPresses,
    PartyPresses,
    EqualiserPresses,
    CorrectionPresses,
    OutputCurvesPresses,
    ListeningPresses,
    MeasurementPresses,
    RoomCorrectionPresses {
    override fun toggle() {}

    override fun previous() {}

    override fun next() {}

    override fun seek(positionMs: Long) {}

    override fun openPlayer() {}

    override suspend fun followExpansion(fraction: Float) {}

    override fun settleExpansion(velocity: Float, dragged: Float) {}

    override fun retryLyrics() {}

    override fun singAlong(enabled: Boolean) {}

    override fun skipBy(deltaMs: Long, durationMs: Long) {}

    override fun shuffle(enabled: Boolean) {}

    override fun repeat(mode: Repeat) {}

    override fun volume(value: Float) {}

    override fun favourite(track: Track, enabled: Boolean) {}

    override fun openAlbum(track: Track) {}

    override fun openArtist(track: Track) {}

    override fun options(track: Track) {}

    override fun queue() {}

    override fun zones() {}

    override fun speed() {}

    override fun marks() {}

    override fun signalPath() {}

    override fun sleep() {}

    override fun addFolder() {}

    override fun useDownloads() {}

    override fun rescan() {}

    override fun reread() {}

    override fun party() {}

    override fun tools() {}

    override fun newPlaylist() {}

    override fun play(songs: List<Track>, index: Int) {}

    override fun playInOrder(songs: List<Track>) {}

    override fun playShuffled(songs: List<Track>) {}

    override fun refine(change: (TrackFilter) -> TrackFilter) {}

    override fun clearFilter() {}

    override fun filters() {}

    override fun retryAlbums() {}

    override fun orderAlbums(order: CollectionOrder) {}

    override fun openAlbum(album: AlbumHit) {}

    override fun retryArtists() {}

    override fun orderArtists(order: CollectionOrder) {}

    override fun openArtist(artist: ArtistHit) {}

    override fun openFavourites() {}

    override fun openParty() {}

    override fun pasteALink() {}

    override fun openPlaylist(playlist: MusicPlaylist) {}

    override fun playNext(songs: List<Track>) {}

    override fun addToQueue(songs: List<Track>) {}

    override fun songOptions(song: Track) {}

    @Composable
    override fun SelectionBar(
        tracks: List<Track>,
        onSelectAll: () -> Unit,
        onClose: () -> Unit,
        removal: SelectionRemoval?,
    ) {}

    override fun retryAlbum() {}

    override fun addToPlaylist(songs: List<Track>) {}

    override fun editAlbumTags(songs: List<Track>) {}

    override fun openAlbumArtist(name: String, artworkTrack: ULong?) {}

    override fun downloadPageSong(song: SearchSong) {}

    override fun pageSongOptions(song: SearchSong) {}

    override fun retryArtist() {}

    override fun openArtistAlbum(album: AlbumHit) {}

    override fun openUnheldRelease(release: ReleaseNotHeld) {}

    override fun openArtistLink(link: String) {}

    override fun retryPlaylist() {}

    override fun movePlaylistSong(from: Int, to: Int, revision: ULong?) {}

    override fun removePlaylistSongs(positions: List<Int>, revision: ULong?) {}

    override fun removePlaylistSong(position: Int, revision: ULong?) {}

    override fun sharePlaylist() {}

    override fun addPlaylistSongs() {}

    override fun renamePlaylist(name: String) {}

    override fun editPlaylistSearch(name: String, search: SavedSearch) {}

    override fun undoPlaylistEdit() {}

    override fun findHigherPlaylistSongs() {}

    override fun keepPlaylist(kept: Boolean) {}

    override fun fetchPlaylist(device: SyncedDevice) {}

    override fun keepPlaylistInStep(kept: Boolean) {}

    override fun forgetPlaylistLink() {}

    override fun deletePlaylist() {}

    override fun refreshPlaylistLink() {}

    override fun openSetting(screen: Screen) {}

    override fun setOnline(enabled: Boolean) {}

    override fun setExplore(enabled: Boolean) {}

    override fun allowNotifications() {}

    override fun checkForUpdates(on: Boolean) {}

    override fun openRelease(page: String) {}

    override fun dismissRelease(version: String) {}

    override fun openTour() {}

    override fun chooseMode(mode: ThemeMode) {}

    override fun chooseAccent(accent: Accent?) {}

    override fun choosePitchBlack(pitchBlack: Boolean) {}

    override fun chooseHighContrast(highContrast: Boolean) {}

    override fun chooseBackgroundStrength(strength: Float) {}

    override fun chooseNowPlayingIntensity(intensity: Float) {}

    override fun carryOver(carried: Boolean) {}

    override fun skipRepeatsTheQueue(repeats: Boolean) {}

    override fun chooseShuffle(style: ShuffleStyle) {}

    override fun spreadArtists(spread: Boolean) {}

    override fun spreadAlbums(spread: Boolean) {}

    override fun freshFirst(fresh: Boolean) {}

    override fun previousRestarts(restarts: Boolean) {}

    override fun chooseReplayGain(mode: GainMode) {}

    override fun chooseQuality(quality: ResamplingQuality) {}

    override fun chooseResamplingPhase(phase: ResamplingPhase) {}

    override fun chooseRestoration(restoration: LossyRestoration) {}

    override fun chooseCrossfeed(level: CrossfeedLevel) {}

    override fun chooseTruePeak(enabled: Boolean) {}

    override fun chooseDsdLikePcm(enabled: Boolean) {}

    override fun chooseBuffer(ms: Int) {}

    override fun refreshOutputs() {}

    override fun selectOutput(id: Int) {}

    override fun followSongRate(follows: Boolean) {}

    override fun chooseChannelFold(fold: ChannelFold) {}

    override fun shareCatalog(on: Boolean) {}

    override fun nameCatalog(typed: String) {}

    override fun chooseOutputSetup(name: String?) {}

    override fun saveOutputSetup(name: String) {}

    override fun renameOutputSetup(from: String, to: String) {}

    override fun forgetOutputSetup(name: String) {}

    override fun jump(row: Int) {}

    override fun move(from: Int, to: Int) {}

    override fun remove(track: Track) {}

    override fun removeAll(tracks: List<Track>) {}

    override fun clear() {}

    override fun widen(earlier: Boolean) {}

    override fun saveAsPlaylist(name: String) {}

    override fun continueFrom(handoff: HandedOff) {}

    override fun browseSongs() {}

    override fun showZone(id: UInt) {}

    override fun handOverTo(id: UInt) {}

    override fun renameZone(id: UInt, name: String) {}

    override fun removeZone(id: UInt) {}

    override fun playZoneOn(id: UInt, renderer: String?) {}

    override fun addZone(name: String, output: AudioOutput) {}

    override fun lookForRenderers(enabled: Boolean) {}

    override fun addRendererAddress(address: String) {}

    override fun forgetRendererAddress(address: String) {}

    override fun addReceiverAddress(address: String) {}

    override fun forgetReceiverAddress(address: String) {}

    override fun learnRenderer(node: String) {}

    override fun forgetRendererLearnt(node: String) {}

    override fun chooseSpeed(rate: Double) {}

    override fun pitchFollowsSpeed(follows: Boolean) {}

    override fun loopFromHere() {}

    override fun loopToHere() {}

    override fun nudgeLoop(side: LoopSide, nudge: LoopNudge) {}

    override fun clearLoop() {}

    override fun bookmarkHere() {}

    override fun jumpToBookmark(bookmark: Bookmark) {}

    override fun renameBookmark(bookmark: Bookmark, name: String?) {}

    override fun forgetBookmark(bookmark: Bookmark) {}

    override fun pull() {}

    override fun open(screen: Screen) {}

    override fun showLibrary(opening: LibraryOpening) {}

    override fun playMix(list: SuggestedList) {}

    override fun playAlbum(album: AlbumHit) {}

    override fun createPlaylist() {}

    override fun wantRelease(release: NewReleaseFound) {}

    override fun dismissRelease(release: NewReleaseFound) {}

    override fun clearSearch() {}

    override fun submitSearch() {}

    override fun listen() {}

    override fun search(query: String) {}

    override fun forgetSearch(query: String) {}

    override fun forgetAllSearches() {}

    override fun turnOnline() {}

    override fun retryLibrary() {}

    override fun chooseScope(scope: LibraryScope) {}

    override fun playSearch(songs: List<Track>, index: Int) {}

    override fun moreSearchSongs() {}

    override fun saveSearch(name: String, search: SavedSearch) {}

    override fun openSearchAlbum(album: AlbumHit) {}

    override fun openSearchArtist(artist: ArtistHit) {}

    override fun openBrowse(screen: Screen) {}

    override fun joinInvitation(link: String) {}

    override fun retryOnline() {}

    override fun openOnline(view: OnlineView) {}

    override fun actOnline(song: SearchSong) {}

    override fun dismissNotice() {}

    override fun beginListeningParty() {}

    override fun pasteAPartyLink() {}

    override fun sayAtTheParty(words: String) {}

    override fun reactAtTheParty(reaction: PartyReactionKind) {}

    override fun makePartyHost(person: ByteArray) {}

    override fun removeFromParty(person: ByteArray) {}

    override fun passOverPartyRequest(request: ByteArray) {}

    override fun playPartyRequestNext(request: ByteArray) {}

    override fun leaveTheParty() {}

    override fun enableEqualiser(enabled: Boolean) {}

    override fun bindCurveToOutput(bound: Boolean) {}

    override fun holdCurve(curve: EqualiserCurve) {}

    override fun releaseCurve() {}

    override fun commitCurve(curve: EqualiserCurve) {}

    override fun choosePreset(preset: EqualiserPreset) {}

    override fun fitPreampTo(curve: EqualiserCurve) {}

    override fun resetCurve() {}

    override fun typeCorrectionSearch(text: String) {}

    override fun submitCorrectionSearch() {}

    override fun applyCorrection(device: AutoEqDevice) {}

    override fun nameProfile(name: String) {}

    override fun typeProfile(text: String) {}

    override fun importTypedProfile() {}

    override fun forgetCurveFor(route: OutputRoute) {}

    override fun chooseTested(tested: Testing) {}

    override fun chooseAgainst(setting: TestedSetting) {}

    override fun beginListening(trials: UInt) {}

    override fun hearArm(hear: TestHear) {}

    override fun sayArm(arm: TestArm) {}

    override fun endListening() {}

    override fun aimAtTarget(name: String) {}

    override fun pickTargetFile() {}

    override fun pickMeasurementFile() {}

    override fun pickCalibrationFile() {}

    override fun forgetCalibrationFile() {}

    override fun startMeasuring() {}

    override fun stopMeasuring() {}

    override fun openMicrophoneSettings() {}

    override fun turnRoomCorrection(on: Boolean) {}

    override fun chooseRoomResponse() {}

    override fun pickLeftResponse() {}

    override fun pickRightResponse() {}

    override fun cancelResponsePair() {}

    override fun forgetRoomResponse() {}

    override fun speakerAngle(degrees: Int) {}

    override fun speakerElevation(degrees: Int) {}

    override fun headYaw(degrees: Int) {}
}
