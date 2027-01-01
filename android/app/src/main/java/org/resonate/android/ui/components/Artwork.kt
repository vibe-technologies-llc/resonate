package org.resonate.android.ui.components

import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.resonate.android.ArtistPortraits
import org.resonate.android.ArtworkSizes
import org.resonate.android.OnlineCovers
import org.resonate.android.decoded
import org.resonate.android.nativecore.Track
import org.resonate.android.served
import org.resonate.android.streamed
import org.resonate.android.ui.LocalResonate

@Stable
class ArtworkClock {
    var generation by mutableIntStateOf(0)
    val stamps = mutableStateMapOf<ULong, Int>()

    fun changed(songs: List<ULong>) {
        songs.forEach { stamps[it] = (stamps[it] ?: 0) + 1 }
    }
}

val LocalArtworkClock = staticCompositionLocalOf { ArtworkClock() }

class HeldCovers(
    private val bySong: Map<ULong, Bitmap>,
    private val byUri: Map<String, Bitmap> = emptyMap(),
) {
    fun served(uri: String): Bitmap? = byUri[uri]

    fun of(song: ULong?): Bitmap? = song?.let(bySong::get)
}

val LocalHeldCovers = staticCompositionLocalOf<HeldCovers?> { null }

@Composable
fun FollowArtworkChanges(clock: ArtworkClock) {
    val features = LocalResonate.current.features
    LaunchedEffect(features) { features.artworkGeneration.collect { clock.generation = it } }
    LaunchedEffect(features) { features.artChanges.collect(clock::changed) }
}

@Composable
fun rememberArtwork(song: ULong?, revision: ULong, edgePx: Int): Bitmap? {
    val held = LocalHeldCovers.current
    return if (held != null) held.of(song) else rememberCatalogArtwork(song, revision, edgePx)
}

@Composable
private fun rememberCatalogArtwork(song: ULong?, revision: ULong, edgePx: Int): Bitmap? {
    val features = LocalResonate.current.features
    val clock = LocalArtworkClock.current
    val stamp = song?.let { clock.stamps[it] } ?: 0
    val bucket = ArtworkSizes.edgeFor(edgePx)
    val generation = clock.generation
    val cached =
        remember(song, revision, generation, stamp, bucket) {
            song?.let { features.cachedArtwork(it, bucket, revision, generation, stamp) }
        }
    val drawn = remember { DrawnSong() }
    val bitmap by
        produceState(cached, song, revision, generation, stamp, bucket) {
            if (cached != null || song != drawn.song) value = cached
            drawn.song = song
            if (song == null || cached != null) return@produceState
            value = features.artworkBitmap(song, bucket, revision, generation, stamp)
        }
    return bitmap
}

@Composable
fun rememberServedCover(uri: String, cover: String?, edgePx: Int, revision: ULong = 0u): Bitmap? {
    LocalHeldCovers.current?.let { return it.served(uri) }
    val served = LocalResonate.current.features.served
    val bucket = ArtworkSizes.edgeFor(edgePx)
    val cached = remember(uri, bucket, revision) { served.cached(uri, bucket, revision) }
    val bitmap by
        produceState(cached, uri, cover, bucket, revision) {
            if (cached != null) {
                value = cached
                return@produceState
            }
            value = served.bitmap(uri, cover, bucket, revision) ?: cached
        }
    return bitmap
}

@Composable
fun rememberCover(track: Track?, edgePx: Int): Bitmap? =
    when {
        LocalHeldCovers.current != null && track?.served != true -> rememberArtwork(track?.id, 0u, edgePx)
        track?.served == true || track?.streamed == true ->
            rememberServedCover(track.uri, null, edgePx, track.artRevision)
        else -> rememberArtwork(track?.id, track?.artRevision ?: 0u, edgePx)
    }

private class DrawnSong {
    var song: ULong? = null
}

private object Pictures {
    private const val KEPT_BYTES = 16 * 1024 * 1024
    private val kept =
        object : LruCache<String, Bitmap>(KEPT_BYTES) {
            override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
        }

    fun cached(key: String, edge: Int): Bitmap? = kept.get(keyed(key, edge))

    fun decode(key: String, bytes: ByteArray, edge: Int): Bitmap? =
        decoded(bytes, edge)?.also { kept.put(keyed(key, edge), it) }

    fun clear() {
        kept.evictAll()
    }

    private fun keyed(key: String, edge: Int) = "$key@$edge"
}

fun trimPictureMemory() {
    Pictures.clear()
}

