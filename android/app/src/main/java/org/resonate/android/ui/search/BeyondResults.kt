package org.resonate.android.ui.search

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material.icons.rounded.TravelExplore
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.resonate.android.R
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.SearchFound
import org.resonate.android.nativecore.SearchFrom
import org.resonate.android.nativecore.SearchStanding
import org.resonate.android.nativecore.ServedAlbum
import org.resonate.android.nativecore.ServedArtist
import org.resonate.android.nativecore.ServedService
import org.resonate.android.playSongsOf
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.components.UnboxedRow
import org.resonate.android.ui.components.rememberTitleMaxLines
import org.resonate.android.ui.library.MenuEntry
import org.resonate.android.ui.library.OverflowMenu
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.server.ServedAlbumRow
import org.resonate.android.ui.server.ServedArtistRow
import org.resonate.android.ui.server.ServedCover
import org.resonate.android.ui.server.rememberStartsAStation
import org.resonate.android.ui.server.screen
import org.resonate.android.ui.server.servedEntries
import org.resonate.android.ui.server.shownTitle
import org.resonate.android.ui.server.songLine
import org.resonate.android.words

private const val SONGS_SHOWN = 5
private const val COLLECTIONS_SHOWN = 3

private val TEXT_BUTTON_INSET = 12.dp

fun LazyListScope.beyondLibrary(
    beyond: Beyond,
    services: List<ServedService>,
    widened: Set<OnlineKind>,
    presses: SearchPresses,
) {
    item(key = "online-header") { SectionHeader(stringResource(R.string.search_online)) }
    when (beyond) {
        is Beyond.Asking -> asking(beyond.source)
        Beyond.Nobody -> nobody(presses)
        is Beyond.Failed -> unreached(null, beyond.reason, presses::retryOnline)
        is Beyond.Found -> {
            val found = beyond.found
            if (!found.holdsNothing()) answeredBy(found.answeredBy)
            offered(found, services, widened, presses)
            looked(found, presses)
            found.asking?.let { asking(it) }
            unreached(found, presses::retryOnline)
            if (found.holdsNothing() && found.asking == null && found.unreached.isEmpty() &&
                found.standing != SearchStanding.REFUSED) nothing()
        }
    }
}

private fun LazyListScope.answeredBy(source: SearchFrom) {
    item(key = "online-answered") {
        Text(
            stringResource(R.string.search_beyond_from, source.title),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = Sizes.gutter).testTag("online-answered"),
        )
    }
}

private fun LazyListScope.looked(found: SearchFound, presses: SearchPresses) {
    section(OnlineKind.SONGS, "online", found.songs.size, SONGS_SHOWN, presses::openFound)
    songs(found.songs.take(SONGS_SHOWN), numbered = false, act = presses::actOnline)
    section(OnlineKind.ALBUMS, "online", found.albums.size, COLLECTIONS_SHOWN, presses::openFound)
    albums(found.albums.take(COLLECTIONS_SHOWN), presses::openOnline)
    section(OnlineKind.ARTISTS, "online", found.artists.size, COLLECTIONS_SHOWN, presses::openFound)
    artists(found.artists.take(COLLECTIONS_SHOWN), presses::openOnline)
}

private fun SearchPresses.openFound(kind: OnlineKind) = openOnline(OnlineView.Found(kind))

private fun LazyListScope.offered(
    found: SearchFound,
    services: List<ServedService>,
    widened: Set<OnlineKind>,
    presses: SearchPresses,
) {
    fun <T> shown(rows: List<T>, kind: OnlineKind, atMost: Int) = if (kind in widened) rows else rows.take(atMost)
    val songs = shown(found.offeredSongs, OnlineKind.SONGS, SONGS_SHOWN)
    val albums = shown(found.offeredAlbums, OnlineKind.ALBUMS, COLLECTIONS_SHOWN)
    val artists = shown(found.offeredArtists, OnlineKind.ARTISTS, COLLECTIONS_SHOWN)
    section(OnlineKind.SONGS, "offered", found.offeredSongs.size, songs.size, presses::widenOffered)
    itemsIndexed(songs, key = { index, offer -> "offered-song-$index-${offer.song.uri}" }) { _, offer ->
        OfferedSongRow(offer, found.albumOf(offer), found.artistOf(offer), services.playSongsOf(offer.song.uri), presses)
    }
    section(OnlineKind.ALBUMS, "offered", found.offeredAlbums.size, albums.size, presses::widenOffered)
    itemsIndexed(albums, key = { index, album -> "offered-album-$index-${album.uri}" }) { _, album ->
        ServedAlbumRow(
            album,
            onClick = { presses.openOffered(album.screen()) },
            actions = presses,
            plays = services.playSongsOf(album.uri),
        )
    }
    section(OnlineKind.ARTISTS, "offered", found.offeredArtists.size, artists.size, presses::widenOffered)
    itemsIndexed(artists, key = { index, artist -> "offered-artist-$index-${artist.uri}" }) { _, artist ->
        ServedArtistRow(
            artist,
            onClick = { presses.openOffered(artist.screen()) },
            actions = presses,
            plays = services.playSongsOf(artist.uri),
        )
    }
}

private fun LazyListScope.section(
    kind: OnlineKind,
    of: String,
    held: Int,
    shown: Int,
    onAll: (OnlineKind) -> Unit,
) {
    if (held == 0) return
    item(key = "$of-${kind.name}-header") {
        SectionHeader(
            stringResource(kind.label),
            action = if (held > shown) stringResource(R.string.search_see_all) else null,
            onAction = { onAll(kind) },
        )
    }
}

