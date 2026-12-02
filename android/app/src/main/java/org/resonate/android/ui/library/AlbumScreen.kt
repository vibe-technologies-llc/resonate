package org.resonate.android.ui.library

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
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
import org.resonate.android.Words
import org.resonate.android.heldKey
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.clock
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.SongArtwork
import org.resonate.android.ui.components.SongSelectionBar
import org.resonate.android.ui.components.TrackRow
import org.resonate.android.ui.components.rememberArtwork
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.search.DownloadChooser
import org.resonate.android.ui.search.Downloads
import org.resonate.android.ui.search.OnlineSongSheet
import org.resonate.android.ui.search.onlineSongActions
import org.resonate.android.ui.shownArtist
import org.resonate.android.ui.theme.ArtworkTheme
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
    val page = loaded.valueOrNull()
    val album = page?.album
    val title = album?.shownTitle ?: screen.title.ifBlank { stringResource(R.string.library_unknown_album) }
    val cover = album?.artworkTrack ?: screen.artworkTrack ?: page?.tracks?.firstOrNull()?.id
    val owner = album?.artist ?: screen.artist
    val various = album?.variousArtists == true
    val seed = rememberSeedOf(rememberArtwork(cover, 0u, SEED_EDGE))
    val songs = page?.tracks.orEmpty()
    val selection = rememberSelection<ULong>()
    LaunchedEffect(songs) { selection.retain(songs.map { it.id }) }
    ArtworkTheme(seed) {
        CollectionPage(
            title,
            loaded,
            model.retry::again,
            tag = "album",
        selectionBar =
            if (!selection.active) null
            else {
                {
                    SongSelectionBar(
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
                                resonate.playNext(tracks)
                            },
                            MenuEntry.Action(
                                stringResource(R.string.library_add_to_queue),
                                Icons.AutoMirrored.Rounded.QueueMusic,
                            ) {
                                resonate.addToQueue(tracks)
                            },
                            MenuEntry.Action(
                                stringResource(R.string.library_add_to_playlist),
                                Icons.AutoMirrored.Rounded.PlaylistAdd,
                            ) {
                                sheets.addToPlaylist(tracks)
                            },
                        ),
                        if (tracks.none(resonate.features.tags::writable)) emptyList()
                        else listOf(
                            MenuEntry.Action(stringResource(R.string.library_edit_album_tags), Icons.Rounded.Edit) {
                                sheets.editTags(tracks)
                            }
                        ),
                        if (various || owner.isBlank()) emptyList()
                        else listOf(
                            MenuEntry.Action(stringResource(R.string.library_go_to_artist), Icons.Rounded.Person) {
                                navigator.open(Screen.Artist(owner, cover))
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
                    overline = stringResource(R.string.library_overline_album),
                    summary = collectionSummary(words(), shown.album?.year?.toString(), tracks = tracks),
                    onPlay = { resonate.playInOrder(tracks) },
                    onShuffle = { resonate.playShuffled(tracks) },
                    playable = tracks.isNotEmpty(),
                    link = {
                        if (various) ArtistLink(stringResource(R.string.library_various_artists), null, null)
                        else if (owner.isNotBlank())
                            ArtistLink(owner, cover) { navigator.open(Screen.Artist(owner, cover)) }
                    },
                ) { side ->
                    SongArtwork(cover, side, shape = MaterialTheme.shapes.extraLarge)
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
                                    onClick = { resonate.playback.play(tracks, row.index) },
                                    playing = track.id == playing,
                                    number = trackNumber(track, row.index),
                                    supporting = track.shownArtist(words()),
                                    note = clock(track.durationMs),
                                    onMore = { sheets.song(track) },
                                    selection = selection.row(track.id),
                                )
                            }
                        }
                        is AlbumRow.NotHeld -> {
                            val song = row.song
                            item("not-held:${song.disc}:${song.position}:${song.recording}:${song.title}") {
                                NotHeldSongRow(
                                    song,
                                    standing = standings[song.heldKey()],
                                    onDownload = {
                                        model.downloads.request(listOf(song)) { choosing = listOf(song) }
                                    },
                                    onMore = { acting = song },
                                    number = song.position?.toString().orEmpty(),
                                )
                            }
                        }
                    }
                }
            }
        }
    }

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

private const val SEED_EDGE = 96
