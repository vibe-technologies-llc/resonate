package org.resonate.android.ui.home

import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import org.resonate.android.R
import org.resonate.android.nativecore.AlbumHit
import org.resonate.android.nativecore.SuggestedList
import org.resonate.android.ui.components.PlaylistCover
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SongArtwork
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.components.rememberTitleMaxLines
import org.resonate.android.ui.icon
import org.resonate.android.ui.library.ArtistCard
import org.resonate.android.ui.library.CoverCard
import org.resonate.android.ui.library.LibraryOpening
import org.resonate.android.ui.library.Shelf
import org.resonate.android.ui.library.Shelves
import org.resonate.android.ui.library.byline
import org.resonate.android.ui.library.rememberRowHeldAtItsHead
import org.resonate.android.ui.library.screen
import org.resonate.android.ui.library.shownTitle
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.screen

fun LazyListScope.catalogSections(state: HomeState, presses: HomePresses) {
    jumpBackIn(state.played, presses)
    recentlyAdded(state.recent, presses)
    madeForYou(state.mixes, presses)
    if (state.artists.isNotEmpty()) {
        item("artists-title") {
            SectionHeader(
                stringResource(R.string.home_artists),
                onOpen = { presses.showLibrary(LibraryOpening.mostPlayedArtists) },
            )
        }
        item("artists") {
            Shelf(state.artists, key = { "artist:${it.name}" }, Modifier.testTag("home-artists")) { artist ->
                ArtistCard(
                    artist.name.ifBlank { stringResource(R.string.unknown_artist) },
                    artist.cover,
                    pluralStringResource(R.plurals.home_artist_plays, artist.plays.toInt(), artist.plays.toInt()),
                    onClick = { presses.open(Screen.Artist(artist.name, artist.cover)) },
                )
            }
        }
    }
}

private fun LazyListScope.jumpBackIn(albums: List<HeardAlbum>, presses: HomePresses) {
    if (albums.isEmpty()) return
    item("jump-back-title") { SectionHeader(stringResource(R.string.home_jump_back_in)) }
    item("jump-back") {
        val edge = min(HEARD_COVER * LocalDensity.current.fontScale, HEARD_COVER_WIDEST)
        Shelf(albums, key = { it.key }, Modifier.testTag("jump-back-in")) { album ->
            CoverCard(
                title = album.title,
                detail = album.artist.ifBlank { null },
                onClick = { presses.open(album.screen) },
                modifier = Modifier.width(edge).testTag("jump-back-tile"),
            ) {
                SongArtwork(album.cover, edge, shape = MaterialTheme.shapes.medium)
            }
        }
    }
}

private fun LazyListScope.madeForYou(mixes: List<SuggestedList>, presses: HomePresses) {
    if (mixes.isEmpty()) return
    item("mixes-title") {
        SectionHeader(stringResource(R.string.library_made_for_you), onOpen = { presses.open(Screen.Suggestions) })
    }
    item("mixes") {
        Shelf(mixes, key = { it.id }, Modifier.testTag("home-mixes")) { list ->
            MixCard(list, onOpen = { presses.open(list.screen) }, onPlay = { presses.playMix(list) })
        }
    }
}

private fun LazyListScope.recentlyAdded(albums: List<AlbumHit>, presses: HomePresses) {
    if (albums.isEmpty()) return
    item("recent-title") {
        SectionHeader(
            stringResource(R.string.home_recently_added),
            onOpen = { presses.showLibrary(LibraryOpening.recentlyAdded) },
        )
    }
    item("recent") { RecentAlbums(albums, onOpen = { presses.open(it.screen) }, onPlay = presses::playAlbum) }
}

@Composable
private fun MixCard(list: SuggestedList, onOpen: () -> Unit, onPlay: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val lines = rememberTitleMaxLines()
    CoverCard(
        title = list.name,
        detail = list.detail,
        onClick = onOpen,
        modifier = Modifier.width(Shelves.playlistWidth).testTag("mix-${list.reason.name.lowercase()}"),
        titleLines = maxOf(lines, MIX_TITLE_LINES),
        detailLines = maxOf(lines, MIX_DETAIL_LINES),
    ) {
        Box {
            PlaylistCover(list.covers, Shelves.playlistWidth, shape = MaterialTheme.shapes.large)
            Surface(
                color = scheme.surface.copy(alpha = REASON_BADGE_ALPHA),
                contentColor = scheme.onSurface,
                shape = CircleShape,
                modifier = Modifier.align(Alignment.BottomStart).padding(8.dp).size(28.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(list.reason.icon, contentDescription = null, modifier = Modifier.size(16.dp))
                }
            }
            PlayOnCover(list.name, onPlay, Modifier.align(Alignment.BottomEnd).padding(6.dp))
        }
    }
}

@Composable
private fun RecentAlbums(albums: List<AlbumHit>, onOpen: (AlbumHit) -> Unit, onPlay: (AlbumHit) -> Unit) {
    val list = rememberRowHeldAtItsHead(albums.firstOrNull()?.key)
    val edge = min(RECENT_COVER * LocalDensity.current.fontScale, RECENT_COVER_WIDEST)
    LazyRow(
        state = list,
        flingBehavior = rememberSnapFlingBehavior(list, SnapPosition.Start),
        contentPadding = PaddingValues(horizontal = Sizes.gutter),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp).testTag("recent-albums"),
    ) {
        items(albums.size, key = { albums[it].key }) { index ->
            RecentAlbumCard(albums[index], edge, onOpen, onPlay)
        }
    }
}

@Composable
private fun RecentAlbumCard(album: AlbumHit, edge: Dp, onOpen: (AlbumHit) -> Unit, onPlay: (AlbumHit) -> Unit) {
    val lines = rememberTitleMaxLines()
    val title = album.shownTitle
    Column(Modifier.width(edge).testTag("recent-album")) {
        Box {
            Box(
                Modifier.clip(MaterialTheme.shapes.large)
                    .semantics { hideFromAccessibility() }
                    .clickable { onOpen(album) }
            ) {
                SongArtwork(album.artworkTrack, edge, shape = MaterialTheme.shapes.large)
            }
            PlayOnCover(title, { onPlay(album) }, Modifier.align(Alignment.BottomEnd).padding(10.dp))
        }
        Spacer(Modifier.height(8.dp))
        Column(
            Modifier.fillMaxWidth()
                .clip(MaterialTheme.shapes.small)
                .clickable(role = Role.Button) { onOpen(album) }
                .padding(vertical = 2.dp)
        ) {
            SuppliedText(title, style = MaterialTheme.typography.titleSmall, maxLines = lines, overflow = TextOverflow.Ellipsis)
            SuppliedText(
                album.byline,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = lines,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun PlayOnCover(named: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    FilledIconButton(onClick = onClick, modifier = modifier.size(PLAY_BUTTON).testTag("play-on-cover")) {
        Icon(Icons.Rounded.PlayArrow, contentDescription = stringResource(R.string.home_play_named, named))
    }
}

private val HEARD_COVER = 124.dp
private val HEARD_COVER_WIDEST = 180.dp
private val RECENT_COVER = 200.dp
private val RECENT_COVER_WIDEST = 260.dp
private val PLAY_BUTTON = 44.dp

private const val MIX_TITLE_LINES = 2
private const val MIX_DETAIL_LINES = 2
private const val REASON_BADGE_ALPHA = 0.88f
