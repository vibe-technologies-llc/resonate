package org.resonate.android.ui.search

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.launch
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.MobilePlayerInterface
import org.resonate.android.nativecore.SearchAnswers
import org.resonate.android.nativecore.SearchFound
import org.resonate.android.nativecore.SearchFrom
import org.resonate.android.nativecore.SearchPlace
import org.resonate.android.nativecore.SearchStanding
import org.resonate.android.nativecore.ServedAlbum
import org.resonate.android.nativecore.ServedArtist

sealed interface Beyond {
    data class Asking(val source: SearchFrom?) : Beyond

    data object Nobody : Beyond

    data class Found(val found: SearchFound) : Beyond

    data class Failed(val reason: String?) : Beyond
}

val Beyond.settled: Boolean
    get() =
        when (this) {
            is Beyond.Asking -> false
            is Beyond.Found -> found.asking == null
            Beyond.Nobody,
            is Beyond.Failed -> true
        }

val Beyond.worthKeeping: Boolean
    get() =
        this is Beyond.Found &&
            settled &&
            found.standing == SearchStanding.WHOLE &&
            found.unreached.isEmpty()

fun SearchFound.holdsNothing(): Boolean =
    songs.isEmpty() &&
        albums.isEmpty() &&
        artists.isEmpty() &&
        offeredSongs.isEmpty() &&
        offeredAlbums.isEmpty() &&
        offeredArtists.isEmpty()

fun SearchFound.albumOf(offer: ExploreSong): ServedAlbum? {
    val name = offer.song.album?.takeIf(String::isNotBlank) ?: return null
    val named = offeredAlbums.filter { it.name.equals(name, ignoreCase = true) }
    return named.firstOrNull { it.artist.equals(offer.song.artist, ignoreCase = true) } ?: named.singleOrNull()
}

fun SearchFound.artistOf(offer: ExploreSong): ServedArtist? {
    val name = offer.song.artist?.takeIf(String::isNotBlank) ?: return null
    return offeredArtists.firstOrNull { it.name.equals(name, ignoreCase = true) }
}

fun whoAnswers(places: List<SearchPlace>): List<String> =
    places.filter { it.rank != null && it.answers == SearchAnswers.READY }.sortedBy { it.rank }.map { it.source }

fun asksBeyond(online: Boolean, text: String): Boolean =
    online && text.length >= ONLINE_TEXT_AT_LEAST && !isLink(text)

fun walkBeyond(text: String, native: MobilePlayerInterface): Flow<Beyond> =
    flow {
            val begun = native.beginSearchBeyond(text)
            if (begun == null) {
                emit(Beyond.Nobody)
                return@flow
            }
            try {
                emit(Beyond.Asking(begun.asking))
                var heard: SearchFound? = null
                do {
                    val step = native.stepSearchBeyond(begun.walk)
                    if (step != null) heard = step
                    val shown = if (step == null) heard?.copy(asking = null) else step
                    emit(if (shown == null) Beyond.Failed(null) else Beyond.Found(shown))
                } while (step?.asking != null)
            } finally {
                native.endSearchBeyond(begun.walk)
            }
        }
        .flowOn(Dispatchers.IO)

data class BeyondAsked(val text: String, val beyond: Beyond)

class BeyondSearch(
    private val scope: CoroutineScope,
    private val walk: (String) -> Flow<Beyond>,
) {
    private val kept = LinkedHashMap<String, Beyond>()
    private val state = MutableStateFlow<BeyondAsked?>(null)
    private var walking: Job? = null

    val asked: StateFlow<BeyondAsked?> = state.asStateFlow()

    fun ask(text: String, forced: Boolean = false) {
        val shown = state.value
        if (!forced && shown?.text == text && (!shown.beyond.settled || shown.beyond.worthKeeping)) return
        walking?.cancel()
        val known = kept[text]
        if (!forced && known != null) {
            state.value = BeyondAsked(text, known)
            return
        }
        state.value = BeyondAsked(text, Beyond.Asking(null))
        walking =
            scope.launch {
                walk(text).collect { beyond ->
                    state.value = BeyondAsked(text, beyond)
                    if (beyond.worthKeeping) keep(text, beyond)
                }
            }
    }

    fun leave() {
        walking?.cancel()
        state.value = null
    }

    fun forget() {
        kept.clear()
        leave()
    }

    private fun keep(text: String, beyond: Beyond) {
        kept.remove(text)
        kept[text] = beyond
        if (kept.size > WALKS_KEPT) kept.remove(kept.keys.first())
    }
}

private const val WALKS_KEPT = 16
