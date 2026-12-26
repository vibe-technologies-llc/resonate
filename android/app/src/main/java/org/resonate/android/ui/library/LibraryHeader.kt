package org.resonate.android.ui.library

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Handyman
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import org.resonate.android.R
import org.resonate.android.ui.components.QuietLine
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.rememberLargeText

class LibraryTools(val presses: LibraryPresses, val foremost: Boolean)

val LocalLibraryTools = staticCompositionLocalOf<LibraryTools?> { null }

@Composable
fun LibraryMasthead(chosen: LibraryShelf, onChoose: (LibraryShelf) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    BoxWithConstraints(
        Modifier.fillMaxWidth()
            .background(scheme.surface)
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .testTag("library-masthead")
    ) {
        val names = LibraryShelf.entries.map { stringResource(it.title) }
        val style = nameStyle(names, constraints.maxWidth)
        Row(
            Modifier.horizontalScroll(rememberScrollState())
                .widthIn(min = maxWidth)
                .heightIn(min = MASTHEAD_HEIGHT)
                .padding(horizontal = Sizes.gutter - NAME_INSET)
                .selectableGroup(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            LibraryShelf.entries.forEach { shelf ->
                ShelfName(names[shelf.ordinal], style, shelf == chosen, Modifier.testTag("shelf-${shelf.name.lowercase()}")) {
                    onChoose(shelf)
                }
            }
        }
    }
}

@Composable
private fun nameStyle(names: List<String>, available: Int): TextStyle {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    val base =
        MaterialTheme.typography.headlineSmall.copy(fontWeight = FontWeight.ExtraBold, letterSpacing = NAME_TRACKING)
    return remember(names, available, density, base) {
        val taken = with(density) { ((Sizes.gutter - NAME_INSET) * 2 + NAME_INSET * 2 * names.size).roundToPx() }
        val sized = NAME_SIZES.map { base.copy(fontSize = it) }
        sized.firstOrNull { style ->
            names.sumOf { measurer.measure(it, style, maxLines = 1).size.width } + taken <= available
        } ?: sized[SCROLLED_SIZE]
    }
}

@Composable
private fun ShelfName(name: String, style: TextStyle, chosen: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val shown = remember { BringIntoViewRequester() }
    LaunchedEffect(chosen) { if (chosen) shown.bringIntoView() }
    Box(
        modifier
            .bringIntoViewRequester(shown)
            .selectable(selected = chosen, role = Role.Tab, interactionSource = null, indication = null, onClick = onClick)
            .semantics { if (chosen) heading() }
            .heightIn(min = NAME_TOUCH)
            .padding(horizontal = NAME_INSET),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            name,
            style = style,
            color = if (chosen) scheme.onSurface else scheme.onSurfaceVariant.copy(alpha = QUIET_NAME_ALPHA),
            maxLines = 1,
            softWrap = false,
        )
    }
}

@Stable
class RidingBand {
    var height by mutableIntStateOf(0)
        internal set

    private var ridden by mutableFloatStateOf(0f)

    val connection =
        object : NestedScrollConnection {
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                ridden = (ridden + available.y).coerceIn(-height.toFloat(), 0f)
                return Offset.Zero
            }
        }

    fun place(scrolled: Int): Int = maxOf(ridden.roundToInt(), -scrolled)
}

val LazyListState.scrolled: Int
    get() = if (firstVisibleItemIndex == 0) firstVisibleItemScrollOffset else Int.MAX_VALUE

val LazyGridState.scrolled: Int
    get() = if (firstVisibleItemIndex == 0) firstVisibleItemScrollOffset else Int.MAX_VALUE

@Composable
fun BandedShelf(
    padding: PaddingValues,
    scrolled: () -> Int,
    band: @Composable () -> Unit,
    rows: @Composable (PaddingValues) -> Unit,
) {
    val riding = remember { RidingBand() }
    val density = LocalDensity.current
    val direction = LocalLayoutDirection.current
    val under =
        PaddingValues(
            start = padding.calculateStartPadding(direction),
            end = padding.calculateEndPadding(direction),
            top = with(density) { riding.height.toDp() },
            bottom = padding.calculateBottomPadding(),
        )
    Box(Modifier.fillMaxSize().nestedScroll(riding.connection)) {
        rows(under)
        Box(
            Modifier.fillMaxWidth()
                .offset { IntOffset(0, riding.place(scrolled())) }
                .onSizeChanged { riding.height = it.height }
                .background(MaterialTheme.colorScheme.surface)
                .padding(start = under.calculateStartPadding(direction), end = under.calculateEndPadding(direction))
        ) {
            band()
        }
    }
}

