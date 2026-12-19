package org.resonate.android.ui.library

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.resonate.android.Bidi
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.ArtistHit
import org.resonate.android.nativecore.MusicPlaylist
import org.resonate.android.ui.components.ArtistPortrait
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.PlayShuffleButtons
import org.resonate.android.ui.components.PlaylistCover
import org.resonate.android.ui.components.ResonateMark
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SongArtwork
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.components.rememberTitleMaxLines
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.words

internal val NARROW_HEADER_COVER_AT_MOST = Sizes.headerCover + 24.dp

object Shelves {
    val albumWidth = 152.dp
    val playlistWidth = 152.dp
    val artistWidth = 112.dp
    val spacing = 12.dp
    val pageWidest = 840.dp
}

val AlbumHit.screen: Screen.Album
    get() = Screen.Album(key, title, artist, artworkTrack)

val ArtistHit.screen: Screen.Artist
    get() = Screen.Artist(name, artworkTrack)

fun ArtistHit.shownName(words: Words): String =
    name.ifBlank { words.string(R.string.unknown_artist) }

val ArtistHit.shownName: String
    @Composable get() = shownName(words())

fun AlbumHit.shownTitle(words: Words): String =
    title.ifBlank { words.string(R.string.library_unknown_album) }

val AlbumHit.shownTitle: String
    @Composable get() = shownTitle(words())

fun AlbumHit.byline(words: Words): String =
    listOfNotNull(
            if (variousArtists) words.string(R.string.library_various_artists)
            else artist.ifBlank { words.string(R.string.unknown_artist) },
            year?.toString(),
        )
        .let(Bidi::joined)

val AlbumHit.byline: String
    @Composable get() = byline(words())

fun ArtistHit.summary(words: Words): String {
    val songCount = words.plural(R.plurals.count_songs, songs.toInt(), songs.toInt())
    val albumCount = words.plural(R.plurals.count_albums, albums.toInt(), albums.toInt())
    return if (albums > 0u) "$albumCount · $songCount" else songCount
}

val ArtistHit.summary: String
    @Composable get() = summary(words())

val MusicPlaylist.screen: Screen.Playlist
    get() = Screen.Playlist(id, name)

@Composable
fun SquareCover(song: ULong?, modifier: Modifier = Modifier, shape: Shape = MaterialTheme.shapes.large) {
    BoxWithConstraints(modifier.fillMaxWidth().aspectRatio(1f)) {
        SongArtwork(song, maxWidth, shape = shape)
    }
}

@Composable
fun AlbumCard(
    album: AlbumHit,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    detail: String? = album.byline,
) {
    CoverCard(
        title = album.shownTitle,
        detail = detail,
        onClick = onClick,
        modifier = modifier,
    ) {
        SquareCover(album.artworkTrack)
    }
}

@Composable
fun PlaylistCard(
    playlist: MusicPlaylist,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    badge: String? = null,
) {
    val songs = playlist.songs.toInt()
    CoverCard(
        title = playlist.name,
        detail =
            listOfNotNull(
                    badge ?: stringResource(R.string.library_saved_search).takeIf { playlist.search != null },
                    pluralStringResource(R.plurals.count_songs, songs, songs),
                )
                .let(Bidi::joined),
        onClick = onClick,
        modifier = modifier,
    ) {
        BoxWithConstraints(Modifier.fillMaxWidth().aspectRatio(1f)) {
            PlaylistCover(playlist.covers, maxWidth, shape = MaterialTheme.shapes.large)
        }
    }
}

@Composable
fun CoverCard(
    title: String,
    detail: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    titleLines: Int = rememberTitleMaxLines(),
    detailLines: Int = rememberTitleMaxLines(),
    cover: @Composable () -> Unit,
) {
    Column(
        modifier
            .clip(MaterialTheme.shapes.large)
            .clickable(onClick = onClick, role = Role.Button)
            .semantics(mergeDescendants = true) {}
    ) {
        cover()
        Spacer(Modifier.height(8.dp))
        SuppliedText(
            title,
            style = MaterialTheme.typography.titleSmall,
            maxLines = titleLines,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 4.dp),
        )
        if (detail != null) {
            SuppliedText(
                detail,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = detailLines,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 4.dp).padding(bottom = 4.dp),
            )
        }
    }
}

