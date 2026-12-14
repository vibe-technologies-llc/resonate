package org.resonate.android.ui.search

import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.MusicFolder
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BookmarkBorder
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.viewModelScope
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.WantedSong
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.TitleSize
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.settings.SwitchRow
import org.resonate.android.words

fun wantedSummary(words: Words, songs: List<WantedSong>): String? {
    if (songs.isEmpty()) return null
    val held = songs.count { it.held }
    val saved = words.plural(R.plurals.count_songs, songs.size, songs.size)
    return if (held == 0) saved else words.string(R.string.wanted_summary_held, saved, held)
}

class WantedViewModel(private val resonate: Resonate) : ViewModel() {
    private val features = resonate.features
    private val songs = MutableStateFlow<List<WantedSong>?>(null)

    val downloads = Downloads(resonate, viewModelScope)
    val shown: StateFlow<List<WantedSong>?> = songs.asStateFlow()

    init {
        viewModelScope.launch { features.wanted.drop(1).collect { songs.value = it } }
        viewModelScope.launch {
            val read = resonate.read { native -> withContext(Dispatchers.IO) { allWanted(native) } }
            if (songs.value == null) songs.value = read.getOrDefault(features.wanted.value)
        }
    }

    fun remove(song: WantedSong) {
        features.removeWanted(song.id)
    }

    fun saveAgain(song: SearchSong) {
        features.saveWanted(listOf(song))
    }
}

private fun allWanted(native: MobilePlayer): List<WantedSong> {
    val rows = ArrayList<WantedSong>()
    do {
        val page = native.wantedSongs(rows.size.toUInt(), WANTED_PAGE)
        rows.addAll(page)
    } while (page.size.toUInt() == WANTED_PAGE)
    return rows
}

private const val WANTED_PAGE = 500u

data class WantedState(
    val songs: List<WantedSong>?,
    val automatic: Boolean,
    val remembered: MusicFolder?,
    val ready: Boolean,
)

interface WantedPresses {
    fun downloadAutomatically(enabled: Boolean)

    fun forgetDownloadFolder()

    fun downloadWanted(songs: List<SearchSong>)

    fun searchForMusic()

    fun chooseWanted(wanted: WantedSong)
}

private class ModelWantedPresses(
    private val model: WantedViewModel,
    private val navigator: Navigator,
    private val choose: (List<SearchSong>) -> Unit,
    private val act: (WantedSong) -> Unit,
) : WantedPresses {
    override fun downloadAutomatically(enabled: Boolean) = model.downloads.automatically(enabled)

    override fun forgetDownloadFolder() = model.downloads.forgetFolder()

    override fun downloadWanted(songs: List<SearchSong>) {
        model.downloads.request(songs) { choose(songs) }
    }

    override fun searchForMusic() {
        navigator.selectAtRoot(Screen.Search)
    }

    override fun chooseWanted(wanted: WantedSong) = act(wanted)
}

@Composable
fun WantedScreen() {
    val model = resonateViewModel { WantedViewModel(it) }
    val songs by model.shown.collectAsStateWithLifecycle()
    val automatic by model.downloads.automatic.collectAsStateWithLifecycle()
    val remembered by model.downloads.remembered.collectAsStateWithLifecycle()
    val ready by model.downloads.ready.collectAsStateWithLifecycle()
    val navigator = LocalNavigator.current
    val sheets = LocalSheets.current
    val scope = rememberCoroutineScope()
    val lasting = (LocalActivity.current as? LifecycleOwner)?.lifecycleScope ?: scope
    var acting by remember { mutableStateOf<WantedSong?>(null) }
    var choosing by remember { mutableStateOf<List<SearchSong>?>(null) }
    LaunchedEffect(Unit) { model.downloads.refresh() }
    val words = words()
    val presses =
        remember(model, navigator) {
            ModelWantedPresses(model, navigator, choose = { choosing = it }, act = { acting = it })
        }

    WantedPage(WantedState(songs, automatic, remembered, ready), presses) {
        DownloadCard(model.downloads)
    }

    acting?.let { wanted ->
        OnlineSongSheet(
            song = wanted.song,
            held = wanted.held,
            dismiss = { acting = null },
            actions =
                wantedSongActions(
                    download = { model.downloads.request(listOf(wanted.song)) { choosing = listOf(wanted.song) } },
                    remove = {
                        model.remove(wanted)
                        lasting.launch {
                            val answer =
                                sheets.snackbar.showSnackbar(
                                    words.string(R.string.wanted_removed, wanted.song.title),
                                    actionLabel = words.string(R.string.wanted_undo),
                                    duration = SnackbarDuration.Long,
                                )
                            if (answer == SnackbarResult.ActionPerformed) {
                                model.saveAgain(wanted.song)
                            }
                        }
                    },
                ),
        )
    }
    choosing?.let { songs -> DownloadChooser(songs, model.downloads) { choosing = null } }
}

