package org.resonate.android.ui.search

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Hearing
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SearchBarDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.R
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.ServedService
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.components.LocalPageBottomPadding
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.Selection
import org.resonate.android.ui.components.SettingsAction
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SongSelectionBar
import org.resonate.android.ui.components.rememberSelection
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.server.ServedPresses
import org.resonate.android.ui.server.rememberServerActions

val ContentWidth = 840.dp

data class SearchState(
    val typed: String,
    val library: LibraryShown,
    val scope: LibraryScope,
    val playing: ULong?,
    val recent: List<String>,
    val online: Boolean,
    val beyond: Beyond? = null,
    val services: List<ServedService> = emptyList(),
    val widened: Set<OnlineKind> = emptySet(),
    val loadingMoreSongs: Boolean = false,
    val onlinePage: Boolean = false,
)

interface SearchPresses : ServedPresses {
    fun clearSearch()

    fun submitSearch()

    fun listen()

    fun search(query: String)

    fun forgetSearch(query: String)

    fun forgetAllSearches()

    fun turnOnline()

    fun retryLibrary()

    fun chooseScope(scope: LibraryScope)

    fun playSearch(songs: List<Track>, index: Int)

    fun moreSearchSongs()

    fun saveSearch(name: String, search: SavedSearch)

    fun openSearchAlbum(album: AlbumHit)

    fun openSearchArtist(artist: ArtistHit)

    fun openBrowse(screen: Screen)

    fun songOptions(song: Track)

    fun joinInvitation(link: String)

    fun retryOnline()

    fun openOnline(view: OnlineView)

    fun actOnline(song: SearchSong)

    fun playOffered(song: ServedSong)

    fun openOffered(screen: Screen)

    fun downloadOffered(song: SearchSong)

    fun widenOffered(kind: OnlineKind)
}

private class ModelSearchPresses(
    private val model: SearchViewModel,
    private val navigator: Navigator,
    private val sheets: Sheets,
    private val actions: ServedPresses,
    private val act: (SearchSong) -> Unit,
    private val choose: (List<SearchSong>) -> Unit,
) : SearchPresses, ServedPresses by actions {
    override fun clearSearch() = model.clear()

    override fun submitSearch() = model.submit()

    override fun listen() = sheets.listen()

    override fun search(query: String) = model.search(query)

    override fun forgetSearch(query: String) = model.forget(query)

    override fun forgetAllSearches() = model.forgetAll()

    override fun turnOnline() = model.turnOnline()

    override fun retryLibrary() = model.retryLibrary()

    override fun chooseScope(scope: LibraryScope) = model.choose(scope)

    override fun playSearch(songs: List<Track>, index: Int) = model.play(songs, index)

    override fun moreSearchSongs() = model.moreSongs()

    override fun saveSearch(name: String, search: SavedSearch) = model.saveSearch(name, search)

    override fun openSearchAlbum(album: AlbumHit) {
        model.keep()
        navigator.open(Screen.Album(album.key, album.title, album.artist, album.artworkTrack))
    }

    override fun openSearchArtist(artist: ArtistHit) {
        model.keep()
        navigator.open(Screen.Artist(artist.name, artist.artworkTrack))
    }

    override fun openBrowse(screen: Screen) = navigator.open(screen)

    override fun songOptions(song: Track) = sheets.song(song)

    override fun joinInvitation(link: String) = model.join(link)

    override fun retryOnline() = model.retryOnline()

    override fun openOnline(view: OnlineView) = model.open(view)

    override fun actOnline(song: SearchSong) = act(song)

    override fun playOffered(song: ServedSong) {
        model.keep()
        actions.playFrom(listOf(song), 0)
    }

    override fun openOffered(screen: Screen) {
        model.keep()
        navigator.open(screen)
    }

    override fun downloadOffered(song: SearchSong) {
        val songs = listOf(song)
        model.downloads.request(songs) { choose(songs) }
    }

    override fun widenOffered(kind: OnlineKind) = model.widen(kind)
}

