package org.resonate.android.ui.components

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.resonate.android.ArtistPortraits
import org.resonate.android.Bidi
import org.resonate.android.R
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.byline
import org.resonate.android.ui.clock
import org.resonate.android.ui.shownTitle

object Sizes {
    val rowArt = 46.dp
    val rowGap = 12.dp
    val rowBreath = 5.dp
    val carouselCover = 156.dp
    val artistCircle = 96.dp
    val numberColumn = 28.dp
    val gutter = 16.dp
}

@Composable
fun TrackRow(
    track: Track,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    playing: Boolean = false,
    number: String? = null,
    supporting: String = track.byline,
    title: AnnotatedString? = null,
    subtitle: AnnotatedString? = null,
    note: String? = null,
    onMore: (() -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    selection: RowSelection? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val selecting = selection?.selecting == true
    val selected = selection?.selected == true
    val label = title?.text ?: track.shownTitle
    val lines = rememberTitleMaxLines()
    val oneLine = subtitle == null && supporting.isEmpty()
    val favourite = stringResource(R.string.rows_favourite)
    val moreOptions = stringResource(R.string.library_more_options)
    val select = stringResource(R.string.rows_select)
    val selectThis = stringResource(R.string.rows_select_this, label)
    val action: (@Composable () -> Unit)? =
        if (selecting) null
        else
            trailing
                ?: onMore?.let { more ->
                    {
                        IconButton(onClick = more) {
                            Icon(
                                Icons.Rounded.MoreVert,
                                contentDescription = moreOptions,
                                tint = scheme.onSurfaceVariant,
                            )
                        }
                    }
                }
    val live = stringResource(R.string.live).takeIf { track.live && track.artist.isNotBlank() }
    val length = clock(track.durationMs).takeIf { track.durationMs > 0uL && !track.live }
    val figure = note ?: (live ?: length).takeIf { trailing == null }
    UnboxedRow(
        onClick = if (selection != null && selecting) selection.toggle else onClick,
        onLongClick =
            selection?.let { held ->
                {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    if (held.selecting) held.toggle() else held.begin()
                }
            },
        onLongClickLabel = selection?.let { select },
        modifier =
            modifier
                .then(if (selected) Modifier.background(scheme.secondaryContainer) else Modifier)
                .then(
                    if (selection == null) Modifier
                    else
                        Modifier.semantics {
                            this.selected = selected
                            customActions =
                                if (selecting) emptyList()
                                else
                                    listOf(
                                        CustomAccessibilityAction(selectThis) {
                                            selection.begin()
                                            true
                                        }
                                    )
                        }
                ),
        leading = {
            if (number != null) TrackNumber(number, playing, selected)
            else TrackCover(track, playing, selected)
        },
        trailing =
            if (figure == null && action == null && !track.favourite) null
            else {
                {
                    if (track.favourite) {
                        Icon(
                            Icons.Rounded.Favorite,
                            contentDescription = favourite,
                            tint = scheme.primary,
                            modifier = Modifier.size(HEART),
                        )
                    }
                    if (figure != null) {
                        Text(
                            figure,
                            style = SleeveType.figure(),
                            color = scheme.onSurfaceVariant,
                            modifier = Modifier.padding(start = 8.dp, end = if (action == null) 0.dp else 4.dp),
                        )
                    }
                    action?.invoke()
                }
            },
    ) {
        SuppliedText(
            title ?: AnnotatedString(track.shownTitle),
            style = MaterialTheme.typography.bodyLarge,
            color = if (playing) scheme.primary else scheme.onSurface,
            modifier = Modifier.fillMaxWidth(),
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
            fontWeight = if (playing) FontWeight.SemiBold else null,
        )
        if (!oneLine) {
            SuppliedText(
                subtitle ?: AnnotatedString(supporting),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                modifier = Modifier.fillMaxWidth(),
                maxLines = lines,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun TrackNumber(number: String, playing: Boolean, selected: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Box(Modifier.width(Sizes.numberColumn), contentAlignment = Alignment.Center) {
        when {
            selected -> Icon(Icons.Rounded.CheckCircle, null, tint = scheme.primary)
            playing -> Icon(Icons.Rounded.GraphicEq, null, tint = scheme.primary, modifier = Modifier.size(20.dp))
            else ->
                Text(
                    number,
                    style = MaterialTheme.typography.bodyMedium,
                    color = scheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
        }
    }
}

@Composable
private fun TrackCover(track: Track, playing: Boolean, selected: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Box(contentAlignment = Alignment.Center) {
        Artwork(track, Sizes.rowArt)
        if (!selected && !playing) return@Box
        Box(
            Modifier.size(Sizes.rowArt)
                .clip(MaterialTheme.shapes.small)
                .background(
                    if (selected) scheme.primary.copy(alpha = CHOSEN_COVER_ALPHA)
                    else Color.Black.copy(alpha = PLAYING_COVER_ALPHA)
                ),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (selected) Icons.Rounded.Check else Icons.Rounded.GraphicEq,
                null,
                tint = if (selected) scheme.onPrimary else Color.White,
                modifier = Modifier.size(24.dp),
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun UnboxedRow(
    modifier: Modifier = Modifier,
    onClick: (() -> Unit)? = null,
    onLongClick: (() -> Unit)? = null,
    onLongClickLabel: String? = null,
    enabled: Boolean = true,
    breath: Dp = Sizes.rowBreath,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable RowScope.() -> Unit)? = null,
    words: @Composable ColumnScope.() -> Unit,
) {
    val pressed =
        if (onClick == null) Modifier
        else
            Modifier.combinedClickable(
                enabled = enabled,
                onLongClick = onLongClick,
                onLongClickLabel = onLongClickLabel,
                onClick = onClick,
            )
    Row(
        modifier
            .fillMaxWidth()
            .then(pressed)
            .semantics(mergeDescendants = true) {}
            .heightIn(min = ROW_TOUCH)
            .padding(start = Sizes.gutter, end = if (trailing == null) Sizes.gutter else ROW_END)
            .padding(vertical = breath),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (leading != null) {
            leading()
            Spacer(Modifier.width(Sizes.rowGap))
        }
        Column(Modifier.weight(1f), content = words)
        if (trailing != null) {
            Spacer(Modifier.width(8.dp))
            trailing()
        }
    }
}

@Composable
fun CollectionRow(
    title: String,
    supporting: String?,
    onClick: (() -> Unit)?,
    leading: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    titleText: AnnotatedString? = null,
    supportingFollowsTitle: Boolean = false,
    trailing: (@Composable () -> Unit)? = null,
) {
    val lines = rememberTitleMaxLines()
    val headline = titleText ?: AnnotatedString(title)
    val textAlign =
        if (supportingFollowsTitle) {
            val right =
                Bidi.startsRightToLeft(headline.text) ?: (LocalLayoutDirection.current == LayoutDirection.Rtl)
            if (right) TextAlign.Right else TextAlign.Left
        } else {
            TextAlign.Unspecified
        }
    UnboxedRow(
        modifier = modifier,
        onClick = onClick,
        leading = leading,
        trailing = trailing?.let { { it() } },
    ) {
        SuppliedText(
            headline,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.fillMaxWidth(),
            textAlign = textAlign,
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
        )
        if (supporting != null) {
            Text(
                supporting,
                modifier = Modifier.fillMaxWidth(),
                textAlign = textAlign,
                style =
                    MaterialTheme.typography.bodyMedium.let {
                        if (supportingFollowsTitle) it else it.supplied()
                    },
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = lines,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
fun HandoffRow(
    handoff: HandedOff,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    supportingFollowsTitle: Boolean = false,
) {
    CollectionRow(
        title = handoff.device,
        supporting =
            pluralStringResource(
                if (handoff.playing) R.plurals.queue_handoff_songs_playing else R.plurals.count_songs,
                handoff.songs.toInt(),
                handoff.songs.toInt(),
            ),
        onClick = onClick,
        leading = { IconTile(Icons.Rounded.Devices) },
        modifier = modifier,
        supportingFollowsTitle = supportingFollowsTitle,
    )
}

@Composable
fun IconTile(
    icon: ImageVector,
    modifier: Modifier = Modifier,
    container: Color = Color.Transparent,
    content: Color = MaterialTheme.colorScheme.onSurface,
) {
    Surface(color = container, shape = MaterialTheme.shapes.small, modifier = modifier.size(Sizes.rowArt)) {
        Box(contentAlignment = Alignment.Center) { Icon(icon, null, tint = content) }
    }
}

fun Modifier.bleeding(by: Dp): Modifier = layout { measurable, constraints ->
    val edge = by.roundToPx()
    val placeable =
        measurable.measure(
            constraints.copy(
                minWidth = constraints.maxWidth + edge * 2,
                maxWidth = constraints.maxWidth + edge * 2,
            )
        )
    layout(constraints.maxWidth, placeable.height) { placeable.placeRelative(-edge, 0) }
}

@Composable
fun ArtistPortrait(song: ULong?, size: androidx.compose.ui.unit.Dp, modifier: Modifier = Modifier) {
    val edge = with(LocalDensity.current) { size.roundToPx() }
    val portrait = rememberArtistPortrait(song, edge)
    val cover = rememberArtwork(song, 0u, edge)
    Picture(ArtistPortraits.drawn(portrait, cover), modifier.size(size), CircleShape, Icons.Rounded.Person)
}

@Composable
fun SectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    action: String? = null,
    onAction: (() -> Unit)? = null,
    onOpen: (() -> Unit)? = null,
) {
    val everything = stringResource(R.string.search_see_all)
    val opens =
        if (onOpen == null) Modifier
        else Modifier.clickable(onClickLabel = everything, role = Role.Button, onClick = onOpen)
    Row(
        modifier
            .fillMaxWidth()
            .then(opens)
            .heightIn(min = if (onOpen == null) 0.dp else ROW_TOUCH)
            .padding(start = Sizes.gutter, end = 4.dp, top = 20.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            style = SleeveType.section(),
            color = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier.weight(1f, fill = onOpen == null).semantics { heading() },
        )
        if (onOpen != null) OpensChevron()
        if (action != null && onAction != null) {
            TextButton(onClick = onAction) { Text(action) }
        }
    }
}

@Composable
fun EmptyState(
    icon: ImageVector,
    title: String,
    modifier: Modifier = Modifier,
    detail: String? = null,
    action: String? = null,
    onAction: (() -> Unit)? = null,
    second: (@Composable () -> Unit)? = null,
    verticalPadding: Dp = 32.dp,
) {
    Column(
        modifier.fillMaxSize().padding(horizontal = 32.dp, vertical = verticalPadding),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            icon,
            null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(40.dp),
        )
        Spacer(Modifier.height(16.dp))
        Text(
            title,
            style = MaterialTheme.typography.titleLarge,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 420.dp),
        )
        if (detail != null) {
            Spacer(Modifier.height(8.dp))
            Text(
                detail,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
                modifier = Modifier.widthIn(max = 420.dp),
            )
        }
        if (action != null && onAction != null) {
            Spacer(Modifier.height(24.dp))
            Button(onClick = onAction) { Text(action) }
        }
        if (second != null) {
            Spacer(Modifier.height(4.dp))
            second()
        }
    }
}

fun lit(text: String, ranges: List<IntRange>, emphasis: SpanStyle): AnnotatedString =
    if (ranges.isEmpty()) AnnotatedString(text)
    else
        buildAnnotatedString {
            var at = 0
            ranges
                .sortedBy { it.first }
                .forEach { range ->
                    val start = range.first.coerceIn(at, text.length)
                    val end = (range.last + 1).coerceIn(start, text.length)
                    append(text.substring(at, start))
                    withStyle(emphasis) { append(text.substring(start, end)) }
                    at = end
                }
            append(text.substring(at))
        }

private val HEART = 14.dp
private val ROW_TOUCH = 48.dp
private val ROW_END = 4.dp

private const val PLAYING_COVER_ALPHA = 0.5f
private const val CHOSEN_COVER_ALPHA = 0.8f
