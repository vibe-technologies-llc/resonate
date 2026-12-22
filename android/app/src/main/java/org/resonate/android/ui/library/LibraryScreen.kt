package org.resonate.android.ui.library

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import org.resonate.android.R
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.SongSelectionBar
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel

data class LibraryState(val ready: Boolean, val empty: Boolean, val unread: Boolean)

interface LibraryPresses {
    fun addFolder()

    fun useDownloads()

    fun rescan()

    fun reread()

    fun party()

    fun tools()

    fun newPlaylist()

    fun search()

    fun settings()
}

private class ModelLibraryPresses(
    private val model: LibraryViewModel,
    private val resonate: Resonate,
    private val navigator: Navigator,
    private val sheets: Sheets,
    private val newPlaylistTitle: String,
) : LibraryPresses {
    override fun addFolder() = resonate.host.chooseFolder()

    override fun useDownloads() = resonate.host.useDownloads()

    override fun rescan() = model.rescan()

    override fun reread() = model.reread()

    override fun party() = navigator.open(Screen.Party)

    override fun tools() = navigator.open(Screen.LibraryTools)

    override fun newPlaylist() = sheets.name(newPlaylistTitle) { model.createOrJoin(it) }

    override fun search() = navigator.open(Screen.Search)

    override fun settings() = navigator.open(Screen.Settings)
}

@Composable
fun LibraryScreen() {
    val model = resonateViewModel { LibraryViewModel(it) }
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val pager = rememberPagerState { LibraryShelf.entries.size }
    val ready by model.ready.collectAsStateWithLifecycle()
    val empty by model.catalogEmpty.collectAsStateWithLifecycle()
    val unread by model.unread.collectAsStateWithLifecycle()
    val selection = rememberSelection<ULong>()
    LaunchedEffect(pager.currentPage) { selection.clear() }
    LaunchedEffect(model, selection) { model.songs.collect { selection.retain(it) { song -> song.id } } }
    val newPlaylistTitle = stringResource(R.string.library_new_playlist)
    val presses =
        remember(model, resonate, navigator, sheets, newPlaylistTitle) {
            ModelLibraryPresses(model, resonate, navigator, sheets, newPlaylistTitle)
        }
    val opening by resonate.features.libraryOpening.collectAsStateWithLifecycle()
    LaunchedEffect(opening) {
        val asked = opening ?: return@LaunchedEffect
        model.open(asked)
        pager.scrollToPage(asked.shelf.ordinal)
        resonate.features.libraryOpening.compareAndSet(asked, null)
    }
    LibraryPage(
        LibraryState(ready = ready, empty = empty, unread = unread),
        pager,
        presses,
        selectionBar =
            if (!selection.active) null
            else {
                {
                    val songs by model.songs.collectAsStateWithLifecycle()
                    SongSelectionBar(
                        tracks = selection.picked(songs) { it.id },
                        onSelectAll = { selection.selectAll(songs.map { it.id }) },
                        onClose = selection::clear,
                    )
                }
            },
    ) { shelf, padding ->
        when (shelf) {
            LibraryShelf.SONGS -> SongsTab(model, padding, selection)
            LibraryShelf.ALBUMS -> AlbumsTab(model, padding)
            LibraryShelf.ARTISTS -> ArtistsTab(model, padding)
            LibraryShelf.PLAYLISTS -> PlaylistsTab(model, padding)
        }
    }
}

@Composable
fun LibraryPage(
    state: LibraryState,
    pager: PagerState,
    presses: LibraryPresses,
    selectionBar: (@Composable () -> Unit)?,
    shelf: @Composable (LibraryShelf, PaddingValues) -> Unit,
) {
    val scope = rememberCoroutineScope()
    Page(
        stringResource(R.string.library_title),
        back = false,
        selectionBar = selectionBar,
        header = {
            LibraryMasthead(LibraryShelf.entries[pager.currentPage]) { shelf ->
                scope.launch { pager.animateScrollToPage(shelf.ordinal) }
            }
        },
    ) { padding ->
        val direction = LocalLayoutDirection.current
        val below =
            PaddingValues(
                start = padding.calculateStartPadding(direction),
                end = padding.calculateEndPadding(direction),
                bottom = padding.calculateBottomPadding(),
            )
        when {
            !state.ready -> Loading(Modifier.padding(padding))
            state.empty && state.unread -> Unreadable(presses::reread, Modifier.padding(padding))
            else ->
                HorizontalPager(
                    state = pager,
                    modifier = Modifier.fillMaxSize().padding(top = padding.calculateTopPadding()),
                    beyondViewportPageCount = 1,
                    key = { LibraryShelf.entries[it].name },
                ) { page ->
                    val shown = LibraryShelf.entries[page]
                    val tools = LibraryTools(presses, foremost = page == pager.currentPage)
                    CompositionLocalProvider(LocalLibraryTools provides tools) {
                        if (state.empty && shown != LibraryShelf.PLAYLISTS) EmptyShelf(below, presses)
                        else shelf(shown, below)
                    }
                }
        }
    }
}

@Composable
private fun EmptyShelf(padding: PaddingValues, presses: LibraryPresses) {
    BandedShelf(padding, scrolled = { 0 }, band = { LibraryBand(facts = null) }) { under ->
        Box(Modifier.fillMaxSize().padding(under)) { Welcome(presses::addFolder, presses::useDownloads) }
    }
}

const val LARGE_TEXT = 1.3f
