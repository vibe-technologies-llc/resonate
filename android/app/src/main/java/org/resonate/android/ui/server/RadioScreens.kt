package org.resonate.android.ui.server

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material3.MaterialTheme
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import org.resonate.android.R
import org.resonate.android.nativecore.RadioShelves
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.nativecore.Station
import org.resonate.android.nativecore.StationKind
import org.resonate.android.nativecore.StationPage
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.LiveMark
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.PrimaryAction
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.SleeveHeader
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.library.CollectionPage
import org.resonate.android.ui.library.CoverCard
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.library.LoadedContent
import org.resonate.android.ui.library.LocalSleeveInset
import org.resonate.android.ui.library.Retry
import org.resonate.android.ui.library.Shelf
import org.resonate.android.ui.library.Shelves
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.theme.SleeveTheme

class RadioViewModel(resonate: Resonate, service: String) : ViewModel() {
    val retry = Retry()

    val shelves: StateFlow<Loaded<RadioShelves>> =
        resonate
            .servedRead(retry) { it.servedRadio(service) }
            .stateIn(viewModelScope, SharingStarted.Lazily, Loaded.Loading)
}

class StationViewModel(resonate: Resonate, uri: String) : ViewModel() {
    val retry = Retry()

    val page: StateFlow<Loaded<StationPage>> =
        resonate
            .servedRead(retry) { it.servedStation(uri) }
            .stateIn(viewModelScope, SharingStarted.Lazily, Loaded.Loading)
}

data class RadioState(val title: String, val shelves: Loaded<RadioShelves>)

interface RadioPresses {
    fun retryRadio()

    fun openStation(station: Station)
}

private class ModelRadioPresses(
    private val model: RadioViewModel,
    private val navigator: Navigator,
) : RadioPresses {
    override fun retryRadio() = model.retry.again()

    override fun openStation(station: Station) = navigator.open(station.screen())
}

fun Station.screen(): Screen.Station = Screen.Station(uri, name, tagline)

fun RadioShelves.isEmpty(): Boolean = live.isEmpty() && stations.isEmpty() && shows.isEmpty()

@Composable
fun RadioScreen(screen: Screen.Radio) {
    val model = resonateViewModel(key = "radio:${screen.service}") { RadioViewModel(it, screen.service) }
    val navigator = LocalNavigator.current
    val shelves by model.shelves.collectAsStateWithLifecycle()
    val presses = remember(model, navigator) { ModelRadioPresses(model, navigator) }
    RadioPage(RadioState(screen.title, shelves), presses)
}

@Composable
fun RadioPage(state: RadioState, presses: RadioPresses) {
    Page(stringResource(R.string.radio_title)) { padding ->
        LoadedContent(
            state.shelves,
            presses::retryRadio,
            Modifier.padding(padding),
            failed = { Unreached(presses::retryRadio, it) },
        ) { shelves ->
            if (shelves.isEmpty()) {
                EmptyState(
                    Icons.Rounded.Radio,
                    stringResource(R.string.radio_empty),
                    Modifier.padding(padding),
                    detail = stringResource(R.string.radio_empty_detail, state.title),
                    action = stringResource(R.string.library_try_again),
                    onAction = presses::retryRadio,
                )
            } else {
                RadioList(shelves, padding, presses)
            }
        }
    }
}

@Composable
private fun Unreached(onRetry: () -> Unit, modifier: Modifier = Modifier) {
    EmptyState(
        Icons.Rounded.CloudOff,
        stringResource(R.string.radio_unreached),
        modifier,
        detail = stringResource(R.string.radio_unreached_detail),
        action = stringResource(R.string.library_try_again),
        onAction = onRetry,
    )
}

@Composable
private fun RadioList(shelves: RadioShelves, padding: PaddingValues, presses: RadioPresses) {
    LazyColumn(contentPadding = padding, modifier = Modifier.fillMaxSize().testTag("radio-page")) {
        shelf("live", R.string.radio_live, shelves.live, presses)
        shelf("stations", R.string.radio_stations, shelves.stations, presses)
        shelf("shows", R.string.radio_shows, shelves.shows, presses)
    }
}

