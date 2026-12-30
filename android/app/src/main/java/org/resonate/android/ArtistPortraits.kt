package org.resonate.android

import org.resonate.android.nativecore.Track

object ArtistPortraits {
    fun mbidOf(track: Track?): String? = track?.artistMbid?.takeIf { it.isNotEmpty() }

    fun keyOf(mbid: String, generation: Int): String = "portrait:$mbid@$generation"

    fun <P : Any> drawn(portrait: P?, cover: P?): P? = portrait ?: cover
}
