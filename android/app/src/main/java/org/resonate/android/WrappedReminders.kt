package org.resonate.android

import android.content.SharedPreferences
import android.util.Log
import java.util.TimeZone
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.withContext
import org.resonate.android.nativecore.WrappedYear

object WrappedReminders {
    const val REMINDED_AFTER_MS = 5_000L
    const val QUIET_LOOKED_FOR_EVERY_MS = 1_000L

    enum class Step {
        WAIT,
        KEEP_UNTOLD,
        TELL,
    }

    fun quiet(resumed: Boolean, noticeStanding: Boolean, snackbarStanding: Boolean): Boolean =
        resumed && !noticeStanding && !snackbarStanding

    fun step(year: Long, deckShowing: Long?, quiet: Boolean): Step =
        when {
            deckShowing == year -> Step.KEEP_UNTOLD
            deckShowing != null || !quiet -> Step.WAIT
            else -> Step.TELL
        }

    fun ready(words: Words, year: Long): String = words.string(R.string.wrapped_reminder_ready, year)
}

class WrappedReminder(private val library: LibraryRepository, private val settings: SharedPreferences) {
    private val mutableShowing = MutableStateFlow<Long?>(null)
    private val mutableDeck = MutableStateFlow<WrappedYear?>(null)

    val showing: StateFlow<Long?> = mutableShowing.asStateFlow()
    val deck: StateFlow<WrappedYear?> = mutableDeck.asStateFlow()

    suspend fun due(): Long? {
        if (library.staged.value != null) return null
        val reminded = StoredChoices.wrappedReminded(settings::storedLong)
        val zone = TimeZone.getDefault()
        val offset = zone.getOffset(System.currentTimeMillis()) / 1000
        return try {
            library.holding { native ->
                withContext(Dispatchers.IO) { native.yearToRemindOf(reminded, zone.id, offset) }
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            Log.w("Resonate", "The year to recall was not read", failure)
            null
        }
    }

    fun remember(year: Long) {
        settings.edit().putLong(StoredChoices.WRAPPED_REMINDED, year).apply()
    }

    fun deckShown(year: Long) {
        mutableShowing.value = year
    }

    fun deckClosed(year: Long) {
        mutableShowing.compareAndSet(year, null)
    }

    suspend fun open(year: Long) {
        val zone = TimeZone.getDefault()
        val offset = zone.getOffset(System.currentTimeMillis()) / 1000
        try {
            val read =
                library.holding { native ->
                    withContext(Dispatchers.IO) { native.wrapped(year, zone.id, offset) }
                }
            mutableDeck.value = read
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            library.report(failure)
        }
    }

    fun close() {
        mutableDeck.value = null
    }
}
