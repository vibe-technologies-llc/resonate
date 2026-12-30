package org.resonate.android

import android.content.SharedPreferences
import android.util.Log
import java.io.IOException
import org.resonate.android.nativecore.ChannelFold
import org.resonate.android.nativecore.EqualiserCurve
import org.resonate.android.nativecore.CrossfeedLevel
import org.resonate.android.nativecore.GainMode
import org.resonate.android.nativecore.LossyRestoration
import org.resonate.android.nativecore.PlaybackPreferences
import org.resonate.android.nativecore.Polarity
import org.resonate.android.nativecore.ResamplingPhase
import org.resonate.android.nativecore.ResamplingQuality
import org.resonate.android.nativecore.ShuffleStyle
import org.resonate.android.nativecore.defaultPlaybackPreferences
import org.resonate.android.nativecore.equaliserText
import org.resonate.android.nativecore.parseEqProfile

class PlaybackPreferencesStore(private val storage: SharedPreferences, private val words: Words) {
    fun read(): PlaybackPreferences {
        val defaults = defaultPlaybackPreferences()
        return defaults.copy(
            equaliserEnabled = storage.getBoolean("equaliser-enabled", defaults.equaliserEnabled),
            equaliser = storedCurve() ?: defaults.equaliser,
            replayGain =
                GainMode.entries.find { it.name == storage.getString("replay-gain", null) }
                    ?: defaults.replayGain,
            quality = storedQuality() ?: defaults.quality,
            phase =
                ResamplingPhase.entries.find { it.name == storage.getString("phase", null) }
                    ?: defaults.phase,
            bufferMs =
                storage.getInt("buffer-ms", defaults.bufferMs.toInt()).coerceIn(50, 2000).toUInt(),
            dsdLikePcm = storage.getBoolean("dsd-like-pcm", defaults.dsdLikePcm),
            truePeak = storage.getBoolean("true-peak", defaults.truePeak),
            crossfeed =
                CrossfeedLevel.entries.find { it.name == storage.getString("crossfeed", null) }
                    ?: defaults.crossfeed,
            channelFold =
                ChannelFold.entries.find { it.name == storage.getString(CHANNEL_FOLD, null) }
                    ?: defaults.channelFold,
            balance = storedBalance(defaults.balance),
            swapChannels = storedBoolean(SWAP_CHANNELS, defaults.swapChannels),
            invertPolarity =
                Polarity.entries.find { it.name == storage.getString(INVERT_POLARITY, null) }
                    ?: defaults.invertPolarity,
            restoration =
                LossyRestoration.entries.find { it.name == storage.getString("restoration", null) }
                    ?: defaults.restoration,
            carriesTheQueueOver = storage.getBoolean(RESUME, defaults.carriesTheQueueOver),
            skipRepeatsTheQueue =
                storage.getBoolean(SKIP_REPEATS_QUEUE, defaults.skipRepeatsTheQueue),
            previousRestarts = storage.getBoolean(PREVIOUS_RESTARTS, defaults.previousRestarts),
            shuffle =
                ShuffleStyle.entries.find { it.name == storage.getString(SHUFFLE_STYLE, null) }
                    ?: defaults.shuffle,
            shuffleSpreadsArtists =
                storage.getBoolean(SHUFFLE_SPREADS_ARTISTS, defaults.shuffleSpreadsArtists),
            shuffleSpreadsAlbums =
                storage.getBoolean(SHUFFLE_SPREADS_ALBUMS, defaults.shuffleSpreadsAlbums),
            shuffleFreshFirst = storage.getBoolean(SHUFFLE_FRESH_FIRST, defaults.shuffleFreshFirst),
        )
    }

    fun read(route: OutputRoute?): PlaybackPreferences {
        val preferences = read()
        val bound = route?.let(::boundCurve) ?: return preferences
        return preferences.copy(equaliser = bound)
    }

    fun write(preferences: PlaybackPreferences) {
        val edit = choices(storage.edit(), preferences)
        edit.putString(CURVE, equaliserText(preferences.equaliser))
        edit.putString(CURVE_NAME, preferences.equaliser.name)
        if (!edit.commit()) throw IOException(words.string(R.string.sound_settings_not_saved))
    }

    fun write(preferences: PlaybackPreferences, route: OutputRoute?) {
        if (route == null || !isBound(route)) return write(preferences)
        val edit = choices(storage.edit(), preferences)
        keepCurve(edit, route, preferences.equaliser)
        if (!edit.commit()) throw IOException(words.string(R.string.sound_settings_not_saved))
    }

    fun followsSongRate(): Boolean = storage.getBoolean(FOLLOW_SONG_RATE, false)

    fun keepFollowsSongRate(follows: Boolean) {
        if (!storage.edit().putBoolean(FOLLOW_SONG_RATE, follows).commit())
            throw IOException(words.string(R.string.sound_song_rate_not_saved))
    }

    fun boundRoutes(): List<OutputRoute> =
        storage.all
            .mapNotNull { (key, value) ->
                if (key.startsWith(ROUTE_NAMES) && value is String)
                    OutputRoute(key.removePrefix(ROUTE_NAMES), value)
                else null
            }
            .sortedBy { it.name }

    fun isBound(route: OutputRoute): Boolean = storage.contains(ROUTE_CURVES + route.id)

