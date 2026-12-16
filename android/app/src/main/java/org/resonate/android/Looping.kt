package org.resonate.android

import org.resonate.android.nativecore.Bookmark
import org.resonate.android.nativecore.LoopedPassage
import org.resonate.android.ui.clock

data class LoopBand(val from: Float, val to: Float?)

object Looping {
    fun band(looped: LoopedPassage?, durationMs: Long): LoopBand? {
        if (looped == null || durationMs <= 0L) return null
        val whole = durationMs.toFloat()
        val share = { at: ULong -> (at.toLong().toFloat() / whole).coerceIn(0f, 1f) }
        return LoopBand(share(looped.startMs), looped.endMs?.let(share))
    }

    fun span(looped: LoopedPassage, words: Words): String =
        looped.endMs?.let { end -> words.string(R.string.loop_span, clock(looped.startMs), clock(end)) }
            ?: words.string(R.string.loop_span_open, clock(looped.startMs))

    fun reading(looped: LoopedPassage, words: Words): String =
        looped.endMs?.let { end ->
            words.string(R.string.loop_reading_closed, clock(looped.startMs), clock(end))
        } ?: words.string(R.string.loop_reading_open, clock(looped.startMs))

    fun named(bookmark: Bookmark, words: Words): String =
        bookmark.name?.let { name -> words.string(R.string.bookmark_named, clock(bookmark.atMs), name) }
            ?: clock(bookmark.atMs)

    fun nameField(bookmark: Bookmark): String = bookmark.name.orEmpty()

    fun nameKept(typed: String): String? = typed.trim().takeIf { it.isNotEmpty() }
}
