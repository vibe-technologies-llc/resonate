package org.resonate.android.ui

import android.net.Uri
import android.os.SystemClock
import android.util.Log
import java.io.File
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.LibraryFeatures
import org.resonate.android.LibraryRepository
import org.resonate.android.R
import org.resonate.android.Seeking
import org.resonate.android.Welcoming
import org.resonate.android.mediaItem
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.QueueSong
import org.resonate.android.nativecore.Track
import org.resonate.android.served

interface Host {
    fun chooseFolder()

    fun chooseRoomResponse()

    fun useDownloads()

    fun allowNotifications()

    fun share(title: String, link: String)

    fun shareImage(title: String, picture: File)

    fun open(link: Uri)

    suspend fun confirmDelete(uris: List<Uri>): Boolean

    suspend fun confirmWrite(uris: List<Uri>): Boolean

    suspend fun allowMicrophone(): Boolean

    fun openAppSettings()
}

enum class Repeat {
    OFF,
    ONE,
    ALL,
}

class Playback(
    private val library: LibraryRepository,
    private val controller: () -> MediaController?,
) {
    private fun remote(): MediaController? =
        controller().also { if (it == null) library.notice(R.string.notice_playback_connecting) }

    fun playFromSearch(found: List<Track>, index: Int) {
        val chosen = found.getOrNull(index) ?: return
        val everything = library.allTracks.value
        val place = everything.indexOfFirst { it.id == chosen.id }
        if (remote()?.shuffleModeEnabled != true) return play(found, index)
        if (place >= 0) play(everything, place) else play(found, index)
        shuffle(true)
    }

    fun play(tracks: List<Track>, index: Int = 0) {
        val remote = remote() ?: return
        if (tracks.isEmpty()) return
        val start = index.coerceIn(tracks.indices).toUInt()
        val songs =
            tracks.map { if (it.served) QueueSong.Served(it.uri) else QueueSong.Library(it.id) }
        library.request { it.loadSongs(songs, start, false) }
        remote.prepare()
        remote.play()
    }

    fun playServed(uris: List<String>, index: Int = 0) {
        val remote = remote() ?: return
        if (uris.isEmpty()) return
        val start = index.coerceIn(uris.indices).toUInt()
        val songs = uris.map { QueueSong.Served(it) }
        library.request { it.loadSongs(songs, start, false) }
        remote.prepare()
        remote.play()
    }

    fun playStation(station: String, uris: List<String>, index: Int = 0) {
        val remote = remote() ?: return
        val start = index.coerceAtLeast(0).toUInt()
        library.request { it.playStation(station, uris, start) }
        remote.prepare()
        remote.play()
    }

    fun takeOver() {
        val remote = remote() ?: return
        remote.prepare()
        remote.play()
    }

    fun playMixed(songs: List<QueueSong>, tracksById: Map<ULong, Track>, index: Int = 0) {
        val remote = remote() ?: return
        if (songs.isEmpty()) return
        val playable =
            songs.filter { song ->
                when (song) {
                    is QueueSong.Library -> song.id in tracksById
                    is QueueSong.Served -> true
                }
            }
        if (playable.isEmpty()) return
        val start = index.coerceIn(playable.indices).toUInt()
        library.request { it.loadSongs(playable, start, false) }
        remote.prepare()
        remote.play()
    }

    fun toggle() {
        val remote = remote() ?: return
        if (remote.playWhenReady) remote.pause() else remote.play()
    }

    fun resume() {
        remote()?.play()
    }

    fun previous() {
        library.request { it.previous() }
    }

    fun next() {
        library.request { it.next() }
    }

    fun seek(positionMs: Long) {
        remote()?.seekTo(positionMs)
    }

    fun jump(row: Int) {
        val chosen = Seeking.chosenRow(row)
        library.request { it.jumpToAt(chosen.row, chosen.positionMs) }
    }

    fun shuffle(enabled: Boolean) {
        remote()?.shuffleModeEnabled = enabled
    }

    fun repeat(mode: Repeat) {
        remote()?.repeatMode =
            when (mode) {
                Repeat.OFF -> Player.REPEAT_MODE_OFF
                Repeat.ONE -> Player.REPEAT_MODE_ONE
                Repeat.ALL -> Player.REPEAT_MODE_ALL
            }
    }

    fun volume(value: Float) {
        remote()?.volume = value.coerceIn(0f, 1f)
    }
}

private fun servedItem(uri: String): MediaItem =
    MediaItem.Builder().setMediaId(uri).setUri(uri).build()

class Resonate(
    val library: LibraryRepository,
    val playback: Playback,
    val host: Host,
    val welcoming: Welcoming,
) {
    val features: LibraryFeatures
        get() = library.features

    val syncAskedAt = MutableStateFlow<Long?>(null)

    fun listen() = features.listening.listen(host::allowMicrophone)

    fun keepListening(keeps: Boolean) = features.listening.keepListening(keeps, host::allowMicrophone)

    fun deleteSongs(tracks: List<Track>, everywhere: Boolean = false) =
        features.deleteSongs(tracks, host::confirmDelete, everywhere)

    fun editTags(tracks: List<Track>, change: org.resonate.android.nativecore.SongTags) =
        features.tags.edit(tracks, change, host::confirmWrite)

    fun undoTags() = features.tags.undo(host::confirmWrite)

    fun saveLyricsIntoTags(track: Track) = features.tags.saveLyricsIntoTags(track, host::confirmWrite)

    fun recompress(track: Track) = features.recompressing.one(track, host::confirmWrite)

    fun recompressEvery() = features.recompressing.every(host::confirmWrite)

    suspend fun deleteCopies(sets: List<org.resonate.android.nativecore.IdenticalSongs>) =
        features.deleteCopies(sets, host::confirmDelete)

    fun forceSync(scope: CoroutineScope): Job {
        syncAskedAt.value = SystemClock.elapsedRealtime()
        return attempt(scope) { native -> withContext(Dispatchers.IO) { native.syncForce() } }
    }

    fun attempt(scope: CoroutineScope, action: suspend (MobilePlayer) -> Unit): Job =
        scope.launch {
            try {
                library.holding { action(it) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                library.report(failure)
            } catch (failure: LinkageError) {
                Log.e("Resonate", "A native call failed", failure)
                library.notice(R.string.notice_action_failed)
            }
        }

    suspend fun <T> read(action: suspend (MobilePlayer) -> T): Result<T> =
        try {
            Result.success(library.holding { action(it) })
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            Result.failure(failure)
        } catch (failure: LinkageError) {
            Log.e("Resonate", "A native call failed", failure)
            Result.failure(IllegalStateException(library.words.string(R.string.notice_action_failed), failure))
        }
}

val LocalResonate = staticCompositionLocalOf<Resonate> { error("No Resonate in composition") }

@Composable
inline fun <reified T : ViewModel> resonateViewModel(
    key: String? = null,
    crossinline make: (Resonate) -> T,
): T {
    val resonate = LocalResonate.current
    return viewModel(key = key) { make(resonate) }
}
