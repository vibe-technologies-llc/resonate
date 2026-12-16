package org.resonate.android.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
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
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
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
import org.resonate.android.Bidi
import org.resonate.android.R
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.byline
import org.resonate.android.ui.shownTitle

object Sizes {
    val rowArt = 56.dp
    val carouselCover = 156.dp
    val artistCircle = 120.dp
    val headerCover = 240.dp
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
    val heart: @Composable () -> Unit = {
        Icon(
            Icons.Rounded.Favorite,
            contentDescription = favourite,
            tint = scheme.primary,
            modifier = Modifier.size(14.dp),
        )
    }
    val action: (@Composable () -> Unit)? =
        if (selecting) null
        else
            trailing
                ?: onMore?.let { more ->
                    {
                        IconButton(onClick = more) {
                            Icon(Icons.Rounded.MoreVert, contentDescription = moreOptions)
                        }
                    }
                }
    ListItem(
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
        colors =
            ListItemDefaults.colors(
                containerColor = Color.Transparent,
                contentColor = if (playing) scheme.primary else scheme.onSurface,
            ),
        leadingContent =
            if (number != null) {
                {
                    Box(Modifier.width(32.dp), contentAlignment = Alignment.Center) {
                        if (selected) {
                            Icon(Icons.Rounded.CheckCircle, null, tint = scheme.primary)
                        } else if (playing) {
                            Icon(Icons.Rounded.GraphicEq, null, tint = scheme.primary)
                        } else {
                            Text(
                                number,
                                style = MaterialTheme.typography.bodyMedium,
                                color = scheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                            )
                        }
                    }
                }
            } else {
                {
                    Box {
                        Artwork(track, Sizes.rowArt, shape = MaterialTheme.shapes.medium)
                        if (selected) {
                            Surface(
                                color = scheme.primary,
                                shape = CircleShape,
                                modifier = Modifier.align(Alignment.Center).size(28.dp),
                            ) {
                                Icon(
                                    Icons.Rounded.Check,
                                    null,
                                    tint = scheme.onPrimary,
                                    modifier = Modifier.padding(4.dp),
                                )
                            }
                        } else if (playing) {
                            Surface(
                                color = scheme.primary,
                                shape = CircleShape,
                                modifier = Modifier.align(Alignment.BottomEnd).size(20.dp),
                            ) {
                                Icon(
                                    Icons.Rounded.GraphicEq,
                                    null,
                                    tint = scheme.onPrimary,
                                    modifier = Modifier.padding(3.dp),
                                )
                            }
                        }
                    }
                }
            },
        supportingContent =
            if (oneLine) null
            else {
                {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (track.favourite) {
                            heart()
                            Spacer(Modifier.width(4.dp))
                        }
                        SuppliedText(
                            subtitle ?: AnnotatedString(supporting),
                            modifier = Modifier.weight(1f),
                            maxLines = lines,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            },
        trailingContent =
            if (note == null && !(oneLine && track.favourite)) action
            else {
                {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (oneLine && track.favourite) heart()
                        if (note != null) {
                            Text(note, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
                        }
                        action?.invoke()
                    }
                }
            },
    ) {
        SuppliedText(
            title ?: AnnotatedString(track.shownTitle),
            modifier = Modifier.fillMaxWidth(),
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
            fontWeight = if (playing) FontWeight.SemiBold else null,
        )
    }
}

@Composable
fun CollectionRow(
    title: String,
    supporting: String?,
    onClick: () -> Unit,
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
    ListItem(
        onClick = onClick,
        modifier = modifier,
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        leadingContent = leading,
        supportingContent =
            supporting?.let {
                {
                    Text(
                        it,
                        modifier = Modifier.fillMaxWidth(),
                        textAlign = textAlign,
                        style = LocalTextStyle.current.let { if (supportingFollowsTitle) it else it.supplied() },
                        maxLines = lines,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            },
        trailingContent = trailing,
    ) {
        SuppliedText(
            headline,
            modifier = Modifier.fillMaxWidth(),
            textAlign = textAlign,
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
        )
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
    container: Color = MaterialTheme.colorScheme.surfaceContainerHigh,
    content: Color = MaterialTheme.colorScheme.primary,
) {
    Surface(color = container, shape = MaterialTheme.shapes.medium, modifier = modifier.size(Sizes.rowArt)) {
        Box(contentAlignment = Alignment.Center) { Icon(icon, null, tint = content) }
    }
}

@Composable
fun Shortcut(
    icon: ImageVector,
    title: String,
    detail: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scheme = MaterialTheme.colorScheme
    Surface(
        onClick = onClick,
        color = scheme.surfaceContainerHigh,
        contentColor = scheme.onSurface,
        shape = MaterialTheme.shapes.large,
        modifier = modifier.heightIn(min = 72.dp),
    ) {
        Row(
            Modifier.padding(start = 16.dp, end = 12.dp, top = 12.dp, bottom = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(icon, contentDescription = null, tint = scheme.primary)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    title,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    detail,
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
fun ShortcutPair(
    modifier: Modifier = Modifier,
    first: @Composable (Modifier) -> Unit,
    second: @Composable (Modifier) -> Unit,
) {
    if (rememberLargeText()) {
        Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            first(Modifier.fillMaxWidth())
            second(Modifier.fillMaxWidth())
        }
    } else {
        Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            first(Modifier.weight(1f))
            second(Modifier.weight(1f))
        }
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
    SongArtwork(song, size, modifier, shape = CircleShape, placeholder = Icons.Rounded.Person)
}

@Composable
fun SectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    action: String? = null,
    onAction: (() -> Unit)? = null,
) {
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = Sizes.gutter, end = 4.dp, top = 20.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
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

@Composable
fun PlayShuffleButtons(
    onPlay: () -> Unit,
    onShuffle: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    Row(
        modifier.fillMaxWidth().padding(horizontal = Sizes.gutter),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Button(
            onClick = onPlay,
            enabled = enabled,
            modifier = Modifier.weight(1f).heightIn(min = 56.dp),
            contentPadding = PaddingValues(horizontal = 16.dp),
        ) {
            Icon(
                Icons.Rounded.PlayArrow,
                null,
                modifier = Modifier.size(ButtonDefaults.IconSize),
            )
            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
            Text(stringResource(R.string.rows_play))
        }
        FilledTonalButton(
            onClick = onShuffle,
            enabled = enabled,
            modifier = Modifier.weight(1f).heightIn(min = 56.dp),
            contentPadding = PaddingValues(horizontal = 16.dp),
        ) {
            Icon(
                Icons.Rounded.Shuffle,
                null,
                modifier = Modifier.size(ButtonDefaults.IconSize),
            )
            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
            Text(stringResource(R.string.rows_shuffle))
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
