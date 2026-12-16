package org.resonate.android.ui.server

import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.R
import org.resonate.android.nativecore.ServedAlbum
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.rememberServedCover
import org.resonate.android.ui.library.ArtistLink
import org.resonate.android.ui.library.CollectionHeader
import org.resonate.android.ui.library.CollectionPage
import org.resonate.android.ui.library.EmptyCollection
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.library.MenuEntry
import org.resonate.android.ui.library.OverflowMenu
import org.resonate.android.ui.library.Shelf
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.theme.ArtworkTheme
import org.resonate.android.ui.theme.rememberSeedOf
import org.resonate.android.words

private const val SEED_EDGE = 96

data class ServedArtistState(val artist: Screen.ServedArtist, val albums: Loaded<List<ServedAlbum>>)

data class ServedAlbumState(val album: Screen.ServedAlbum, val songs: Loaded<List<ServedSong>>)

interface ServedPagePresses : ServedPresses {
    fun retryServed()

    fun openAlbum(album: ServedAlbum)
}

@Composable
private fun servedPagePresses(retry: () -> Unit): ServedPagePresses {
    val navigator = LocalNavigator.current
    val actions = rememberServerActions()
    return remember(navigator, actions, retry) {
        object : ServedPagePresses, ServedPresses by actions {
            override fun retryServed() = retry()

            override fun openAlbum(album: ServedAlbum) {
                navigator.open(album.screen())
            }
        }
    }
}

@Composable
fun ServedArtistScreen(screen: Screen.ServedArtist) {
    val model = resonateViewModel(key = "served-artist:${screen.uri}") {
        ServedAlbumsViewModel(it, screen.uri)
    }
    val loaded by model.albums.collectAsStateWithLifecycle()
    ServedArtistPage(ServedArtistState(screen, loaded), servedPagePresses(model.retry::again))
}

@Composable
fun ServedArtistPage(state: ServedArtistState, presses: ServedPagePresses) {
    val screen = state.artist
    val seed = rememberSeedOf(rememberServedCover(screen.uri, screen.cover, SEED_EDGE))
    val name = screen.name.ifBlank { stringResource(R.string.unknown_artist) }
    ArtworkTheme(seed) {
        CollectionPage(
            name,
            state.albums,
            presses::retryServed,
            tag = "served-artist-page",
            actions = {
                OverflowMenu(
                    listOf(
                        listOf(
                            MenuEntry.Action(
                                stringResource(R.string.server_play_next),
                                Icons.AutoMirrored.Rounded.PlaylistPlay,
                            ) {
                                presses.playNext(screen.uri)
                            },
                            MenuEntry.Action(
                                stringResource(R.string.server_add_to_queue),
                                Icons.AutoMirrored.Rounded.QueueMusic,
                            ) {
                                presses.addToQueue(screen.uri)
                            },
                        )
                    ),
                    description = stringResource(R.string.server_artist_options),
                )
            },
        ) { albums ->
            item("header") {
                CollectionHeader(
                    title = name,
                    overline = stringResource(R.string.server_artist),
                    summary = artistSummary(words(), albums),
                    onPlay = { presses.play(screen.uri) },
                    onShuffle = { presses.shuffle(screen.uri) },
                    playable = albums.isNotEmpty(),
                    coverShape = CircleShape,
                ) { side ->
                    ServedCover(
                        screen.uri,
                        screen.cover,
                        side,
                        shape = CircleShape,
                        placeholder = Icons.Rounded.Person,
                    )
                }
            }
            if (albums.isEmpty()) {
                item("empty") {
                    EmptyCollection(detail = stringResource(R.string.server_artist_empty))
                }
            } else {
                item("albums-title") { SectionHeader(stringResource(R.string.server_albums)) }
                item("albums") {
                    Shelf(albums, key = { it.uri }) { album ->
                        ServedAlbumCard(album, onClick = { presses.openAlbum(album) })
                    }
                }
            }
        }
    }
}

@Composable
fun ServedAlbumScreen(screen: Screen.ServedAlbum) {
    val model = resonateViewModel(key = "served-album:${screen.uri}") {
        ServedSongsViewModel(it, screen.uri)
    }
    val loaded by model.songs.collectAsStateWithLifecycle()
    ServedAlbumPage(ServedAlbumState(screen, loaded), servedPagePresses(model.retry::again))
}

@Composable
fun ServedAlbumPage(state: ServedAlbumState, presses: ServedPagePresses) {
    val screen = state.album
    val title = screen.name.ifBlank { stringResource(R.string.server_unknown_album) }
    val seed = rememberSeedOf(rememberServedCover(screen.uri, screen.cover, SEED_EDGE))
    ArtworkTheme(seed) {
        CollectionPage(
            title,
            state.songs,
            presses::retryServed,
            tag = "served-album-page",
            actions = {
                OverflowMenu(
                    listOf(
                        listOf(
                            MenuEntry.Action(
                                stringResource(R.string.server_play_next),
                                Icons.AutoMirrored.Rounded.PlaylistPlay,
                            ) {
                                presses.playNext(screen.uri)
                            },
                            MenuEntry.Action(
                                stringResource(R.string.server_add_to_queue),
                                Icons.AutoMirrored.Rounded.QueueMusic,
                            ) {
                                presses.addToQueue(screen.uri)
                            },
                        )
                    ),
                    description = stringResource(R.string.server_album_options),
                )
            },
        ) { shown ->
            item("header") {
                CollectionHeader(
                    title = title,
                    overline = stringResource(R.string.server_album),
                    summary = albumSummary(words(), shown),
                    onPlay = { presses.play(screen.uri) },
                    onShuffle = { presses.shuffle(screen.uri) },
                    playable = shown.isNotEmpty(),
                    link = {
                        if (screen.artist.isNotBlank()) ArtistLink(screen.artist, null, null)
                    },
                ) { side ->
                    ServedCover(
                        screen.uri,
                        screen.cover,
                        side,
                        shape = MaterialTheme.shapes.extraLarge,
                    )
                }
            }
            if (shown.isEmpty()) {
                item("empty") {
                    EmptyCollection(detail = stringResource(R.string.server_album_empty))
                }
            }
            shown.forEachIndexed { index, song ->
                item("row:$index:${song.uri}") {
                    ServedSongRow(
                        song,
                        onClick = { presses.playFrom(shown, index) },
                        actions = presses,
                        number = songNumber(song, index),
                    )
                }
            }
        }
    }
}
