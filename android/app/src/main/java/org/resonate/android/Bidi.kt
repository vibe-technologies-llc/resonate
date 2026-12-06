package org.resonate.android

object Bidi {
    const val LEFT_TO_RIGHT_ISOLATE = '\u2066'
    const val FIRST_STRONG_ISOLATE = '\u2068'
    const val POP_DIRECTIONAL_ISOLATE = '\u2069'
    const val SEPARATOR = " · "

    fun leftToRight(text: String): String =
        "$LEFT_TO_RIGHT_ISOLATE$text$POP_DIRECTIONAL_ISOLATE"

    fun ownDirection(text: String): String =
        "$FIRST_STRONG_ISOLATE$text$POP_DIRECTIONAL_ISOLATE"

    fun joined(parts: List<String>): String =
        if (parts.any(::reachesRightToLeft) && parts.any(::reachesLeftToRight)) {
            parts.joinToString(SEPARATOR, transform = ::ownDirection)
        } else {
            parts.joinToString(SEPARATOR)
        }

    fun reachesRightToLeft(text: String): Boolean =
        text.codePoints().anyMatch { directionality(it) in RIGHT_TO_LEFT }

    fun reachesLeftToRight(text: String): Boolean =
        text.codePoints().anyMatch { directionality(it) == Character.DIRECTIONALITY_LEFT_TO_RIGHT }

    private fun directionality(codePoint: Int): Byte = Character.getDirectionality(codePoint)

    private val RIGHT_TO_LEFT =
        setOf(
            Character.DIRECTIONALITY_RIGHT_TO_LEFT,
            Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC,
        )
}
