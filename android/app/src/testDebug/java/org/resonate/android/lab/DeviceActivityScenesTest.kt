package org.resonate.android.lab

import android.app.Application
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToKey
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.resonate.android.R
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = PHONE, application = Application::class)
class DeviceActivityScenesTest(private val scene: String, private val shade: Shade) {
    @get:Rule val compose = createComposeRule()

    private val context get() = RuntimeEnvironment.getApplication()

    @Test
    fun theHostShowsTheInvitation() {
        val staged = LabScene.read(context, scene)
        compose.setContent { Staged(staged, shade.dark) { PartyHostOnStage(staged) } }

        compose.onNodeWithTag("party-link").assertIsDisplayed()
        compose.onNodeWithTag("party-qr").assertIsDisplayed()
        capture("party-host")
    }

    @Test
    fun theHostShowsTheGuestControlsAndRequests() {
        val staged = LabScene.read(context, scene)
        val spoken = context.speaking(staged.language)
        compose.setContent { Staged(staged, shade.dark) { PartyHostOnStage(staged) } }

        compose.onNodeWithTag("party-leave").performScrollTo()
        compose.onNodeWithTag("party-hand-over").assertIsDisplayed()
        compose.onNodeWithTag("party-remove").assertIsDisplayed()
        compose.onNodeWithTag("party-handing").assertIsDisplayed()
        compose.onNodeWithTag("party-request").assertIsDisplayed()
        compose.onNodeWithText(spoken.getString(R.string.party_pass)).assertIsDisplayed()
        compose.onNodeWithText(spoken.getString(R.string.party_play_next)).assertIsDisplayed()
        capture("party-requests")
    }

    @Test
    fun homeShowsNewReleasesDevicesAndHandoffs() {
        val staged = LabScene.read(context, scene)
        val spoken = context.speaking(staged.language)
        compose.setContent { Staged(staged, shade.dark) { HomeOnStage(staged, withReleasesAndDevices = true) } }

        val home = compose.onNodeWithTag("home")
        home.performScrollToKey("new-releases-title")
        compose.onNodeWithTag("new-release").assertIsDisplayed()
        compose.onNodeWithTag("want-new-release").assertIsDisplayed()
        compose.onNodeWithTag("dismiss-new-release").assertIsDisplayed()
        capture("home-new-releases")

        home.performScrollToKey("together-title")
        compose.onNodeWithTag("home-device").assertIsDisplayed()
        compose.onNodeWithText(spoken.resources.getQuantityString(R.plurals.queue_handoff_songs_playing, 4, 4))
            .assertIsDisplayed()
        capture("home-devices")
    }

    @Test
    fun scanningAndSyncingDrawTogether() {
        val staged = LabScene.read(context, scene)
        val spoken = context.speaking(staged.language)
        compose.mainClock.autoAdvance = false
        compose.setContent { Staged(staged, shade.dark) { ScanAndSyncOnStage(staged) } }
        compose.mainClock.advanceTimeBy(INDETERMINATE_FRAME_MS)

        val indeterminate =
            SemanticsMatcher.expectValue(SemanticsProperties.ProgressBarRangeInfo, ProgressBarRangeInfo.Indeterminate)
        compose.onNodeWithContentDescription(spoken.getString(R.string.banner_reading_folder))
            .assertIsDisplayed()
            .assert(indeterminate)
        compose.onNodeWithContentDescription(spoken.getString(R.string.banner_syncing))
            .assertIsDisplayed()
            .assert(indeterminate)
        capture("banners-scan-sync")
    }

    @Test
    fun fetchingDrawsItsProgress() {
        val staged = LabScene.read(context, scene)
        val spoken = context.speaking(staged.language)
        compose.setContent { Staged(staged, shade.dark) { FetchingOnStage(staged) } }

        compose.onNodeWithContentDescription(spoken.getString(R.string.banner_fetching))
            .assertIsDisplayed()
            .assert(
                SemanticsMatcher.expectValue(
                    SemanticsProperties.ProgressBarRangeInfo,
                    ProgressBarRangeInfo(0.6f, 0f..1f),
                ),
            )
        capture("banners-fetching")
    }

    private fun capture(screen: String) {
        compose.onRoot().captureRoboImage(shotName(screen, scene, shade))
    }

    companion object {
        private const val INDETERMINATE_FRAME_MS = 600L

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0} {1}")
        fun shots() = shotsOf(DEVICE_ACTIVITY_SCENES)
    }
}