@Composable
fun ArtistCard(
    name: String,
    song: ULong?,
    detail: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier
            .width(Shelves.artistWidth)
            .clip(MaterialTheme.shapes.large)
            .clickable(onClick = onClick, role = Role.Button)
            .semantics(mergeDescendants = true) {}
            .padding(vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        ArtistPortrait(song, Shelves.artistWidth - 8.dp)
        Spacer(Modifier.height(8.dp))
        SuppliedText(
            name,
            style = MaterialTheme.typography.titleSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
        if (detail != null) {
            Text(
                detail,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
    }
}

@Composable
fun <T> Shelf(
    items: List<T>,
    key: (T) -> Any,
    modifier: Modifier = Modifier,
    content: @Composable (T) -> Unit,
) {
    LazyRow(
        state = rememberRowHeldAtItsHead(items.firstOrNull()?.let(key)),
        modifier = modifier.fillMaxWidth(),
        contentPadding = PaddingValues(horizontal = Sizes.gutter),
        horizontalArrangement = Arrangement.spacedBy(Shelves.spacing),
    ) {
        items(items.size, key = { key(items[it]) }) { content(items[it]) }
    }
}

@Composable
fun rememberRowHeldAtItsHead(head: Any?): LazyListState {
    val row = rememberLazyListState()
    val shown = remember { ShownHead(head) }
    if (shown.key != head) {
        shown.key = head
        Snapshot.withoutReadObservation { if (row.atItsHead) row.requestScrollToItem(0) }
    }
    return row
}

private class ShownHead(var key: Any?)

private val LazyListState.atItsHead: Boolean
    get() = firstVisibleItemIndex == 0 && firstVisibleItemScrollOffset == 0

@Composable
fun rememberPastHeader(list: LazyListState): Boolean {
    val past by remember(list) { derivedStateOf { list.firstVisibleItemIndex > 0 } }
    return past
}

@Composable
fun CollectionHeader(
    title: String,
    summary: String,
    onPlay: () -> Unit,
    onShuffle: () -> Unit,
    modifier: Modifier = Modifier,
    playable: Boolean = true,
    overline: String? = null,
    link: (@Composable () -> Unit)? = null,
    extra: (@Composable (TextAlign) -> Unit)? = null,
    coverShape: Shape = MaterialTheme.shapes.extraLarge,
    below: (@Composable () -> Unit)? = null,
    cover: @Composable (Dp) -> Unit,
) {
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val wide = maxWidth >= 600.dp
        val side = if (wide) minOf(maxWidth * 0.32f, Sizes.headerCover) else minOf(maxWidth - 96.dp, NARROW_HEADER_COVER_AT_MOST)
        val details: @Composable (Alignment.Horizontal, TextAlign) -> Unit = { alignment, align ->
            Column(horizontalAlignment = alignment, modifier = Modifier.fillMaxWidth()) {
                if (overline != null) {
                    Text(
                        overline,
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                        textAlign = align,
                    )
                    Spacer(Modifier.height(4.dp))
                }
                SuppliedText(
                    title,
                    style = MaterialTheme.typography.headlineMedium,
                    textAlign = align,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { heading() },
                )
                if (link != null) {
                    Spacer(Modifier.height(8.dp))
                    link()
                }
                Spacer(Modifier.height(8.dp))
                Text(
                    summary,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = align,
                )
                if (extra != null) {
                    Spacer(Modifier.height(12.dp))
                    extra(align)
                }
            }
        }
        if (wide) {
            Column(Modifier.padding(vertical = 8.dp)) {
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(24.dp),
                ) {
                    Box(Modifier.shadow(8.dp, coverShape)) { cover(side) }
                    Box(Modifier.weight(1f)) { details(Alignment.Start, TextAlign.Start) }
                }
                if (playable) {
                    Spacer(Modifier.height(20.dp))
                    PlayShuffleButtons(onPlay, onShuffle, modifier = Modifier.widthIn(max = 520.dp))
                }
                if (below != null) {
                    Spacer(Modifier.height(12.dp))
                    Box(Modifier.widthIn(max = 520.dp).fillMaxWidth().padding(horizontal = Sizes.gutter)) { below() }
                }
            }
        } else {
            Column(
                Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Box(Modifier.shadow(12.dp, coverShape)) { cover(side) }
                Spacer(Modifier.height(20.dp))
                Box(Modifier.padding(horizontal = 24.dp)) {
                    details(Alignment.CenterHorizontally, TextAlign.Center)
                }
                if (playable) {
                    Spacer(Modifier.height(20.dp))
                    PlayShuffleButtons(onPlay, onShuffle)
                }
                if (below != null) {
                    Spacer(Modifier.height(12.dp))
                    Box(Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter)) { below() }
                }
            }
        }
    }
}

