package org.resonate.android

import java.util.Collections
import java.util.IdentityHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

object PollPace {
    const val BUSY_MS = 250L
    const val IDLE_MS = 1_000L
    const val BACKGROUND_MS = 2_000L
    const val BACKGROUND_TOLD_BY_THE_BOUNDARY_MS = 10_000L
    const val BUSY_AFTER_ASKING_MS = 2_000L

    fun intervalMs(
        foreground: Boolean,
        moving: Boolean,
        working: Boolean,
        asked: Boolean,
        backgroundHeld: Boolean = false,
    ): Long? =
        when {
            asked -> BUSY_MS
            !foreground && (working || backgroundHeld) -> BACKGROUND_MS
            !foreground -> if (moving) BACKGROUND_TOLD_BY_THE_BOUNDARY_MS else null
            moving || working -> BUSY_MS
            else -> IDLE_MS
        }
}

class EngineClosed : CancellationException()

class AwaitedEngine<T : Any> {
    private var awaited = CompletableDeferred<T>()

    val settled: Boolean
        get() = current().isCompleted

    @Synchronized private fun current(): CompletableDeferred<T> = awaited

    @Synchronized
    fun opening(): CompletableDeferred<T> {
        if (awaited.isCompleted) awaited = CompletableDeferred()
        return awaited
    }

    @Synchronized
    fun closing() {
        val left = awaited
        awaited = CompletableDeferred()
        left.cancel()
    }

    suspend fun await(): T {
        while (true) {
            val asked = current()
            try {
                return asked.await()
            } catch (cancelled: CancellationException) {
                currentCoroutineContext().ensureActive()
                if (asked === current()) throw cancelled
            }
        }
    }
}

class OpenEngine<T : Any>(private val release: (T) -> Unit = {}) {
    private var open: T? = null
    private val holders = IdentityHashMap<T, Int>()
    private val owed = Collections.newSetFromMap(IdentityHashMap<T, Boolean>())

    @Synchronized
    fun opened(engine: T) {
        open = engine
    }

    @Synchronized
    fun closing(engine: T) {
        if (open === engine) open = null
    }

    fun closed(engine: T) {
        val now =
            synchronized(this) {
                closing(engine)
                val held = (holders[engine] ?: 0) > 0
                if (held) owed.add(engine)
                !held
            }
        if (now) release(engine)
    }

    fun run(engine: T, action: (T) -> Unit): Boolean {
        if (!take(engine)) return false
        try {
            action(engine)
        } finally {
            give(engine)
        }
        return true
    }

    inline fun <R> holding(engine: T, action: (T) -> R): R {
        if (!take(engine)) throw EngineClosed()
        try {
            return action(engine)
        } finally {
            give(engine)
        }
    }

    @PublishedApi
    @Synchronized
    internal fun take(engine: T): Boolean {
        if (open !== engine) return false
        holders[engine] = (holders[engine] ?: 0) + 1
        return true
    }

    @PublishedApi
    internal fun give(engine: T) {
        val due =
            synchronized(this) {
                val left = (holders[engine] ?: 1) - 1
                if (left > 0) {
                    holders[engine] = left
                    false
                } else {
                    holders.remove(engine)
                    owed.remove(engine)
                }
            }
        if (due) release(engine)
    }
}