@Composable
private fun OfferedSongRow(
    offer: ExploreSong,
    album: ServedAlbum?,
    artist: ServedArtist?,
    plays: Boolean,
    presses: SearchPresses,
) {
    val song = offer.song
    OfferedRow(
        title = song.shownTitle,
        supporting = songLine(words(), song, withAlbum = true),
        held = offer.download.held,
        onClick = { presses.playOffered(song) }.takeIf { plays },
        leading = { ServedCover(song.uri, song.cover, Sizes.rowArt) },
        trailing = { OfferedSongMenu(offer, album, artist, plays, presses) },
    )
}

@Composable
private fun OfferedRow(
    title: String,
    supporting: String,
    held: Boolean,
    onClick: (() -> Unit)?,
    leading: @Composable () -> Unit,
    trailing: @Composable () -> Unit,
) {
    val lines = rememberTitleMaxLines()
    UnboxedRow(
        Modifier.testTag("offered-song"),
        onClick = onClick,
        leading = leading,
        trailing = { trailing() },
    ) {
        SuppliedText(
            title,
            style = MaterialTheme.typography.bodyLarge,
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
        )
        if (supporting.isNotBlank()) {
            SuppliedText(
                supporting,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = lines,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (held) HeldLabel()
    }
}

@Composable
private fun OfferedSongMenu(
    offer: ExploreSong,
    album: ServedAlbum?,
    artist: ServedArtist?,
    plays: Boolean,
    presses: SearchPresses,
) {
    val uri = offer.song.uri
    val starts = plays && rememberStartsAStation(uri, presses::startsAStation)
    val queueing = if (plays) servedEntries(uri, presses, starts) else emptyList()
    val further =
        listOfNotNull(
            if (offer.downloads)
                MenuEntry.Action(stringResource(R.string.search_action_download), Icons.Rounded.Download) {
                    presses.downloadOffered(offer.download)
                }
            else null,
            album?.let {
                MenuEntry.Action(stringResource(R.string.search_action_album), Icons.Rounded.Album) {
                    presses.openOffered(it.screen())
                }
            },
            artist?.let {
                MenuEntry.Action(stringResource(R.string.search_action_artist), Icons.Rounded.Person) {
                    presses.openOffered(it.screen())
                }
            },
        )
    val groups = (queueing + listOf(further)).filter { it.isNotEmpty() }
    if (groups.isEmpty()) return
    OverflowMenu(
        groups,
        description = stringResource(R.string.search_more_options_for, offer.song.shownTitle),
        tag = "offered-options",
    )
}

private fun LazyListScope.asking(source: SearchFrom?) {
    item(key = "online-waiting") {
        ListItem(
            modifier =
                Modifier.testTag("online-waiting").semantics { liveRegion = LiveRegionMode.Polite },
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            leadingContent = { LoadingIndicator(Modifier.size(24.dp)) },
        ) {
            Text(
                if (source == null) stringResource(R.string.search_beyond_asking_someone)
                else stringResource(R.string.search_beyond_asking, source.title)
            )
        }
    }
}

private fun LazyListScope.unreached(found: SearchFound, onRetry: () -> Unit) {
    val settled = found.asking == null
    val refused = found.standing == SearchStanding.REFUSED
    if (found.unreached.isEmpty()) {
        if (settled && refused) unreached(null, found.refusal, onRetry)
        return
    }
    found.unreached.forEachIndexed { index, source ->
        val last = index == found.unreached.lastIndex
        unreached(source, found.refusal.takeIf { last && refused }, onRetry.takeIf { last && settled })
    }
}

private fun LazyListScope.unreached(source: SearchFrom?, reason: String?, onRetry: (() -> Unit)?) {
    item(key = "online-unreached-${source?.source.orEmpty()}") {
        BeyondNote(
            Icons.Rounded.CloudOff,
            if (source == null) stringResource(R.string.online_unreached)
            else stringResource(R.string.search_beyond_unreached, source.title),
            reason ?: stringResource(R.string.online_unreached_detail),
            tag = "online-unreached",
            action = stringResource(R.string.online_try_again),
            onAction = onRetry,
        )
    }
}

private fun LazyListScope.nobody(presses: SearchPresses) {
    item(key = "online-nobody") {
        BeyondNote(
            Icons.Rounded.TravelExplore,
            stringResource(R.string.search_beyond_nobody),
            stringResource(R.string.search_beyond_nobody_detail),
            tag = "online-nobody",
            action = stringResource(R.string.search_beyond_choose),
            onAction = { presses.openBrowse(Screen.Searching) },
        )
    }
}

private fun LazyListScope.nothing() {
    item(key = "online-nothing") {
        BeyondNote(
            Icons.Rounded.SearchOff,
            stringResource(R.string.online_nothing),
            stringResource(R.string.online_try_title_or_artist),
            tag = "online-nothing",
        )
    }
}

@Composable
private fun BeyondNote(
    icon: ImageVector,
    title: String,
    detail: String,
    tag: String,
    action: String = "",
    onAction: (() -> Unit)? = null,
) {
    ListItem(
        modifier = Modifier.testTag(tag),
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        leadingContent = { Icon(icon, contentDescription = null) },
        supportingContent = {
            Column {
                Text(detail)
                if (onAction != null) {
                    TextButton(
                        onClick = onAction,
                        modifier = Modifier.offset(x = -TEXT_BUTTON_INSET).testTag("$tag-action"),
                    ) {
                        Text(action)
                    }
                }
            }
        },
    ) {
        Text(title)
    }
}
