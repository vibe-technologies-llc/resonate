package org.resonate.android.ui.library

import android.content.ActivityNotFoundException
import android.util.Log
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.UploadFile
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.PlaylistFiles
import org.resonate.android.R
import org.resonate.android.TogetherWords
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.CollectionOrder
import org.resonate.android.nativecore.ListeningParty
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.nativecore.SharedPlaylist
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.components.ArtistPortrait
import org.resonate.android.ui.components.CollectionRow
import org.resonate.android.ui.components.IconTile
import org.resonate.android.ui.components.RoundAction
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.bleeding
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.together.rememberPasteALink
import org.resonate.android.words

@get:StringRes
val CollectionOrder.label: Int
    get() =
        when (this) {
            CollectionOrder.ALPHABETICAL -> R.string.library_order_name
            CollectionOrder.ARTIST -> R.string.library_order_artist
            CollectionOrder.YEAR -> R.string.library_order_year
            CollectionOrder.ADDED -> R.string.library_order_recently_added
            CollectionOrder.PLAYS -> R.string.library_order_most_played
        }

private val artistOrders = listOf(CollectionOrder.ALPHABETICAL, CollectionOrder.ADDED, CollectionOrder.PLAYS)

@Composable
private fun ArrangeCollections(
    order: CollectionOrder,
    orders: List<CollectionOrder>,
    onOrder: (CollectionOrder) -> Unit,
) {
    ArrangeMenu(
        Icons.AutoMirrored.Rounded.Sort,
        stringResource(R.string.library_arrange, stringResource(order.label)),
        listOf(
            orders.map { choice ->
                MenuEntry.Choice(stringResource(choice.label), choice == order) { onOrder(choice) }
            }
        ),
        tag = "sort",
    )
}

data class AlbumsState(
    val albums: Loaded<List<AlbumHit>>,
    val order: CollectionOrder,
    val count: Int = albums.valueOrNull()?.size ?: 0,
)

interface AlbumsPresses {
    fun retryAlbums()

    fun orderAlbums(order: CollectionOrder)

    fun openAlbum(album: AlbumHit)
}

private class ModelAlbumsPresses(
    private val model: LibraryViewModel,
    private val navigator: Navigator,
) : AlbumsPresses {
    override fun retryAlbums() = model.albumsRetry.again()

    override fun orderAlbums(order: CollectionOrder) {
        model.albumOrder.value = order
    }

    override fun openAlbum(album: AlbumHit) = navigator.open(album.screen)
}

@Composable
fun AlbumsTab(model: LibraryViewModel, padding: PaddingValues) {
    val navigator = LocalNavigator.current
    val albums by model.albums.collectAsStateWithLifecycle()
    val order by model.albumOrder.collectAsStateWithLifecycle()
    val presses = remember(model, navigator) { ModelAlbumsPresses(model, navigator) }
    AlbumsShelf(AlbumsState(albums, order), padding, presses)
}

@Composable
fun AlbumsShelf(state: AlbumsState, padding: PaddingValues, presses: AlbumsPresses) {
    val direction = LocalLayoutDirection.current
    val grid = rememberLazyGridState()
    BandedShelf(
        padding,
        scrolled = { grid.scrolled },
        band = {
            LibraryBand(
                facts = pluralStringResource(R.plurals.count_albums, state.count, state.count),
                arrange = { ArrangeCollections(state.order, CollectionOrder.entries, presses::orderAlbums) },
            )
        },
    ) { under ->
        LoadedContent(state.albums, presses::retryAlbums, Modifier.padding(under)) { shown ->
            LazyVerticalGrid(
                columns = GridCells.Adaptive(150.dp),
                state = grid,
                contentPadding = under.withGutters(direction),
                horizontalArrangement = Arrangement.spacedBy(GRID_GAP),
                verticalArrangement = Arrangement.spacedBy(GRID_RISE),
                modifier = Modifier.fillMaxSize().testTag("albums"),
            ) {
                items(shown, key = { it.key }) { album ->
                    AlbumCard(album, onClick = { presses.openAlbum(album) })
                }
            }
        }
    }
}

private fun PaddingValues.withGutters(direction: LayoutDirection) =
    PaddingValues(
        start = calculateStartPadding(direction) + Sizes.gutter,
        end = calculateEndPadding(direction) + Sizes.gutter,
        top = calculateTopPadding(),
        bottom = calculateBottomPadding(),
    )

private val GRID_GAP = 14.dp
private val GRID_RISE = 16.dp