    fun bind(route: OutputRoute, curve: EqualiserCurve) {
        val edit = storage.edit().putString(ROUTE_NAMES + route.id, route.name)
        keepCurve(edit, route, curve)
        if (!edit.commit()) throw IOException(words.string(R.string.sound_curve_not_kept_for_output))
    }

    fun unbind(route: OutputRoute) {
        val edit =
            storage
                .edit()
                .remove(ROUTE_CURVES + route.id)
                .remove(ROUTE_CURVE_NAMES + route.id)
                .remove(ROUTE_NAMES + route.id)
        if (!edit.commit()) throw IOException(words.string(R.string.sound_curve_not_forgotten_for_output))
    }

    private fun choices(
        edit: SharedPreferences.Editor,
        preferences: PlaybackPreferences,
    ): SharedPreferences.Editor =
        edit
            .putBoolean("equaliser-enabled", preferences.equaliserEnabled)
            .putString("replay-gain", preferences.replayGain.name)
            .putString("quality", preferences.quality.name)
            .putString("phase", preferences.phase.name)
            .putInt("buffer-ms", preferences.bufferMs.toInt())
            .putBoolean("dsd-like-pcm", preferences.dsdLikePcm)
            .putBoolean("true-peak", preferences.truePeak)
            .putString("crossfeed", preferences.crossfeed.name)
            .putString(CHANNEL_FOLD, preferences.channelFold.name)
            .putInt(BALANCE, preferences.balance.toInt().coerceIn(BALANCE_LEAST, BALANCE_MOST))
            .putBoolean(SWAP_CHANNELS, preferences.swapChannels)
            .putString(INVERT_POLARITY, preferences.invertPolarity.name)
            .putString("restoration", preferences.restoration.name)
            .putBoolean(RESUME, preferences.carriesTheQueueOver)
            .putBoolean(SKIP_REPEATS_QUEUE, preferences.skipRepeatsTheQueue)
            .putBoolean(PREVIOUS_RESTARTS, preferences.previousRestarts)
            .putString(SHUFFLE_STYLE, preferences.shuffle.name)
            .putBoolean(SHUFFLE_SPREADS_ARTISTS, preferences.shuffleSpreadsArtists)
            .putBoolean(SHUFFLE_SPREADS_ALBUMS, preferences.shuffleSpreadsAlbums)
            .putBoolean(SHUFFLE_FRESH_FIRST, preferences.shuffleFreshFirst)

    private fun keepCurve(
        edit: SharedPreferences.Editor,
        route: OutputRoute,
        curve: EqualiserCurve,
    ) {
        edit.putString(ROUTE_CURVES + route.id, equaliserText(curve))
        edit.putString(ROUTE_CURVE_NAMES + route.id, curve.name)
    }

    private fun boundCurve(route: OutputRoute): EqualiserCurve? {
        val text = storage.getString(ROUTE_CURVES + route.id, null) ?: return null
        val name = storage.getString(ROUTE_CURVE_NAMES + route.id, "").orEmpty()
        return parsedCurve(text, name)
    }

    private fun storedBalance(default: Byte): Byte =
        try {
            storage.getInt(BALANCE, default.toInt()).coerceIn(BALANCE_LEAST, BALANCE_MOST).toByte()
        } catch (_: ClassCastException) {
            default
        }

    private fun storedBoolean(key: String, default: Boolean): Boolean =
        try {
            storage.getBoolean(key, default)
        } catch (_: ClassCastException) {
            default
        }

    private fun storedQuality(): ResamplingQuality? {
        val stored = storage.getString("quality", null)
        if (stored == QUALITY_ONCE_CALLED_FAST) return ResamplingQuality.LOW_LATENCY
        return ResamplingQuality.entries.find { it.name == stored }
    }

    private fun storedCurve(): EqualiserCurve? {
        val kept = storage.getString(CURVE, null) ?: return null
        val name = storage.getString(CURVE_NAME, "").orEmpty()
        return parsedCurve(kept, name)
    }

    private fun parsedCurve(text: String, name: String): EqualiserCurve? =
        try {
            parseEqProfile(text.toByteArray(Charsets.UTF_8), name).curve
        } catch (failure: Exception) {
            Log.w("Resonate", "A kept equaliser curve could not be read", failure)
            null
        }

    private companion object {
        const val CURVE = "equaliser-curve"
        const val CURVE_NAME = "equaliser-curve-name"
        const val ROUTE_CURVES = "equaliser-curve-for."
        const val ROUTE_CURVE_NAMES = "equaliser-curve-name-for."
        const val ROUTE_NAMES = "equaliser-route-names."
        const val FOLLOW_SONG_RATE = "follow-song-rate"
        const val QUALITY_ONCE_CALLED_FAST = "FAST"
        const val RESUME = "resume"
        const val CHANNEL_FOLD = "channel-fold"
        const val BALANCE = "balance"
        const val SWAP_CHANNELS = "swap-channels"
        const val INVERT_POLARITY = "invert-polarity"
        const val SKIP_REPEATS_QUEUE = "skip-repeats-queue"
        const val PREVIOUS_RESTARTS = "previous-restarts"
        const val SHUFFLE_STYLE = "shuffle-style"
        const val SHUFFLE_SPREADS_ARTISTS = "shuffle-spreads-artists"
        const val SHUFFLE_SPREADS_ALBUMS = "shuffle-spreads-albums"
        const val SHUFFLE_FRESH_FIRST = "shuffle-fresh-first"
    }
}