@Composable
fun ArtistLink(name: String, song: ULong?, onClick: (() -> Unit)?) {
    Surface(
        onClick = onClick ?: {},
        enabled = onClick != null,
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Row(
            Modifier.padding(start = 4.dp, end = 16.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ArtistPortrait(song, 32.dp)
            Spacer(Modifier.width(8.dp))
            SuppliedText(
                name,
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
fun ShapeCover(side: Dp, shape: Shape) {
    Surface(
        color = MaterialTheme.colorScheme.primaryContainer,
        shape = MaterialTheme.shapes.extraLarge,
        modifier = Modifier.size(side),
    ) {
        Box(contentAlignment = Alignment.Center) {
            Surface(color = MaterialTheme.colorScheme.primary, shape = shape, modifier = Modifier.size(side * 0.5f)) {}
        }
    }
}

@Composable
fun Loading(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        LoadingIndicator(Modifier.testTag("loading"))
    }
}

@Composable
fun Unreadable(onRetry: () -> Unit, modifier: Modifier = Modifier) {
    EmptyState(
        Icons.Rounded.ErrorOutline,
        stringResource(R.string.library_unreadable),
        modifier = modifier,
        detail = stringResource(R.string.library_unreadable_detail),
        action = stringResource(R.string.library_try_again),
        onAction = onRetry,
    )
}

@Composable
fun <T> LoadedContent(
    loaded: Loaded<T>,
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable (T) -> Unit,
) {
    when (loaded) {
        Loaded.Loading -> Loading(modifier)
        Loaded.Failed -> Unreadable(onRetry, modifier)
        is Loaded.Ready -> content(loaded.value)
    }
}

@Composable
fun Welcome(onAddFolder: () -> Unit, onUseDownloads: () -> Unit, modifier: Modifier = Modifier) {
    BoxWithConstraints(modifier.fillMaxSize()) {
        WelcomeWords(
            onAddFolder,
            onUseDownloads,
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = maxHeight),
        )
    }
}

@Composable
fun WelcomeWords(onAddFolder: () -> Unit, onUseDownloads: () -> Unit, modifier: Modifier = Modifier) {
    Column(
        modifier.padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        ResonateMark(WELCOME_MARK, MaterialTheme.colorScheme.primary)
        Spacer(Modifier.height(24.dp))
        Text(
            stringResource(R.string.library_welcome_title),
            style = MaterialTheme.typography.headlineSmall,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 420.dp),
        )
        Spacer(Modifier.height(8.dp))
        Text(
            stringResource(R.string.library_welcome_detail),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 420.dp),
        )
        Spacer(Modifier.height(24.dp))
        BoxWithConstraints(Modifier.widthIn(max = WELCOME_BUTTON_WIDTH * 2 + WELCOME_GAP)) {
            val beside = (maxWidth - WELCOME_GAP) / 2
            val minimum = if (beside >= WELCOME_BUTTON_MIN) beside else WELCOME_BUTTON_WIDTH
            val inset =
                if (minimum < WELCOME_BUTTON_WIDTH) PaddingValues(horizontal = 12.dp, vertical = 8.dp)
                else ButtonDefaults.ContentPadding
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(WELCOME_GAP, Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.spacedBy(WELCOME_GAP),
            ) {
                Button(
                    onClick = onAddFolder,
                    modifier = Modifier.widthIn(min = minimum).testTag("add-folder"),
                    contentPadding = inset,
                ) {
                    Icon(Icons.Rounded.CreateNewFolder, null, Modifier.size(ButtonDefaults.IconSize))
                    Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                    Text(stringResource(R.string.library_add_folder))
                }
                OutlinedButton(
                    onClick = onUseDownloads,
                    modifier = Modifier.widthIn(min = minimum).testTag("use-downloads"),
                    contentPadding = inset,
                ) {
                    Icon(Icons.Rounded.Download, null, Modifier.size(ButtonDefaults.IconSize))
                    Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                    Text(stringResource(R.string.library_use_downloads))
                }
            }
        }
    }
}

@Composable
fun EmptyCollection(
    modifier: Modifier = Modifier,
    title: String = stringResource(R.string.library_empty_title),
    detail: String = stringResource(R.string.library_empty_detail),
    action: (@Composable () -> Unit)? = null,
) {
    Column(
        modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
        Spacer(Modifier.height(4.dp))
        Text(
            detail,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 420.dp),
        )
        if (action != null) {
            Spacer(Modifier.height(16.dp))
            action()
        }
    }
}

fun LazyListScope.sectionTitle(key: String, title: String, action: String? = null, onAction: (() -> Unit)? = null) {
    item(key) { org.resonate.android.ui.components.SectionHeader(title, action = action, onAction = onAction) }
}

private val WELCOME_BUTTON_WIDTH = 216.dp
private val WELCOME_BUTTON_MIN = 168.dp
private val WELCOME_GAP = 8.dp
private val WELCOME_MARK = 88.dp
