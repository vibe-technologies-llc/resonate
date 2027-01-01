package org.resonate.android.ui.settings

import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.RemoveCircleOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.R
import org.resonate.android.ProviderAccountBook
import org.resonate.android.Words
import org.resonate.android.nativecore.SearchAnswers
import org.resonate.android.nativecore.SearchPlace
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.rememberReorder
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.words

class SearchingViewModel(resonate: Resonate) : ViewModel() {
    private val features = resonate.features

    val ranked = features.served.ranked
    val book = features.providerAccounts

    fun move(source: String, onto: Int) = features.moveSearched(source, onto)

    fun add(source: String) = features.searchAlso(source)

    fun remove(source: String) = features.searchNoMore(source)

    fun asBuilt() = features.searchAsBuilt()
}

data class SearchingState(val places: List<SearchPlace>, val book: ProviderAccountBook?) {
    val asked: List<SearchPlace>
        get() = places.filter { it.rank != null }.sortedBy { it.rank }

    val leftOut: List<SearchPlace>
        get() = places.filter { it.rank == null }
}

interface SearchingPresses {
    fun open(screen: Screen)

    fun moveSearched(source: String, onto: Int)

    fun searchAlso(source: String)

    fun searchNoMore(source: String)

    fun searchAsBuilt()
}

private class ModelSearchingPresses(
    private val model: SearchingViewModel,
    private val navigator: Navigator,
) : SearchingPresses {
    override fun open(screen: Screen) = navigator.open(screen)

    override fun moveSearched(source: String, onto: Int) = model.move(source, onto)

    override fun searchAlso(source: String) = model.add(source)

    override fun searchNoMore(source: String) = model.remove(source)

    override fun searchAsBuilt() = model.asBuilt()
}

@Composable
fun SearchingScreen() {
    val model = resonateViewModel { SearchingViewModel(it) }
    val navigator = LocalNavigator.current
    val ranked by model.ranked.collectAsStateWithLifecycle()
    val book by model.book.collectAsStateWithLifecycle()
    val presses = remember(model, navigator) { ModelSearchingPresses(model, navigator) }
    SearchingPage(SearchingState(ranked.searched, book), presses)
}

fun searchStanding(words: Words, place: SearchPlace, rank: Int): String =
    words.string(
        when (place.answers) {
            SearchAnswers.WITHOUT_AN_ACCOUNT -> R.string.searching_without_an_account
            SearchAnswers.TURNED_OFF -> R.string.searching_turned_off
            SearchAnswers.READY -> if (rank == 0) R.string.searching_first else R.string.searching_fallback
        }
    )

private fun SearchingState.mending(place: SearchPlace): Screen? =
    when (place.answers) {
        SearchAnswers.WITHOUT_AN_ACCOUNT -> book.signInOf(place.source) ?: Screen.Providers
        SearchAnswers.TURNED_OFF -> Screen.Providers
        SearchAnswers.READY -> null
    }

@Composable
fun SearchingPage(state: SearchingState, presses: SearchingPresses) {
    val words = words()
    val list = rememberLazyListState()
    val asked = remember(state.places) { state.asked }
    val leftOut = remember(state.places) { state.leftOut }
    val reorder =
        rememberReorder(
            items = asked,
            list = list,
            keyOf = { it.source },
            firstIndex = { ROWS_ABOVE_THE_ASKED },
            onMove = { from, to -> asked.getOrNull(from)?.let { presses.moveSearched(it.source, to) } },
        )
    Page(stringResource(R.string.searching_title)) { padding ->
        SettingsList(padding, Modifier.testTag("searching-list"), list) {
            item(key = "intro") { Note(stringResource(R.string.searching_intro)) }
            item(key = "asked-header") { SectionHeader(stringResource(R.string.searching_asked)) }
            if (asked.isEmpty()) {
                item(key = "nobody") { Note(stringResource(R.string.searching_nobody)) }
            }
            itemsIndexed(reorder.shown, key = { _, place -> place.source }) { rank, place ->
                RankedRow(
                    reorder = reorder,
                    key = place.source,
                    title = place.title,
                    supporting = searchStanding(words, place, rank),
                    icon = iconOf(place.source),
                    place = rank,
                    last = reorder.shown.lastIndex,
                    onMove = { presses.moveSearched(place.source, it) },
                    modifier = Modifier.testTag("searched-${place.source}"),
                    removal = RowRemoval(R.string.searching_remove) { presses.searchNoMore(place.source) },
                    trailing = {
                        IconButton(
                            onClick = { presses.searchNoMore(place.source) },
                            modifier = Modifier.testTag("search-no-more-${place.source}"),
                        ) {
                            Icon(
                                Icons.Rounded.RemoveCircleOutline,
                                contentDescription = stringResource(R.string.searching_remove, place.title),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    },
                    onClick = state.mending(place)?.let { screen -> { presses.open(screen) } },
                )
            }
            if (leftOut.isNotEmpty()) {
                item(key = "left-out-header") { SectionHeader(stringResource(R.string.searching_left_out)) }
            }
            items(leftOut, key = { "left-out-${it.source}" }) { place ->
                SettingRow(
                    title = stringResource(R.string.searching_add, place.title),
                    icon = Icons.Rounded.Add,
                    supporting =
                        when (place.answers) {
                            SearchAnswers.READY -> null
                            else -> searchStanding(words, place, 0)
                        },
                    onClick = { presses.searchAlso(place.source) },
                    modifier = Modifier.testTag("search-also-${place.source}"),
                )
            }
            item(key = "as-built") {
                ButtonRow {
                    TextButton(onClick = presses::searchAsBuilt, modifier = Modifier.testTag("search-as-built")) {
                        Text(stringResource(R.string.searching_as_built))
                    }
                }
            }
        }
    }
}

private const val ROWS_ABOVE_THE_ASKED = 2
