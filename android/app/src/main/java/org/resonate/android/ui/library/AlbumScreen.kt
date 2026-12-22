package org.resonate.android.ui.library

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Person
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.DownloadPlan
import org.resonate.android.DownloadState
import org.resonate.android.R
import org.resonate.android.heldKey
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.clock
import org.resonate.android.ui.components.Credit
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.SongArtwork
import org.resonate.android.ui.components.TrackRow
import org.resonate.android.ui.components.rememberArtwork
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.search.DownloadChooser
import org.resonate.android.ui.search.Downloads
import org.resonate.android.ui.search.OnlineSongSheet
import org.resonate.android.ui.search.onlineSongActions
import org.resonate.android.ui.shownArtist
import org.resonate.android.ui.theme.SleeveTheme
import org.resonate.android.ui.theme.rememberSeedOf
import org.resonate.android.words

data class AlbumPage(val album: AlbumHit?, val tracks: List<Track>, val notHeld: List<SearchSong>)

class AlbumViewModel(private val resonate: Resonate, key: String) : ViewModel() {
    private val shared = SharingStarted.WhileSubscribed(5_000)

    val retry = Retry()
    val downloads = Downloads(resonate, viewModelScope)

    val standings: StateFlow<Map<String, DownloadState>> =
        resonate.features.downloads.jobs
            .map(DownloadPlan::standings)
            .distinctUntilChanged()
            .stateIn(viewModelScope, shared, emptyMap())

    init {
        viewModelScope.launch {
            val learned =
                resonate.read { native -> withContext(Dispatchers.IO) { native.learnAlbumSongs(key) } }
            if (learned.getOrDefault(false)) retry.again()
        }
    }

