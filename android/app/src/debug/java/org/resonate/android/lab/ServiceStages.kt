package org.resonate.android.lab

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import org.resonate.android.AppleMusicCodeSent
import org.resonate.android.AppleMusicSigning
import org.resonate.android.AppleMusicStep
import org.resonate.android.Appearance
import org.resonate.android.ProviderAccountBook
import org.resonate.android.RankedServices
import org.resonate.android.nativecore.SearchAnswers
import org.resonate.android.nativecore.SearchPlace
import org.resonate.android.nativecore.SearchStanding
import org.resonate.android.nativecore.ServedService
import org.resonate.android.nativecore.ServiceBackend
import org.resonate.android.nativecore.StationKind
import org.resonate.android.nativecore.Track
import org.resonate.android.nativecore.Transport
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.player.MiniPlayerCapsule
import org.resonate.android.ui.player.MiniPlayerState
import org.resonate.android.ui.player.NowPlayingScreen
import org.resonate.android.ui.player.NowPlayingState
import org.resonate.android.ui.player.PlayerExpansion
import org.resonate.android.ui.search.Beyond
import org.resonate.android.ui.server.RadioPage
import org.resonate.android.ui.server.RadioState
import org.resonate.android.ui.server.StationPage
import org.resonate.android.ui.server.StationState
import org.resonate.android.ui.server.screen
import org.resonate.android.ui.settings.AppleMusicPage
import org.resonate.android.ui.settings.AppleMusicState
import org.resonate.android.ui.settings.AppleMusicTyped
import org.resonate.android.ui.settings.SearchingPage
import org.resonate.android.ui.settings.SearchingState
import org.resonate.android.ui.welcome.WelcomeStep

val SERVICE_SCENES = listOf("playing-with-lyrics", "hebrew-rtl", "long-titles")

internal fun stagedAppleMusic() =
    ServedService(
        "apple-music",
        "Apple Music",
        favourites = false,
        plays = true,
        downloads = true,
        radio = true,
    )

internal fun stagedRanking(scene: LabScene): RankedServices =
    scene.services?.ranked
        ?: RankedServices(
            listOf("tidal" to "TIDAL", "apple-music" to "Apple Music", "subsonic" to "Subsonic").map {
                (scheme, title) ->
                ServiceBackend(
                    scheme,
                    title,
                    offersStream = true,
                    offersDownload = true,
                    stream = true,
                    download = true,
                    setUp = false,
                )
            },
            listOf(SearchPlace("musicbrainz", "MusicBrainz", 0u, SearchAnswers.READY)),
        )

@Composable
fun SearchingOnStage(scene: LabScene) =
    SearchingPage(SearchingState(stagedRanking(scene).searched, ProviderAccountBook()), Unpressed)

enum class AppleMusicShown {
    FORM,
    REFUSED,
    CODE,
    SIGNED_IN,
}

@Composable
fun AppleMusicOnStage(shown: AppleMusicShown) =
    AppleMusicPage(
        when (shown) {
            AppleMusicShown.FORM -> AppleMusicState(AppleMusicSigning(), AppleMusicTyped(), online = true)
            AppleMusicShown.REFUSED ->
                AppleMusicState(
                    AppleMusicSigning(
                        AppleMusicStep.Code(AppleMusicCodeSent.ToOwnDevices),
                        refusal = "That code is wrong or has lapsed",
                    ),
                    AppleMusicTyped(),
                    online = true,
                )
            AppleMusicShown.CODE ->
                AppleMusicState(
                    AppleMusicSigning(AppleMusicStep.Code(AppleMusicCodeSent.Texted("+• (•••) •••-••42"))),
                    AppleMusicTyped(code = "123456"),
                    online = true,
                )
            AppleMusicShown.SIGNED_IN ->
                AppleMusicState(AppleMusicSigning(signedIn = true), AppleMusicTyped(), online = true)
        },
        Unpressed,
    )

@Composable
fun RadioOnStage(scene: LabScene) {
    val radio = requireNotNull(scene.services).radio
    RadioPage(RadioState("Apple Music", Loaded.Ready(radio.shelves)), Unpressed)
}

@Composable
fun RadioUnreachedOnStage() =
    RadioPage(RadioState("Apple Music", Loaded.Failed), Unpressed)

@Composable
fun StationOnStage(scene: LabScene, kind: StationKind) {
    val page = requireNotNull(scene.services).radio.pages.first { it.kind == kind }
    StationPage(StationState(page.station.screen(), Loaded.Ready(page), plays = true), Unpressed)
}

enum class BeyondShown {
    ASKING,
    ANSWERED,
    UNREACHED,
    NOBODY,
}

