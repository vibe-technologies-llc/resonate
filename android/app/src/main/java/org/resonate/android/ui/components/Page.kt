package org.resonate.android.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MediumFlexibleTopAppBar
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.TopAppBarScrollBehavior
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import org.resonate.android.R
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen

enum class TitleSize {
    LARGE,
    MEDIUM,
    SMALL,
}

val LocalPageBottomPadding = compositionLocalOf { 0.dp }

private const val TALL_BAR_TITLE_LINES = 2

@Composable
fun Page(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    supplied: Boolean = false,
    size: TitleSize = TitleSize.MEDIUM,
    back: Boolean = true,
    actions: @Composable RowScope.() -> Unit = {},
    floatingActionButton: @Composable () -> Unit = {},
    selectionBar: (@Composable () -> Unit)? = null,
    overCover: Boolean = false,
    header: (@Composable () -> Unit)? = null,
    connection: NestedScrollConnection? = null,
    content: @Composable (PaddingValues) -> Unit,
) {
    val navigator = LocalNavigator.current
    val scrollBehavior =
        when {
            header != null || size == TitleSize.SMALL -> TopAppBarDefaults.pinnedScrollBehavior()
            else -> TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
        }
    val navigation: @Composable () -> Unit = {
        if (back) {
            OverTheCover(overCover) {
                IconButton(onClick = navigator::back) {
                    Icon(
                        Icons.AutoMirrored.Rounded.ArrowBack,
                        contentDescription = stringResource(R.string.page_back),
                    )
                }
            }
        }
    }
    val shownActions: @Composable RowScope.() -> Unit = {
        OverTheCover(overCover) { Row(verticalAlignment = Alignment.CenterVertically) { actions() } }
    }
    val ground = MaterialTheme.colorScheme.surface
    WearFooterGround(ground)
    val density = LocalDensity.current
    var belowPage by remember { mutableIntStateOf(0) }
    val keyboard = WindowInsets.ime.getBottom(density)
    val covered = with(density) { (keyboard - belowPage).coerceAtLeast(0).toDp() }
    Scaffold(
        modifier =
            modifier
                .onGloballyPositioned { page ->
                    val window = page.findRootCoordinates().size.height
                    belowPage = (window - page.boundsInRoot().bottom).roundToInt().coerceAtLeast(0)
                }
                .padding(bottom = covered)
                .semantics { paneTitle = title }
                .nestedScroll(connection ?: scrollBehavior.nestedScrollConnection),
        containerColor = ground,
        contentWindowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal),
        floatingActionButton = floatingActionButton,
        bottomBar = {
            Spacer(Modifier.height((LocalPageBottomPadding.current - covered).coerceAtLeast(0.dp)))
        },
        topBar = {
            if (selectionBar != null) selectionBar()
            else if (header != null) header()
            else
              Box(if (overCover) Modifier.veiling(ground) else Modifier) {
                PageBar(
                    title,
                    subtitle,
                    supplied,
                    size,
                    scrollBehavior,
                    navigation,
                    shownActions,
                    if (overCover) Color.Transparent else ground,
                )
              }
        },
    ) { padding ->
        val direction = LocalLayoutDirection.current
        content(
            PaddingValues(
                start = padding.calculateStartPadding(direction),
                top = padding.calculateTopPadding(),
                end = padding.calculateEndPadding(direction),
                bottom = padding.calculateBottomPadding() + 16.dp,
            )
        )
    }
}

@Composable
private fun PageBar(
    title: String,
    subtitle: String?,
    supplied: Boolean,
    size: TitleSize,
    scrollBehavior: TopAppBarScrollBehavior,
    navigation: @Composable () -> Unit,
    actions: @Composable RowScope.() -> Unit,
    ground: Color,
) {
    val scaledLines = rememberTitleMaxLines()
    val titleLines =
        if (size == TitleSize.SMALL || subtitle != null) scaledLines
        else maxOf(scaledLines, TALL_BAR_TITLE_LINES)
    val titleText: @Composable () -> Unit = {
        if (supplied) {
            SuppliedText(
                title,
                maxLines = titleLines,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
        } else {
            Text(
                title,
                maxLines = titleLines,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
        }
    }
    val heavyTitle: @Composable () -> Unit = {
        ProvideTextStyle(LocalTextStyle.current.copy(fontWeight = FontWeight.ExtraBold)) { titleText() }
    }
    val subtitleText: (@Composable () -> Unit)? =
        subtitle?.let { { Text(it, maxLines = scaledLines, overflow = TextOverflow.Ellipsis) } }
    val colors =
        TopAppBarDefaults.topAppBarColors(containerColor = ground, scrolledContainerColor = ground)
    when (size) {
        TitleSize.LARGE ->
            LargeFlexibleTopAppBar(
                title = heavyTitle,
                subtitle = subtitleText,
                navigationIcon = navigation,
                actions = actions,
                scrollBehavior = scrollBehavior,
                colors = colors,
            )
        TitleSize.MEDIUM ->
            MediumFlexibleTopAppBar(
                title = heavyTitle,
                subtitle = subtitleText,
                navigationIcon = navigation,
                actions = actions,
                scrollBehavior = scrollBehavior,
                colors = colors,
            )
        TitleSize.SMALL ->
            TopAppBar(
                title = titleText,
                subtitle = subtitleText ?: {},
                navigationIcon = navigation,
                actions = actions,
                scrollBehavior = scrollBehavior,
                colors = colors,
            )
    }
}

private fun Modifier.veiling(ground: Color): Modifier =
    background(Brush.verticalGradient(listOf(ground.copy(alpha = VEIL_ALPHA), ground.copy(alpha = 0f))))

private const val VEIL_ALPHA = 0.6f

@Composable
internal fun OverTheCover(over: Boolean, content: @Composable () -> Unit) {
    if (!over) return content()
    val scheme = MaterialTheme.colorScheme
    Surface(
        color = scheme.surface.copy(alpha = OVER_THE_COVER_ALPHA),
        contentColor = scheme.onSurface,
        shape = CircleShape,
        modifier = Modifier.padding(horizontal = 4.dp),
        content = content,
    )
}

@Stable
class FooterGround {
    private val worn = mutableStateListOf<Worn>()

    private class Worn(val page: Any, val color: Color)

    val color: Color?
        get() = worn.lastOrNull()?.color

    fun wear(page: Any, color: Color) {
        val at = worn.indexOfFirst { it.page === page }
        if (at >= 0) worn[at] = Worn(page, color) else worn.add(Worn(page, color))
    }

    fun shed(page: Any) {
        worn.removeAll { it.page === page }
    }
}

val LocalFooterGround = staticCompositionLocalOf<FooterGround?> { null }

@Composable
private fun WearFooterGround(color: Color) {
    val footer = LocalFooterGround.current ?: return
    val page = remember { Any() }
    SideEffect { footer.wear(page, color) }
    DisposableEffect(footer, page) { onDispose { footer.shed(page) } }
}

private const val OVER_THE_COVER_ALPHA = 0.72f

@Composable
fun SettingsAction() {
    val navigator = LocalNavigator.current
    IconButton(onClick = { navigator.open(Screen.Settings) }) {
        Icon(Icons.Rounded.Settings, contentDescription = stringResource(R.string.page_settings))
    }
}