@Composable
fun rememberPicture(key: String?, edgePx: Int, bytes: suspend () -> ByteArray?): Bitmap? {
    val bucket = ArtworkSizes.edgeFor(edgePx)
    val cached = remember(key, bucket) { key?.let { Pictures.cached(it, bucket) } }
    val bitmap by
        produceState(cached, key, bucket) {
            if (key == null || cached != null) {
                value = cached
                return@produceState
            }
            value =
                bytes()?.let { fetched ->
                    withContext(Dispatchers.Default) { Pictures.decode(key, fetched, bucket) }
                }
        }
    return bitmap
}

@Composable
fun rememberArtistPortrait(song: ULong?, edgePx: Int): Bitmap? {
    if (LocalHeldCovers.current != null) return null
    val resonate = LocalResonate.current
    val tracks by resonate.library.allTracks.collectAsStateWithLifecycle()
    val generation by resonate.features.portraitGeneration.collectAsStateWithLifecycle()
    val mbid = remember(tracks, song) { ArtistPortraits.mbidOf(song?.let(resonate.library::findTrack)) }
    return mbid?.let { named ->
        key(named) {
            rememberPicture(ArtistPortraits.keyOf(named, generation), edgePx) {
                resonate.features.artistPortrait(named)
            }
        }
    }
}

@Composable
fun rememberOnlineCover(release: String, group: String, edgePx: Int): Bitmap? {
    if (LocalHeldCovers.current != null) return null
    val features = LocalResonate.current.features
    val online by features.online.collectAsStateWithLifecycle()
    return key(release, group, online) {
        rememberPicture(OnlineCovers.keyOf(release, group), edgePx) { features.onlineCovers.cover(release, group) }
    }
}

@Composable
fun rememberPicture(bytes: ByteArray?, edgePx: Int): Bitmap? {
    val key = remember(bytes) { bytes?.let { "held-${it.size}-${it.contentHashCode()}" } }
    return rememberPicture(key, edgePx) { bytes }
}

@Composable
fun Artwork(
    track: Track?,
    size: Dp,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.small,
    placeholder: ImageVector = Icons.Rounded.MusicNote,
) {
    val edge = with(LocalDensity.current) { size.roundToPx() }
    Picture(
        bitmap = rememberCover(track, edge),
        modifier = modifier.size(size),
        shape = shape,
        placeholder = placeholder,
    )
}

@Composable
fun SongArtwork(
    song: ULong?,
    size: Dp,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.small,
    placeholder: ImageVector = Icons.Rounded.MusicNote,
) {
    val edge = with(LocalDensity.current) { size.roundToPx() }
    Picture(
        bitmap = rememberArtwork(song, 0u, edge),
        modifier = modifier.size(size),
        shape = shape,
        placeholder = placeholder,
    )
}

@Composable
fun WideArtwork(
    track: Track?,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.extraLarge,
    placeholder: ImageVector = Icons.Rounded.MusicNote,
) {
    BoxWithConstraints(modifier.fillMaxWidth().aspectRatio(1f)) {
        val edge = with(LocalDensity.current) { maxWidth.roundToPx() }
        Picture(
            bitmap = rememberCover(track, edge),
            modifier = Modifier.fillMaxSize(),
            shape = shape,
            placeholder = placeholder,
        )
    }
}

@Composable
fun Picture(
    bitmap: Bitmap?,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.small,
    placeholder: ImageVector = Icons.Rounded.MusicNote,
    ground: Color = MaterialTheme.colorScheme.surfaceContainerHighest,
    ink: Color = MaterialTheme.colorScheme.onSurfaceVariant,
) {
    Box(
        modifier.clip(shape).background(ground),
        contentAlignment = Alignment.Center,
    ) {
        Crossfade(bitmap, label = "artwork") { shown ->
            if (shown != null) {
                val image = remember(shown) { shown.asImageBitmap() }
                Image(
                    image,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Icon(
                        placeholder,
                        contentDescription = null,
                        tint = ink,
                        modifier = Modifier.fillMaxSize(PLACEHOLDER_SHARE),
                    )
                }
            }
        }
    }
}

@Composable
fun PlaylistCover(
    covers: List<ULong>,
    size: Dp,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.small,
) {
    when {
        covers.isEmpty() ->
            Picture(
                null,
                modifier.size(size),
                shape,
                Icons.AutoMirrored.Rounded.QueueMusic,
                ground = MaterialTheme.colorScheme.secondaryContainer,
                ink = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        covers.size < 4 -> SongArtwork(covers.first(), size, modifier, shape)
        else -> {
            val quarter = size / 2
            Box(modifier.size(size).clip(shape)) {
                Column {
                    Row {
                        SongArtwork(covers[0], quarter, shape = RectangleShape)
                        SongArtwork(covers[1], quarter, shape = RectangleShape)
                    }
                    Row {
                        SongArtwork(covers[2], quarter, shape = RectangleShape)
                        SongArtwork(covers[3], quarter, shape = RectangleShape)
                    }
                }
            }
        }
    }
}

private const val PLACEHOLDER_SHARE = 0.42f
