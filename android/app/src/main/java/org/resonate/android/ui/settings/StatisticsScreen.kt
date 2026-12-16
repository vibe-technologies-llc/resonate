package org.resonate.android.ui.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.History
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import java.time.ZoneId
import java.util.Locale
import java.util.TimeZone
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.Bidi
import org.resonate.android.R
import org.resonate.android.nativecore.LibraryBreakdown
import org.resonate.android.nativecore.LibraryShare
import org.resonate.android.nativecore.LibraryStatistics
import org.resonate.android.nativecore.ListenedOnDay
import org.resonate.android.nativecore.ListenedTo
import org.resonate.android.nativecore.ListeningDetail
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.WrappedYear
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.albumOwner
import org.resonate.android.ui.components.ArtistPortrait
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.Shortcut
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SongArtwork
import org.resonate.android.ui.components.TrackRow
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.wrapped.WrappedDeck
import org.resonate.android.ui.wrapped.WrappedWords
import org.resonate.android.words

data class Ranked(val entry: ListenedTo, val artworkSong: ULong?)

data class Listening(
    val period: Period,
    val totals: LibraryStatistics,
    val detail: ListeningDetail?,
    val albums: List<Ranked>,
    val artists: List<Ranked>,
)

sealed interface StatisticsState {
    data object Loading : StatisticsState

    data class Failed(val message: String) : StatisticsState

    data class Ready(val listening: Listening) : StatisticsState
}

private const val MOST_LISTENED_SHOWN = 5u
private const val TOP_SONGS_FIRST_SHOWN = 10
private const val DAYS_DRAWN = 60

private fun albumSong(entry: ListenedTo, tracks: List<Track>): ULong? =
    (tracks.firstOrNull {
            it.album.equals(entry.name, ignoreCase = true) &&
                it.albumOwner.equals(entry.by, ignoreCase = true)
        } ?: tracks.firstOrNull { it.album.equals(entry.name, ignoreCase = true) })
        ?.id

private fun artistSong(entry: ListenedTo, tracks: List<Track>): ULong? =
    (tracks.firstOrNull { it.artist.equals(entry.name, ignoreCase = true) }
            ?: tracks.firstOrNull { it.albumArtist.equals(entry.name, ignoreCase = true) })
        ?.id

fun rankedBy(detail: ListeningDetail?, tracks: List<Track>): Pair<List<Ranked>, List<Ranked>> =
    detail?.albums.orEmpty().map { Ranked(it, albumSong(it, tracks)) } to
        detail?.artists.orEmpty().map { Ranked(it, artistSong(it, tracks)) }

class StatisticsViewModel(private val resonate: Resonate) : ViewModel() {
    private val mutableWrapped = MutableStateFlow<WrappedYear?>(null)
    val wrapped = mutableWrapped.asStateFlow()

    fun readWrapped(year: Long? = null) {
        viewModelScope.launch {
            val zone = TimeZone.getDefault()
            val offset = zone.getOffset(System.currentTimeMillis()) / 1000
            resonate
                .read { native -> withContext(Dispatchers.IO) { native.wrapped(year, zone.id, offset) } }
                .onSuccess { mutableWrapped.value = it }
                .onFailure { android.util.Log.w("Resonate", "The year in review was not read", it) }
        }
    }

    private val mutableState = MutableStateFlow<StatisticsState>(StatisticsState.Loading)
    val state = mutableState.asStateFlow()
    private val mutableBreakdown = MutableStateFlow<LibraryBreakdown?>(null)
    val breakdown = mutableBreakdown.asStateFlow()
    private var loading: Job? = null

