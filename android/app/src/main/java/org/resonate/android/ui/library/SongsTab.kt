package org.resonate.android.ui.library

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.FilterList
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.InputChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.R
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.TrackFilter
import org.resonate.android.nativecore.TrackOrder
import org.resonate.android.nativecore.defaultTrackFilter
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.RoundAction
import org.resonate.android.ui.components.Selection
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.TrackRow
import org.resonate.android.ui.length
import org.resonate.android.words

interface SongsPresses {
    fun play(songs: List<Track>, index: Int)

    fun playInOrder(songs: List<Track>)

    fun playShuffled(songs: List<Track>)

    fun options(track: Track)

    fun refine(change: (TrackFilter) -> TrackFilter)

    fun clearFilter()

    fun filters()
}

private class ModelSongsPresses(
    private val model: LibraryViewModel,
    private val resonate: Resonate,
    private val sheets: Sheets,
    private val filtering: MutableState<Boolean>,
) : SongsPresses {
    override fun play(songs: List<Track>, index: Int) = resonate.playback.play(songs, index)

    override fun playInOrder(songs: List<Track>) = resonate.playInOrder(songs)

    override fun playShuffled(songs: List<Track>) = resonate.playShuffled(songs)

    override fun options(track: Track) = sheets.song(track)

    override fun refine(change: (TrackFilter) -> TrackFilter) = model.change(change)

    override fun clearFilter() = model.clearFilter()

    override fun filters() {
        filtering.value = true
    }
}

@Composable
fun SongsTab(model: LibraryViewModel, padding: PaddingValues, selection: Selection<ULong>) {
    val resonate = LocalResonate.current
    val sheets = LocalSheets.current
    val songs by model.songs.collectAsStateWithLifecycle()
    val chosen by model.filter.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    val defaultFilter = remember { defaultTrackFilter() }
    val filter = chosen ?: defaultFilter
    val filtering = rememberSaveable { mutableStateOf(false) }
    val presses =
        remember(model, resonate, sheets) { ModelSongsPresses(model, resonate, sheets, filtering) }
    SongsShelf(songs, filter, playing, padding, selection, presses)
    if (filtering.value) {
        FilterSheet(model, filter, onDismiss = { filtering.value = false })
    }
}

@Composable
fun SongsShelf(
    songs: List<Track>,
    filter: TrackFilter,
    playing: ULong?,
    padding: PaddingValues,
    selection: Selection<ULong>,
    presses: SongsPresses,
    count: Int = songs.size,
) {
    val list = rememberLazyListState()
    val words = words()
    val totalLength =
        remember(songs, words) {
            songs.takeIf { it.isNotEmpty() }?.let { rows -> length(words, rows.sumOf { it.durationMs }) }
        }
    val parts = filter.parts()
    BandedShelf(
        padding,
        scrolled = { list.scrolled },
        band = {
            LibraryBand(
                facts = pluralStringResource(R.plurals.count_songs, count, count),
                detail = totalLength,
                lead =
                    if (songs.isEmpty()) null
                    else {
                        {
                            RoundAction(
                                Icons.Rounded.PlayArrow,
                                stringResource(R.string.rows_play),
                                onClick = { presses.playInOrder(songs) },
                                modifier = Modifier.testTag("play-all"),
                                accented = true,
                            )
                            RoundAction(
                                Icons.Rounded.Shuffle,
                                stringResource(R.string.rows_shuffle),
                                onClick = { presses.playShuffled(songs) },
                                modifier = Modifier.testTag("shuffle-all"),
                            )
                        }
                    },
                arrange = { ArrangeSongs(filter, parts, presses) },
            )
        },
    ) { under ->
        Box(Modifier.fillMaxSize()) {
        LazyColumn(
            state = list,
            contentPadding = under,
            modifier = Modifier.fillMaxSize().testTag("songs"),
        ) {
            if (parts.isNotEmpty()) {
                item("chips") {
                    FilterChips(
                        filter = filter,
                        parts = parts,
                        onRemove = { part -> presses.refine { it.without(part) } },
                        onClear = presses::clearFilter,
                    )
                }
            }
            if (songs.isEmpty()) {
                item("none") {
                    EmptyState(
                        Icons.Rounded.SearchOff,
                        stringResource(R.string.library_no_songs_match),
                        modifier = Modifier.padding(top = 24.dp),
                        detail = stringResource(R.string.library_loosen_filters),
                        action = stringResource(R.string.library_clear_filters),
                        onAction = presses::clearFilter,
                    )
                }
            }
            itemsIndexed(songs, key = { _, track -> track.id.toString() }) { index, track ->
                TrackRow(
                    track,
                    onClick = { presses.play(songs, index) },
                    playing = track.id == playing,
                    onMore = { presses.options(track) },
                    selection = selection.row(track.id),
                )
            }
        }
        FastScroller(list, songs.size, Modifier.align(Alignment.TopEnd).padding(under))
        }
    }
}

@Composable
private fun ArrangeSongs(filter: TrackFilter, parts: List<FilterPart>, presses: SongsPresses) {
    val filters =
        if (parts.isEmpty()) stringResource(R.string.library_filters)
        else stringResource(R.string.library_filters_count, parts.size)
    ArrangeMenu(
        Icons.Rounded.Tune,
        stringResource(R.string.library_arrange, filter.orderLabel(words())),
        listOf(
            listOf(MenuEntry.Action(filters, Icons.Rounded.FilterList) { presses.filters() }),
            TrackOrder.entries.map { order ->
                MenuEntry.Choice(stringResource(order.label), order == filter.order) {
                    presses.refine {
                        if (order == it.order) it.copy(descending = !it.descending) else it.copy(order = order)
                    }
                }
            },
        ),
        tag = "sort-songs",
        lit = parts.isNotEmpty(),
    )
}

@Composable
private fun FilterChips(
    filter: TrackFilter,
    parts: List<FilterPart>,
    onRemove: (FilterPart) -> Unit,
    onClear: () -> Unit,
) {
    val words = words()
    LazyRow(
        contentPadding = PaddingValues(horizontal = Sizes.gutter, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        parts.forEach { part ->
            item(part.name) {
                InputChip(
                    selected = true,
                    onClick = { onRemove(part) },
                    label = { Text(filter.label(words, part), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    trailingIcon = {
                        Icon(
                            Icons.Rounded.Close,
                            stringResource(R.string.library_remove_named, filter.label(words, part)),
                            Modifier.size(FilterChipDefaults.IconSize),
                        )
                    },
                )
            }
        }
        item("clear") { TextButton(onClick = onClear) { Text(stringResource(R.string.library_clear)) } }
    }
}
