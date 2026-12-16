package org.resonate.android.ui.library

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.DownloadPlan
import org.resonate.android.R
import org.resonate.android.heldKey
import org.resonate.android.nativecore.ExploreScope
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Mix
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.SuggestedSearch
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.PlaylistCover
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.TrackRow
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.search.DownloadCard
import org.resonate.android.ui.search.DownloadChooser
import org.resonate.android.ui.search.Downloads
import org.resonate.android.words

data class MixPage(val tracks: List<Track>, val covers: List<ULong>)

class FavouritesViewModel(resonate: Resonate) : ViewModel() {
    private val shared = SharingStarted.WhileSubscribed(5_000)

    val tracks: StateFlow<Loaded<List<Track>>> =
        resonate.library.allTracks
            .map { songs -> Loaded.Ready(songs.filter { it.favourite }) }
            .stateIn(viewModelScope, shared, Loaded.Ready(resonate.library.allTracks.value.filter { it.favourite }))

    val playing: StateFlow<ULong?> = resonate.playingId().stateIn(viewModelScope, shared, null)
}

class MixViewModel(private val resonate: Resonate, mix: Mix) : ViewModel() {
    private val shared = SharingStarted.WhileSubscribed(5_000)

    val retry = Retry()

    val page: StateFlow<Loaded<MixPage>> =
        combine(
                resonate.catalogRead(retry, follow = false) { native ->
                    val filter = mix.filter()
                    MixPage(filteredFully(native, filter), native.picturedBy(filter))
                },
                resonate.library.allTracks,
            ) { loaded, _ ->
                when (loaded) {
                    is Loaded.Ready -> Loaded.Ready(loaded.value.copy(tracks = resonate.current(loaded.value.tracks)))
                    else -> loaded
                }
            }
            .stateIn(viewModelScope, shared, Loaded.Loading)

    val playing: StateFlow<ULong?> = resonate.playingId().stateIn(viewModelScope, shared, null)
}

class SuggestedViewModel(private val resonate: Resonate, search: SuggestedSearch) : ViewModel() {
    private val shared = SharingStarted.WhileSubscribed(5_000)

    val retry = Retry()

    val page: StateFlow<Loaded<MixPage>> =
        combine(
                resonate.catalogRead(retry, follow = false) { native ->
                    val asked = search.native()
                    MixPage(
                        savedSearchFully(native, asked),
                        native.measureSavedSearch(asked).covers,
                    )
                },
                resonate.library.allTracks,
            ) { loaded, _ ->
                when (loaded) {
                    is Loaded.Ready -> Loaded.Ready(loaded.value.copy(tracks = resonate.current(loaded.value.tracks)))
                    else -> loaded
                }
            }
            .stateIn(viewModelScope, shared, Loaded.Loading)

    val playing: StateFlow<ULong?> = resonate.playingId().stateIn(viewModelScope, shared, null)
}

data class SongCollectionState(
    val title: String,
    val overline: String,
    val loaded: Loaded<List<Track>>,
    val playing: ULong?,
    val tag: String,
    val empty: String,
    val detail: String? = null,
    val canKeep: Boolean = false,
)

data class SongCollectionExplore(
    val active: Boolean,
    val note: Int?,
    val failed: Boolean,
    val suggested: List<ExploreSong>,
    val queued: Set<String>,
)

interface SongCollectionPresses : CollectionPresses {
    fun retryCollection()
    fun addCollectionToPlaylist(tracks: List<Track>)
    fun keepCollection()
    fun playCollection(tracks: List<Track>, index: Int, shuffled: Boolean)
    fun toggleCollectionExplore()
    fun retryCollectionExplore()
    fun downloadCollectionOffer(offer: SearchSong)
    fun dismissCollectionOffer(uri: String)
}

private class ModelSongCollectionPresses(
    resonate: Resonate,
    private val sheets: Sheets,
    private val retry: () -> Unit,
    private val keep: (() -> Unit)?,
    private val blended: (List<Track>, Int, Boolean) -> Unit,
    private val toggleExplore: () -> Unit,
    private val retryExplore: () -> Unit,
    private val downloadOffer: (SearchSong) -> Unit,
    private val dismissOffer: (String) -> Unit,
) : SongCollectionPresses, CollectionPresses by ModelCollectionPresses(resonate, sheets) {
    override fun retryCollection() = retry()

    override fun addCollectionToPlaylist(tracks: List<Track>) = sheets.addToPlaylist(tracks)

    override fun keepCollection() {
        keep?.invoke()
    }

    override fun playCollection(tracks: List<Track>, index: Int, shuffled: Boolean) =
        blended(tracks, index, shuffled)

    override fun toggleCollectionExplore() = toggleExplore()

    override fun retryCollectionExplore() = retryExplore()

    override fun downloadCollectionOffer(offer: SearchSong) = downloadOffer(offer)

    override fun dismissCollectionOffer(uri: String) = dismissOffer(uri)
}

@Composable
fun favouritesState(loaded: Loaded<List<Track>>, playing: ULong?) =
    SongCollectionState(
        title = stringResource(R.string.library_favourites),
        overline = stringResource(R.string.library_overline_playlist),
        loaded = loaded,
        playing = playing,
        tag = "favourites",
        empty = stringResource(R.string.library_favourites_empty),
    )

