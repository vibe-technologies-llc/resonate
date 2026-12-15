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

    fun path(parts: List<String>, separator: String = " / "): String {
        val name = parts.lastOrNull().orEmpty()
        val dot = name.lastIndexOf('.')
        val displayed = parts.map { if (reachesRightToLeft(it)) leftToRight(it) else it }
        val withExtension =
            if (reachesRightToLeft(name) && dot > 0) {
                displayed.dropLast(1) + (leftToRight(name.take(dot)) + "." + leftToRight(name.drop(dot + 1)))
            } else {
                displayed
            }
        return leftToRight(withExtension.joinToString(separator))
    }

    fun startsRightToLeft(text: String): Boolean? =
        text.codePoints()
            .filter { directionality(it) in RIGHT_TO_LEFT || directionality(it) == Character.DIRECTIONALITY_LEFT_TO_RIGHT }
            .findFirst()
            .orElse(-1)
            .takeIf { it >= 0 }
            ?.let { directionality(it) in RIGHT_TO_LEFT }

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