@Composable
fun SearchBeyondOnStage(scene: LabScene, shown: BeyondShown) {
    val beyond = requireNotNull(scene.services).searchBeyond
    SearchOnStage(
        scene,
        beyond =
            when (shown) {
                BeyondShown.ASKING -> Beyond.Found(beyond.steps.first())
                BeyondShown.ANSWERED -> Beyond.Found(beyond.steps.last())
                BeyondShown.UNREACHED ->
                    Beyond.Found(
                        beyond.steps.first().copy(
                            standing = SearchStanding.REFUSED,
                            asking = null,
                            unreached = listOf(beyond.asking, beyond.steps.last().answeredBy),
                        )
                    )
                BeyondShown.NOBODY -> Beyond.Nobody
            },
    )
}

private fun stagedChannel(scene: LabScene): Track {
    val page = requireNotNull(scene.services).radio.pages.first { it.kind == StationKind.LIVE }
    return requireNotNull(scene.queue?.current)
        .copy(
            id = 0uL,
            uri = page.station.uri,
            title = page.station.name,
            artist = page.station.tagline.orEmpty(),
            album = "",
            durationMs = 0uL,
            favourite = false,
            live = true,
        )
}

@Composable
fun LivePlayerOnStage(scene: LabScene, paused: Boolean = false) {
    val track = stagedChannel(scene)
    val scope = rememberCoroutineScope()
    val expansion = remember(scope) { PlayerExpansion(scope, opened = true) }
    val playing = playingOf(requireNotNull(scene.queue), track)
    NowPlayingScreen(
        NowPlayingState(
            playing =
                playing.copy(
                    transport = if (paused) Transport.STOPPED else Transport.PLAYING,
                    live = true,
                    seekable = false,
                ),
            next = null,
            appearance = Appearance(),
            sleepRemainingMs = null,
            zoneShown = null,
            favouriteAllowed = false,
        ),
        position = remember { mutableLongStateOf(83_000L) },
        presses = Unpressed,
        expansion = expansion,
        lyrics = { _, _ -> },
        servedDownload = {},
        sheetsOver = {},
    )
}

@Composable
fun LiveMiniPlayerOnStage(scene: LabScene) {
    Box(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface),
        contentAlignment = Alignment.BottomCenter,
    ) {
        MiniPlayerCapsule(
            MiniPlayerState(stagedChannel(scene), active = true, durationMs = 0L, showProgress = false),
            remember { mutableLongStateOf(0L) },
            Unpressed,
        )
    }
}

enum class ServicePage(
    val shot: String,
    val draw: @Composable (LabScene) -> Unit,
    val from: String? = null,
) {
    PROVIDERS("providers-ranked", { ProvidersOnStage(it) }),
    SEARCHING("searching", { SearchingOnStage(it) }),
    APPLE_MUSIC("apple-music", { AppleMusicOnStage(AppleMusicShown.FORM) }),
    APPLE_MUSIC_CODE("apple-music-code", { AppleMusicOnStage(AppleMusicShown.CODE) }),
    APPLE_MUSIC_REFUSED("apple-music-refused", { AppleMusicOnStage(AppleMusicShown.REFUSED) }),
    APPLE_MUSIC_SIGNED_IN("apple-music-signed-in", { AppleMusicOnStage(AppleMusicShown.SIGNED_IN) }),
    SEARCH_ASKING("search-beyond-asking", { SearchBeyondOnStage(it, BeyondShown.ASKING) }, from = "online-header"),
    SEARCH_ANSWERED("search-beyond", { SearchBeyondOnStage(it, BeyondShown.ANSWERED) }, from = "online-header"),
    SEARCH_UNREACHED("search-beyond-unreached", { SearchBeyondOnStage(it, BeyondShown.UNREACHED) }, from = "online-header"),
    SEARCH_NOBODY("search-beyond-nobody", { SearchBeyondOnStage(it, BeyondShown.NOBODY) }, from = "online-header"),
    RADIO("radio", { RadioOnStage(it) }),
    RADIO_UNREACHED("radio-unreached", { RadioUnreachedOnStage() }),
    STATION_OF_SONGS("station", { StationOnStage(it, StationKind.OF_SONGS) }),
    STATION_LIVE("station-live", { StationOnStage(it, StationKind.LIVE) }),
    LIVE_PLAYER("live-player", { LivePlayerOnStage(it) }),
    LIVE_PLAYER_PAUSED("live-player-paused", { LivePlayerOnStage(it, paused = true) }),
    LIVE_MINI_PLAYER("live-mini-player", { LiveMiniPlayerOnStage(it) }),
    WELCOME_ACCOUNTS("welcome-accounts", { WelcomeOnStage(it, WelcomeStep.ACCOUNTS) }),
    WELCOME_SERVICE("welcome-service", { WelcomeOnStage(it, WelcomeStep.SERVICE) }),
}