data class ArtistsState(
    val artists: Loaded<List<ArtistHit>>,
    val order: CollectionOrder,
    val count: Int = artists.valueOrNull()?.size ?: 0,
)

interface ArtistsPresses {
    fun retryArtists()

    fun orderArtists(order: CollectionOrder)

    fun openArtist(artist: ArtistHit)
}

private class ModelArtistsPresses(
    private val model: LibraryViewModel,
    private val navigator: Navigator,
) : ArtistsPresses {
    override fun retryArtists() = model.artistsRetry.again()

    override fun orderArtists(order: CollectionOrder) {
        model.artistOrder.value = order
    }

    override fun openArtist(artist: ArtistHit) = navigator.open(artist.screen)
}

@Composable
fun ArtistsTab(model: LibraryViewModel, padding: PaddingValues) {
    val navigator = LocalNavigator.current
    val artists by model.artists.collectAsStateWithLifecycle()
    val order by model.artistOrder.collectAsStateWithLifecycle()
    val presses = remember(model, navigator) { ModelArtistsPresses(model, navigator) }
    ArtistsShelf(ArtistsState(artists, order), padding, presses)
}

@Composable
fun ArtistsShelf(state: ArtistsState, padding: PaddingValues, presses: ArtistsPresses) {
    val list = rememberLazyListState()
    BandedShelf(
        padding,
        scrolled = { list.scrolled },
        band = {
            LibraryBand(
                facts = pluralStringResource(R.plurals.count_artists, state.count, state.count),
                arrange = { ArrangeCollections(state.order, artistOrders, presses::orderArtists) },
            )
        },
    ) { under ->
        LoadedContent(state.artists, presses::retryArtists, Modifier.padding(under)) { shown ->
            Box(Modifier.fillMaxSize()) {
                LazyColumn(state = list, contentPadding = under, modifier = Modifier.fillMaxSize().testTag("artists")) {
                    items(shown, key = { "artist:${it.name}" }) { artist ->
                        CollectionRow(
                            title = artist.shownName,
                            supporting = artist.summary,
                            onClick = { presses.openArtist(artist) },
                            leading = { ArtistPortrait(artist.artworkTrack, Sizes.rowArt) },
                        )
                    }
                }
                FastScroller(list, shown.size, Modifier.align(Alignment.TopEnd).padding(under))
            }
        }
    }
}

data class PlaylistsState(
    val playlists: List<MusicPlaylist>,
    val favourites: Int,
    val sharedLists: List<SharedPlaylist>,
    val party: ListeningParty?,
)

interface PlaylistsPresses {
    fun openFavourites()

    fun openParty()

    fun pasteALink()

    fun importFile()

    fun openPlaylist(playlist: MusicPlaylist)
}

private class ModelPlaylistsPresses(
    private val navigator: Navigator,
    private val paste: () -> Unit,
    private val choose: () -> Unit,
) : PlaylistsPresses {
    override fun openFavourites() = navigator.open(Screen.Favourites)

    override fun openParty() = navigator.open(Screen.Party)

    override fun pasteALink() = paste()

    override fun importFile() = choose()

    override fun openPlaylist(playlist: MusicPlaylist) = navigator.open(playlist.screen)
}

@Composable
fun PlaylistsTab(model: LibraryViewModel, padding: PaddingValues) {
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val playlists by model.playlists.collectAsStateWithLifecycle()
    val favourites by model.favourites.collectAsStateWithLifecycle()
    val sharedLists by model.sharedLists.collectAsStateWithLifecycle()
    val party by resonate.features.together.party.collectAsStateWithLifecycle()
    val paste = rememberPasteALink()
    val importing =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            uri?.let(resonate.features::importPlaylistFile)
        }
    val presses =
        remember(navigator, paste, importing) {
            ModelPlaylistsPresses(navigator, paste) {
                try {
                    importing.launch(PlaylistFiles.OPENED_TYPES.toTypedArray())
                } catch (refused: ActivityNotFoundException) {
                    Log.w("Resonate", "No document picker answered", refused)
                }
            }
        }
    val imported by resonate.features.playlistImported.collectAsStateWithLifecycle()
    LaunchedEffect(imported, playlists) {
        val opened = playlists.firstOrNull { it.id == imported } ?: return@LaunchedEffect
        resonate.features.openedImportedPlaylist()
        navigator.open(opened.screen)
    }
    LaunchedEffect(Unit) { model.refreshPlaylists() }
    PlaylistsShelf(PlaylistsState(playlists, favourites, sharedLists, party), padding, presses)
}

