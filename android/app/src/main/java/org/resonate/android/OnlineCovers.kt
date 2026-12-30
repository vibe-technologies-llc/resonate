package org.resonate.android

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async

class OnlineCovers(
    private val scope: CoroutineScope,
    private val online: () -> Boolean,
    private val bytesAtMost: Int = BYTES_KEPT,
    private val failed: (Exception) -> Unit = {},
    private val ask: suspend (release: String, group: String) -> ByteArray?,
) {
    private val kept = LinkedHashMap<String, ByteArray>(16, 0.75f, true)
    private var keptBytes = 0
    private val coverless = HashSet<String>()
    private val asking = HashMap<String, Deferred<ByteArray?>>()

    suspend fun cover(release: String, group: String): ByteArray? {
        if (release.isEmpty() && group.isEmpty()) return null
        val key = keyOf(release, group)
        val asked =
            synchronized(this) {
                kept[key]?.let { return it }
                if (key in coverless || !online()) return null
                asking.getOrPut(key) { scope.async { fetched(key, release, group) } }
            }
        return asked.await()
    }

    private suspend fun fetched(key: String, release: String, group: String): ByteArray? {
        var answered = false
        var found: ByteArray? = null
        try {
            found = ask(release, group)
            answered = true
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            failed(failure)
        } finally {
            synchronized(this) {
                asking.remove(key)
                if (answered) keep(key, found)
            }
        }
        return found
    }

    private fun keep(key: String, bytes: ByteArray?) {
        if (bytes == null) {
            coverless.add(key)
            return
        }
        keptBytes += bytes.size - (kept.put(key, bytes)?.size ?: 0)
        val oldest = kept.values.iterator()
        while (keptBytes > bytesAtMost && oldest.hasNext()) {
            keptBytes -= oldest.next().size
            oldest.remove()
        }
    }

    companion object {
        private const val BYTES_KEPT = 8 * 1024 * 1024

        fun keyOf(release: String, group: String): String = "online:$release/$group"
    }
}