    fun load(period: Period) {
        val shown = (mutableState.value as? StatisticsState.Ready)?.listening?.period
        if (shown == period) return
        loading?.cancel()
        if (mutableState.value !is StatisticsState.Ready) mutableState.value = StatisticsState.Loading
        loading = viewModelScope.launch {
            val zone = TimeZone.getDefault()
            val offset = zone.getOffset(System.currentTimeMillis()) / 1000
            val read =
                resonate.read { native ->
                    withContext(Dispatchers.IO) {
                        val totals = native.statistics(period.days)
                        val detail =
                            try {
                                native.listeningDetail(period.days, MOST_LISTENED_SHOWN, zone.id, offset)
                            } catch (failure: Exception) {
                                android.util.Log.w("Resonate", "Listening detail unavailable", failure)
                                null
                            }
                        totals to detail
                    }
                }
            mutableState.value =
                read.fold(
                    onSuccess = { (totals, detail) ->
                        val tracks = resonate.library.allTracks.value
                        val ranked =
                            withContext(Dispatchers.Default) { rankedBy(detail, tracks) }
                        StatisticsState.Ready(
                            Listening(period, totals, detail, ranked.first, ranked.second)
                        )
                    },
                    onFailure = {
                        StatisticsState.Failed(
                            it.message ?: resonate.library.words.string(R.string.stats_unread)
                        )
                    },
                )
        }
        if (mutableBreakdown.value == null)
            viewModelScope.launch {
                resonate
                    .read { native -> withContext(Dispatchers.IO) { native.libraryBreakdown() } }
                    .onSuccess { mutableBreakdown.value = it }
            }
    }

    fun retry(period: Period) {
        mutableState.value = StatisticsState.Loading
        load(period)
    }
}

enum class BreakdownKind(@StringRes val label: Int) {
    FORMATS(R.string.stats_kind_formats),
    RATES(R.string.stats_kind_rates),
    GENRES(R.string.stats_kind_genres),
    DECADES(R.string.stats_kind_decades),
}

private fun LibraryBreakdown.of(kind: BreakdownKind): List<LibraryShare> =
    when (kind) {
        BreakdownKind.FORMATS -> formats
        BreakdownKind.RATES -> rates
        BreakdownKind.GENRES -> genres
        BreakdownKind.DECADES -> decades
    }

data class StatisticsPageState(
    val period: Period,
    val listening: StatisticsState,
    val breakdown: LibraryBreakdown?,
    val wrappedYear: Long?,
    val zone: ZoneId,
    val locale: Locale,
)

interface StatisticsPresses {
    fun open(screen: Screen)

    fun choosePeriod(period: Period)

    fun retryStatistics()

    fun openWrapped()

    fun playSongs(tracks: List<Track>, index: Int)

    fun songMenu(track: Track)
}

private class ModelStatisticsPresses(
    private val resonate: Resonate,
    private val sheets: Sheets,
    private val navigator: Navigator,
    private val choose: (Period) -> Unit,
    private val retry: () -> Unit,
    private val wrapped: () -> Unit,
) : StatisticsPresses {
    override fun open(screen: Screen) = navigator.open(screen)

    override fun choosePeriod(period: Period) = choose(period)

    override fun retryStatistics() = retry()

    override fun openWrapped() = wrapped()

    override fun playSongs(tracks: List<Track>, index: Int) = resonate.playback.play(tracks, index)

    override fun songMenu(track: Track) {
        sheets.song(track)
    }
}

@Composable
fun StatisticsScreen() {
    val model = resonateViewModel { StatisticsViewModel(it) }
    var period by rememberSaveable { mutableStateOf(Period.ALL_TIME) }
    val state by model.state.collectAsStateWithLifecycle()
    val breakdown by model.breakdown.collectAsStateWithLifecycle()
    val resonate = LocalResonate.current
    val sheets = LocalSheets.current
    val navigator = LocalNavigator.current
    val wrapped by model.wrapped.collectAsStateWithLifecycle()
    var deckOpen by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(period) { model.load(period) }
    LaunchedEffect(Unit) { model.readWrapped() }
    val presses =
        remember(model, resonate, sheets, navigator) {
            ModelStatisticsPresses(
                resonate,
                sheets,
                navigator,
                choose = { period = it },
                retry = { model.retry(period) },
                wrapped = { deckOpen = true },
            )
        }
    StatisticsPage(
        StatisticsPageState(
            period = period,
            listening = state,
            breakdown = breakdown,
            wrappedYear = wrapped?.year,
            zone = ZoneId.systemDefault(),
            locale = LocalLocale.current.platformLocale,
        ),
        presses,
    )
    val year = wrapped
    if (deckOpen && year != null) {
        WrappedDeck(year, onYear = model::readWrapped, onClose = { deckOpen = false })
    }
}

