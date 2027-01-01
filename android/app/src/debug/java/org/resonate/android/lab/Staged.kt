package org.resonate.android.lab

import android.content.Context
import android.content.res.Configuration
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.net.Uri
import android.os.LocaleList
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalProvidableLocaleList
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.text.intl.LocaleList as ScriptLocales
import androidx.compose.ui.unit.LayoutDirection
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.util.Locale
import kotlin.coroutines.EmptyCoroutineContext
import org.resonate.android.Accent
import org.resonate.android.ServiceRole
import org.resonate.android.nativecore.SuggestedBy
import org.resonate.android.Appearance
import org.resonate.android.AudioOutput
import org.resonate.android.KeptAccount
import org.resonate.android.MusicFolder
import org.resonate.android.OutputRoute
import org.resonate.android.ProviderAccountBook
import org.resonate.android.RecompressTo
import org.resonate.android.RoomView
import org.resonate.android.SpotifyAccount
import org.resonate.android.ThemeMode
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.AnalysisReport
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.AutoEqDevice
import org.resonate.android.nativecore.Bookmark
import org.resonate.android.nativecore.ChannelFold
import org.resonate.android.nativecore.Polarity
import org.resonate.android.nativecore.CollectionOrder
import org.resonate.android.nativecore.CrossfeedLevel
import org.resonate.android.nativecore.DevicePlatform
import org.resonate.android.nativecore.DownloadAccount
import org.resonate.android.nativecore.EnrichmentStatus
import org.resonate.android.nativecore.EnrichmentStop
import org.resonate.android.nativecore.EqualiserCurve
import org.resonate.android.nativecore.EqualiserPreset
import org.resonate.android.nativecore.ExplorePlaylistsFeed
import org.resonate.android.nativecore.FiledSong
import org.resonate.android.nativecore.GainMode
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.IdenticalSongs
import org.resonate.android.nativecore.KeptHistory
import org.resonate.android.nativecore.LoopNudge
import org.resonate.android.nativecore.LoopSide
import org.resonate.android.nativecore.LossyRestoration
import org.resonate.android.nativecore.LyricNudge
import org.resonate.android.nativecore.LyricsStanding
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.MusicProvider
import org.resonate.android.nativecore.MusicbrainzCopy
import org.resonate.android.nativecore.MusicbrainzCopyStanding
import org.resonate.android.nativecore.NewReleaseFound
import org.resonate.android.nativecore.OutputEncoding
import org.resonate.android.nativecore.OutputFormat
import org.resonate.android.nativecore.OutputPath
import org.resonate.android.nativecore.OutputSetupsHeld
import org.resonate.android.nativecore.OutputStream
import org.resonate.android.nativecore.PartyReactionKind
import org.resonate.android.nativecore.ProfileFollowed
import org.resonate.android.nativecore.ReleaseNotHeld
import org.resonate.android.nativecore.RemoteControl
import org.resonate.android.nativecore.ResamplingPhase
import org.resonate.android.nativecore.ResamplingQuality
import org.resonate.android.nativecore.RoomCorrection
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.ScrobbleAccount
import org.resonate.android.nativecore.ScrobbleService
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.ServedAlbum
import org.resonate.android.nativecore.ServedArtist
import org.resonate.android.nativecore.ServedFound
import org.resonate.android.nativecore.ServedService
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.nativecore.ShuffleStyle
import org.resonate.android.nativecore.SongFeel
import org.resonate.android.nativecore.SuggestedList
import org.resonate.android.nativecore.SyncConfig
import org.resonate.android.nativecore.SyncControl
import org.resonate.android.nativecore.SyncStanding
import org.resonate.android.nativecore.SyncStatus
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
import org.resonate.android.nativecore.WantedSong
import org.resonate.android.outputKind
import org.resonate.android.outputName
import org.resonate.android.outputRouteOf
import org.resonate.android.served
import org.resonate.android.ui.AppShell
import org.resonate.android.ui.Repeat
import org.resonate.android.ui.SyncActivity
import org.resonate.android.ui.components.BannerStack
import org.resonate.android.ui.components.BannersPresses
import org.resonate.android.ui.components.BannersState
import org.resonate.android.ui.components.Calm
import org.resonate.android.ui.components.LocalHeldCovers
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.PlaylistCover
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
import org.resonate.android.ui.home.HeardAlbum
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
import org.resonate.android.ui.library.ExplorePlaylistPresses
import org.resonate.android.ui.library.FavouritesCover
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
import org.resonate.android.ui.library.SongCollectionPage
import org.resonate.android.ui.library.SongCollectionPresses
import org.resonate.android.ui.library.SongsPresses
import org.resonate.android.ui.library.SongsShelf
import org.resonate.android.ui.library.favouritesState
import org.resonate.android.ui.library.suggestedState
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
import org.resonate.android.ui.search.OnlineResultsPresses
import org.resonate.android.ui.search.Beyond
import org.resonate.android.ui.search.OnlineView
import org.resonate.android.ui.search.SearchPage
import org.resonate.android.ui.search.SearchPresses
import org.resonate.android.ui.search.SearchState
import org.resonate.android.ui.search.WantedPage
import org.resonate.android.ui.search.WantedPresses
import org.resonate.android.ui.search.WantedState
import org.resonate.android.ui.server.ServedPagePresses
import org.resonate.android.ui.server.ServerPage
import org.resonate.android.ui.server.ServerPageState
import org.resonate.android.ui.server.RadioPresses
import org.resonate.android.ui.server.ServerPresses
import org.resonate.android.ui.server.StationPresses
import org.resonate.android.ui.search.OnlineKind
import org.resonate.android.ui.settings.AppleMusicPresses
import org.resonate.android.ui.settings.SearchingPresses
import org.resonate.android.ui.welcome.MainService
import org.resonate.android.ServiceUse
import org.resonate.android.nativecore.Station
import org.resonate.android.ui.settings.AppearancePage
import org.resonate.android.ui.settings.AppearancePresses
import org.resonate.android.ui.settings.DrivenPresses
import org.resonate.android.ui.settings.FoldersPage
import org.resonate.android.ui.settings.FoldersPresses
import org.resonate.android.ui.settings.FoldersState
import org.resonate.android.ui.settings.IdenticalSongsPage
import org.resonate.android.ui.settings.IdenticalSongsPresses
import org.resonate.android.ui.settings.IdenticalSongsState
import org.resonate.android.ui.settings.IdenticalState
import org.resonate.android.ui.settings.LibraryToolsPage
import org.resonate.android.ui.settings.LibraryToolsPresses
import org.resonate.android.ui.settings.LibraryToolsState
import org.resonate.android.ui.settings.Listening
import org.resonate.android.ui.settings.MusicbrainzCopyPage
import org.resonate.android.ui.settings.MusicbrainzCopyPageState
import org.resonate.android.ui.settings.MusicbrainzCopyPresses
import org.resonate.android.ui.settings.OrganisePage
import org.resonate.android.ui.settings.OrganisePageState
import org.resonate.android.ui.settings.OrganisePresses
import org.resonate.android.ui.settings.OutputPage
import org.resonate.android.ui.settings.OutputPresses
import org.resonate.android.ui.settings.OutputState
import org.resonate.android.ui.settings.Period
import org.resonate.android.ui.settings.Planned
import org.resonate.android.ui.settings.PlaybackPage
import org.resonate.android.ui.settings.PlaybackPresses
import org.resonate.android.ui.settings.ProcessingPage
import org.resonate.android.ui.settings.ProcessingPresses
import org.resonate.android.ui.settings.ProviderAccountPage
import org.resonate.android.ui.settings.ProviderAccountPresses
import org.resonate.android.ui.settings.ProviderAccountState
import org.resonate.android.ui.settings.ProviderField
import org.resonate.android.ui.settings.ProvidersPage
import org.resonate.android.ui.settings.ProvidersPresses
import org.resonate.android.ui.settings.ProvidersState
import org.resonate.android.ui.settings.ScrobbleDraft
import org.resonate.android.ui.settings.ScrobblingPage
import org.resonate.android.ui.settings.ScrobblingPresses
import org.resonate.android.ui.settings.ScrobblingState
import org.resonate.android.ui.settings.SettingsPage
import org.resonate.android.ui.settings.SettingsPresses
import org.resonate.android.ui.settings.SettingsState
import org.resonate.android.ui.settings.SpotifyPage
import org.resonate.android.ui.settings.SpotifyPresses
import org.resonate.android.ui.settings.SpotifyState
import org.resonate.android.ui.settings.StatisticsPage
import org.resonate.android.ui.settings.StatisticsPageState
import org.resonate.android.ui.settings.StatisticsPresses
import org.resonate.android.ui.settings.StatisticsState
import org.resonate.android.ui.settings.StoragePage
import org.resonate.android.ui.settings.StoragePageState
import org.resonate.android.ui.settings.StoragePresses
import org.resonate.android.ui.settings.StorageView
import org.resonate.android.ui.settings.SuggestionsPage
import org.resonate.android.ui.settings.SuggestionsPresses
import org.resonate.android.ui.settings.SuggestionsState
import org.resonate.android.ui.settings.SyncPage
import org.resonate.android.ui.settings.SyncPageState
import org.resonate.android.ui.settings.SyncPresses
import org.resonate.android.ui.settings.mayDrive
import org.resonate.android.ui.settings.rankedBy
import org.resonate.android.ui.theme.LocalDarkTheme
import org.resonate.android.ui.theme.LocalSchemeWork
import org.resonate.android.ui.theme.ResonateTheme
import org.resonate.android.ui.together.PartyPage
import org.resonate.android.ui.together.PartyPresses
import org.resonate.android.ui.tools.AnalysisPage
import org.resonate.android.ui.tools.AnalysisPresses
import org.resonate.android.ui.tools.AnalysisState
import org.resonate.android.ui.tools.DetailsPage
import org.resonate.android.ui.tools.DetailsPresses
import org.resonate.android.ui.tools.DetailsState
import org.resonate.android.ui.tools.InspectorState
import org.resonate.android.ui.tools.LyricsPane
import org.resonate.android.ui.tools.SingingAlong
import org.resonate.android.ui.tools.SongLyricsPresses
import org.resonate.android.ui.tools.VisualizerFrame
import org.resonate.android.ui.tools.VisualizerPage
import org.resonate.android.ui.tools.VisualizerPresses
import org.resonate.android.ui.tools.VisualizerState
import org.resonate.android.ui.welcome.AccountPage
import org.resonate.android.ui.welcome.AccountsHeld
import org.resonate.android.ui.welcome.WelcomePage
import org.resonate.android.ui.welcome.WelcomePresses
import org.resonate.android.ui.welcome.WelcomeState
import org.resonate.android.ui.welcome.WelcomeStep
import org.resonate.android.ui.wrapped.WrappedPage
import org.resonate.android.ui.wrapped.WrappedPresses
import org.resonate.android.ui.wrapped.WrappedState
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

