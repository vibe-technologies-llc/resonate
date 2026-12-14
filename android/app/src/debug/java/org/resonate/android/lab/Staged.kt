package org.resonate.android.lab

import android.content.Context
import android.content.res.Configuration
import android.os.LocaleList
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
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
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.unit.LayoutDirection
import java.util.Locale
import kotlin.coroutines.EmptyCoroutineContext
import org.resonate.android.Accent
import org.resonate.android.Appearance
import org.resonate.android.ThemeMode
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.CollectionOrder
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.ReleaseNotHeld
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.SyncedDevice
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.TrackFilter
import org.resonate.android.nativecore.TrackOrder
import org.resonate.android.nativecore.Transport
import org.resonate.android.ui.Repeat
import org.resonate.android.ui.components.LocalHeldCovers
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.SelectionRemoval
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.rememberSelection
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
import org.resonate.android.ui.navigation.rememberNavigator
import org.resonate.android.ui.player.MiniPlayerCapsule
import org.resonate.android.ui.player.MiniPlayerPresses
import org.resonate.android.ui.player.MiniPlayerState
import org.resonate.android.ui.player.NowPlayingScreen
import org.resonate.android.ui.player.NowPlayingState
import org.resonate.android.ui.player.PlayerExpansion
import org.resonate.android.ui.player.PlayerPresses
import org.resonate.android.ui.player.Playing
import org.resonate.android.ui.theme.LocalSchemeWork
import org.resonate.android.ui.theme.ResonateTheme
import org.resonate.android.ui.tools.LyricsPane
import org.resonate.android.ui.tools.LyricsPresses
import org.resonate.android.ui.tools.SingingAlong

@Composable
fun Staged(scene: LabScene, dark: Boolean, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val spoken = remember(context, scene.language) { context.speaking(scene.language) }
    CompositionLocalProvider(
        LocalContext provides spoken,
        LocalConfiguration provides spoken.resources.configuration,
        LocalResources provides spoken.resources,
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
    val queue = requireNotNull(scene.queue)
    val track = requireNotNull(queue.current)
    val position = remember(queue) { mutableLongStateOf(queue.positionMs) }
    Box(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface),
        contentAlignment = Alignment.BottomCenter,
    ) {
        MiniPlayerCapsule(
            MiniPlayerState(track, queue.playing, track.durationMs.toLong(), showProgress = true),
            position,
            Unpressed,
        )
    }
}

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
    PlayerPresses, MiniPlayerPresses, LyricsPresses, LibraryPresses, SongsPresses,
    AlbumsPresses, ArtistsPresses, PlaylistsPresses, AlbumPresses, ArtistPresses, PlaylistPresses {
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
}
