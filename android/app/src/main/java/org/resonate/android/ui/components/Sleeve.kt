package org.resonate.android.ui.components

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.resonate.android.R

object SleeveType {
    private val TRACKING = (-0.6).sp
    private val SECTION_TRACKING = (-0.2).sp
    private val GRAND_SIZE = 34.sp
    private val GRAND_LINE = 40.sp

    @Composable
    fun headline(title: String): TextStyle {
        val typography = MaterialTheme.typography
        val sized =
            when (HeadlineScale.of(title)) {
                HeadlineScale.GRAND -> typography.headlineLarge.copy(fontSize = GRAND_SIZE, lineHeight = GRAND_LINE)
                HeadlineScale.BROAD -> typography.headlineMedium
                HeadlineScale.PLAIN -> typography.titleLarge
            }
        return sized.copy(fontWeight = FontWeight.ExtraBold, letterSpacing = TRACKING)
    }

    @Composable
    fun spec(): TextStyle =
        MaterialTheme.typography.labelMedium.copy(
            fontFamily = FontFamily.Monospace,
            fontWeight = FontWeight.Medium,
            letterSpacing = 0.sp,
        )

    @Composable
    fun section(): TextStyle =
        MaterialTheme.typography.titleLarge.copy(
            fontSize = 20.sp,
            lineHeight = 26.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = SECTION_TRACKING,
        )

    @Composable fun figure(): TextStyle = MaterialTheme.typography.bodySmall
}

private fun fadeBrush(stops: List<SleeveFade.Stop>, end: Float): Brush =
    Brush.verticalGradient(
        *stops.map { it.place to Color.Black.copy(alpha = it.strength) }.toTypedArray(),
        endY = end,
    )

private fun sideBrush(stops: List<SleeveFade.Stop>, from: Float, to: Float): Brush =
    Brush.horizontalGradient(
        *stops.map { it.place to Color.Black.copy(alpha = it.strength) }.toTypedArray(),
        startX = from,
        endX = to,
    )

fun Modifier.dissolvingAtItsFoot(
    wholeUntil: Float = SleeveFade.WHOLE_UNTIL,
    goneAt: Float = SleeveFade.GONE_AT,
    besideWords: Boolean = false,
    clearOfTheStart: Boolean = false,
    direction: LayoutDirection = LayoutDirection.Ltr,
): Modifier =
    graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
        .drawWithCache {
            val stops = SleeveFade.stops(wholeUntil, goneAt)
            val foot = fadeBrush(stops, size.height)
            val towardTheEnd = if (direction == LayoutDirection.Ltr) 0f to size.width else size.width to 0f
            val trailing =
                if (besideWords) sideBrush(stops, towardTheEnd.first, towardTheEnd.second) else null
            val leading =
                if (clearOfTheStart) sideBrush(stops, towardTheEnd.second, towardTheEnd.first) else null
            onDrawWithContent {
                drawContent()
                drawRect(foot, blendMode = BlendMode.DstIn)
                trailing?.let { drawRect(it, blendMode = BlendMode.DstIn) }
                leading?.let { drawRect(it, blendMode = BlendMode.DstIn) }
            }
        }

@Stable
class SleeveReading {
    var titleGoneAfter by mutableIntStateOf(Int.MAX_VALUE)
        private set

    private var page: LayoutCoordinates? = null

    fun headerStands(at: LayoutCoordinates) {
        page = at
    }

    fun titleStands(at: LayoutCoordinates) {
        val header = page?.takeIf { it.isAttached && at.isAttached } ?: return
        titleGoneAfter = (header.localPositionOf(at).y + at.size.height).toInt()
    }
}

val LocalSleeveReading = staticCompositionLocalOf<SleeveReading?> { null }

class Credit(val name: String, val supplied: Boolean = true, val open: (() -> Unit)? = null)

