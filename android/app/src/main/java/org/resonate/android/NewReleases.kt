package org.resonate.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.os.SystemClock
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.resonate.android.Bidi
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.NewReleaseFound
import org.resonate.android.nativecore.NewReleasesLooked
import org.resonate.android.ui.components.titleLinesAt

object NewReleases {
    const val KEY = "new-releases"
    const val CHANNEL = "new-releases"
    const val NOTIFICATION = 3
    const val FIRST_LOOK_MS = 2 * 60 * 1_000L
    const val LOOKED_AT_EVERY_MS = 60 * 60 * 1_000L
    const val DETAIL_LINES = 3

    fun mayLook(chosen: Boolean, online: Boolean, foreground: Boolean): Boolean =
        chosen && online && foreground

    fun goesOn(looked: NewReleasesLooked): Boolean = looked.stopped == null

    fun waitUntil(lookedAtMs: Long?, nowMs: Long): Long =
        if (lookedAtMs == null) FIRST_LOOK_MS
        else (LOOKED_AT_EVERY_MS - (nowMs - lookedAtMs)).coerceAtLeast(0L)

    fun detailLinesAt(fontScale: Float): Int = maxOf(titleLinesAt(fontScale), DETAIL_LINES)

    fun line(release: NewReleaseFound): String =
        listOf(release.artist, listOf(release.kind, release.released).filter { it.isNotBlank() }.let(Bidi::joined))
            .filter { it.isNotBlank() }
            .joinToString("\n")

    fun toldTitle(words: Words, release: NewReleaseFound): String =
        words.string(R.string.new_releases_told_title, release.artist)

    fun toldText(release: NewReleaseFound): String =
        listOf(release.title, release.kind, release.released).filter { it.isNotBlank() }.let(Bidi::joined)

    fun toldInTheApp(words: Words, untold: List<NewReleaseFound>): String =
        words.plural(R.plurals.new_releases_found, untold.size, untold.size)
}

class NewReleasesLook(
    private val context: Context,
    private val library: LibraryRepository,
    private val settings: SharedPreferences,
    private val scope: CoroutineScope,
    private val online: StateFlow<Boolean>,
    private val shown: StateFlow<Boolean>,
    private val wantsChanged: (MobilePlayer) -> Unit,
) {
    private val mutableChosen = MutableStateFlow(settings.getBoolean(NewReleases.KEY, true))
    private val mutableFound = MutableStateFlow<List<NewReleaseFound>>(emptyList())
    private var lookedAtMs: Long? = null
    private var looking: Job? = null

    val chosen: StateFlow<Boolean> = mutableChosen.asStateFlow()
    val found: StateFlow<List<NewReleaseFound>> = mutableFound.asStateFlow()

    fun begin() {
        act { read(it) }
        looking?.cancel()
        looking = scope.launch { lookNowAndThen() }
    }

    fun choose(on: Boolean) {
        mutableChosen.value = on
        settings.edit().putBoolean(NewReleases.KEY, on).apply()
    }

    fun want(release: NewReleaseFound) = act { native ->
        val saved = native.wantNewRelease(release.group)
        read(native)
        wantsChanged(native)
        forgetTheNotice(release)
        library.notice(
            library.words.plural(R.plurals.features_wants_saved_for_later, saved.toInt(), saved.toInt())
        )
    }

    fun dismiss(release: NewReleaseFound) = act { native ->
        native.dismissNewRelease(release.group)
        read(native)
        forgetTheNotice(release)
    }

    private fun mayLook(): Boolean = NewReleases.mayLook(chosen.value, online.value, shown.value)

    private suspend fun lookNowAndThen() {
        combine(mutableChosen, online, shown) { chosen, isOnline, visible ->
                NewReleases.mayLook(chosen, isOnline, visible)
            }
            .distinctUntilChanged()
            .collectLatest { allowed ->
                if (!allowed) return@collectLatest
                while (currentCoroutineContext().isActive) {
                    val wait = NewReleases.waitUntil(lookedAtMs, SystemClock.elapsedRealtime())
                    if (wait > 0L) delay(wait)
                    if (!mayLook()) break
                    quietly { lookNow() }
                    lookedAtMs = SystemClock.elapsedRealtime()
                }
            }
    }

    private suspend fun lookNow() {
        while (currentCoroutineContext().isActive && mayLook()) {
            val looked = library.holding { it.lookForNewReleases() }
            if (!NewReleases.goesOn(looked)) break
        }
        library.holding { native ->
            val untold = native.newReleasesUntold()
            if (untold.isNotEmpty()) {
                tell(untold)
                native.tellOfNewReleases(untold.map { it.group })
            }
            read(native)
        }
    }

    private fun read(native: MobilePlayer) {
        mutableFound.value = native.newReleases()
    }

    private fun tell(untold: List<NewReleaseFound>) {
        val notifications = context.getSystemService(NotificationManager::class.java)
        if (notifications == null || !notifications.areNotificationsEnabled()) {
            library.notice(NewReleases.toldInTheApp(library.words, untold))
            return
        }
        notifications.createNotificationChannel(
            NotificationChannel(
                NewReleases.CHANNEL,
                library.words.string(R.string.new_releases_title),
                NotificationManager.IMPORTANCE_DEFAULT,
            )
        )
        val open =
            PendingIntent.getActivity(
                context,
                0,
                Intent(context, MainActivity::class.java),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        untold.forEach { release ->
            notifications.notify(
                release.group,
                NewReleases.NOTIFICATION,
                Notification.Builder(context, NewReleases.CHANNEL)
                    .setSmallIcon(R.drawable.ic_launcher_monochrome)
                    .setContentTitle(NewReleases.toldTitle(library.words, release))
                    .setContentText(NewReleases.toldText(release))
                    .setContentIntent(open)
                    .setAutoCancel(true)
                    .build(),
            )
        }
    }

    private fun forgetTheNotice(release: NewReleaseFound) {
        context.getSystemService(NotificationManager::class.java)?.cancel(release.group, NewReleases.NOTIFICATION)
    }

    private fun act(action: suspend (MobilePlayer) -> Unit) {
        scope.launch {
            try {
                library.holding { action(it) }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                library.report(failure)
            }
        }
    }

    private suspend fun quietly(action: suspend () -> Unit) {
        try {
            action()
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            Log.w("ResonateNewReleases", "the look for new releases failed", failure)
        }
    }
}
