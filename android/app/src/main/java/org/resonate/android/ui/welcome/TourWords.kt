package org.resonate.android.ui.welcome

import androidx.annotation.StringRes
import org.resonate.android.Appearance
import org.resonate.android.ProviderAccountBook
import org.resonate.android.R
import org.resonate.android.RankedServices
import org.resonate.android.Words
import org.resonate.android.emptyAccount
import org.resonate.android.nativecore.SyncedDevice

enum class WelcomeStep(@StringRes val title: Int) {
    HELLO(R.string.welcome_step_hello),
    LOOK(R.string.welcome_step_look),
    LIBRARY(R.string.welcome_step_library),
    ACCOUNTS(R.string.welcome_step_accounts),
    SERVICE(R.string.welcome_step_service),
    GUIDE(R.string.welcome_step_guide),
    DONE(R.string.welcome_step_done),
}

enum class GuideCard(
    @StringRes val title: Int,
    @StringRes val first: Int,
    @StringRes val second: Int,
) {
    HOME(
        R.string.welcome_guide_home,
        R.string.welcome_guide_home_first,
        R.string.welcome_guide_home_second,
    ),
    PLAYING(
        R.string.welcome_guide_playing,
        R.string.welcome_guide_playing_first,
        R.string.welcome_guide_playing_second,
    ),
    SOUND(
        R.string.welcome_guide_sound,
        R.string.welcome_guide_sound_first,
        R.string.welcome_guide_sound_second,
    ),
    LYRICS(
        R.string.welcome_guide_lyrics,
        R.string.welcome_guide_lyrics_first,
        R.string.welcome_guide_lyrics_second,
    ),
    TOGETHER(
        R.string.welcome_guide_together,
        R.string.welcome_guide_together_first,
        R.string.welcome_guide_together_second,
    ),
}

sealed interface TourMove {
    data class ToStep(val step: WelcomeStep) : TourMove

    data class ToCard(val card: Int) : TourMove

    data object Finish : TourMove

    data object Stay : TourMove
}

object TourFlow {
    fun forward(step: WelcomeStep, card: Int): TourMove =
        when {
            step == WelcomeStep.GUIDE && card < GuideCard.entries.lastIndex ->
                TourMove.ToCard(card + 1)
            step == WelcomeStep.DONE -> TourMove.Finish
            else -> TourMove.ToStep(WelcomeStep.entries[step.ordinal + 1])
        }

    fun backward(step: WelcomeStep, card: Int, returning: Boolean): TourMove =
        when {
            step == WelcomeStep.GUIDE && card > 0 -> TourMove.ToCard(card - 1)
            step == WelcomeStep.HELLO -> if (returning) TourMove.Finish else TourMove.Stay
            else -> TourMove.ToStep(WelcomeStep.entries[step.ordinal - 1])
        }

    fun skips(step: WelcomeStep): Boolean = step != WelcomeStep.HELLO && step != WelcomeStep.DONE
}

data class AccountsHeld(
    val services: Int = 0,
    val appleMusic: Boolean = false,
    val lastfm: Boolean = false,
    val listenbrainz: Boolean = false,
    val spotify: Boolean = false,
    val devices: Int = 0,
) {
    val paired: Boolean
        get() = devices > 0

    val count: Int
        get() = services + listOf(appleMusic, lastfm, listenbrainz, spotify, paired).count { it }

    companion object {
        fun servicesBrought(book: ProviderAccountBook?): Int =
            book?.kept.orEmpty().count { it.account != emptyAccount(it.account.provider) }

        fun otherDevices(devices: List<SyncedDevice>?): Int =
            devices.orEmpty().count { !it.thisDevice }
    }
}

data class MainService(
    val scheme: String,
    val title: String,
    val linked: Boolean = false,
    val leads: Boolean = false,
) {
    companion object {
        private val ASKED = listOf("apple-music", "tidal", "jellyfin", "subsonic")

        fun offered(ranked: RankedServices): List<MainService> {
            val leading = ranked.searched.firstOrNull { it.rank == 0u }?.source
            return ASKED.mapNotNull { scheme ->
                ranked.providers
                    .firstOrNull { it.scheme == scheme }
                    ?.let { MainService(scheme, it.title, linked = it.setUp, leads = scheme == leading) }
            }
        }

        fun linked(services: List<MainService>): List<String> = services.filter { it.linked }.map { it.scheme }
    }
}

data class LibraryHeld(
    val sources: Int = 0,
    val scanning: Boolean = false,
    val read: Int = 0,
    val songs: Int = 0,
)

object TourWords {
    fun services(words: Words, held: AccountsHeld): String =
        if (held.services == 0) words.string(R.string.welcome_accounts_none)
        else words.plural(R.plurals.welcome_accounts_services_kept, held.services, held.services)

    fun appleMusic(words: Words, held: AccountsHeld): String =
        words.string(
            if (held.appleMusic) R.string.welcome_accounts_apple_music_signed_in
            else R.string.welcome_accounts_none
        )

    fun mainService(words: Words, services: List<MainService>): String {
        val main = services.firstOrNull { it.leads } ?: return words.string(R.string.welcome_service_none_means)
        return words.string(
            if (main.linked) R.string.welcome_service_leads else R.string.welcome_service_waits,
            main.title,
        )
    }

    fun scrobbling(words: Words, held: AccountsHeld): String =
        when {
            held.lastfm && held.listenbrainz -> words.string(R.string.welcome_accounts_both)
            held.lastfm -> words.string(R.string.welcome_accounts_lastfm)
            held.listenbrainz -> words.string(R.string.welcome_accounts_listenbrainz)
            else -> words.string(R.string.welcome_accounts_none)
        }

    fun spotify(words: Words, held: AccountsHeld): String =
        if (held.spotify) words.string(R.string.welcome_accounts_spotify_signed_in)
        else words.string(R.string.welcome_accounts_none)

    fun devices(words: Words, held: AccountsHeld): String =
        if (!held.paired) words.string(R.string.welcome_accounts_none)
        else words.plural(R.plurals.welcome_accounts_devices_paired, held.devices, held.devices)

    fun look(words: Words, appearance: Appearance): String =
        words.string(
            R.string.welcome_done_look_value,
            words.string(appearance.mode.label),
            words.string(appearance.accentLabel),
        )

    fun library(words: Words, held: LibraryHeld): String =
        when {
            held.scanning -> words.string(R.string.welcome_done_library_reading)
            held.songs > 0 -> words.plural(R.plurals.welcome_library_held, held.songs, held.songs)
            held.sources > 0 ->
                words.plural(R.plurals.welcome_done_library_folders, held.sources, held.sources)
            else -> words.string(R.string.welcome_done_library_none)
        }

    fun accounts(words: Words, held: AccountsHeld): String =
        if (held.count == 0) words.string(R.string.welcome_accounts_none)
        else words.plural(R.plurals.welcome_done_accounts_kept, held.count, held.count)
}
