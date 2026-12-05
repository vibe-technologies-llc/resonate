package org.resonate.android

import androidx.annotation.StringRes
import androidx.media3.common.PlaybackParameters
import java.text.NumberFormat
import java.util.Locale
import kotlin.math.roundToLong
import org.resonate.android.nativecore.HeardElsewhere
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.nativecore.SpeedHold

data class Pace(
    val chosen: Double,
    val pitchFollows: Boolean,
    val heard: Double,
    val held: SpeedHold?,
) {
    val moved: Boolean
        get() = chosen != Pacing.NORMAL

    companion object {
        val NORMAL = Pace(Pacing.NORMAL, false, Pacing.NORMAL, null)
    }
}

object Pacing {
    const val NORMAL = 1.0
    private const val FRACTION_DIGITS_AT_MOST = 2

    fun of(snapshot: Snapshot): Pace =
        Pace(
            chosen = snapshot.speed,
            pitchFollows = snapshot.pitchFollowsSpeed,
            heard = snapshot.speedHeard,
            held = snapshot.speedHeld,
        )

    fun figure(speed: Double, locale: Locale): String =
        NumberFormat.getNumberInstance(locale)
            .apply {
                minimumFractionDigits = 0
                maximumFractionDigits = FRACTION_DIGITS_AT_MOST
            }
            .format(speed)

    fun parameters(pace: Pace): PlaybackParameters {
        val heard = pace.heard.toFloat()
        return PlaybackParameters(heard, if (pace.pitchFollows) heard else NORMAL.toFloat())
    }

    fun parameters(heard: HeardElsewhere): PlaybackParameters =
        PlaybackParameters(heard.speedHeard.toFloat())

    fun asked(speed: Float, steps: List<Double>): Double? {
        val slowest = steps.minOrNull() ?: return null
        val fastest = steps.maxOrNull() ?: return null
        if (!speed.isFinite() || speed <= 0f) return null
        return speed.toDouble().coerceIn(slowest, fastest)
    }

    fun reached(positionMs: Long, elapsedMs: Long, speed: Double): Long =
        positionMs + (elapsedMs * speed).roundToLong()

    @StringRes
    fun heldBy(hold: SpeedHold): Int =
        when (hold) {
            SpeedHold.PARTY -> R.string.speed_held_party
            SpeedHold.LISTENING_TEST -> R.string.speed_held_listening_test
            SpeedHold.STREAM -> R.string.speed_held_stream
        }
}