@Composable
fun LibraryBand(
    facts: String?,
    detail: String? = null,
    lead: (@Composable RowScope.() -> Unit)? = null,
    arrange: (@Composable () -> Unit)? = null,
) {
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val factsBeneath = lead != null && (rememberLargeText() || maxWidth < FACTS_BESIDE_FROM)
        Column(Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter).padding(bottom = 8.dp)) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = BAND_HEIGHT),
                horizontalArrangement = Arrangement.spacedBy(BAND_GAP),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                lead?.invoke(this)
                if (facts != null && !factsBeneath) BandFacts(facts, detail, Modifier.weight(1f))
                else Spacer(Modifier.weight(1f))
                BandTools(arrange)
            }
            if (facts != null && factsBeneath) FactsLine(facts, detail)
        }
    }
}

@Composable
private fun BandFacts(facts: String, detail: String?, modifier: Modifier) {
    Column(modifier.testTag("shelf-facts")) {
        Text(
            facts,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (detail != null) {
            Text(
                detail,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FactsLine(facts: String, detail: String?) {
    FlowRow(
        Modifier.fillMaxWidth().padding(top = 10.dp, bottom = 2.dp).testTag("shelf-facts"),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            facts,
            style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.alignByBaseline(),
        )
        if (detail != null) QuietLine(detail, Modifier.alignByBaseline())
    }
}

@Composable
private fun BandTools(arrange: (@Composable () -> Unit)?) {
    val tools = LocalLibraryTools.current ?: return
    val presses = tools.presses
    val scheme = MaterialTheme.colorScheme
    Surface(shape = CircleShape, color = scheme.onSurface.copy(alpha = CAPSULE_ALPHA), contentColor = scheme.onSurface) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = presses::search, modifier = Modifier.testTag("library-search")) {
                Icon(Icons.Rounded.Search, contentDescription = stringResource(R.string.library_search))
            }
            arrange?.invoke()
            OverflowMenu(
                listOf(
                    listOf(
                        MenuEntry.Action(stringResource(R.string.library_add_folder), Icons.Rounded.CreateNewFolder) {
                            presses.addFolder()
                        },
                        MenuEntry.Action(stringResource(R.string.library_use_downloads), Icons.Rounded.Download) {
                            presses.useDownloads()
                        },
                        MenuEntry.Action(stringResource(R.string.library_rescan), Icons.Rounded.Refresh) {
                            presses.rescan()
                        },
                    ),
                    listOf(
                        MenuEntry.Action(stringResource(R.string.library_listening_party), Icons.Rounded.Groups) {
                            presses.party()
                        },
                        MenuEntry.Action(stringResource(R.string.library_tools), Icons.Rounded.Handyman) {
                            presses.tools()
                        },
                        MenuEntry.Action(stringResource(R.string.page_settings), Icons.Rounded.Settings) {
                            presses.settings()
                        },
                    ),
                ),
                tag = if (tools.foremost) "overflow" else "overflow-aside",
            )
        }
    }
}

@Composable
fun ArrangeMenu(
    icon: ImageVector,
    description: String,
    groups: List<List<MenuEntry>>,
    tag: String,
    lit: Boolean = false,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }, modifier = Modifier.testTag(tag)) {
            Icon(
                icon,
                contentDescription = description,
                tint = if (lit) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            )
        }
        GroupedMenu(open, { open = false }, groups)
    }
}

private val MASTHEAD_HEIGHT = 64.dp
private val NAME_TOUCH = 48.dp
private val NAME_INSET = 6.dp
private val NAME_SIZES = listOf(26.sp, 24.sp, 22.sp, 20.sp, 18.sp)
private val NAME_TRACKING = (-0.6).sp
private val BAND_HEIGHT = 52.dp
private val BAND_GAP = 8.dp
private val FACTS_BESIDE_FROM = 380.dp

private const val SCROLLED_SIZE = 2
private const val QUIET_NAME_ALPHA = 0.75f
private const val CAPSULE_ALPHA = 0.08f