@Composable
fun SleeveHeader(
    title: String,
    cover: @Composable (Dp) -> Unit,
    modifier: Modifier = Modifier,
    topInset: Dp = 0.dp,
    eyebrow: String? = null,
    onTitle: (() -> Unit)? = null,
    onTitleLabel: String? = null,
    words: @Composable () -> Unit,
) {
    val reading = LocalSleeveReading.current
    val direction = LocalLayoutDirection.current
    val density = LocalDensity.current
    val window = LocalWindowInfo.current.containerSize
    val largeText = rememberLargeText()
    BoxWithConstraints(modifier.fillMaxWidth().onGloballyPositioned { reading?.headerStands(it) }) {
        val shape = SleeveShape.of(maxWidth, with(density) { window.height.toDp() }, largeText)
        val sleeve = shape.cover(maxWidth)
        val inTheMiddleOfItsWindow = with(density) { window.width.toDp() } - maxWidth > MIDDLE_FROM
        val art: @Composable () -> Unit = {
            Box(
                Modifier.size(sleeve.width, sleeve.height)
                    .dissolvingAtItsFoot(
                        besideWords = shape.beside,
                        clearOfTheStart = shape.beside && inTheMiddleOfItsWindow,
                        direction = direction,
                    )
                    .clipToBounds(),
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.requiredHeight(sleeve.width).width(sleeve.width)) { cover(sleeve.width) }
            }
        }
        val written: @Composable (Modifier) -> Unit = { placed ->
            Column(placed) {
                if (eyebrow != null) {
                    Text(
                        eyebrow,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                SuppliedText(
                    title,
                    style = SleeveType.headline(title),
                    maxLines = if (onTitle == null) TITLE_LINES else LEAD_TITLE_LINES,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = if (direction == LayoutDirection.Ltr) TextAlign.Left else TextAlign.Right,
                    modifier =
                        Modifier.fillMaxWidth()
                            .then(if (onTitle == null) Modifier else Modifier.clickable(onClickLabel = onTitleLabel, role = Role.Button, onClick = onTitle))
                            .onGloballyPositioned { reading?.titleStands(it) }
                            .semantics { heading() },
                )
                words()
            }
        }
        if (shape.beside) {
            Row(
                Modifier.fillMaxWidth().padding(end = Sizes.gutter, bottom = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(BESIDE_GAP),
                verticalAlignment = Alignment.Bottom,
            ) {
                art()
                written(Modifier.weight(1f).padding(top = topInset))
            }
        } else {
            art()
            written(
                Modifier.fillMaxWidth()
                    .padding(top = shape.wordsBegin(sleeve.height))
                    .padding(horizontal = Sizes.gutter)
                    .padding(bottom = 8.dp)
            )
        }
    }
}

@Composable
fun CreditLine(credit: Credit) {
    val scheme = MaterialTheme.colorScheme
    val open = credit.open
    Row(
        Modifier.then(
                if (open == null) Modifier
                else Modifier.clickable(role = Role.Button, onClick = open).heightIn(min = CREDIT_TOUCH)
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold)
        if (credit.supplied) {
            SuppliedText(
                credit.name,
                style = style,
                maxLines = CREDIT_LINES,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        } else {
            Text(
                credit.name,
                style = style,
                maxLines = CREDIT_LINES,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        if (open != null) OpensChevron(scheme.onSurfaceVariant)
    }
}

@Composable
fun OpensChevron(tint: Color = MaterialTheme.colorScheme.onSurfaceVariant) {
    Icon(
        Icons.AutoMirrored.Rounded.KeyboardArrowRight,
        contentDescription = null,
        tint = tint,
        modifier = Modifier.size(CHEVRON),
    )
}

@Composable
fun SpecText(line: String, modifier: Modifier = Modifier, maxLines: Int = rememberTitleMaxLines()) {
    Text(
        line,
        style = SleeveType.spec(),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

@Composable
fun QuietLine(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier,
    )
}

@Composable
fun PrimaryAction(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    Button(
        onClick = onClick,
        enabled = enabled,
        shape = CircleShape,
        contentPadding = PaddingValues(start = 20.dp, end = 24.dp),
        modifier = modifier.widthIn(min = PRIMARY_WIDTH).heightIn(min = ACTION_HEIGHT),
    ) {
        Icon(icon, null, modifier = Modifier.size(PRIMARY_ICON))
        Spacer(Modifier.width(ButtonDefaults.IconSpacing))
        Text(label, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
}

@Composable
fun RoundAction(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    accented: Boolean = false,
) {
    val scheme = MaterialTheme.colorScheme
    FilledIconButton(
        onClick = onClick,
        enabled = enabled,
        shape = CircleShape,
        colors =
            if (accented) IconButtonDefaults.filledIconButtonColors()
            else
                IconButtonDefaults.filledIconButtonColors(
                    containerColor = scheme.onSurface.copy(alpha = NEUTRAL_CONTAINER_ALPHA),
                    contentColor = scheme.onSurface,
                ),
        modifier = modifier.size(ACTION_HEIGHT),
    ) {
        Icon(icon, contentDescription = label, modifier = Modifier.size(ROUND_ICON))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PlaybackButtons(
    onPlay: () -> Unit,
    onShuffle: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    FlowRow(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(ACTION_GAP),
        verticalArrangement = Arrangement.spacedBy(ACTION_GAP),
    ) {
        PrimaryAction(
            Icons.Rounded.PlayArrow,
            stringResource(R.string.rows_play),
            onPlay,
            Modifier.testTag("play-all"),
            enabled,
        )
        RoundAction(
            Icons.Rounded.Shuffle,
            stringResource(R.string.rows_shuffle),
            onShuffle,
            Modifier.testTag("shuffle-all"),
            enabled,
        )
    }
}

@Composable
fun rememberSleeveReading(): SleeveReading = remember { SleeveReading() }

private val BESIDE_GAP = 24.dp
private val MIDDLE_FROM = 48.dp
private val CREDIT_TOUCH = 40.dp
private val CHEVRON = 20.dp
private val PRIMARY_WIDTH = 132.dp
private val ACTION_HEIGHT = 48.dp
private val ACTION_GAP = 12.dp
private val PRIMARY_ICON = 22.dp
private val ROUND_ICON = 22.dp

private const val TITLE_LINES = 4
private const val LEAD_TITLE_LINES = 3
private const val CREDIT_LINES = 2
private const val NEUTRAL_CONTAINER_ALPHA = 0.1f