@Composable
fun WantedPage(state: WantedState, presses: WantedPresses, downloads: @Composable () -> Unit) {
    val songs = state.songs
    val words = words()

    Page(
        stringResource(R.string.wanted_title),
        subtitle = songs?.let { wantedSummary(words, it) },
        size = TitleSize.MEDIUM,
    ) { padding ->
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
            LazyColumn(
                contentPadding = padding,
                modifier = Modifier.widthIn(max = ContentWidth).fillMaxSize().testTag("wanted-list"),
            ) {
                item(key = "download") { downloads() }
                item(key = "controls") {
                    WantedControls(
                        state,
                        songs.orEmpty().filter { !it.held }.map { it.song },
                        presses,
                    )
                }
                val shown = songs
                if (shown == null) loading()
                else if (shown.isEmpty()) {
                    item(key = "empty") {
                        EmptyState(
                            Icons.Outlined.BookmarkBorder,
                            stringResource(R.string.wanted_empty),
                            Modifier.fillParentMaxHeight(0.8f).padding(bottom = 32.dp),
                            detail = stringResource(R.string.wanted_empty_detail),
                            action = stringResource(R.string.wanted_search_online),
                            onAction = presses::searchForMusic,
                        )
                    }
                }
                items(shown.orEmpty(), key = { it.id.toString() }) { wanted ->
                    OnlineSongRow(
                        song = wanted.song,
                        held = wanted.held,
                        saved = true,
                        onClick = { presses.chooseWanted(wanted) },
                        modifier = Modifier.animateItem(),
                    )
                }
            }
        }
    }
}

@Composable
private fun WantedControls(
    state: WantedState,
    missing: List<SearchSong>,
    presses: WantedPresses,
) {
    val automatic = state.automatic
    val remembered = state.remembered
    Column {
        SwitchRow(
            title = stringResource(R.string.wanted_automatic),
            supporting =
                when {
                    !automatic -> stringResource(R.string.wanted_automatic_off)
                    remembered == null -> stringResource(R.string.wanted_automatic_no_folder)
                    else ->
                        stringResource(R.string.wanted_automatic_into, remembered?.name.orEmpty())
                },
            checked = automatic,
            onCheckedChange = presses::downloadAutomatically,
            modifier = Modifier.testTag("wants-automatic"),
        )
        if (remembered != null) {
            TextButton(
                onClick = presses::forgetDownloadFolder,
                modifier = Modifier.padding(horizontal = 8.dp).testTag("forget-download-folder"),
            ) {
                Text(stringResource(R.string.wanted_forget_folder, remembered?.name.orEmpty()))
            }
        }
        if (state.ready && missing.isNotEmpty()) {
            FilledTonalButton(
                onClick = { presses.downloadWanted(missing) },
                modifier = Modifier.padding(horizontal = Sizes.gutter).testTag("download-missing"),
            ) {
                Text(
                    pluralStringResource(
                        R.plurals.wanted_download_missing,
                        missing.size,
                        missing.size,
                    )
                )
            }
        }
    }
}