@Composable
fun SearchScreen() {
    val model = resonateViewModel { SearchViewModel(it) }
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val trail by model.trail.collectAsStateWithLifecycle()
    val typed by model.typed.collectAsStateWithLifecycle()
    val onlinePage = trail.nested || isOnlineLink(typed)
    val libraryGrid = rememberLazyListState()
    val onlineScroll = remember { OnlineScroll() }
    var acting by remember { mutableStateOf<SearchSong?>(null) }
    var choosing by remember { mutableStateOf<List<SearchSong>?>(null) }
    val keyboard = LocalSoftwareKeyboardController.current
    val focus = LocalFocusManager.current
    val scrolling by remember {
        derivedStateOf { libraryGrid.isScrollInProgress || onlineScroll.moving }
    }
    LaunchedEffect(scrolling) {
        if (scrolling) {
            keyboard?.hide()
            focus.clearFocus()
        }
    }
    val library by model.libraryShown.collectAsStateWithLifecycle()
    val chosen by model.scope.collectAsStateWithLifecycle()
    val playing by model.playing.collectAsStateWithLifecycle()
    val recent by model.recent.collectAsStateWithLifecycle()
    val online by model.online.collectAsStateWithLifecycle()
    val beyond by model.beyond.collectAsStateWithLifecycle()
    val services by model.services.collectAsStateWithLifecycle()
    val widened by model.widened.collectAsStateWithLifecycle()
    val loadingMoreSongs by model.loadingMoreSongs.collectAsStateWithLifecycle()
    val songs = (library as? LibraryShown.Answered)?.let { shownSongs(chosen, it.answer.found) }.orEmpty()
    val selection = rememberSelection<ULong>()
    LaunchedEffect(songs) { selection.retain(songs) { it.id } }
    LaunchedEffect(onlinePage) { if (onlinePage) selection.clear() }
    BackHandler(enabled = trail.nested) { model.back() }
    val actions = rememberServerActions()
    val presses =
        remember(model, navigator, sheets, actions) {
            ModelSearchPresses(
                model,
                navigator,
                sheets,
                actions,
                act = { acting = it },
                choose = { choosing = it },
            )
        }

    SearchPage(
        SearchState(
            typed = typed,
            library = library,
            scope = chosen,
            playing = playing,
            recent = recent,
            online = online,
            beyond = beyond,
            services = services,
            widened = widened,
            loadingMoreSongs = loadingMoreSongs,
            onlinePage = onlinePage,
        ),
        field = model.field,
        listState = libraryGrid,
        selection = selection,
        presses = presses,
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
        downloadCard = { DownloadCard(model.downloads) },
        onlineContent = { content ->
            OnlineResults(
                model = model,
                scroll = onlineScroll,
                padding = content,
                act = { acting = it },
            )
        },
    )

    acting?.let { song ->
        OnlineSongSheet(
            song = song,
            held = song.held,
            dismiss = { acting = null },
            actions =
                onlineSongActions(
                    save = { model.save(song) },
                    download = { model.downloads.request(listOf(song)) { choosing = listOf(song) } },
                    album =
                        song.releaseGroup
                            .takeIf { it.isNotBlank() }
                            ?.let { group ->
                                { model.open(OnlineView.Editions(group, song.album, song.artist)) }
                            },
                    artist =
                        song.artistId
                            .takeIf { it.isNotBlank() }
                            ?.let { id -> { model.open(OnlineView.Discography(id, song.artist)) } },
                ),
        )
    }
    choosing?.let { songs -> DownloadChooser(songs, model.downloads) { choosing = null } }
}

@Composable
fun SearchPage(
    state: SearchState,
    field: TextFieldState,
    listState: LazyListState,
    selection: Selection<ULong>,
    presses: SearchPresses,
    selectionBar: (@Composable () -> Unit)? = null,
    downloadCard: @Composable () -> Unit = {},
    onlineContent: @Composable (PaddingValues) -> Unit = {},
) {
    val footer = LocalPageBottomPadding.current
    val busy = (state.library as? LibraryShown.Answered)?.asking == true
    Scaffold(
        containerColor = MaterialTheme.colorScheme.surface,
        contentWindowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal),
        topBar = {
            if (selectionBar != null) {
                selectionBar()
            } else {
                SearchHeader(field, state.typed, busy, presses)
            }
        },
    ) { padding ->
        AnimatedContent(
            state.onlinePage,
            transitionSpec = { fadeIn(tween(220)) togetherWith fadeOut(tween(120)) },
            label = "search-place",
            modifier = Modifier.fillMaxSize(),
        ) { shown ->
            val content = PaddingValues(top = padding.calculateTopPadding(), bottom = footer + 16.dp)
            if (shown) {
                onlineContent(content)
            } else {
                LibraryResults(state, listState, content, selection, presses, downloadCard)
            }
        }
    }
}

@Composable
private fun SearchHeader(
    field: TextFieldState,
    typed: String,
    busy: Boolean,
    presses: SearchPresses,
) {
    Surface(
        color = MaterialTheme.colorScheme.surface,
        contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
    ) {
        Column(
            Modifier.fillMaxWidth()
                .windowInsetsPadding(
                    WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal)
                ),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(Modifier.widthIn(max = ContentWidth).fillMaxWidth()) {
                Row(
                    Modifier.padding(start = Sizes.gutter, end = 4.dp, top = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    SearchField(field, typed, presses::clearSearch, presses::submitSearch, Modifier.weight(1f))
                    IconButton(
                        onClick = presses::listen,
                        modifier = Modifier.testTag("listen"),
                    ) {
                        Icon(
                            Icons.Rounded.Hearing,
                            contentDescription = stringResource(R.string.search_listen),
                        )
                    }
                    SettingsAction()
                }
            }
            Box(Modifier.fillMaxWidth().height(4.dp)) {
                if (busy) {
                    LinearProgressIndicator(Modifier.fillMaxWidth().testTag("search-busy"))
                }
            }
        }
    }
}

@Composable
private fun SearchField(
    field: TextFieldState,
    typed: String,
    onClear: () -> Unit,
    onSubmit: () -> Unit,
    modifier: Modifier,
) {
    val keyboard = LocalSoftwareKeyboardController.current
    val scheme = MaterialTheme.colorScheme
    TextField(
        state = field,
        modifier = modifier.heightIn(min = 56.dp).testTag("search-field"),
        placeholder = {
            Text(
                stringResource(R.string.search_placeholder),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        },
        leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
        trailingIcon =
            if (typed.isNotEmpty() || field.text.isNotEmpty()) {
                {
                    IconButton(onClick = onClear, modifier = Modifier.testTag("search-clear")) {
                        Icon(
                            Icons.Rounded.Close,
                            contentDescription = stringResource(R.string.search_clear),
                        )
                    }
                }
            } else null,
        lineLimits = TextFieldLineLimits.SingleLine,
        shape = SearchBarDefaults.inputFieldShape,
        colors =
            TextFieldDefaults.colors(
                focusedContainerColor = scheme.surfaceContainerHigh,
                unfocusedContainerColor = scheme.surfaceContainerHigh,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                disabledIndicatorColor = Color.Transparent,
            ),
        keyboardOptions =
            KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                imeAction = ImeAction.Search,
            ),
        onKeyboardAction = {
            onSubmit()
            keyboard?.hide()
        },
    )
}
