package org.resonate.android.ui.library

import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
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
import org.resonate.android.nativecore.ArtistInformation
import org.resonate.android.nativecore.ReleaseNotHeld
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.ArtistPortrait
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.Picture
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.TrackRow
import org.resonate.android.ui.components.rememberArtwork
import org.resonate.android.ui.components.rememberPicture
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.search.DownloadChooser
import org.resonate.android.ui.search.Downloads
import org.resonate.android.ui.search.OnlineSongSheet
import org.resonate.android.ui.search.onlineSongActions
import org.resonate.android.ui.theme.ArtworkTheme
import org.resonate.android.ui.theme.rememberSeedOf
import org.resonate.android.words

data class ArtistPage(
    val albums: List<AlbumHit>,
    val tracks: List<Track>,
    val releasesLacked: List<ReleaseNotHeld>,
    val songsLacked: List<SearchSong>,
)

class ArtistViewModel(private val resonate: Resonate, name: String) : ViewModel() {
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
                resonate.read { native -> withContext(Dispatchers.IO) { native.learnArtistDiscography(name) } }
            if (learned.getOrDefault(false)) retry.again()
            do {
                val read =
                    resonate
                        .read { native -> withContext(Dispatchers.IO) { native.learnArtistSongs(name) } }
                        .getOrDefault(0u)
                if (read > 0u) retry.again()
            } while (read > 0u)
            do {
                val covered =
                    resonate
                        .read { native -> withContext(Dispatchers.IO) { native.learnArtistCovers(name) } }
                        .getOrDefault(0u)
                if (covered > 0u) retry.again()
            } while (covered > 0u)
        }
    }

    val page: StateFlow<Loaded<ArtistPage>> =
        combine(
                resonate.catalogRead(retry) { native -> ArtistPage(
                        native.albumsBy(name),
                        native.artistTracks(name),
                        native.artistReleasesNotHeld(name),
                        native.artistSongsNotHeld(name),
                    ) },
                resonate.library.allTracks,
            ) { loaded, _ ->
                when (loaded) {
                    is Loaded.Ready -> Loaded.Ready(loaded.value.copy(tracks = resonate.current(loaded.value.tracks)))
                    else -> loaded
                }
            }
            .stateIn(viewModelScope, shared, Loaded.Loading)

    private val learned = MutableStateFlow<ArtistInformation?>(null)
    private var learnedFor: ULong? = null

    val information: StateFlow<ArtistInformation?> = learned.asStateFlow()

    val playing: StateFlow<ULong?> = resonate.playingId().stateIn(viewModelScope, shared, null)

    fun learn(song: ULong) {
        if (song == learnedFor) return
        learnedFor = song
        viewModelScope.launch {
            resonate
                .read { native -> withContext(Dispatchers.IO) { native.artistInformation(song) } }
                .onSuccess { found -> if (song == learnedFor) learned.value = found }
        }
    }
}

data class ArtistScreenState(
    val name: String,
    val portraitSong: ULong?,
    val page: Loaded<ArtistPage>,
    val information: ArtistInformation?,
    val playing: ULong?,
    val standings: Map<String, DownloadState>,
)

interface ArtistPresses : CollectionPresses {
    fun retryArtist()
    fun addToPlaylist(songs: List<Track>)
    fun openArtistAlbum(album: AlbumHit)
    fun openUnheldRelease(release: ReleaseNotHeld)
    fun downloadPageSong(song: SearchSong)
    fun pageSongOptions(song: SearchSong)
    fun openArtistLink(link: String)
}

private class ModelArtistPresses(
    private val resonate: Resonate,
    private val model: ArtistViewModel,
    private val navigator: Navigator,
    private val sheets: Sheets,
    private val openRelease: (ReleaseNotHeld) -> Unit,
    private val choose: (List<SearchSong>) -> Unit,
    private val act: (SearchSong) -> Unit,
) : ArtistPresses, CollectionPresses by ModelCollectionPresses(resonate, sheets) {
    override fun retryArtist() = model.retry.again()

    override fun addToPlaylist(songs: List<Track>) = sheets.addToPlaylist(songs)

    override fun openArtistAlbum(album: AlbumHit) {
        navigator.open(album.screen)
    }

    override fun openUnheldRelease(release: ReleaseNotHeld) = openRelease(release)

    override fun downloadPageSong(song: SearchSong) {
        model.downloads.request(listOf(song)) { choose(listOf(song)) }
    }

    override fun pageSongOptions(song: SearchSong) = act(song)

    override fun openArtistLink(link: String) {
        resonate.host.open(Uri.parse(link))
    }
}