@Composable
fun suggestedState(name: String, detail: String, loaded: Loaded<List<Track>>, playing: ULong?) =
    SongCollectionState(
        title = name,
        overline = stringResource(R.string.library_made_for_you),
        detail = detail,
        loaded = loaded,
        playing = playing,
        tag = "suggested",
        empty = stringResource(R.string.library_suggested_empty),
        canKeep = true,
    )

@Composable
fun FavouritesScreen() {
    val model = resonateViewModel { FavouritesViewModel(it) }
    val loaded by model.tracks.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    SongCollection(favouritesState(loaded, playing), onRetry = {}, cover = { FavouritesCover(it) })
}

@Composable
fun FavouritesCover(side: Dp) {
    ShapeCover(side, MaterialShapes.Heart.toShape())
}

@Composable
fun MixScreen(mix: Mix) {
    val model = resonateViewModel(key = "mix:${mix.name}") { MixViewModel(it, mix) }
    val loaded by model.page.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    val covers = loaded.valueOrNull()?.covers.orEmpty()
    SongCollection(
        state = SongCollectionState(
            title = stringResource(mix.title),
            overline = stringResource(R.string.library_made_for_you),
            detail = stringResource(mix.subtitle),
            loaded = loaded.map { it.tracks },
            playing = playing,
            tag = "mix",
            empty = stringResource(R.string.library_mix_empty),
        ),
        onRetry = model.retry::again,
        exploreScope = ExploreScope.Filtered(mix.filter()),
    ) { side ->
        PlaylistCover(covers, side, shape = MaterialTheme.shapes.extraLarge)
    }
}

@Composable
fun SuggestedScreen(suggested: Screen.Suggested) {
    val resonate = LocalResonate.current
    val model =
        resonateViewModel(key = "suggested:${suggested.name}:${suggested.search}") {
            SuggestedViewModel(it, suggested.search)
        }
    val loaded by model.page.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    val covers = loaded.valueOrNull()?.covers.orEmpty()
    SongCollection(
        state = suggestedState(suggested.name, suggested.detail, loaded.map { it.tracks }, playing),
        onRetry = model.retry::again,
        exploreScope = ExploreScope.Saved(suggested.search.native()),
        keep = { resonate.features.keepSearchAsPlaylist(suggested.name, suggested.search.native()) },
    ) { side ->
        PlaylistCover(covers, side, shape = MaterialTheme.shapes.extraLarge)
    }
}

private fun <T, R> Loaded<T>.map(transform: (T) -> R): Loaded<R> =
    when (this) {
        Loaded.Loading -> Loaded.Loading
        Loaded.Failed -> Loaded.Failed
        is Loaded.Ready -> Loaded.Ready(transform(value))
    }

@Composable
private fun SongCollection(
    state: SongCollectionState,
    onRetry: () -> Unit,
    keep: (() -> Unit)? = null,
    exploreScope: ExploreScope? = null,
    cover: @Composable (Dp) -> Unit,
) {
    val resonate = LocalResonate.current
    val sheets = LocalSheets.current
    val exploreEnabled by resonate.features.explore.collectAsStateWithLifecycle()
    val online by resonate.features.online.collectAsStateWithLifecycle()
    val jobs by resonate.features.downloads.jobs.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val downloads = remember(resonate, scope) { Downloads(resonate, scope) }
    var mixExplore by remember(exploreScope, exploreEnabled) { mutableStateOf(false) }
    var exploreRetry by remember(exploreScope) { mutableIntStateOf(0) }
    var dismissed by remember(exploreScope) { mutableStateOf(emptySet<String>()) }
    var choosing by remember(exploreScope) { mutableStateOf<SearchSong?>(null) }
    val mixFeed = rememberMixExplore(exploreScope, exploreScope != null && exploreEnabled && mixExplore, exploreRetry)
    val suggested =
        if (exploreScope != null && exploreEnabled && mixExplore) {
            mixFeed.valueOrNull()?.songs.orEmpty().filter { it.song.uri !in dismissed }
        } else {
            emptyList()
        }
    val playBlended: (List<Track>, Int, Boolean) -> Unit = { shown, startAt, shuffled ->
        if (mixExplore && suggested.isNotEmpty()) {
            scope.launch {
                val byId = shown.associateBy { it.id }
                val queue =
                    withContext(Dispatchers.IO) {
                        runCatching {
                            resonate.library.holding { native ->
                                native.weaveMixQueue(shown.map { it.id }, suggested, shuffled)
                            }
                        }.getOrNull()
                    }
                if (!queue.isNullOrEmpty()) {
                    resonate.playback.playMixed(queue, byId, if (shuffled) 0 else startAt)
                } else if (shuffled) {
                    resonate.playShuffled(shown)
                } else {
                    resonate.playInOrder(shown)
                }
            }
        } else if (shuffled) {
            resonate.playShuffled(shown)
        } else {
            resonate.playback.play(shown, startAt)
        }
    }
    val presses =
        ModelSongCollectionPresses(
            resonate,
            sheets,
            retry = onRetry,
            keep = keep,
            blended = playBlended,
            toggleExplore = { mixExplore = !mixExplore },
            retryExplore = { exploreRetry++ },
            downloadOffer = { offer -> downloads.request(listOf(offer)) { choosing = offer } },
            dismissOffer = { uri -> dismissed = dismissed + uri },
        )
    val explore =
        if (exploreScope != null && exploreEnabled) {
            SongCollectionExplore(
                active = mixExplore,
                note = exploreNote(mixExplore, online, mixFeed, suggested),
                failed = mixFeed is Loaded.Failed,
                suggested = suggested,
                queued = DownloadPlan.held(jobs),
            )
        } else {
            null
        }
    SongCollectionPage(state, presses, explore, downloadCard = { DownloadCard(downloads) }, cover = cover)
    choosing?.let { song -> DownloadChooser(song, downloads) { choosing = null } }
}

