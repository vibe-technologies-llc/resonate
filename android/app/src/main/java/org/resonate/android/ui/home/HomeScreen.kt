package org.resonate.android.ui.home

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.SettingsRemote
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfo
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.window.core.layout.WindowSizeClass
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filter
import org.resonate.android.R
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.NewReleaseFound
import org.resonate.android.nativecore.SuggestedList
import org.resonate.android.nativecore.SyncedDevice
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.BrowsePlaces
import org.resonate.android.ui.components.CollectionRow
import org.resonate.android.ui.components.HandoffRow
import org.resonate.android.ui.components.IconTile
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.LocalSleeveReading
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.SettingsAction
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.TitleSize
import org.resonate.android.ui.components.rememberSleeveReading
import org.resonate.android.ui.library.HoldAtItsHead
import org.resonate.android.ui.library.LibraryOpening
import org.resonate.android.ui.library.Loading
import org.resonate.android.ui.library.LocalSleeveInset
import org.resonate.android.ui.library.PlaylistCard
import org.resonate.android.ui.library.SLEEVE_BAR
import org.resonate.android.ui.library.Shelf
import org.resonate.android.ui.library.Shelves
import org.resonate.android.ui.library.Unreadable
import org.resonate.android.ui.library.WelcomeWords
import org.resonate.android.ui.library.greeting
import org.resonate.android.ui.library.rememberPastHeader
import org.resonate.android.ui.library.screen
import org.resonate.android.ui.library.showLibrary
import org.resonate.android.ui.library.withoutTop
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.player.LocalPlayerExpansion
import org.resonate.android.ui.player.PlayerExpansion
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.settings.deviceState
import org.resonate.android.ui.settings.iconFor
import org.resonate.android.ui.theme.SleeveTheme
import org.resonate.android.words

data class HomeState(
    val ready: Boolean,
    val empty: Boolean,
    val unread: Boolean,
    val refreshing: Boolean,
    val hour: Int,
    val played: List<HeardAlbum>,
    val mixes: List<SuggestedList>,
    val recent: List<AlbumHit>,
    val artists: List<PlayedArtist>,
    val playlists: List<MusicPlaylist>,
    val heard: ListeningGlance.Heard?,
    val day: LocalDate?,
    val zone: ZoneId = ZoneId.systemDefault(),
    val newReleases: List<NewReleaseFound> = emptyList(),
    val devices: List<SyncedDevice> = emptyList(),
    val handoffs: List<HandedOff> = emptyList(),
    val loaded: Track? = null,
    val sounding: Boolean = false,
) {
    val lead: HomeLead?
        get() = if (empty && loaded == null) null else HomeLead.of(loaded, sounding, played)
}

interface HomePresses {
    fun reread()

    fun pull()

    fun open(screen: Screen)

    fun addFolder()

    fun useDownloads()

    fun showLibrary(opening: LibraryOpening)

    fun playMix(list: SuggestedList)

    fun playAlbum(album: AlbumHit)

    fun createPlaylist()

    fun continueFrom(handoff: HandedOff)

    fun wantRelease(release: NewReleaseFound)

    fun dismissRelease(release: NewReleaseFound)

    fun toggle()

    fun openPlayer()

    fun playHeard(album: HeardAlbum, shuffled: Boolean)
}

private class ModelHomePresses(
    private val model: HomeViewModel,
    private val resonate: Resonate,
    private val navigator: Navigator,
    private val sheets: Sheets,
    private val newPlaylistTitle: String,
    private val expansion: PlayerExpansion,
) : HomePresses {
    override fun reread() = model.reread()

    override fun pull() = model.pull()

    override fun open(screen: Screen) = navigator.open(screen)

    override fun addFolder() = resonate.host.chooseFolder()

    override fun useDownloads() = resonate.host.useDownloads()

    override fun showLibrary(opening: LibraryOpening) = navigator.showLibrary(resonate.features, opening)

    override fun playMix(list: SuggestedList) {
        model.playMix(list)
    }

    override fun playAlbum(album: AlbumHit) {
        model.playAlbum(album)
    }

    override fun createPlaylist() = sheets.name(newPlaylistTitle) { model.createPlaylist(it) }

    override fun continueFrom(handoff: HandedOff) = model.continueFrom(handoff)

    override fun wantRelease(release: NewReleaseFound) = resonate.features.newReleases.want(release)

    override fun dismissRelease(release: NewReleaseFound) = resonate.features.newReleases.dismiss(release)

    override fun toggle() {
        model.toggle()
    }

    override fun openPlayer() = expansion.expand()

    override fun playHeard(album: HeardAlbum, shuffled: Boolean) {
        model.playHeard(album, shuffled)
    }
}

