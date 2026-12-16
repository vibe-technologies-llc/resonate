package org.resonate.android.ui.library

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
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
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Shortcut
import org.resonate.android.ui.components.ShortcutPair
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
private fun SortHeader(
    title: String,
    order: CollectionOrder,
    orders: List<CollectionOrder>,
    onOrder: (CollectionOrder) -> Unit,
    inset: Dp = Sizes.gutter,
) {
    var open by remember { mutableStateOf(false) }
    Row(
        Modifier.fillMaxWidth().padding(start = inset, end = inset, top = 8.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            style = MaterialTheme.typography.titleMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        Box {
            AssistChip(
                onClick = { open = true },
                label = { Text(stringResource(order.label), maxLines = 1) },
                leadingIcon = { Icon(Icons.AutoMirrored.Rounded.Sort, null, Modifier.size(AssistChipDefaults.IconSize)) },
                trailingIcon = { Icon(Icons.Rounded.ArrowDropDown, null, Modifier.size(AssistChipDefaults.IconSize)) },
                modifier = Modifier.testTag("sort"),
            )
            GroupedMenu(
                open,
                { open = false },
                listOf(
                    orders.map { choice ->
                        MenuEntry.Choice(stringResource(choice.label), choice == order) { onOrder(choice) }
                    }
                ),
            )
        }
    }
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
    LoadedContent(state.albums, presses::retryAlbums, Modifier.padding(padding)) { shown ->
        LazyVerticalGrid(
            columns = GridCells.Adaptive(150.dp),
            state = grid,
            contentPadding =
                PaddingValues(
                    start = padding.calculateStartPadding(direction) + Sizes.gutter,
                    end = padding.calculateEndPadding(direction) + Sizes.gutter,
                    bottom = padding.calculateBottomPadding(),
                ),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            modifier = Modifier.fillMaxSize().testTag("albums"),
        ) {
            item("header", span = { GridItemSpan(maxLineSpan) }) {
                SortHeader(
                    pluralStringResource(R.plurals.count_albums, state.count, state.count),
                    state.order,
                    CollectionOrder.entries,
                    presses::orderAlbums,
                    inset = 0.dp,
                )
            }
            items(shown, key = { it.key }) { album ->
                AlbumCard(album, onClick = { presses.openAlbum(album) })
            }
        }
    }
}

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
    LoadedContent(state.artists, presses::retryArtists, Modifier.padding(padding)) { shown ->
        Box(Modifier.fillMaxSize()) {
            LazyColumn(state = list, contentPadding = padding, modifier = Modifier.fillMaxSize().testTag("artists")) {
                item("header") {
                    SortHeader(
                        pluralStringResource(R.plurals.count_artists, state.count, state.count),
                        state.order,
                        artistOrders,
                        presses::orderArtists,
                    )
                }
                items(shown, key = { "artist:${it.name}" }) { artist ->
                    CollectionRow(
                        title = artist.shownName,
                        supporting = artist.summary,
                        onClick = { presses.openArtist(artist) },
                        leading = { ArtistPortrait(artist.artworkTrack, Sizes.rowArt) },
                    )
                }
            }
            FastScroller(list, shown.size, Modifier.align(Alignment.TopEnd).padding(padding))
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

    fun openPlaylist(playlist: MusicPlaylist)
}

private class ModelPlaylistsPresses(
    private val navigator: Navigator,
    private val paste: () -> Unit,
) : PlaylistsPresses {
    override fun openFavourites() = navigator.open(Screen.Favourites)

    override fun openParty() = navigator.open(Screen.Party)

    override fun pasteALink() = paste()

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
    val presses = remember(navigator, paste) { ModelPlaylistsPresses(navigator, paste) }
    LaunchedEffect(Unit) { model.refreshPlaylists() }
    PlaylistsShelf(PlaylistsState(playlists, favourites, sharedLists, party), padding, presses)
}

@Composable
fun PlaylistsShelf(state: PlaylistsState, padding: PaddingValues, presses: PlaylistsPresses) {
    val direction = LocalLayoutDirection.current
    val grid = rememberLazyGridState()
    LazyVerticalGrid(
        columns = GridCells.Adaptive(150.dp),
        state = grid,
        contentPadding =
            PaddingValues(
                start = padding.calculateStartPadding(direction) + Sizes.gutter,
                end = padding.calculateEndPadding(direction) + Sizes.gutter,
                top = 12.dp,
                bottom = padding.calculateBottomPadding(),
            ),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier.fillMaxSize().testTag("playlists"),
    ) {
        item("shortcuts", span = { GridItemSpan(maxLineSpan) }) {
            ShortcutPair(
                first = { modifier ->
                    Shortcut(
                        icon = Icons.Rounded.Favorite,
                        title = stringResource(R.string.library_favourites),
                        detail = pluralStringResource(R.plurals.count_songs, state.favourites, state.favourites),
                        onClick = presses::openFavourites,
                        modifier = modifier.testTag("favourites"),
                    )
                },
                second = { modifier ->
                    Shortcut(
                        icon = Icons.Rounded.Groups,
                        title = stringResource(R.string.library_party),
                        detail =
                            state.party?.let { TogetherWords.partyLine(words(), it) }
                                ?: stringResource(R.string.library_listen_together),
                        onClick = presses::openParty,
                        modifier = modifier.testTag("listening-party"),
                    )
                },
            )
        }
        item("heading", span = { GridItemSpan(maxLineSpan) }) {
            SectionHeader(
                stringResource(R.string.library_your_playlists),
                action = stringResource(R.string.library_paste_a_link),
                onAction = presses::pasteALink,
                modifier = Modifier.bleeding(Sizes.gutter).testTag("playlists-heading"),
            )
        }
        if (state.playlists.isEmpty()) {
            item("none", span = { GridItemSpan(maxLineSpan) }) {
                EmptyCollection(
                    title = stringResource(R.string.library_no_playlists),
                    detail = stringResource(R.string.library_playlist_invitation),
                    modifier = Modifier.testTag("no-playlists"),
                )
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
    }
}
