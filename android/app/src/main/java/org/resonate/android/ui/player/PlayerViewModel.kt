package org.resonate.android.ui.player

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.withContext
import org.resonate.android.Pace
import org.resonate.android.Pacing
import org.resonate.android.nativecore.Bookmark
import org.resonate.android.nativecore.HandedOff
import org.resonate.android.nativecore.LoopNudge
import org.resonate.android.nativecore.LoopSide
import org.resonate.android.nativecore.LoopedPassage
import org.resonate.android.nativecore.SignalPath
import org.resonate.android.nativecore.SleepTimer
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.Transport
import org.resonate.android.served
import org.resonate.android.ui.Repeat
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.queueLanding

data class Playing(
    val track: Track?,
    val transport: Transport,
    val durationMs: Long,
    val volume: Float,
    val shuffle: Boolean,
    val repeat: Repeat,
    val sleep: SleepTimer?,
    val queueIndex: Int,
    val pace: Pace = Pace.NORMAL,
    val looped: LoopedPassage? = null,
    val signalPath: SignalPath? = null,
    val live: Boolean = false,
    val seekable: Boolean = true,
) {
    val seekableMs: Long
        get() = if (seekable && !live) durationMs else 0L

    val active: Boolean
        get() = transport == Transport.PLAYING || transport == Transport.LOADING
}

data class QueueView(
    val history: List<Track>,
    val current: Track?,
    val upNext: List<Track>,
    val handoffs: List<HandedOff>,
    val first: Int = 0,
    val total: Int = history.size + (if (current == null) 0 else 1) + upNext.size,
) {
    val size: Int
        get() = total

    val earlier: Int
        get() = first

    val later: Int
        get() = (total - first - history.size - (if (current == null) 0 else 1) - upNext.size).coerceAtLeast(0)

    val firstUpNext: Int
        get() = history.size + (if (current == null) 0 else 1)
}

private fun Snapshot.playing() =
    Playing(
        track = current,
        transport = transport,
        durationMs = durationMs.toLong(),
        volume = volume,
        shuffle = shuffle,
        repeat =
            when (repeat) {
                1u -> Repeat.ONE
                2u -> Repeat.ALL
                else -> Repeat.OFF
            },
        sleep = sleep,
        queueIndex = queueIndex.toInt(),
        pace = Pacing.of(this),
        looped = looped,
        signalPath = signalPath,
        live = live,
        seekable = seekable,
    )

@OptIn(ExperimentalCoroutinesApi::class)
class PlayerViewModel(private val resonate: Resonate) : ViewModel() {
    private val library = resonate.library

    val playing: StateFlow<Playing?> =
        library.snapshot
            .map { it?.playing() }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    val position: StateFlow<Long> =
        library.place
            .map { place ->
                when {
                    place == null -> 0L to false
                    place.moving -> 0L to true
                    else -> place.positionMs to false
                }
            }
            .distinctUntilChanged()
            .flatMapLatest { (still, moving) ->
                if (!moving) flowOf(still)
                else
                    flow {
                        while (true) {
                            emit(library.place.value?.now() ?: 0L)
                            delay(POSITION_EVERY_MS)
                        }
                    }
            }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), 0L)

    val sleepRemaining: StateFlow<Long?> =
        library.snapshot
            .map { snapshot ->
                snapshot?.sleepRemainingMs?.toLong()?.let { ms -> ((ms + 999L) / 1000L) * 1000L }
            }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    val queue: StateFlow<QueueView> =
        combine(library.queueRead, playing, resonate.features.syncHandoffs) { read, now, handoffs ->
                val rows = read.tracks
                val currentRow = now?.track?.queueId
                val at = rows.indexOfFirst { currentRow != null && it.queueId == currentRow }
                if (at < 0) QueueView(emptyList(), null, rows, handoffs, read.first, read.total)
                else
                    QueueView(
                        rows.subList(0, at),
                        rows[at],
                        rows.subList(at + 1, rows.size),
                        handoffs,
                        read.first,
                        read.total,
                    )
            }
            .distinctUntilChanged()
            .stateIn(
                viewModelScope,
                SharingStarted.WhileSubscribed(5_000),
                QueueView(emptyList(), null, emptyList(), emptyList()),
            )

    val nextTrack: StateFlow<Track?> =
        queue
            .map { it.upNext.firstOrNull() }
            .distinctUntilChanged()
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    fun toggle() = resonate.playback.toggle()

    fun previous() = resonate.playback.previous()

    fun next() = resonate.playback.next()

    fun seek(positionMs: Long) = resonate.playback.seek(positionMs)

    fun shuffle(enabled: Boolean) = resonate.playback.shuffle(enabled)

    fun repeat(mode: Repeat) = resonate.playback.repeat(mode)

    fun volume(value: Float) = resonate.playback.volume(value)

    fun speed(rate: Double) = library.request { it.setSpeed(rate) }

    fun pitchFollowsSpeed(follows: Boolean) = library.request { it.setPitchFollowsSpeed(follows) }

    fun loopFromHere() = library.request { it.setLoopStart(null) }

    fun loopToHere() = library.request { it.setLoopEnd(null) }

    fun nudgeLoop(side: LoopSide, nudge: LoopNudge) = library.request { it.nudgeLoop(side, nudge) }

    fun clearLoop() = library.request { it.clearLoop() }

    fun jumpTo(bookmark: Bookmark) = library.request { it.jumpToBookmark(bookmark.id) }

    fun jump(row: Int) = resonate.playback.jump(row)

    fun move(from: Int, to: Int) {
        if (from == to) return
        val landing = queueLanding(from, to).toUInt()
        library.request { it.moveInQueue(from.toUInt(), landing) }
    }

    fun remove(track: Track) = removeAll(listOf(track))

    fun removeAll(tracks: List<Track>) = library.removeFromQueue(tracks.mapNotNull { it.queueId })

    fun clear() {
        library.request { it.clearQueue() }
    }

    fun sleep(timer: SleepTimer?) {
        library.request { it.setSleep(timer) }
    }

    fun continueFrom(handoff: HandedOff) {
        resonate.features.continueFrom(handoff) { resonate.playback.resume() }
    }

    fun widen(earlier: Boolean) = library.widenQueue(earlier)

    fun saveAsPlaylist(name: String) {
        resonate.attempt(viewModelScope) { native ->
            val rows = library.wholeQueue().filterNot { it.served }.map { it.id }
            withContext(Dispatchers.IO) {
                val id = native.createPlaylist(name)
                if (rows.isNotEmpty()) native.addToPlaylist(id, rows)
            }
            resonate.features.loadPlaylists()
        }
    }
}

private const val POSITION_EVERY_MS = 50L