@Composable
fun HomeScreen() {
    val model = resonateViewModel { HomeViewModel(it) }
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val expansion = LocalPlayerExpansion.current
    val ready by model.ready.collectAsStateWithLifecycle()
    val empty by model.empty.collectAsStateWithLifecycle()
    val unread by model.unread.collectAsStateWithLifecycle()
    val refreshing by model.refreshing.collectAsStateWithLifecycle()
    val played by model.played.collectAsStateWithLifecycle()
    val loaded by model.loaded.collectAsStateWithLifecycle()
    val sounding by model.sounding.collectAsStateWithLifecycle()
    val mixes by model.mixes.collectAsStateWithLifecycle()
    val recent by model.recent.collectAsStateWithLifecycle()
    val artists by model.artists.collectAsStateWithLifecycle()
    val playlists by model.playlists.collectAsStateWithLifecycle()
    val heard by model.heard.collectAsStateWithLifecycle()
    val day by model.feed.day.collectAsStateWithLifecycle()
    val released by resonate.features.newReleases.found.collectAsStateWithLifecycle()
    val devices by model.devices.collectAsStateWithLifecycle()
    val handoffs by model.handoffs.collectAsStateWithLifecycle()
    var hour by remember { mutableIntStateOf(LocalTime.now().hour) }
    FollowTheFeed(model)
    LifecycleResumeEffect(model) {
        hour = LocalTime.now().hour
        model.cameForward()
        onPauseOrDispose {}
    }
    val newPlaylistTitle = stringResource(R.string.library_new_playlist)
    val presses =
        remember(model, resonate, navigator, sheets, newPlaylistTitle, expansion) {
            ModelHomePresses(model, resonate, navigator, sheets, newPlaylistTitle, expansion)
        }
    HomePage(
        HomeState(
            ready = ready,
            empty = empty,
            unread = unread,
            refreshing = refreshing,
            hour = hour,
            played = played,
            mixes = mixes,
            recent = recent,
            artists = artists,
            playlists = playlists,
            heard = heard,
            day = day,
            newReleases = released,
            devices = devices,
            handoffs = handoffs,
            loaded = loaded,
            sounding = sounding,
        ),
        presses,
    )
}

@Composable
fun HomePage(state: HomeState, presses: HomePresses) {
    val lead = state.lead.takeIf { state.ready }
    SleeveTheme(rememberLeadSeed(lead)) {
        val list = rememberLazyListState()
        HoldAtItsHead(list, lead != null)
        val reading = rememberSleeveReading()
        val bar = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + SLEEVE_BAR
        val past = rememberPastHeader(list, reading, bar)
        val overCover = lead != null && !past
        Page(
            if (overCover) "" else greeting(words(), state.hour),
            size = if (lead == null) TitleSize.LARGE else TitleSize.SMALL,
            back = false,
            actions = { SettingsAction() },
            overCover = overCover,
        ) { padding ->
            when {
                !state.ready -> Loading(Modifier.padding(padding))
                state.empty && state.unread -> Unreadable(presses::reread, Modifier.padding(padding))
                else ->
                    CompositionLocalProvider(
                        LocalSleeveReading provides reading,
                        LocalSleeveInset provides padding.calculateTopPadding(),
                    ) {
                        HomeFeedList(state, lead, list, presses, padding)
                    }
            }
        }
    }
}