@Composable
fun ArtistScreen(screen: Screen.Artist) {
    val model = resonateViewModel(key = "artist:${screen.name}") { ArtistViewModel(it, screen.name) }
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val loaded by model.page.collectAsStateWithLifecycle()
    val information by model.information.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    val standings by model.standings.collectAsStateWithLifecycle()
    var openRelease by remember { mutableStateOf<ReleaseNotHeld?>(null) }
    var choosing by remember { mutableStateOf<List<SearchSong>?>(null) }
    var acting by remember { mutableStateOf<SearchSong?>(null) }
    val portraitSong = screen.artworkTrack ?: loaded.valueOrNull()?.tracks?.firstOrNull()?.id
    val name = screen.name.ifBlank { stringResource(R.string.unknown_artist) }
    LaunchedEffect(portraitSong) { portraitSong?.let(model::learn) }
    ArtistScreen(
        ArtistScreenState(name, portraitSong, loaded, information, playing, standings),
        ModelArtistPresses(
            resonate, model, navigator, sheets, { openRelease = it }, { choosing = it }, { acting = it },
        ),
    )

    openRelease?.let { release ->
        UnheldReleaseSheet(
            resonate,
            name,
            release,
            standings,
            onDownload = { songs -> model.downloads.request(songs) { choosing = songs } },
            dismiss = { openRelease = null },
        )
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

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ArtistScreen(state: ArtistScreenState, presses: ArtistPresses) {
    var everySong by rememberSaveable { mutableStateOf(false) }
    var everySongLacked by rememberSaveable { mutableStateOf(false) }
    val page = state.page.valueOrNull()
    val portraitSong = state.portraitSong
    val portraitEdge = with(LocalDensity.current) { NARROW_HEADER_COVER_AT_MOST.roundToPx() }
    val picture = rememberPicture(state.information?.picture, portraitEdge)
    val seed = rememberSeedOf(picture ?: rememberArtwork(portraitSong, 0u, 96))
    val every = page?.tracks.orEmpty()
    val listed = if (everySong || every.size <= SONGS_FOLDED) every else every.take(SONGS_FOLDED)
    val selection = rememberSelection<ULong>()
    LaunchedEffect(listed) { selection.retain(listed) { it.id } }
    ArtworkTheme(seed) {
        CollectionPage(
            state.name,
            state.page,
            presses::retryArtist,
            tag = "artist",
            selectionBar =
                if (!selection.active) null
                else {
                    {
                        presses.SelectionBar(
                            tracks = selection.picked(listed) { it.id },
                            onSelectAll = { selection.selectAll(listed.map { it.id }) },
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
                        )
                    ),
                    description = stringResource(R.string.library_artist_options),
                )
            },
        ) { shown ->
            val tracks = shown.tracks
            val about = state.information
            item("header") {
                CollectionHeader(
                    title = state.name,
                    overline =
                        about?.let { artistLine(it.kind, it.country, it.area) }?.ifBlank { null }
                            ?: stringResource(R.string.library_overline_artist),
                    summary =
                        collectionSummary(
                            words(),
                            shown.albums.size.takeIf { it > 0 }?.let {
                                pluralStringResource(R.plurals.count_albums, it, it)
                            },
                            tracks = tracks,
                        ),
                    onPlay = { presses.playInOrder(tracks) },
                    onShuffle = { presses.playShuffled(tracks) },
                    playable = tracks.isNotEmpty(),
                    extra =
                        about?.genres?.takeIf { it.isNotEmpty() }?.let { genres ->
                            { _ ->
                                FlowRow(
                                    horizontalArrangement = Arrangement.spacedBy(6.dp, androidx.compose.ui.Alignment.CenterHorizontally),
                                    verticalArrangement = Arrangement.spacedBy(6.dp),
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    genres.take(GENRES_SHOWN).forEach { Tag(it) }
                                }
                            }
                        },
                    coverShape = CircleShape,
                ) { side ->
                    Portrait(picture, portraitSong, side)
                }
            }
            if (shown.albums.isNotEmpty()) {
                item("albums-title") { SectionHeader(stringResource(R.string.library_shelf_albums)) }
                item("albums") {
                    Shelf(shown.albums, key = { it.key }) { album ->
                        AlbumCard(
                            album,
                            onClick = { presses.openArtistAlbum(album) },
                            modifier = Modifier.width(Shelves.albumWidth),
                            detail = album.year?.toString(),
                        )
                    }
                }
            }
            if (shown.releasesLacked.isNotEmpty()) {
                item("releases-lacked-title") {
                    val count = shown.releasesLacked.size
                    SectionHeader(pluralStringResource(R.plurals.library_not_held_releases, count, count))
                }
                item("releases-lacked") {
                    Shelf(shown.releasesLacked, key = { it.group }) { release ->
                        UnheldReleaseCard(
                            release,
                            onClick = { presses.openUnheldRelease(release) },
                            modifier = Modifier.width(Shelves.albumWidth),
                        )
                    }
                }
            }
            if (tracks.isEmpty()) {
                item("empty") { EmptyCollection(detail = stringResource(R.string.library_artist_no_songs)) }
            } else {
                item("songs-title") {
                    SectionHeader(
                        stringResource(R.string.library_shelf_songs),
                        action =
                            when {
                                tracks.size <= SONGS_FOLDED -> null
                                everySong -> stringResource(R.string.library_show_fewer)
                                else -> stringResource(R.string.library_show_all, tracks.size)
                            },
                        onAction = { everySong = !everySong },
                    )
                }
                listed.forEachIndexed { index, track ->
                    item("song:$index:${track.id}") {
                        TrackRow(
                            track,
                            onClick = { presses.play(tracks, index) },
                            playing = track.id == state.playing,
                            supporting = track.album.ifBlank { track.artist },
                            onMore = { presses.songOptions(track) },
                            selection = selection.row(track.id),
                        )
                    }
                }
            }
            if (shown.songsLacked.isNotEmpty()) {
                val lacked = shown.songsLacked
                item("songs-lacked-title") {
                    SectionHeader(
                        pluralStringResource(R.plurals.library_not_held_songs, lacked.size, lacked.size),
                        action =
                            when {
                                lacked.size <= SONGS_LACKED_FOLDED -> null
                                everySongLacked -> stringResource(R.string.library_show_fewer)
                                else -> stringResource(R.string.library_show_all, lacked.size)
                            },
                        onAction = { everySongLacked = !everySongLacked },
                    )
                }
                firstOf(lacked, everySongLacked).forEachIndexed { index, song ->
                    item("song-lacked:$index:${song.recording}:${song.title}") {
                        NotHeldSongRow(
                            song,
                            standing = state.standings[song.heldKey()],
                            onDownload = { presses.downloadPageSong(song) },
                            onMore = { presses.pageSongOptions(song) },
                            withAlbum = true,
                        )
                    }
                }
            }
            val links = about?.links.orEmpty().distinct()
            if (links.isNotEmpty()) {
                item("links-title") { SectionHeader(stringResource(R.string.library_artist_elsewhere)) }
                links.forEach { link ->
                    item("link:$link") {
                        ListItem(
                            modifier = Modifier.clickable { presses.openArtistLink(link) },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            leadingContent = { Icon(Icons.Rounded.Link, contentDescription = null) },
                            supportingContent = { Text(link, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        ) {
                            Text(siteOf(link), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Portrait(picture: android.graphics.Bitmap?, song: ULong?, side: Dp) {
    if (picture != null) Picture(picture, Modifier.size(side), CircleShape, Icons.Rounded.Person)
    else ArtistPortrait(song, side)
}

@Composable
private fun Tag(text: String) {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        shape = MaterialTheme.shapes.small,
    ) {
        Text(text, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp))
    }
}

fun siteOf(link: String): String =
    link.substringAfter("://").substringBefore('/').removePrefix("www.").ifBlank { link }

private const val SONGS_FOLDED = 5
private const val GENRES_SHOWN = 6
