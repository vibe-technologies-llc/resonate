package org.resonate.android.ui.components

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

object SleeveFade {
    const val WHOLE_UNTIL = 0.56f
    const val GONE_AT = 0.94f

    private const val STEPS = 10

    data class Stop(val place: Float, val strength: Float)

    val stops: List<Stop> = stops(WHOLE_UNTIL, GONE_AT)

    fun stops(wholeUntil: Float, goneAt: Float): List<Stop> =
        (0..STEPS).map { step ->
            val place = wholeUntil + (goneAt - wholeUntil) * step / STEPS
            Stop(place, strength(place, wholeUntil, goneAt))
        }

    fun strength(place: Float, wholeUntil: Float = WHOLE_UNTIL, goneAt: Float = GONE_AT): Float {
        val gone = ((place - wholeUntil) / (goneAt - wholeUntil)).coerceIn(0f, 1f)
        return 1f - gone * gone * (3f - 2f * gone)
    }
}

data class SleeveShape(val beside: Boolean, val heightOverWidth: Float) {
    data class Cover(val width: Dp, val height: Dp)

    fun cover(within: Dp): Cover {
        if (!beside) return Cover(within, within * heightOverWidth)
        val edge = minOf(within * BESIDE_SHARE, besideWidest)
        return Cover(edge, edge)
    }

    fun wordsBegin(coverHeight: Dp): Dp = if (beside) 0.dp else coverHeight * SleeveFade.GONE_AT

    companion object {
        const val LARGE_TEXT_HEIGHT = 0.62f
        const val BESIDE_SHARE = 0.42f

        val besideWidest = 380.dp
        val besideFrom = 600.dp
        val shortBelow = 480.dp

        fun of(width: Dp, windowHeight: Dp, largeText: Boolean): SleeveShape =
            SleeveShape(
                beside = width >= besideFrom || (windowHeight < shortBelow && width > windowHeight),
                heightOverWidth = if (largeText) LARGE_TEXT_HEIGHT else 1f,
            )
    }
}

object PlayerCover {
    const val WHOLE_UNTIL = 0.72f
    const val TOP_VEIL = 0.55f
    const val VEILED_UNTIL = 0.2f

    private const val TITLES_RISE = 0.08f

    private const val TALLEST_OVER_WIDTH = 1.3f

    val controlsNeed = 440.dp
    val controlsPacked = 380.dp

    fun bleeds(width: Dp, height: Dp, topInset: Dp): Boolean =
        width > 0.dp && width <= height && height - room(width, topInset) >= controlsNeed

    fun height(width: Dp, height: Dp, topInset: Dp): Dp =
        ((height - controlsPacked + topInset) / (1f - TITLES_RISE)).coerceIn(width, width * TALLEST_OVER_WIDTH)

    fun room(coverHeight: Dp, topInset: Dp): Dp =
        (coverHeight * (1f - TITLES_RISE) - topInset).coerceAtLeast(0.dp)
}

enum class HeadlineScale {
    GRAND,
    BROAD,
    PLAIN;

    companion object {
        private const val GRAND_AT_MOST = 24
        private const val BROAD_AT_MOST = 48

        fun of(title: String): HeadlineScale =
            when {
                title.length <= GRAND_AT_MOST -> GRAND
                title.length <= BROAD_AT_MOST -> BROAD
                else -> PLAIN
            }
    }
}
