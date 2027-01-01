package org.resonate.android.lab

import android.app.Application
import androidx.compose.runtime.Composable
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.resonate.android.ProviderAccountBook
import org.resonate.android.nativecore.RadioShelves
import org.resonate.android.nativecore.ServedSong
import org.resonate.android.nativecore.Station
import org.resonate.android.nativecore.StationKind
import org.resonate.android.nativecore.StationPage
import org.resonate.android.ui.library.Loaded
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.ui.server.RadioPage
import org.resonate.android.ui.server.RadioPresses
import org.resonate.android.ui.server.RadioState
import org.resonate.android.ui.server.StationPage
import org.resonate.android.ui.server.StationPresses
import org.resonate.android.ui.server.StationState
import org.resonate.android.ui.server.screen
import org.resonate.android.ui.settings.ProvidersPage
import org.resonate.android.ui.settings.ProvidersPresses
import org.resonate.android.ui.settings.ProvidersState
import org.resonate.android.ui.settings.SearchingPage
import org.resonate.android.ui.settings.SearchingPresses
import org.resonate.android.ui.settings.SearchingState
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = PHONE, application = Application::class)
class ServicePagesPressesTest {
    @get:Rule val compose = createComposeRule()

    private val scene by lazy { LabScene.read(RuntimeEnvironment.getApplication(), "playing-with-lyrics") }
    private val pressed = mutableListOf<String>()

    private fun stage(content: @Composable () -> Unit) =
        compose.setContent { Staged(scene, dark = false) { content() } }

    private fun actionsOn(tag: String): List<String> =
        compose
            .onNodeWithTag(tag)
            .fetchSemanticsNode()
            .config
            .getOrNull(SemanticsActions.CustomActions)
            .orEmpty()
            .map { it.label }

    private fun take(tag: String, action: String) =
        compose.runOnIdle {
            compose
                .onNodeWithTag(tag)
                .fetchSemanticsNode()
                .config[SemanticsActions.CustomActions]
                .first { it.label == action }
                .action()
        }

    private val searching =
        object : SearchingPresses by Unpressed {
            override fun moveSearched(source: String, onto: Int) {
                pressed += "$source onto $onto"
            }

            override fun searchNoMore(source: String) {
                pressed += "without $source"
            }

            override fun searchAlso(source: String) {
                pressed += "with $source"
            }

            override fun searchAsBuilt() {
                pressed += "as built"
            }
        }

    @Test
    fun whoASearchAsksIsReorderedWithoutDraggingAndAddedAndRemoved() {
        stage { SearchingPage(SearchingState(stagedRanking(scene).searched, null), searching) }

        assertEquals(
            listOf("Stop searching TIDAL", "Move TIDAL down"),
            actionsOn("searched-tidal"),
        )
        take("searched-musicbrainz", "Move MusicBrainz up")
        compose.onNodeWithTag("search-no-more-tidal").performClick()
        compose.onNodeWithTag("searching-list").performScrollToNode(hasTestTag("search-also-subsonic"))
        compose.onNodeWithTag("search-also-subsonic").performClick()
        compose.onNodeWithTag("searching-list").performScrollToNode(hasTestTag("search-as-built"))
        compose.onNodeWithTag("search-as-built").performClick()

        assertEquals(
            listOf("musicbrainz onto 1", "without tidal", "with subsonic", "as built"),
            pressed,
        )
    }

    @Test
    fun aProviderNotSetUpLeadsToItsSignInAndAnyIsMovedWithoutDragging() {
        val presses =
            object : ProvidersPresses by Unpressed {
                override fun open(screen: Screen) {
                    pressed += "opened ${(screen as Screen.ProviderAccount).provider}"
                }

                override fun moveProvider(scheme: String, onto: Int) {
                    pressed += "$scheme onto $onto"
                }
            }
        stage { ProvidersPage(ProvidersState(ProviderAccountBook(), true, true, stagedRanking(scene).providers), presses) }

        compose.onNodeWithTag("providers-list").performScrollToNode(hasTestTag("ranked-apple-music"))
        compose.onNodeWithTag("ranked-apple-music").performClick()
        take("ranked-apple-music", "Move Apple Music up")

        assertEquals(listOf("opened APPLE_MUSIC", "apple-music onto 0"), pressed)
    }