private fun LazyListScope.shelf(key: String, title: Int, stations: List<Station>, presses: RadioPresses) {
    if (stations.isEmpty()) return
    item("$key-header") { SectionHeader(stringResource(title)) }
    item(key) {
        Shelf(stations, key = { it.uri }, modifier = Modifier.testTag("radio-$key")) { station ->
            StationCard(station) { presses.openStation(station) }
        }
    }
}

@Composable
private fun StationCard(station: Station, onClick: () -> Unit) {
    CoverCard(
        title = station.name,
        detail = station.tagline?.takeIf { it.isNotBlank() },
        onClick = onClick,
        modifier = Modifier.width(Shelves.albumWidth).testTag("station"),
    ) {
        ServedSquare(station.uri, null)
    }
}

data class StationState(val station: Screen.Station, val page: Loaded<StationPage>, val plays: Boolean)

interface StationPresses : ServedPresses {
    fun retryStation()
}

@Composable
fun StationScreen(screen: Screen.Station) {
    val model = resonateViewModel(key = "station:${screen.uri}") { StationViewModel(it, screen.uri) }
    val page by model.page.collectAsStateWithLifecycle()
    val actions = rememberServerActions()
    val presses =
        remember(model, actions) {
            object : StationPresses, ServedPresses by actions {
                override fun retryStation() = model.retry.again()
            }
        }
    StationPage(StationState(screen, page, servicePlays(screen.uri)), presses)
}

@Composable
fun StationPage(state: StationState, presses: StationPresses) {
    val screen = state.station
    val seed = rememberStationSeed(screen.uri)
    SleeveTheme(seed) {
        CollectionPage(
            screen.name,
            state.page,
            presses::retryStation,
            tag = "station-page",
            failed = { Unreached(presses::retryStation, it) },
        ) { page ->
            val songs = page.songs.takeIf { page.kind == StationKind.OF_SONGS }.orEmpty()
            item("header") {
                StationHeader(
                    page.station.name.ifBlank { screen.name },
                    page.station.tagline ?: screen.tagline,
                    live = page.kind == StationKind.LIVE,
                    cover = screen.uri,
                    onPlay = { presses.playStation(screen.uri, page.songs, 0) }.takeIf { state.plays },
                )
            }
            stationSongs(songs, screen.uri, state.plays, presses)
        }
    }
}

private fun LazyListScope.stationSongs(
    songs: List<ServedSong>,
    station: String,
    plays: Boolean,
    presses: StationPresses,
) {
    if (songs.isEmpty()) return
    item("songs-header") { SectionHeader(stringResource(R.string.radio_coming_up)) }
    songs.forEachIndexed { index, song ->
        item("row:$index:${song.uri}") {
            ServedSongRow(
                song,
                onPlay = { presses.playStation(station, songs, index) },
                actions = presses,
                plays = plays,
            )
        }
    }
}

@Composable
private fun StationHeader(
    title: String,
    tagline: String?,
    live: Boolean,
    cover: String,
    onPlay: (() -> Unit)?,
) {
    SleeveHeader(
        title,
        cover = { side -> ServedCover(cover, null, side, shape = RectangleShape, placeholder = Icons.Rounded.Radio) },
        topInset = LocalSleeveInset.current,
    ) {
        if (!tagline.isNullOrBlank()) {
            Spacer(Modifier.height(6.dp))
            SuppliedText(
                tagline,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (live) {
            Spacer(Modifier.height(8.dp))
            LiveMark()
        }
        if (onPlay != null) {
            Spacer(Modifier.height(16.dp))
            PrimaryAction(
                Icons.Rounded.PlayArrow,
                stringResource(R.string.rows_play),
                onPlay,
                Modifier.testTag("play-station"),
            )
        }
        Spacer(Modifier.height(4.dp))
    }
}