@Composable
fun StatisticsPage(state: StatisticsPageState, presses: StatisticsPresses) {
    var allSongs by rememberSaveable { mutableStateOf(false) }
    var kind by rememberSaveable { mutableStateOf(BreakdownKind.FORMATS) }
    val words = words()
    Page(stringResource(R.string.stats_title)) { padding ->
        SettingsList(padding, Modifier.testTag("statistics-list")) {
            item(key = "periods") { Periods(state.period, presses::choosePeriod) }
            state.wrappedYear?.let { year ->
                item(key = "wrapped") {
                    Shortcut(
                        icon = Icons.Rounded.History,
                        title = WrappedWords.entry(words, year),
                        detail = stringResource(R.string.stats_wrapped_detail),
                        onClick = presses::openWrapped,
                        modifier =
                            Modifier.fillMaxWidth()
                                .padding(horizontal = Sizes.gutter, vertical = 4.dp)
                                .testTag("wrapped-open"),
                    )
                }
            }
            when (val current = state.listening) {
                StatisticsState.Loading -> item(key = "loading") { ListLoading() }
                is StatisticsState.Failed ->
                    item(key = "failed") {
                        EmptyState(
                            Icons.Rounded.BarChart,
                            stringResource(R.string.stats_unread),
                            detail = current.message,
                            action = stringResource(R.string.stats_try_again),
                            onAction = presses::retryStatistics,
                        )
                    }
                is StatisticsState.Ready -> {
                    val listening = current.listening
                    val totals = listening.totals
                    item(key = "listening-header") {
                        SectionHeader(stringResource(R.string.stats_listening_header))
                    }
                    item(key = "listening") { ListeningFigures(listening, state.zone, state.locale) }
                    val days = listening.detail?.days.orEmpty()
                    if (days.count { it.listenedMs > 0uL } > 1) {
                        item(key = "days") { DaysChart(daysShown(days, DAYS_DRAWN), state.zone, state.locale) }
                    }
                    if (totals.topTracks.isNotEmpty()) {
                        val shown =
                            if (allSongs) totals.topTracks
                            else totals.topTracks.take(TOP_SONGS_FIRST_SHOWN)
                        item(key = "top-header") {
                            SectionHeader(
                                stringResource(R.string.stats_top_songs),
                                action =
                                    if (totals.topTracks.size > TOP_SONGS_FIRST_SHOWN)
                                        stringResource(
                                            if (allSongs) R.string.stats_show_fewer
                                            else R.string.stats_show_all
                                        )
                                    else null,
                                onAction = { allSongs = !allSongs },
                            )
                        }
                        itemsIndexed(shown, key = { _, track -> "top-${track.id}" }) { index, track ->
                            TrackRow(
                                track = track,
                                onClick = { presses.playSongs(totals.topTracks, index) },
                                onMore = { presses.songMenu(track) },
                                modifier = Modifier.testTag("top-song"),
                            )
                        }
                    }
                    if (listening.albums.isNotEmpty()) {
                        item(key = "albums-header") {
                            SectionHeader(stringResource(R.string.stats_albums_header))
                        }
                        itemsIndexed(listening.albums, key = { _, it -> "album-${it.entry.key}" }) { _, ranked ->
                            RankedRow(ranked, circle = false) {
                                presses.open(
                                    Screen.Album(
                                        ranked.entry.key,
                                        ranked.entry.name,
                                        ranked.entry.by,
                                        ranked.artworkSong,
                                    )
                                )
                            }
                        }
                    }
                    if (listening.artists.isNotEmpty()) {
                        item(key = "artists-header") {
                            SectionHeader(stringResource(R.string.stats_artists_header))
                        }
                        itemsIndexed(listening.artists, key = { _, it -> "artist-${it.entry.key}" }) { _, ranked ->
                            RankedRow(ranked, circle = true) {
                                presses.open(Screen.Artist(ranked.entry.name, ranked.artworkSong))
                            }
                        }
                    }
                    if (totals.plays == 0uL) {
                        item(key = "nothing") {
                            NoticeCard(
                                Icons.Rounded.BarChart,
                                stringResource(listening.period.nothing),
                            )
                        }
                    }
                    item(key = "library-header") {
                        SectionHeader(stringResource(R.string.stats_library_header))
                    }
                    item(key = "library") { LibraryFigures(totals) }
                    state.breakdown?.let { found ->
                        item(key = "kinds") { Kinds(kind) { kind = it } }
                        val shares = found.of(kind)
                        val whole = shareWhole(shares, totals.songs)
                        if (shares.isEmpty()) {
                            item(key = "no-shares") {
                                Note(stringResource(R.string.stats_no_shares))
                            }
                        }
                        itemsIndexed(shares, key = { _, it -> "${kind.name}-${it.name}" }) { _, share ->
                            ShareRow(share, whole)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Periods(selected: Period, onSelect: (Period) -> Unit) {
    SingleChoiceSegmentedButtonRow(
        Modifier.fillMaxWidth()
            .padding(horizontal = Sizes.gutter, vertical = 8.dp)
            .testTag("periods")
    ) {
        Period.entries.forEachIndexed { index, period ->
            SegmentedButton(
                selected = period == selected,
                onClick = { onSelect(period) },
                shape = SegmentedButtonDefaults.itemShape(index, Period.entries.size),
                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 10.dp),
                icon = {},
            ) {
                Text(stringResource(period.label), maxLines = 1, textAlign = TextAlign.Center)
            }
        }
    }
}

@Composable
private fun FigureTile(label: String, figure: Figure, modifier: Modifier = Modifier, hero: Boolean = false) {
    val scheme = MaterialTheme.colorScheme
    val ink = if (hero) scheme.onPrimaryContainer else scheme.primary
    Card(
        modifier = modifier,
        shape = if (hero) MaterialTheme.shapes.extraLarge else MaterialTheme.shapes.large,
        colors =
            CardDefaults.cardColors(
                containerColor = if (hero) scheme.primaryContainer else scheme.surfaceContainerHigh
            ),
    ) {
        Column(
            Modifier.padding(if (hero) 20.dp else 16.dp).semantics(mergeDescendants = true) {
                contentDescription = "$label: ${figure.value} ${figure.unit}"
            }
        ) {
            Row {
                Text(
                    figure.value,
                    style =
                        if (hero) MaterialTheme.typography.displayMedium
                        else MaterialTheme.typography.headlineMedium,
                    color = ink,
                    maxLines = 1,
                    modifier = Modifier.alignByBaseline(),
                )
                if (figure.unit.isNotEmpty()) {
                    Spacer(Modifier.width(if (hero) 8.dp else 4.dp))
                    Text(
                        figure.unit,
                        style =
                            if (hero) MaterialTheme.typography.titleLarge
                            else MaterialTheme.typography.titleSmall,
                        color = ink,
                        modifier = Modifier.alignByBaseline(),
                    )
                }
            }
            Text(
                label,
                style = MaterialTheme.typography.bodyMedium,
                color = if (hero) scheme.onPrimaryContainer else scheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun Figures(tiles: List<Pair<String, Figure>>) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        tiles.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                pair.forEach { (label, figure) ->
                    FigureTile(label, figure, Modifier.weight(1f))
                }
            }
        }
    }
}

private fun count(value: ULong, unit: String = "") = Figure(grouped(value), unit)

@Composable
private fun ListeningFigures(listening: Listening, zone: ZoneId, locale: Locale) {
    val totals = listening.totals
    val words = words()
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FigureTile(
            stringResource(R.string.stats_time_listening),
            durationFigure(words, totals.listenedMs),
            Modifier.fillMaxWidth(),
            hero = true,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FigureTile(
                stringResource(R.string.stats_listens_tile),
                count(totals.plays),
                Modifier.weight(1f),
            )
            listening.detail?.let {
                FigureTile(
                    stringResource(R.string.stats_different_songs),
                    count(it.songsHeard),
                    Modifier.weight(1f),
                )
            }
        }
    }
    listening.detail?.firstHeard?.let {
        Footnote(stringResource(R.string.stats_counting_since, dayLabel(it, zone, locale)))
    }
}

@Composable
private fun LibraryFigures(totals: LibraryStatistics) {
    val words = words()
    Figures(
        listOf(
            stringResource(R.string.stats_songs) to count(totals.songs),
            stringResource(R.string.stats_albums) to count(totals.albums),
            stringResource(R.string.stats_artists) to count(totals.artists),
            stringResource(R.string.stats_to_listen_through) to
                durationFigure(words, totals.durationMs),
        )
    )
}

private val MAX_DAY_BAR_WIDTH = 24.dp
private val MAX_DAY_BAR_CORNER = 6.dp

@Composable
private fun DaysChart(days: List<ListenedOnDay>, zone: ZoneId, locale: Locale) {
    val scheme = MaterialTheme.colorScheme
    val most = days.maxOf { it.listenedMs }.coerceAtLeast(1uL)
    val busiest = busiestDay(days)
    val bar = scheme.primary
    val track = scheme.surfaceContainerHighest
    val words = words()
    val described =
        if (busiest != null) {
            pluralStringResource(
                R.plurals.stats_days_described_busiest,
                days.size,
                days.size,
                dayLabel(busiest.starts, zone, locale),
            )
        } else {
            pluralStringResource(R.plurals.stats_days_described, days.size, days.size)
        }
    Card(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 8.dp),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = scheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(16.dp)) {
            Text(
                pluralStringResource(R.plurals.stats_days_chart, days.size, days.size),
                style = MaterialTheme.typography.titleSmall,
            )
            busiest?.let {
                Text(
                    stringResource(
                        R.string.stats_busiest,
                        dayLabel(it.starts, zone, locale),
                        listenedLine(words, it.plays, it.listenedMs),
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(12.dp))
            Canvas(
                Modifier.fillMaxWidth().height(96.dp).semantics {
                    contentDescription = described
                }
            ) {
                val slot = size.width / days.size
                val gap = (slot * 0.25f).coerceAtMost(4.dp.toPx())
                val width = (slot - gap).coerceIn(1f, MAX_DAY_BAR_WIDTH.toPx())
                val corner = (width / 2f).coerceAtMost(MAX_DAY_BAR_CORNER.toPx())
                val radius = CornerRadius(corner, corner)
                days.forEachIndexed { index, day ->
                    val x = index * slot + (slot - width) / 2f
                    drawRoundRect(track, Offset(x, 0f), Size(width, size.height), radius)
                    val share = day.listenedMs.toFloat() / most.toFloat()
                    val height =
                        (size.height * share).coerceAtLeast(if (day.listenedMs > 0uL) corner * 2f else 0f)
                    if (height > 0f)
                        drawRoundRect(bar, Offset(x, size.height - height), Size(width, height), radius)
                }
            }
            Spacer(Modifier.height(8.dp))
            Row {
                Text(
                    dayLabel(days.first().starts, zone, locale),
                    style = MaterialTheme.typography.labelSmall,
                    color = scheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    dayLabel(days.last().starts, zone, locale),
                    style = MaterialTheme.typography.labelSmall,
                    color = scheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun RankedRow(ranked: Ranked, circle: Boolean, onClick: () -> Unit) {
    val entry = ranked.entry
    val words = words()
    ListItem(
        onClick = onClick,
        leadingContent = {
            if (circle) ArtistPortrait(ranked.artworkSong, Sizes.rowArt)
            else
                SongArtwork(
                    ranked.artworkSong,
                    Sizes.rowArt,
                    shape = MaterialTheme.shapes.medium,
                    placeholder = Icons.Rounded.Album,
                )
        },
        supportingContent = {
            Text(
                listOfNotNull(
                        entry.by.takeIf { !circle && it.isNotBlank() },
                        listenedLine(words, entry.plays, entry.listenedMs),
                    )
                    .let(Bidi::joined),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
    ) {
        Text(
            entry.name.ifBlank {
                stringResource(
                    if (circle) R.string.unknown_artist else R.string.stats_unknown_album
                )
            },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun Kinds(selected: BreakdownKind, onSelect: (BreakdownKind) -> Unit) {
    Row(
        Modifier.fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = Sizes.gutter, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        BreakdownKind.entries.forEach { kind ->
            FilterChip(
                selected = kind == selected,
                onClick = { onSelect(kind) },
                label = { Text(stringResource(kind.label)) },
            )
        }
    }
}

@Composable
private fun ShareRow(share: LibraryShare, whole: ULong) {
    val figure = durationFigure(words(), share.durationMs)
    val songs =
        pluralStringResource(R.plurals.stats_share_songs, share.songs.toInt(), grouped(share.songs))
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = Sizes.gutter, vertical = 8.dp)
            .semantics(mergeDescendants = true) {}
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                share.name.ifBlank { stringResource(R.string.stats_unknown) },
                style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                percent(share.songs, whole),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
            )
        }
        Spacer(Modifier.height(6.dp))
        LinearProgressIndicator(
            progress = { shareOf(share.songs, whole) },
            modifier = Modifier.fillMaxWidth(),
            drawStopIndicator = {},
        )
        Spacer(Modifier.height(4.dp))
        Text(
            "$songs · ${figure.value} ${figure.unit}",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
