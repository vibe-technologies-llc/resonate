package org.resonate.android.ui.server

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material3.Icon
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.resonate.android.R
import org.resonate.android.nativecore.ServedAlbum
import org.resonate.android.nativecore.ServedArtist
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.ui.components.CollectionRow
import org.resonate.android.ui.components.Picture
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.rememberServedCover
import org.resonate.android.ui.library.CoverCard
import org.resonate.android.ui.library.MenuEntry
import org.resonate.android.ui.library.OverflowMenu
import org.resonate.android.ui.library.Shelves
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.words

@Composable
fun ServedCover(
    uri: String,
    cover: String?,
    size: Dp,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.medium,
    placeholder: ImageVector = Icons.Rounded.MusicNote,
) {
    val edge = with(LocalDensity.current) { size.roundToPx() }
    Picture(
        bitmap = rememberServedCover(uri, cover, edge),
        modifier = modifier.size(size),
        shape = shape,
        placeholder = placeholder,
    )
}

@Composable
fun ServedSquare(uri: String, cover: String?, modifier: Modifier = Modifier) {
    BoxWithConstraints(modifier.fillMaxWidth().aspectRatio(1f)) {
        ServedCover(uri, cover, maxWidth, shape = MaterialTheme.shapes.large)
    }
}

@Composable
fun ServedMenu(uri: String, actions: ServedPresses, description: String) {
    val starts = rememberStartsAStation(uri, actions::startsAStation)
    OverflowMenu(servedEntries(uri, actions, starts), description = description)
}

@Composable
internal fun servedEntries(uri: String, actions: ServedPresses, startsAStation: Boolean): List<List<MenuEntry>> =
    listOfNotNull(
        listOf(
            MenuEntry.Action(stringResource(R.string.server_play), Icons.Rounded.PlayArrow) { actions.play(uri) },
            MenuEntry.Action(
                stringResource(R.string.server_play_next),
                Icons.AutoMirrored.Rounded.PlaylistPlay,
            ) {
                actions.playNext(uri)
            },
            MenuEntry.Action(
                stringResource(R.string.server_add_to_queue),
                Icons.AutoMirrored.Rounded.QueueMusic,
            ) {
                actions.addToQueue(uri)
            },
        ),
        if (startsAStation) stationEntry(uri, actions) else null,
    )

@Composable
internal fun stationEntry(uri: String, actions: ServedPresses): List<MenuEntry> =
    listOf(
        MenuEntry.Action(stringResource(R.string.radio_start_a_station), Icons.Rounded.Radio) {
            actions.startStation(uri)
        }
    )

private fun servedMenu(
    uri: String,
    actions: ServedPresses,
    name: String,
    plays: Boolean,
): (@Composable () -> Unit)? =
    if (plays) {
        { ServedMenu(uri, actions, stringResource(R.string.server_options_for, name)) }
    } else null

fun ServedArtist.screen(): Screen.ServedArtist = Screen.ServedArtist(uri, name, cover)

fun ServedAlbum.screen(): Screen =
    if (station) Screen.Station(uri, name, artist) else Screen.ServedAlbum(uri, name, artist.orEmpty(), cover)

@Composable
fun ServedArtistRow(
    artist: ServedArtist,
    onClick: () -> Unit,
    actions: ServedPresses,
    plays: Boolean,
) {
    CollectionRow(
        title = artist.shownName,
        supporting = artistLine(words(), artist),
        onClick = onClick,
        leading = {
            ServedCover(
                artist.uri,
                artist.cover,
                Sizes.rowArt,
                shape = CircleShape,
                placeholder = Icons.Rounded.Person,
            )
        },
        trailing = servedMenu(artist.uri, actions, artist.shownName, plays),
        modifier = Modifier.testTag("served-artist"),
    )
}

@Composable
fun ServedAlbumRow(
    album: ServedAlbum,
    onClick: () -> Unit,
    actions: ServedPresses,
    plays: Boolean,
) {
    CollectionRow(
        title = album.shownName,
        supporting = albumLine(words(), album).ifBlank { null },
        onClick = onClick,
        leading = { ServedCover(album.uri, album.cover, Sizes.rowArt) },
        trailing = servedMenu(album.uri, actions, album.shownName, plays && !album.station),
        modifier = Modifier.testTag("served-album"),
    )
}

@Composable
fun ServedAlbumCard(album: ServedAlbum, onClick: () -> Unit, modifier: Modifier = Modifier) {
    CoverCard(
        title = album.shownName,
        detail = albumLine(words(), album).ifBlank { null },
        onClick = onClick,
        modifier = modifier.width(Shelves.albumWidth).testTag("served-album"),
    ) {
        ServedSquare(album.uri, album.cover)
    }
}

@Composable
fun ServedSongRow(
    song: ServedSong,
    onPlay: () -> Unit,
    actions: ServedPresses,
    plays: Boolean,
    number: String? = null,
) {
    val menu = servedMenu(song.uri, actions, song.shownTitle, plays)
    CollectionRow(
        title = song.shownTitle,
        supporting = songLine(words(), song, withAlbum = number == null).ifBlank { null },
        onClick = onPlay.takeIf { plays },
        leading = {
            if (number != null) {
                Box(Modifier.width(32.dp), contentAlignment = Alignment.Center) {
                    Text(
                        number,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
            } else {
                ServedCover(song.uri, song.cover, Sizes.rowArt)
            }
        },
        trailing = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                ServedStar(song, actions)
                menu?.invoke()
            }
        },
        modifier = Modifier.testTag("served-song"),
    )
}

@Composable
fun ServedStar(song: ServedSong, actions: ServedPresses) {
    if (song.favourite == null) return
    var starred by remember(song.uri, song.favourite) { mutableStateOf(song.favourite == true) }
    IconToggleButton(
        checked = starred,
        onCheckedChange = { enabled ->
            starred = enabled
            actions.favour(song.uri, enabled) { starred = !enabled }
        },
        modifier = Modifier.testTag("served-star"),
    ) {
        Icon(
            if (starred) Icons.Rounded.Star else Icons.Rounded.StarBorder,
            contentDescription =
                stringResource(
                    if (starred) R.string.server_unstar else R.string.server_star,
                    song.shownTitle,
                ),
            tint =
                if (starred) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
