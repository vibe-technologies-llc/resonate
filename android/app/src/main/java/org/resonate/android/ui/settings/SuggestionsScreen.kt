package org.resonate.android.ui.settings

import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import org.resonate.android.ui.components.IconTile
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.components.UnboxedRow
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.nativecore.ExplorePlaylistsFeed
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.stateIn
import org.resonate.android.R
import org.resonate.android.nativecore.SuggestedList
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.icon
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.library.Retry
import org.resonate.android.ui.library.catalogRead
import org.resonate.android.ui.library.icon
import org.resonate.android.ui.library.rememberExplorePlaylists
import org.resonate.android.ui.library.valueOrNull
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.screen
import org.resonate.android.ui.suggestions

class SuggestionsViewModel(resonate: Resonate) : ViewModel() {
    val retry = Retry()

    val lists: StateFlow<Loaded<List<SuggestedList>>> =
        resonate
            .catalogRead(retry) { native -> native.suggestions() }
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), Loaded.Loading)
}

data class SuggestionsState(
    val loaded: Loaded<List<SuggestedList>>,
    val explore: Boolean,
    val online: Boolean,
    val exploreFeed: Loaded<ExplorePlaylistsFeed>?,
)

interface SuggestionsPresses {
    fun open(screen: Screen)

    fun readListsAgain()

    fun exploreAgain()
}

private class ModelSuggestionsPresses(
    private val model: SuggestionsViewModel,
    private val navigator: Navigator,
    private val retryExplore: () -> Unit,
) : SuggestionsPresses {
    override fun open(screen: Screen) = navigator.open(screen)

    override fun readListsAgain() = model.retry.again()

    override fun exploreAgain() = retryExplore()
}

@Composable
fun SuggestionsScreen() {
    val model = resonateViewModel { SuggestionsViewModel(it) }
    val loaded by model.lists.collectAsStateWithLifecycle()
    val explore by LocalResonate.current.features.explore.collectAsStateWithLifecycle()
    val online by LocalResonate.current.features.online.collectAsStateWithLifecycle()
    var exploreRetry by remember { mutableIntStateOf(0) }
    val exploreFeed = if (explore) rememberExplorePlaylists(exploreRetry) else null
    val navigator = LocalNavigator.current
    val presses =
        remember(model, navigator) {
            ModelSuggestionsPresses(model, navigator) { exploreRetry++ }
        }
    SuggestionsPage(SuggestionsState(loaded, explore, online, exploreFeed), presses)
}

@Composable
fun SuggestionsPage(state: SuggestionsState, presses: SuggestionsPresses) {
    val loaded = state.loaded
    val explore = state.explore
    val online = state.online
    val exploreFeed = state.exploreFeed
    val shelves = loaded.valueOrNull().orEmpty().groupBy { it.shelfName }.entries.toList()
    Page(stringResource(R.string.suggestions_title)) { padding ->
        SettingsList(padding, Modifier.testTag("suggestions")) {
            item(key = "intro") { Note(stringResource(R.string.suggestions_intro)) }
            item(key = "favourites") {
                SuggestionRow(
                    key = "favourites",
                    title = stringResource(R.string.suggestions_favourites),
                    detail = stringResource(R.string.suggestions_favourites_detail),
                    icon = Icons.Rounded.Favorite,
                ) {
                    presses.open(Screen.Favourites)
                }
            }
            if (loaded is Loaded.Failed) {
                item(key = "unread") {
                    TextButton(onClick = presses::readListsAgain, modifier = Modifier.padding(horizontal = 4.dp)) {
                        Text(stringResource(R.string.suggestions_unread))
                    }
                }
            }
            shelves.take(1).forEach { (shelf, lists) -> shelfOf(shelf, lists, presses) }
            if (explore) exploring(exploreFeed, online, presses)
            shelves.drop(1).forEach { (shelf, lists) -> shelfOf(shelf, lists, presses) }
        }
    }
}

private fun LazyListScope.shelfOf(shelf: String, lists: List<SuggestedList>, presses: SuggestionsPresses) {
    item(key = "shelf:$shelf") { SectionHeader(shelf) }
    items(lists, key = { it.id }) { list ->
        SuggestionRow(list.reason.name, list.name, list.detail, list.reason.icon) { presses.open(list.screen) }
    }
}

private fun LazyListScope.exploring(
    feed: Loaded<ExplorePlaylistsFeed>?,
    online: Boolean,
    presses: SuggestionsPresses,
) {
    val playlists = feed?.valueOrNull()?.playlists.orEmpty()
    val message =
        when {
            !online -> R.string.explore_offline
            feed is Loaded.Loading -> R.string.explore_loading
            feed is Loaded.Failed -> R.string.explore_failed
            feed?.valueOrNull()?.services == 0u -> R.string.explore_services
            playlists.isEmpty() -> R.string.explore_empty
            else -> null
        }
    val mayRetry = feed is Loaded.Failed || (feed?.valueOrNull()?.failed ?: 0u) > 0u
    item(key = "explore-shelf") { SectionHeader(stringResource(R.string.explore_title)) }
    items(playlists, key = { "explore:${it.id}" }) { playlist ->
        SuggestionRow("explore-${playlist.id}", playlist.name, playlist.detail, playlist.kind.icon) {
            presses.open(Screen.ExplorePlaylist(playlist.id, playlist.name))
        }
    }
    if (message != null) {
        item(key = "explore-status") {
            Note(stringResource(message))
            if (mayRetry) {
                TextButton(onClick = presses::exploreAgain, modifier = Modifier.padding(horizontal = 4.dp)) {
                    Text(stringResource(R.string.explore_retry))
                }
            }
        }
    }
}

@Composable
private fun SuggestionRow(key: String, title: String, detail: String, icon: ImageVector, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    UnboxedRow(
        Modifier.testTag("mix-${key.lowercase()}"),
        onClick = onClick,
        breath = 8.dp,
        leading = { IconTile(icon, container = scheme.surfaceContainerHighest) },
    ) {
        SuppliedText(title, style = MaterialTheme.typography.bodyLarge)
        SuppliedText(detail, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
    }
}