internal fun Context.speaking(language: String): Context {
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
fun BannersOnStage(
    scene: LabScene,
    scanning: Boolean = false,
    activity: SyncActivity? = null,
) =
    AppShell(
        root = Screen.Library,
        select = {},
        footer = {
            BannerStack(
                BannersState(
                    scanning = scanning,
                    activity = activity,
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

internal fun playingOf(queue: LabQueue, track: Track?) =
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

val WANTED_SCENES = SETTINGS_SCENES + "long-titles"

val BANNER_SCENES = listOf("errors", "offline")

val PARTY_SCENES = listOf("party-guest", "empty")

private const val STAGED_VERSION = "1.0.0"
private const val STAGED_ROOM_RESPONSE = "Living room.wav"
private const val STAGED_CALIBRATION = "Desk microphone.txt"
private const val STAGED_HEADPHONE_SEARCH = "Aurora"
private const val STAGED_WRAPPED_YEAR = 2026L
private const val STAGED_DUMP = "20261130-002111"
private const val STAGED_SERVER = "https://music.example"
private const val STAGED_SYNC_SERVER = "https://sync.example"
private const val STAGED_SYNC_CODE = "7KQ2M-X4HRT-9WPLD-C3NVB-6YFGA-8JSEZ"
private const val STAGED_SPOTIFY_REDIRECT = "http://127.0.0.1:43879/spotify"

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
            suggestedBy = SuggestedBy.RESONATE,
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
fun HomeOnStage(scene: LabScene, withReleasesAndDevices: Boolean = false) {
    HomePage(
        HomeState(
            ready = true,
            empty = scene.library.isEmpty(),
            unread = false,
            refreshing = false,
            hour = STAGED_HOUR,
            played = scene.home.played,
            mixes = scene.home.mixes,
            recent = scene.home.recent,
            artists = scene.home.artists,
            playlists = scene.playlists,
            heard = scene.home.heard,
            day = scene.home.day,
            zone = ZoneOffset.UTC,
            newReleases = if (withReleasesAndDevices) stagedNewReleases(scene) else emptyList(),
            devices = if (withReleasesAndDevices) stagedSyncStatus(scene).devices.filter(::mayDrive) else emptyList(),
            handoffs = if (withReleasesAndDevices) stagedHandoffs() else emptyList(),
            loaded = scene.queue?.current,
            sounding = scene.queue?.playing == true,
        ),
        Unpressed,
    )
}

@Composable
fun SearchOnStage(
    scene: LabScene,
    scope: LibraryScope = LibraryScope.TOP,
    beyond: Beyond? = null,
    onlineContent: (@Composable (PaddingValues) -> Unit)? = null,
) {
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
            scope = scope,
            playing = scene.queue?.current?.id,
            recent = emptyList(),
            online = beyond != null || scene.online,
            beyond = beyond,
            services = listOf(stagedAppleMusic()),
            onlinePage = onlineContent != null,
        ),
        field = field,
        listState = listState,
        selection = selection,
        presses = Unpressed,
        onlineContent = onlineContent ?: {},
    )
}

private fun stagedMusicFolders() =
    listOf(
        stagedFolder("Music", readable = true, writable = true),
        stagedFolder("Vinyl rips", readable = true, writable = false),
        stagedFolder("Memory card", readable = false, writable = false),
    )

private fun stagedFolder(name: String, readable: Boolean, writable: Boolean) =
    MusicFolder(Uri.parse("content://lab/tree/${Uri.encode(name)}"), name, readable, writable)

@Composable
fun FoldersOnStage(scene: LabScene) =
    FoldersPage(
        FoldersState(
            folders = if (scene.online) stagedMusicFolders() else emptyList(),
            scanning = false,
        ),
        Unpressed,
    )

@Composable
fun LibraryToolsOnStage(scene: LabScene) =
    LibraryToolsPage(
        LibraryToolsState(
            online = scene.online,
            automatic = true,
            unmeteredOnly = true,
            enrichOnMetered = false,
            newReleases = true,
            status = stagedEnrichment(scene).takeIf { scene.online },
            coversAskedAgain = null,
            recognitionKey = "",
            auddToken = "",
            rememberSearches = true,
            tellsFindings = false,
            scanning = false,
            songs = scene.songs,
            filesMayBePutBack = false,
            organising = false,
            tagsUndoable = true,
            profilesFollowed =
                listOf(ProfileFollowed("https://deezer.example/profile/1", "Night drive", "Deezer")),
        ),
        Unpressed,
    )

private fun stagedEnrichment(scene: LabScene) =
    EnrichmentStatus(
        running = false,
        due = 0u,
        asked = scene.songs.toUInt(),
        matched = scene.songs.toUInt(),
        covers = scene.albumCount.toUInt(),
        portraits = scene.artistCount.toUInt(),
        lyrics = 2u,
        refused = 0u,
        stopped = EnrichmentStop.FINISHED,
    )

@Composable
fun StatisticsOnStage(scene: LabScene) {
    val statistics = scene.statistics
    val (albums, artists) = rankedBy(statistics.detail, scene.library)

    StatisticsPage(
        StatisticsPageState(
            period = Period.ALL_TIME,
            listening =
                StatisticsState.Ready(
                    Listening(Period.ALL_TIME, statistics.totals, statistics.detail, albums, artists)
                ),
            breakdown = statistics.breakdown,
            wrappedYear = STAGED_WRAPPED_YEAR,
            zone = ZoneOffset.UTC,
            locale = Locale.forLanguageTag(scene.language),
        ),
        Unpressed,
    )
}

@Composable
fun SuggestionsOnStage(scene: LabScene) =
    SuggestionsPage(
        SuggestionsState(
            loaded = Loaded.Ready(scene.suggestions),
            explore = true,
            online = scene.online,
            exploreFeed = Loaded.Ready(ExplorePlaylistsFeed(emptyList(), 0u, 0u)),
        ),
        Unpressed,
    )

@Composable
fun WantedOnStage(scene: LabScene) =
    WantedPage(
        WantedState(
            songs = if (scene.online) scene.wanted else emptyList(),
            automatic = scene.online,
            remembered = stagedMusicFolders().first().takeIf { scene.online },
            ready = true,
        ),
        Unpressed,
        downloads = {},
    )

@Composable
fun StorageOnStage(scene: LabScene) =
    StoragePage(
        StoragePageState(
            view = StorageView(songs = scene.largest, reading = false, ended = true),
            to = RecompressTo.LOSSLESS,
            run = null,
            flacs = 0,
            recompressible = { false },
            deletable = { true },
        ),
        Unpressed,
    )

@Composable
fun MusicbrainzCopyOnStage(scene: LabScene) =
    MusicbrainzCopyPage(
        MusicbrainzCopyPageState(
            config = stagedSyncConfig(scene),
            copy = stagedMusicbrainzCopy(scene),
            zone = ZoneOffset.UTC,
        ),
        Unpressed,
    )

private fun stagedMusicbrainzCopy(scene: LabScene) =
    MusicbrainzCopy(
        standing =
            if (scene.online) MusicbrainzCopyStanding.HELD else MusicbrainzCopyStanding.RECEIVING,
        dump = STAGED_DUMP.takeIf { scene.online },
        bytes = if (scene.online) 10_600_000_000uL else 0uL,
        amendedTo = 184_220uL.takeIf { scene.online },
        amendedAt =
            LocalDateTime.of(2026, 12, 12, 9, 30)
                .toEpochSecond(ZoneOffset.UTC)
                .toULong()
                .takeIf { scene.online },
        received = if (scene.online) 0uL else 4_200_000_000uL,
        of = if (scene.online) 0uL else 10_600_000_000uL,
    )

private fun stagedSubsonic() =
    DownloadAccount(
        provider = MusicProvider.SUBSONIC,
        server = STAGED_SERVER,
        user = "listener",
        password = "correct horse",
        clientId = "",
        clientSecret = "",
        refreshToken = "",
    )

private fun stagedSignedInTidal() =
    stagedEmptyAccount(MusicProvider.TIDAL).copy(clientId = "lab", refreshToken = "lab")

private fun stagedEmptyAccount(provider: MusicProvider) =
    DownloadAccount(
        provider = provider,
        server = "",
        user = "",
        password = "",
        clientId = "",
        clientSecret = "",
        refreshToken = "",
    )

@Composable
fun ProvidersOnStage(scene: LabScene) =
    ProvidersPage(
        ProvidersState(
            book =
                ProviderAccountBook(
                    if (scene.online)
                        listOf(
                            KeptAccount(1L, true, stagedSubsonic()),
                            KeptAccount(2L, true, stagedSignedInTidal()),
                        )
                    else emptyList()
                ),
            hostedServices = true,
            downloadOnMetered = false,
            ranked = stagedRanking(scene).providers,
        ),
        Unpressed,
    )

@Composable
fun ProviderAccountOnStage(scene: LabScene) {
    val adding = !scene.online
    val account =
        if (adding) stagedEmptyAccount(MusicProvider.JELLYFIN) else stagedSubsonic()

    ProviderAccountPage(
        ProviderAccountState(
            provider = account.provider,
            openedUnsaved = adding,
            adding = adding,
            draft = account,
            stored = account.takeUnless { adding },
            authorization = null,
            busy = false,
            jellyfinCode = null,
            jellyfinBusy = false,
        ),
        Unpressed,
    )
}

@Composable
fun ServerOnStage(scene: LabScene) {
    val apple = stagedAppleMusic()
    val subsonic = ServedService("subsonic", "Subsonic", favourites = true, plays = true, downloads = true)
    val monochrome = ServedService("monochrome", "Monochrome", favourites = false, plays = true, downloads = true)
    val field = rememberTextFieldState()

    ServerPage(
        ServerPageState(
            services = if (scene.online) listOf(apple, subsonic) else listOf(subsonic, monochrome),
            chosen = if (scene.online) apple else monochrome,
            firstPage =
                Loaded.Ready(
                    if (scene.online) stagedServed(scene)
                    else ServedFound(emptyList(), emptyList(), emptyList())
                ),
            found = null,
            field = field,
            typed = false,
        ),
        Unpressed,
        Unpressed,
    )
}

internal fun stagedServed(scene: LabScene) =
    ServedFound(
        artists =
            scene.artists.take(3).mapIndexed { index, artist ->
                ServedArtist("subsonic:artist/$index", artist.name, artist.albums, null)
            },
        albums =
            scene.albums.take(3).mapIndexed { index, album ->
                ServedAlbum(
                    "subsonic:album/$index",
                    album.title,
                    album.artist,
                    year = null,
                    songs = album.songs,
                    cover = null,
                )
            },
        songs = emptyList(),
    )

@Composable
fun ScrobblingOnStage(scene: LabScene) {
    val account =
        if (scene.online)
            ScrobbleAccount(
                listenbrainzToken = "1f0c6a9e-4d2b-4c51-9b7a-2e8d5c3f6a10",
                lastfmKey = "8c2e4a6b0d1f3579",
                lastfmSecret = "97531f1d0b6a4e2c",
                lastfmSession = "signed-in",
            )
        else ScrobbleAccount("", "", "", "")

    ScrobblingPage(
        ScrobblingState(
            draft = ScrobbleDraft(account),
            stored = account,
            status = null,
            online = scene.online,
            lastfmAddress = null,
            lastfmBusy = false,
            historyKept = KeptHistory.Forever,
            historyBusy = false,
            historyStatus = null,
            spans = listOf(KeptHistory.Forever, KeptHistory.Days(365u), KeptHistory.Days(30u)),
        ),
        Unpressed,
    )
}

@Composable
fun SpotifyOnStage(scene: LabScene) {
    val account =
        if (scene.online) SpotifyAccount("9b1d5e7c3a2f4860", "signed-in") else SpotifyAccount()

    SpotifyPage(
        SpotifyState(
            account = account,
            address = null,
            signingIn = false,
            reading = false,
            online = scene.online,
            clientId = account.clientId,
            redirect = STAGED_SPOTIFY_REDIRECT,
        ),
        Unpressed,
    )
}

private fun stagedSyncConfig(scene: LabScene) =
    SyncConfig(
        enabled = true,
        nearbyOnly = !scene.online,
        server = STAGED_SYNC_SERVER,
        key = STAGED_SYNC_CODE,
        device = "Pixel",
        favourites = true,
        playlists = true,
        everything = false,
        meteredAllowed = false,
        control = SyncControl.TRANSPORT,
        stun = "",
        certificate = "",
    )

internal fun stagedSyncStatus(scene: LabScene) =
    SyncStatus(
        standing = if (scene.online) SyncStanding.CONNECTED else SyncStanding.NEARBY,
        code = STAGED_SYNC_CODE,
        devices =
            listOf(
                SyncedDevice("phone", "Pixel", DevicePlatform.ANDROID, true, false, true),
                SyncedDevice("desk", "Studio desktop", DevicePlatform.LINUX, true, true, false),
                SyncedDevice("laptop", "Travel laptop", DevicePlatform.MAC_OS, false, false, false),
            ),
        moving = 0u,
        downloading = 0u,
        waiting = 0u,
        owed = 0u,
        arrivals = 0uL,
        settled = true,
        transfers = emptyList(),
    )

@Composable
fun SyncOnStage(scene: LabScene) =
    SyncPage(
        SyncPageState(
            config = stagedSyncConfig(scene),
            trouble = null,
            status = stagedSyncStatus(scene),
            chosen = null,
            folders = stagedMusicFolders().take(2),
            notice = null,
            keeping = 0,
            online = scene.online,
            askedAt = null,
            inBackground = true,
            nameForOthers = "",
            musicbrainzCopy = stagedMusicbrainzCopy(scene),
            control = scene.syncControl,
        ),
        Unpressed,
        driven = {},
    )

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
    SearchingPresses,
    AppleMusicPresses,
    RadioPresses,
    StationPresses,
    PlayerPresses,
    MiniPlayerPresses,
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
    OnlineResultsPresses,
    BannersPresses,
    PartyPresses,
    EqualiserPresses,
    CorrectionPresses,
    OutputCurvesPresses,
    ListeningPresses,
    MeasurementPresses,
    RoomCorrectionPresses,
    FoldersPresses,
    LibraryToolsPresses,
    StatisticsPresses,
    SuggestionsPresses,
    StoragePresses,
    WantedPresses,
    ProvidersPresses,
    ProviderAccountPresses,
    MusicbrainzCopyPresses,
    ServerPresses,
    ServedPagePresses,
    ScrobblingPresses,
    SpotifyPresses,
    SongCollectionPresses,
    ExplorePlaylistPresses,
    SongLyricsPresses,
    DrivenPresses,
    DetailsPresses,
    AnalysisPresses,
    VisualizerPresses,
    WelcomePresses,
    IdenticalSongsPresses,
    OrganisePresses,
    WrappedPresses,
    SyncPresses {
    override fun retry() {}

    override fun play(index: Int) {}

    override fun shuffle() {}

    override fun download(songs: List<SearchSong>) {}

    override fun retryServed() {}

    override fun openAlbum(album: ServedAlbum) {}

    override fun control(zone: UInt, control: RemoteControl, queueRevision: ULong?) {}

    override fun refreshLyrics() {}

    override fun nudgeLyrics(nudge: LyricNudge) {}

    override fun saveLyricsBeside(standing: LyricsStanding) {}

    override fun saveLyricsIntoTags() {}

    override fun back() = false

    override fun followProfile(link: String, keptInStep: Boolean) {}

    override fun open(view: OnlineView) {}

    override fun more() {}

    override fun saveAll(songs: List<SearchSong>) {}

    override fun pressSong(song: SearchSong) {}

    override fun import(name: String, songs: List<SearchSong>) {}

    override fun importLinked(link: String, name: String, songs: List<SearchSong>, keptInStep: Boolean) {}

    override fun retryCollection() {}

    override fun addCollectionToPlaylist(tracks: List<Track>) {}

    override fun keepCollection() {}

    override fun playCollection(tracks: List<Track>, index: Int, shuffled: Boolean) {}

    override fun toggleCollectionExplore() {}

    override fun retryCollectionExplore() {}

    override fun downloadCollectionOffer(offer: SearchSong) {}

    override fun dismissCollectionOffer(uri: String) {}

    override fun retryDetails() {}

    override fun enrichDetails(song: Track) {}

    override fun refreshDetails(song: Track) {}

    override fun lookUpDetailsArtist() {}

    override fun openDetailsLink(link: String) {}

    override fun analyseSong() {}

    override fun cancelSongAnalysis() {}

    override fun recogniseSong() {}

    override fun toggleVisualizer() {}

    override fun chooseWelcomeMode(mode: ThemeMode) {}

    override fun chooseWelcomeAccent(accent: Accent?) {}

    override fun chooseWelcomePitchBlack(pitchBlack: Boolean) {}

    override fun chooseWelcomeFolder() {}

    override fun useWelcomeDownloads() {}

    override fun openWelcomeAppSettings() {}

    override fun refreshWelcomeFolders() {}

    override fun canReadWelcomeAudio() = false

    override fun setWelcomeOnline(enabled: Boolean) {}

    override fun openWelcomeAccount(page: AccountPage) {}

    override fun finishWelcome() {}

    override fun retryIdenticalSongs() {}

    override fun chooseIdenticalSong(set: IdenticalSongs, track: Track) {}

    override fun deleteIdenticalCopies() {}

    override fun typeOrganiseLayout(layout: String) {}

    override fun organiseNewSongs(enabled: Boolean) {}

    override fun organiseSongs(moves: List<FiledSong>) {}

    override fun chooseWrappedYear(year: Long) {}

    override fun closeWrapped() {}

    override fun copyWrapped(title: String, summary: String) {}

    override fun shareWrapped(year: Long, page: Int, card: GraphicsLayer, title: String, notDrawn: String) {}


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

    override fun signalPath() {}

    override fun sleep() {}

    override fun addFolder() {}

    override fun useDownloads() {}

    override fun rescan() {}

    override fun reread() {}

    override fun party() {}

    override fun tools() {}

    override fun newPlaylist() {}

    override fun search() {}

    override fun settings() {}

    override fun playHeard(album: HeardAlbum, shuffled: Boolean) {}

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

    override fun importFile() {}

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

    override fun exportPlaylist() {}

    override fun openSetting(screen: Screen) {}

    override fun setOnline(enabled: Boolean) {}

    override fun setExplore(enabled: Boolean) {}

    override fun suggestBy(algorithm: SuggestedBy) {}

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

    override fun previewBalance(balance: Byte) {}

    override fun commitBalance(balance: Byte) {}

    override fun swapChannels(swapped: Boolean) {}

    override fun choosePolarity(polarity: Polarity) {}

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

    override fun removeFolder(folder: MusicFolder) {}

    override fun setAutomatic(enabled: Boolean) {}

    override fun setUnmeteredOnly(enabled: Boolean) {}

    override fun setEnrichOnMetered(enabled: Boolean) {}

    override fun setNewReleases(enabled: Boolean) {}

    override fun stopEnrichment() {}

    override fun refreshAll() {}

    override fun retryCovers() {}

    override fun putFilesBack() {}

    override fun undoTags() {}

    override fun unfollow(link: String) {}

    override fun saveRecognitionKey(value: String) {}

    override fun saveAuddToken(value: String) {}

    override fun setRememberSearches(enabled: Boolean) {}

    override fun setTellsFindings(enabled: Boolean) {}

    override fun choosePeriod(period: Period) {}

    override fun retryStatistics() {}

    override fun openWrapped() {}

    override fun playSongs(tracks: List<Track>, index: Int) {}

    override fun songMenu(track: Track) {}

    override fun readListsAgain() {}

    override fun exploreAgain() {}

    override fun chooseRecompressTo(to: RecompressTo) {}

    override fun recompress(track: Track) {}

    override fun recompressEvery() {}

    override fun stopRecompressing() {}

    override fun readSizesAgain() {}

    override fun readMoreSizes() {}

    override fun openSizedSong(track: Track) {}

    override fun deleteSong(track: Track) {}

    override fun deleteSongEverywhere(track: Track) {}

    override fun downloadAutomatically(enabled: Boolean) {}

    override fun forgetDownloadFolder() {}

    override fun downloadWanted(songs: List<SearchSong>) {}

    override fun searchForMusic() {}

    override fun chooseWanted(wanted: WantedSong) {}

    override fun turnAccount(id: Long, on: Boolean) {}

    override fun setHostedServices(enabled: Boolean) {}

    override fun setDownloadOnMetered(enabled: Boolean) {}

    override fun useService(service: ServiceBackend, use: ServiceUse) {}

    override fun moveProvider(scheme: String, onto: Int) {}

    override fun moveSearched(source: String, onto: Int) {}

    override fun searchAlso(source: String) {}

    override fun searchNoMore(source: String) {}

    override fun searchAsBuilt() {}

    override fun typeAppleId(value: String) {}

    override fun typeApplePassword(value: String) {}

    override fun typeAppleCode(value: String) {}

    override fun signInToAppleMusic() {}

    override fun verifyAppleCode() {}

    override fun textAppleCode() {}

    override fun cancelAppleSignIn() {}

    override fun signOutOfAppleMusic() {}

    override fun goOnlineForAppleMusic() {}

    override fun retryRadio() {}

    override fun openStation(station: Station) {}

    override fun retryStation() {}

    override fun playStation(station: String, songs: List<ServedSong>, index: Int) {}

    override suspend fun startsAStation(uri: String): Boolean = true

    override fun startStation(uri: String) {}

    override fun openRadio(service: ServedService) {}

    override fun playOffered(song: ServedSong) {}

    override fun openOffered(screen: Screen) {}

    override fun downloadOffered(song: SearchSong) {}

    override fun widenOffered(kind: OnlineKind) {}

    override fun leadWelcomeSearchWith(scheme: String?) {}

    override fun openWelcomeService(scheme: String) {}

    override fun editAccount(field: ProviderField, value: String) {}

    override fun saveAccount() {}

    override fun removeAccount() {}

    override fun signInToTidal() {}

    override fun openVerification() {}

    override fun copyVerificationCode() {}

    override fun cancelTidalSignIn() {}

    override fun quickConnect() {}

    override fun cancelQuickConnect() {}

    override fun keepMusicbrainzCopy(keep: Boolean) {}

    override fun removeMusicbrainzCopy() {}

    override fun chooseService(service: ServedService) {}

    override fun readFirstPageAgain() {}

    override fun searchServiceAgain() {}

    override fun clearServiceSearch() {}

    override fun submitServiceSearch() {}

    override fun play(uri: String) {}

    override fun shuffle(uri: String) {}

    override fun playNext(uri: String) {}

    override fun addToQueue(uri: String) {}

    override fun playFrom(songs: List<ServedSong>, index: Int) {}

    override fun favour(uri: String, enabled: Boolean, undo: () -> Unit) {}

    override fun goOnline() {}

    override fun editScrobbling(change: (ScrobbleDraft) -> ScrobbleDraft) {}

    override fun saveScrobbling() {}

    override fun checkScrobbling() {}

    override fun signInToLastFm() {}

    override fun cancelLastFmSignIn() {}

    override fun openLastFm(page: String) {}

    override fun signOutOfLastFm() {}

    override fun keepHistory(kept: KeptHistory) {}

    override fun exportHistory() {}

    override fun importHistoryFile() {}

    override fun importHistory(service: ScrobbleService) {}

    override fun typeClientId(value: String) {}

    override fun keepClientId() {}

    override fun signInToSpotify() {}

    override fun cancelSpotifySignIn() {}

    override fun signOutOfSpotify() {}

    override fun openSpotifyPage(page: String) {}

    override fun followAccount() {}

    override fun moveAccountOnce() {}

    override fun changeSync(edit: (SyncConfig) -> SyncConfig) {}

    override fun syncNow() {}

    override fun retrySync() {}

    override fun keepSyncCodeAgain() {}

    override fun spelledSyncCode(code: String): String? = null

    override fun joinSync(code: String) {}

    override fun newSyncGroup() {}

    override fun startSyncOver() {}

    override fun forgetSyncDevice(device: SyncedDevice) {}

    override fun syncInBackground(enabled: Boolean) {}

    override fun chooseSyncFolder(folder: MusicFolder) {}

    override fun saveSyncNames(device: String, server: String, stun: String, forOthers: String) {}

    override fun chooseSyncCertificate() {}

    override fun forgetSyncCertificate() {}
}

val SONG_PAGE_SCENES = listOf("playing-with-lyrics", "hebrew-rtl")

@Composable
fun FavouritesOnStage(scene: LabScene) {
    val songs = requireNotNull(scene.songPages).favourites
    SongCollectionPage(favouritesState(Loaded.Ready(songs), scene.queue?.current?.id), Unpressed) {
        FavouritesCover(it)
    }
}

@Composable
fun MixOnStage(scene: LabScene) {
    val mix = requireNotNull(scene.songPages).mix
    SongCollectionPage(
        suggestedState(mix.name, mix.detail, Loaded.Ready(mix.tracks), scene.queue?.current?.id),
        Unpressed,
    ) { side ->
        PlaylistCover(mix.covers, side, shape = RectangleShape)
    }
}

@Composable
fun DetailsOnStage(scene: LabScene) {
    val inspector = requireNotNull(scene.songPages).inspector
    DetailsPage(
        DetailsState(inspector.track, InspectorState.Read(inspector), null, scene.online, false),
        Unpressed,
    )
}

@Composable
fun AnalysisOnStage(scene: LabScene) {
    val song = requireNotNull(scene.queue?.current)
    val report =
        AnalysisReport(
            trackId = song.id,
            verdict = "genuine",
            peak = 0.912f,
            rms = 0.166f,
            truePeak = 0.944f,
            loudnessLufs = -14.2f,
            dynamicRange = 10u,
            clipped = 0uL,
            bitsInUse = 16u,
            waveform = List(160) { index -> 0.18f + (index * 47 % 89) / 125f },
            spectrum = List(128) { index -> -18f - index * 0.38f - (index * 13 % 19) * 0.9f },
            spectrumStepHz = 172f,
            findings = emptyList(),
            feel = SongFeel(null, null, null),
        )
    val progress = remember { mutableStateOf<Float?>(null) }
    AnalysisPage(
        AnalysisState(song, report, false, progress, "", false, emptyList(), scene.online),
        Unpressed,
    )
}

@Composable
fun VisualizerOnStage(scene: LabScene) {
    val frame = remember {
        val levels = List(40) { index -> (0.25f + (index * 17 % 31) / 45f) * (1f - index / 60f) }
        val wave = List(256) { index ->
            val phase = index % 32
            (1f - kotlin.math.abs(phase - 16) / 8f) * (1f - index / 384f)
        }
        mutableStateOf(VisualizerFrame(levels, wave, 0.55f))
    }
    VisualizerPage(
        VisualizerState(scene.queue?.current, frame, null, false, false, false, false),
        Unpressed,
    )
}

@Composable
fun WelcomeOnStage(scene: LabScene, step: WelcomeStep = WelcomeStep.HELLO) {
    Surface(color = MaterialTheme.colorScheme.surface) {
        WelcomePage(
            WelcomeState(
                appearance = stagedAppearance(),
                folders = emptyList(),
                scanning = false,
                read = 0,
                songs = scene.songs,
                downloads = false,
                accounts = AccountsHeld(),
                online = scene.online,
                returning = false,
                firstStep = step,
                mains = MainService.offered(stagedRanking(scene)),
            ),
            Unpressed,
            Calm(reduced = true, spoken = false),
        )
    }
}

val WRAPPED_SCENES = listOf("long-titles", "hebrew-rtl")

@Composable
fun IdenticalSongsOnStage(scene: LabScene) {
    val sets = requireNotNull(scene.songPages).identical
    val places = sets.flatMap { listOf(it.kept) + it.copies }.associate { it.id to it.name }
    IdenticalSongsPage(IdenticalSongsState(IdenticalState.Found(sets), emptyMap(), false, places), Unpressed)
}

@Composable
fun OrganiseOnStage(scene: LabScene) {
    val organise = requireNotNull(scene.songPages).organise
    OrganisePage(
        OrganisePageState(
            folder = organise.rootId,
            rootId = organise.rootId,
            layout = organise.layout,
            usual = organise.layout,
            problem = null,
            planned = Planned(organise.layout, organise.plan),
            failedFor = null,
            planning = false,
            busy = false,
            newSongs = false,
        ),
        Unpressed,
    )
}

@Composable
fun WrappedOnStage(scene: LabScene) {
    WrappedPage(WrappedState(requireNotNull(scene.wrapped)), Unpressed)
}
