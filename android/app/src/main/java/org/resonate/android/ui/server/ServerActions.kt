package org.resonate.android.ui.server

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import kotlin.random.Random
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.Resonate

interface ServedPresses {
    fun play(uri: String)

    fun shuffle(uri: String)

    fun playNext(uri: String)

    fun addToQueue(uri: String)

    fun playFrom(songs: List<ServedSong>, index: Int)

    fun favour(uri: String, enabled: Boolean, undo: () -> Unit)

    fun playStation(station: String, songs: List<ServedSong>, index: Int)

    suspend fun startsAStation(uri: String): Boolean

    fun startStation(uri: String)
}

class ServerActions(private val resonate: Resonate, private val scope: CoroutineScope) :
    ServedPresses {
    override fun play(uri: String) =
        expanded(uri) { uris ->
            resonate.playback.shuffle(false)
            resonate.playback.playServed(uris)
        }

    override fun shuffle(uri: String) =
        expanded(uri) { uris ->
            resonate.playback.playServed(uris, Random.nextInt(uris.size))
            resonate.playback.shuffle(true)
        }

    override fun playNext(uri: String) =
        expanded(uri) { uris -> resonate.library.request { it.playServedNext(uris) } }

    override fun addToQueue(uri: String) =
        expanded(uri) { uris -> resonate.library.request { it.addServedToQueue(uris) } }

    override fun playFrom(songs: List<ServedSong>, index: Int) =
        resonate.playback.playServed(songs.map { it.uri }, index)

    override fun favour(uri: String, enabled: Boolean, undo: () -> Unit) {
        resonate.attempt(scope) { native ->
            resonate.features.served.bind(native)
            try {
                withContext(Dispatchers.IO) { native.favourServedSong(uri, enabled) }
            } catch (failure: Exception) {
                undo()
                throw failure
            }
        }
    }

    override fun playStation(station: String, songs: List<ServedSong>, index: Int) =
        resonate.playback.playStation(station, songs.map { it.uri }, index)

    override suspend fun startsAStation(uri: String): Boolean = resonate.startsAStation(uri)

    override fun startStation(uri: String) = resonate.startStation(uri, scope)

    private fun expanded(uri: String, then: (List<String>) -> Unit) {
        resonate.attempt(scope) { native ->
            resonate.features.served.bind(native)
            val uris = withContext(Dispatchers.IO) { native.servedSongUris(uri) }
            if (uris.isNotEmpty()) then(uris)
        }
    }
}

suspend fun Resonate.startsAStation(uri: String): Boolean =
    read { native -> withContext(Dispatchers.IO) { native.startsAStation(uri) } }.getOrDefault(false)

fun Resonate.startStation(uri: String, scope: CoroutineScope) {
    attempt(scope) { native ->
        features.served.bind(native)
        withContext(Dispatchers.IO) { native.startStationFrom(uri) }
        playback.takeOver()
    }
}

@Composable
fun rememberStartsAStation(uri: String, asks: suspend (String) -> Boolean): Boolean {
    val starts by produceState(false, uri, asks) { value = asks(uri) }
    return starts
}

@Composable
fun rememberServerActions(): ServerActions {
    val resonate = LocalResonate.current
    val scope = rememberCoroutineScope()
    return remember(resonate, scope) { ServerActions(resonate, scope) }
}
