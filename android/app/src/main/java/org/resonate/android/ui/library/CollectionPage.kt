package org.resonate.android.ui.library

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import org.resonate.android.ui.components.LocalSleeveReading
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.TitleSize
import org.resonate.android.ui.components.rememberSleeveReading

@Composable
fun <T> CollectionPage(
    title: String,
    loaded: Loaded<T>,
    onRetry: () -> Unit,
    tag: String,
    list: LazyListState = rememberLazyListState(),
    actions: @Composable RowScope.() -> Unit = {},
    floatingActionButton: @Composable () -> Unit = {},
    selectionBar: (@Composable () -> Unit)? = null,
    failed: @Composable (Modifier) -> Unit = { Unreadable(onRetry, it) },
    content: LazyListScope.(T) -> Unit,
) {
    val reading = rememberSleeveReading()
    val ready = loaded is Loaded.Ready
    val bar = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + SLEEVE_BAR
    val past = rememberPastHeader(list, reading, bar)
    Page(
        if (past || !ready) title else "",
        supplied = true,
        size = TitleSize.SMALL,
        actions = actions,
        floatingActionButton = floatingActionButton,
        selectionBar = selectionBar,
        overCover = ready && !past,
    ) { padding ->
        LoadedContent(loaded, onRetry, Modifier.padding(padding), failed) { value ->
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
                CompositionLocalProvider(
                    LocalSleeveReading provides reading,
                    LocalSleeveInset provides padding.calculateTopPadding(),
                ) {
                    LazyColumn(
                        state = list,
                        contentPadding = padding.withoutTop(),
                        modifier =
                            Modifier.widthIn(max = Shelves.pageWidest)
                                .fillMaxWidth()
                                .fillMaxHeight()
                                .testTag(tag),
                    ) {
                        content(value)
                    }
                }
            }
        }
    }
}

@Composable
internal fun PaddingValues.withoutTop(): PaddingValues {
    val direction = LocalLayoutDirection.current
    return PaddingValues(
        start = calculateStartPadding(direction),
        end = calculateEndPadding(direction),
        bottom = calculateBottomPadding(),
    )
}

internal val SLEEVE_BAR = 64.dp