@Composable
fun PlaylistsShelf(state: PlaylistsState, padding: PaddingValues, presses: PlaylistsPresses) {
    val direction = LocalLayoutDirection.current
    val grid = rememberLazyGridState()
    val library = LocalLibraryTools.current?.presses
    BandedShelf(
        padding,
        scrolled = { grid.scrolled },
        band = {
            val playlists = state.playlists.size
            LibraryBand(
                facts = pluralStringResource(R.plurals.count_playlists, playlists, playlists),
                lead = {
                    if (library != null)
                        MakePlaylist(library::newPlaylist, presses::pasteALink, presses::importFile)
                },
            )
        },
    ) { under ->
        PlaylistsGrid(state, grid, under.withGutters(direction), presses, library)
    }
}

@Composable
private fun MakePlaylist(onNew: () -> Unit, onPaste: () -> Unit, onImport: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        RoundAction(
            Icons.Rounded.Add,
            stringResource(R.string.library_new_playlist),
            onClick = { open = true },
            modifier = Modifier.testTag("new-playlist"),
            accented = true,
        )
        GroupedMenu(
            open,
            { open = false },
            listOf(
                listOf(
                    MenuEntry.Action(stringResource(R.string.library_new_playlist), Icons.Rounded.Add) { onNew() },
                    MenuEntry.Action(stringResource(R.string.library_paste_a_link), Icons.Rounded.Link) { onPaste() },
                    MenuEntry.Action(stringResource(R.string.playlist_file_import), Icons.Rounded.UploadFile) {
                        onImport()
                    },
                )
            ),
        )
    }
}

@Composable
private fun SymbolCover(icon: ImageVector, ground: Color, ink: Color) {
    Box(
        Modifier.fillMaxWidth().aspectRatio(1f).background(ground, MaterialTheme.shapes.medium),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = null, tint = ink, modifier = Modifier.fillMaxSize(SYMBOL_SHARE))
    }
}

private const val SYMBOL_SHARE = 0.36f

@Composable
private fun PlaylistsGrid(
    state: PlaylistsState,
    grid: LazyGridState,
    padding: PaddingValues,
    presses: PlaylistsPresses,
    library: LibraryPresses?,
) {
    val scheme = MaterialTheme.colorScheme
    LazyVerticalGrid(
        columns = GridCells.Adaptive(150.dp),
        state = grid,
        contentPadding = padding,
        horizontalArrangement = Arrangement.spacedBy(GRID_GAP),
        verticalArrangement = Arrangement.spacedBy(GRID_RISE),
        modifier = Modifier.fillMaxSize().testTag("playlists"),
    ) {
        item("favourites") {
            CoverCard(
                title = stringResource(R.string.library_favourites),
                detail = pluralStringResource(R.plurals.count_songs, state.favourites, state.favourites),
                onClick = presses::openFavourites,
                modifier = Modifier.testTag("favourites"),
            ) {
                SymbolCover(Icons.Rounded.Favorite, scheme.primary, scheme.onPrimary)
            }
        }
        if (state.playlists.isEmpty() && library != null) {
            item("none") {
                CoverCard(
                    title = stringResource(R.string.library_new_playlist),
                    detail = stringResource(R.string.library_playlist_invitation),
                    onClick = library::newPlaylist,
                    modifier = Modifier.testTag("no-playlists"),
                    detailLines = INVITATION_LINES,
                ) {
                    SymbolCover(Icons.Rounded.Add, scheme.onSurface.copy(alpha = EMPTY_COVER_ALPHA), scheme.onSurface)
                }
            }
        }
        items(state.playlists, key = { "playlist:${it.id}" }) { playlist ->
            PlaylistCard(
                playlist,
                onClick = { presses.openPlaylist(playlist) },
                badge =
                    TogetherWords.badge(
                        words(),
                        state.sharedLists.firstOrNull { it.playlist == playlist.id },
                        playlist.followed,
                    ),
            )
        }
        item("party", span = { GridItemSpan(maxLineSpan) }) {
            CollectionRow(
                title = stringResource(R.string.library_party),
                supporting =
                    state.party?.let { TogetherWords.partyLine(words(), it) }
                        ?: stringResource(R.string.library_listen_together),
                onClick = presses::openParty,
                leading = { IconTile(Icons.Rounded.Groups) },
                modifier = Modifier.bleeding(Sizes.gutter).testTag("listening-party"),
            )
        }
    }
}

private const val INVITATION_LINES = 3
private const val EMPTY_COVER_ALPHA = 0.08f