@Composable
fun SongCollectionPage(
    state: SongCollectionState,
    presses: SongCollectionPresses,
    explore: SongCollectionExplore? = null,
    downloadCard: @Composable () -> Unit = {},
    cover: @Composable (Dp) -> Unit,
) {
    val tracks = state.loaded.valueOrNull().orEmpty()
    val selection = rememberSelection<ULong>()
    LaunchedEffect(tracks) { selection.retain(tracks) { it.id } }
    val suggested = explore?.suggested.orEmpty()
    CollectionPage(
        state.title,
        state.loaded,
        presses::retryCollection,
        tag = state.tag,
        selectionBar =
            if (!selection.active) null
            else {
                {
                    presses.SelectionBar(
                        tracks = selection.picked(tracks) { it.id },
                        onSelectAll = { selection.selectAll(tracks.map { it.id }) },
                        onClose = selection::clear,
                    )
                }
            },
        actions = {
            OverflowMenu(
                listOf(
                    listOf(
                        MenuEntry.Action(
                            stringResource(R.string.library_play_next),
                            Icons.AutoMirrored.Rounded.PlaylistPlay,
                        ) {
                            presses.playNext(tracks)
                        },
                        MenuEntry.Action(
                            stringResource(R.string.library_add_to_queue),
                            Icons.AutoMirrored.Rounded.QueueMusic,
                        ) {
                            presses.addToQueue(tracks)
                        },
                        MenuEntry.Action(
                            stringResource(R.string.library_add_to_playlist),
                            Icons.AutoMirrored.Rounded.PlaylistAdd,
                        ) {
                            presses.addCollectionToPlaylist(tracks)
                        },
                    )
                ) + if (state.canKeep) {
                    listOf(
                        listOf(
                            MenuEntry.Action(
                                stringResource(R.string.library_keep_as_playlist),
                                Icons.AutoMirrored.Rounded.PlaylistAdd,
                                run = presses::keepCollection,
                            )
                        )
                    )
                } else {
                    emptyList()
                },
                description = stringResource(R.string.library_options_for, state.title),
            )
        },
    ) { shown ->
        item("header") {
            CollectionHeader(
                title = state.title,
                overline = state.overline,
                summary = collectionSummary(words(), tracks = shown),
                extra =
                    state.detail?.let { text ->
                        { align ->
                            Text(
                                text,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = align,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    },
                onPlay = { presses.playCollection(shown, 0, false) },
                onShuffle = { presses.playCollection(shown, 0, true) },
                playable = shown.isNotEmpty(),
                below = explore?.let {
                    {
                        ExploreMixToggle(
                            enabled = it.active,
                            onToggle = presses::toggleCollectionExplore,
                            note = it.note,
                            onRetry = if (it.failed) presses::retryCollectionExplore else null,
                        )
                    }
                },
                cover = cover,
            )
        }
        if (explore?.active == true) item("explore-downloads") { downloadCard() }
        if (shown.isEmpty()) item("empty") { EmptyCollection(detail = state.empty) }
        val entries =
            if (suggested.isNotEmpty()) weaveAndroidMix(shown, suggested)
            else shown.mapIndexed { index, track -> MixListEntry.Local(track, index) }
        entries.forEachIndexed { index, entry ->
            when (entry) {
                is MixListEntry.Local -> {
                    val track = entry.track
                    item("row:$index:${track.id}") {
                        TrackRow(
                            track,
                            onClick = { presses.playCollection(shown, index, false) },
                            playing = track.id == state.playing,
                            onMore = { presses.songOptions(track) },
                            selection = selection.row(track.id),
                        )
                    }
                }
                is MixListEntry.Suggested -> {
                    val offer = entry.song
                    item("suggested:$index:${offer.song.uri}") {
                        ExploreWovenRow(
                            offer = offer,
                            queued = offer.download.heldKey() in explore?.queued.orEmpty(),
                            onPlay = { presses.playCollection(shown, index, false) },
                            onDownload = { presses.downloadCollectionOffer(offer.download) },
                            onDismiss = { presses.dismissCollectionOffer(offer.song.uri) },
                        )
                    }
                }
            }
        }
    }
}