    val page: StateFlow<Loaded<AlbumPage>> =
        combine(
                resonate.catalogRead(retry) { native -> AlbumPage(native.album(key), native.albumTracks(key), native.albumSongsNotHeld(key)) },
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

data class AlbumScreenState(
    val title: String,
    val artist: String,
    val artworkTrack: ULong?,
    val page: Loaded<AlbumPage>,
    val playing: ULong?,
    val standings: Map<String, DownloadState>,
    val tagsWritable: Boolean,
)

interface AlbumPresses : CollectionPresses {
    fun retryAlbum()
    fun addToPlaylist(songs: List<Track>)
    fun editAlbumTags(songs: List<Track>)
    fun openAlbumArtist(name: String, artworkTrack: ULong?)
    fun downloadPageSong(song: SearchSong)
    fun pageSongOptions(song: SearchSong)
}

private class ModelAlbumPresses(
    resonate: Resonate,
    private val model: AlbumViewModel,
    private val navigator: Navigator,
    private val sheets: Sheets,
    private val choose: (List<SearchSong>) -> Unit,
    private val act: (SearchSong) -> Unit,
) : AlbumPresses, CollectionPresses by ModelCollectionPresses(resonate, sheets) {
    override fun retryAlbum() = model.retry.again()

    override fun addToPlaylist(songs: List<Track>) = sheets.addToPlaylist(songs)

    override fun editAlbumTags(songs: List<Track>) = sheets.editTags(songs)

    override fun openAlbumArtist(name: String, artworkTrack: ULong?) {
        navigator.open(Screen.Artist(name, artworkTrack))
    }

    override fun downloadPageSong(song: SearchSong) {
        model.downloads.request(listOf(song)) { choose(listOf(song)) }
    }

    override fun pageSongOptions(song: SearchSong) = act(song)
}

@Composable
fun AlbumScreen(screen: Screen.Album) {
    val model = resonateViewModel(key = "album:${screen.key}") { AlbumViewModel(it, screen.key) }
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val loaded by model.page.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    val standings by model.standings.collectAsStateWithLifecycle()
    var acting by remember { mutableStateOf<SearchSong?>(null) }
    var choosing by remember { mutableStateOf<List<SearchSong>?>(null) }
    AlbumScreen(
        AlbumScreenState(
            screen.title, screen.artist, screen.artworkTrack, loaded, playing, standings,
            tagsWritable = loaded.valueOrNull()?.tracks.orEmpty().any(resonate.features.tags::writable),
        ),
        ModelAlbumPresses(resonate, model, navigator, sheets, { choosing = it }, { acting = it }),
    )

    acting?.let { song ->
        OnlineSongSheet(
            song = song,
            held = false,
            dismiss = { acting = null },
            actions =
                onlineSongActions(
                    save = { resonate.features.saveWanted(listOf(song)) },
                    download = { model.downloads.request(listOf(song)) { choosing = listOf(song) } },
                    album = null,
                    artist = null,
                ),
        )
    }
    choosing?.let { songs -> DownloadChooser(songs, model.downloads) { choosing = null } }
}

@Composable
fun AlbumScreen(state: AlbumScreenState, presses: AlbumPresses) {
    val page = state.page.valueOrNull()
    val album = page?.album
    val title = album?.shownTitle ?: state.title.ifBlank { stringResource(R.string.library_unknown_album) }
    val cover = album?.artworkTrack ?: state.artworkTrack ?: page?.tracks?.firstOrNull()?.id
    val owner = album?.artist ?: state.artist
    val various = album?.variousArtists == true
    val seed = rememberSeedOf(rememberArtwork(cover, 0u, SEED_EDGE))
    val songs = page?.tracks.orEmpty()
    val selection = rememberSelection<ULong>()
    LaunchedEffect(songs) { selection.retain(songs) { it.id } }
    SleeveTheme(seed) {
        CollectionPage(
            title,
            state.page,
            presses::retryAlbum,
            tag = "album",
            selectionBar =
                if (!selection.active) null
                else {
                    {
                        presses.SelectionBar(
                            tracks = selection.picked(songs) { it.id },
                            onSelectAll = { selection.selectAll(songs.map { it.id }) },
                            onClose = selection::clear,
                        )
                    }
                },
            actions = {
                val tracks = page?.tracks.orEmpty()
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
                                presses.addToPlaylist(tracks)
                            },
                        ),
                        if (!state.tagsWritable) emptyList()
                        else listOf(
                            MenuEntry.Action(stringResource(R.string.library_edit_album_tags), Icons.Rounded.Edit) {
                                presses.editAlbumTags(tracks)
                            }
                        ),
                        if (various || owner.isBlank()) emptyList()
                        else listOf(
                            MenuEntry.Action(stringResource(R.string.library_go_to_artist), Icons.Rounded.Person) {
                                presses.openAlbumArtist(owner, cover)
                            }
                        ),
                    ),
                    description = stringResource(R.string.library_album_options),
                )
            },
        ) { shown ->
            val tracks = shown.tracks
            item("header") {
                CollectionHeader(
                    title = title,
                    summary = collectionSummary(words(), shown.album?.year?.toString(), tracks = tracks),
                    onPlay = { presses.playInOrder(tracks) },
                    onShuffle = { presses.playShuffled(tracks) },
                    playable = tracks.isNotEmpty(),
                    credit =
                        when {
                            various -> Credit(stringResource(R.string.library_various_artists), supplied = false)
                            owner.isBlank() -> null
                            else -> Credit(owner) { presses.openAlbumArtist(owner, cover) }
                        },
                    spec = sharedSpec(words(), tracks),
                ) { side ->
                    SongArtwork(cover, side, shape = RectangleShape)
                }
            }
            if (tracks.isEmpty()) item("empty") { EmptyCollection() }
            val discs = discsOf(tracks, shown.notHeld)
            discs.forEach { disc ->
                if (discs.size > 1) {
                    item("disc:${disc.number}") { SectionHeader(discTitle(words(), disc.number)) }
                }
                disc.rows.forEach { row ->
                    when (row) {
                        is AlbumRow.Held -> {
                            val track = row.track
                            item("row:${row.index}:${track.id}") {
                                TrackRow(
                                    track,
                                    onClick = { presses.play(tracks, row.index) },
                                    playing = track.id == state.playing,
                                    number = trackNumber(track, row.index),
                                    supporting = track.shownArtist(words()).takeIf { it != owner }.orEmpty(),
                                    note = clock(track.durationMs),
                                    onMore = { presses.songOptions(track) },
                                    selection = selection.row(track.id),
                                )
                            }
                        }
                        is AlbumRow.NotHeld -> {
                            val song = row.song
                            item("not-held:${song.disc}:${song.position}:${song.recording}:${song.title}") {
                                NotHeldSongRow(
                                    song,
                                    standing = state.standings[song.heldKey()],
                                    onDownload = { presses.downloadPageSong(song) },
                                    onMore = { presses.pageSongOptions(song) },
                                    number = song.position?.toString().orEmpty(),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

private const val SEED_EDGE = 96