    @Test
    fun thePasswordIsReadAsOneAndNothingIsSentBeforeBothAreTyped() {
        stage { AppleMusicOnStage(AppleMusicShown.FORM) }

        compose
            .onNodeWithTag("apple-music-password")
            .assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.Password))
        compose.onNodeWithTag("apple-music-sign-in").assertIsNotEnabled()
    }

    @Test
    fun theCodeStepOffersATextAndACancelBesideItsCheck() {
        stage { AppleMusicOnStage(AppleMusicShown.CODE) }

        compose.onNodeWithTag("apple-music-verify").assertIsEnabled()
        compose.onNodeWithTag("apple-music-text").assertIsEnabled()
        compose.onNodeWithTag("apple-music-cancel").assertIsEnabled()
        compose.onNodeWithTag("apple-music-password").assertDoesNotExist()
    }

    private val radio =
        object : RadioPresses by Unpressed {
            override fun retryRadio() {
                pressed += "again"
            }

            override fun openStation(station: Station) {
                pressed += station.name
            }
        }

    @Test
    fun aRadioThatCannotBeReachedIsAskedAgain() {
        stage { RadioPage(RadioState("Apple Music", Loaded.Failed), radio) }

        compose.onNodeWithText("Try again").performClick()

        assertEquals(listOf("again"), pressed)
    }

    @Test
    fun aRadioWithNothingToPlaySaysSoAndOneStillLoadingSaysNothing() {
        val nothing = RadioShelves(emptyList(), emptyList(), emptyList())
        stage { RadioPage(RadioState("Apple Music", Loaded.Ready(nothing)), radio) }

        compose.onNodeWithText("Apple Music", substring = true).assertExists()
        compose.onNodeWithTag("radio-page").assertDoesNotExist()
    }

    @Test
    fun aRadioStillLoadingShowsNoShelfAndNoFailure() {
        stage { RadioPage(RadioState("Apple Music", Loaded.Loading), radio) }

        compose.onNodeWithTag("radio-page").assertDoesNotExist()
        compose.onNodeWithText("Try again").assertDoesNotExist()
    }

    @Test
    fun aCoverOnAShelfOpensItsStation() {
        val shelves = requireNotNull(scene.services).radio.shelves
        stage { RadioPage(RadioState("Apple Music", Loaded.Ready(shelves)), radio) }

        compose.onAllNodesWithTag("station")[0].performClick()

        assertEquals(listOf(shelves.live.first().name), pressed)
    }

    private fun stagePage(page: StationPage, plays: Boolean) {
        val presses =
            object : StationPresses by Unpressed {
                override fun playStation(uri: String, songs: List<ServedSong>, index: Int) {
                    pressed += "$uri from $index"
                }
            }
        stage { StationPage(StationState(page.station.screen(), Loaded.Ready(page), plays), presses) }
    }

    private fun staged(kind: StationKind) =
        requireNotNull(scene.services).radio.pages.first { it.kind == kind }

    @Test
    fun aLiveStationSaysItIsLiveAndPlays() {
        val page = staged(StationKind.LIVE)
        stagePage(page, plays = true)

        compose.onNodeWithTag("live-mark").assertExists()
        compose.onNodeWithTag("play-station").performClick()

        assertEquals(listOf("${page.station.uri} from 0"), pressed)
    }

    @Test
    fun aStationOfAServiceToldNotToPlayOffersNoPlay() {
        stagePage(staged(StationKind.OF_SONGS), plays = false)

        compose.onNodeWithTag("live-mark").assertDoesNotExist()
        compose.onNodeWithTag("play-station").assertDoesNotExist()
    }

    private val scrubs =
        SemanticsMatcher("sets a place in the song") { node ->
            val said = node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty()
            SemanticsActions.SetProgress in node.config && said.any { it == SEEK_BAR }
        }

    @Test
    fun aLiveSongHasAMarkWhereASongHasItsSeekBar() {
        stage { LivePlayerOnStage(scene) }

        compose.onNodeWithTag("live-mark", useUnmergedTree = true).assertExists()
        compose.onNode(scrubs).assertDoesNotExist()
    }

    @Test
    fun aSongThatCanBeSoughtKeepsItsSeekBar() {
        stage { NowPlayingOnStage(scene) }

        compose.onNodeWithTag("live-mark", useUnmergedTree = true).assertDoesNotExist()
        compose.onNode(scrubs).assertExists()
    }

    @Test
    fun everyServiceNotReachedIsNamed() {
        stage { SearchBeyondOnStage(scene, BeyondShown.UNREACHED) }

        listOf("TIDAL can’t be reached", "Apple Music can’t be reached").forEach { said ->
            compose.onNodeWithTag("library-results").performScrollToNode(hasText(said))
            compose.onNodeWithText(said).assertExists()
        }
    }

    @Test
    fun whoIsBeingAskedIsNamedWhileItIsAwaited() {
        stage { SearchBeyondOnStage(scene, BeyondShown.ASKING) }

        compose.onNodeWithTag("library-results").performScrollToNode(hasTestTag("online-waiting"))
        compose.onNodeWithText("Apple Music", substring = true).assertExists()
    }
}

private const val SEEK_BAR = "Song progress"