@Composable
private fun FollowTheFeed(model: HomeViewModel) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val expansion = LocalPlayerExpansion.current
    val navigator = LocalNavigator.current
    LaunchedEffect(model, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { model.followCatalog() }
    }
    LaunchedEffect(model, expansion) {
        snapshotFlow { expansion.shown }
            .distinctUntilChanged()
            .drop(1)
            .filter { shown -> !shown && navigator.atHome }
            .collect { model.feed.ask() }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun HomeFeedList(
    state: HomeState,
    lead: HomeLead?,
    list: LazyListState,
    presses: HomePresses,
    padding: PaddingValues,
) {
    val pulled = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = state.refreshing,
        onRefresh = presses::pull,
        state = pulled,
        modifier = Modifier.fillMaxSize(),
        indicator = {
            PullToRefreshDefaults.Indicator(
                state = pulled,
                isRefreshing = state.refreshing,
                modifier = Modifier.align(Alignment.TopCenter).padding(top = padding.calculateTopPadding()),
            )
        },
    ) {
        val newPlaylist = stringResource(R.string.library_new_playlist)
        val wide =
            currentWindowAdaptiveInfo()
                .windowSizeClass
                .isWidthAtLeastBreakpoint(WindowSizeClass.WIDTH_DP_MEDIUM_LOWER_BOUND)
        LazyColumn(
            state = list,
            contentPadding = if (lead == null) padding else padding.withoutTop(),
            modifier = Modifier.fillMaxSize().testTag("home"),
        ) {
            if (lead != null) item("lead") { HomeLeadSleeve(lead, presses) }
            if (state.empty) {
                item("welcome") {
                    WelcomeWords(presses::addFolder, presses::useDownloads, Modifier.fillMaxWidth())
                }
            } else {
                catalogSections(state, presses)
                newReleases(
                    state.newReleases,
                    onOpen = { presses.open(Screen.Artist(it.artist)) },
                    onWant = presses::wantRelease,
                    onDismiss = presses::dismissRelease,
                )
            }
            if (state.playlists.isNotEmpty()) {
                item("playlists-title") {
                    SectionHeader(
                        stringResource(R.string.library_your_playlists),
                        onOpen = { presses.showLibrary(LibraryOpening.playlists) },
                    )
                }
                item("playlists") {
                    Shelf(state.playlists.take(HomeFeed.SHELVED), key = { it.id.toString() }, Modifier.testTag("home-playlists")) {
                        playlist ->
                        PlaylistCard(
                            playlist,
                            onClick = { presses.open(playlist.screen) },
                            modifier = Modifier.width(Shelves.playlistWidth),
                        )
                    }
                }
            } else if (!state.empty) {
                item("playlists-title") { SectionHeader(stringResource(R.string.library_your_playlists)) }
                item("playlists-none") {
                    CollectionRow(
                        title = newPlaylist,
                        supporting = stringResource(R.string.library_playlist_invitation),
                        onClick = presses::createPlaylist,
                        leading = { IconTile(Icons.Rounded.Add) },
                        modifier = Modifier.testTag("home-new-playlist"),
                    )
                }
            }
            if (!state.empty) {
                item("listening-title") {
                    SectionHeader(
                        stringResource(R.string.home_your_listening),
                        onOpen = { presses.open(Screen.Statistics) },
                    )
                }
                item("listening") {
                    ListeningGlanceCard(state.heard, state.day, wide, state.zone) { presses.open(Screen.Statistics) }
                }
                item("browse") { BrowsePlaces(presses::open) }
            }
            item("together-title") { SectionHeader(stringResource(R.string.home_together)) }
            item("party") {
                CollectionRow(
                    title = stringResource(R.string.library_listening_party),
                    supporting = stringResource(R.string.home_party_detail),
                    onClick = { presses.open(Screen.Party) },
                    leading = { IconTile(Icons.Rounded.Groups) },
                    modifier = Modifier.testTag("home-party"),
                )
            }
            state.devices.forEach { device ->
                item("device-${device.id}") {
                    val words = words()
                    CollectionRow(
                        title = device.name.ifBlank { stringResource(R.string.sync_unnamed_device) },
                        supporting = deviceState(words, device),
                        onClick = { presses.open(Screen.SyncDevice(device.id)) },
                        leading = { IconTile(iconFor(device)) },
                        modifier = Modifier.testTag("home-device"),
                        supportingFollowsTitle = true,
                    )
                }
            }
            item("remote") {
                CollectionRow(
                    title = stringResource(R.string.home_remote),
                    supporting = stringResource(R.string.home_remote_detail),
                    onClick = { presses.open(Screen.Sync) },
                    leading = { IconTile(Icons.Rounded.SettingsRemote) },
                    modifier = Modifier.testTag("home-remote"),
                )
            }
            state.handoffs.forEach { handoff ->
                item("handoff-${handoff.id}") {
                    HandoffRow(handoff, onClick = { presses.continueFrom(handoff) }, supportingFollowsTitle = true)
                }
            }
        }
    }
}
