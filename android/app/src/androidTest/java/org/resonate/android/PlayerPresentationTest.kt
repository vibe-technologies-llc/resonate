package org.resonate.android

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTouchWidthIsEqualTo
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.resonate.android.lab.LabScene
import org.resonate.android.lab.MiniPlayerOnStage
import org.resonate.android.lab.NowPlayingOnStage
import org.resonate.android.lab.Staged
import org.resonate.android.lab.Unpressed
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.components.LocalSheets
import org.resonate.android.ui.components.Sheets
import org.resonate.android.ui.components.StatusNotice
import org.resonate.android.ui.player.NowPlayingState
import org.resonate.android.ui.player.PlayerActions
import org.resonate.android.ui.player.QueueSheetBody
import org.resonate.android.ui.player.QueueView

@RunWith(AndroidJUnit4::class)
class PlayerPresentationTest {
    @get:Rule val rule = createComposeRule()

    private val resonate =
        (InstrumentationRegistry.getInstrumentation().targetContext.applicationContext
                as ResonateApplication)
            .resonate

    @After
    fun dismissTheNotice() {
        resonate.library.dismissStatus()
    }

    @Test
    fun aDeviceNoticeWrapsAndTimesOut() {
        resonate.library.notice(DEVICE_NOTICE)
        rule.setContent {
            CompositionLocalProvider(LocalResonate provides resonate) {
                MaterialTheme { Box(Modifier.width(280.dp)) { StatusNotice() } }
            }
        }
        val layout = layoutOf(DEVICE_NOTICE)
        assertTrue(layout.lineCount > 1)
        assertFalse(layout.hasVisualOverflow)
        rule.onNodeWithContentDescription("Dismiss").assertIsDisplayed()
        rule.waitUntil(timeoutMillis = 10_000) { resonate.library.status.value == null }
        rule.waitForIdle()
        rule.onNodeWithText(DEVICE_NOTICE).assertDoesNotExist()
    }

    @Test
    fun aDeviceNoticeCanBeDismissedBeforeItTimesOut() {
        resonate.library.notice(DEVICE_NOTICE)
        rule.setContent {
            CompositionLocalProvider(LocalResonate provides resonate) {
                MaterialTheme { StatusNotice() }
            }
        }
        rule.onNodeWithContentDescription("Dismiss").performClick()
        rule.onNodeWithText(DEVICE_NOTICE).assertDoesNotExist()
    }

    @Test
    fun aStatusSetWhileTheQueueSheetIsUpShowsInTheSheetAndGoesWhenDismissed() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val scene = LabScene.read(context, "long-titles")
        val queue = requireNotNull(scene.queue)
        val view =
            QueueView(
                history = emptyList(),
                current = queue.current,
                upNext = queue.tracks.drop(1),
                handoffs = emptyList(),
                first = 0,
                total = queue.tracks.size,
            )
        val lapsed = context.getString(R.string.queue_undo_lapsed)
        rule.setContent {
            CompositionLocalProvider(
                LocalResonate provides resonate,
                LocalSheets provides remember { Sheets(SnackbarHostState()) },
            ) {
                MaterialTheme {
                    val queueSheetShown by resonate.library.queueSheetOpen.collectAsStateWithLifecycle()
                    Box(Modifier.fillMaxSize()) {
                        if (!queueSheetShown) StatusNotice()
                        QueueSheetBody(queue = view, presses = Unpressed, modifier = Modifier.fillMaxSize())
                    }
                }
            }
        }
        rule.waitForIdle()
        assertTrue(resonate.library.queueSheetOpen.value)
        resonate.library.notice(R.string.queue_undo_lapsed)
        rule.waitForIdle()
        rule.onNodeWithText(lapsed).assertIsDisplayed()
        rule.onNodeWithContentDescription("Dismiss").performClick()
        rule.waitForIdle()
        rule.onNodeWithText(lapsed).assertDoesNotExist()
        assertNull(resonate.library.status.value)
    }

    @Test
    fun theLastPlayerActionRemainsReachableInAShortWindow() {
        val scene =
            LabScene.read(InstrumentationRegistry.getInstrumentation().targetContext, "long-titles")
        var scale by mutableStateOf(1f)
        rule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(1f, scale)) {
                Staged(scene, dark = false) {
                    Box(
                        Modifier.size(640.dp, 360.dp).consumeWindowInsets(WindowInsets.safeDrawing)
                    ) {
                        NowPlayingOnStage(scene)
                    }
                }
            }
        }
        rule.onNodeWithTag("play-pause").assertIsDisplayed()
        rule.onNodeWithTag("player-zones").performScrollTo().assertIsDisplayed()
        rule.runOnIdle { scale = 2f }
        rule.onNodeWithTag("play-pause").assertIsDisplayed()
        rule.onNodeWithTag("player-zones").performScrollTo().assertIsDisplayed()
    }

    @Test
    fun theMiniPlayerKeepsOneLinePerNameAtLargeText() {
        val scene =
            LabScene.read(InstrumentationRegistry.getInstrumentation().targetContext, "long-titles")
        val track = requireNotNull(scene.queue?.current)
        rule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2f)) {
                Staged(scene, dark = false) {
                    Box(Modifier.width(360.dp)) { MiniPlayerOnStage(scene) }
                }
            }
        }
        for (name in listOf(track.title, track.artist)) {
            val layout = layoutOf(name)
            assertTrue(layout.lineCount == 1 && layout.isLineEllipsized(0))
        }
    }

    @Test
    fun everyPeerKeepsItsTargetAtNarrowWidthsAndLargeText() {
        val state =
            NowPlayingState(
                playing = null,
                next = null,
                appearance = Appearance(),
                sleepRemainingMs = null,
                zoneShown = null,
                favouriteAllowed = false,
            )
        var fontScale by mutableStateOf(1f)
        rule.setContent {
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, fontScale)
            ) {
                MaterialTheme {
                    Box(Modifier.width(280.dp)) {
                        PlayerActions(state, Unpressed, lyricsShown = false, onLyrics = {})
                    }
                }
            }
        }
        for (scale in listOf(1f, 1.3f, 2f)) {
            rule.runOnIdle { fontScale = scale }
            for (label in listOf("Lyrics", "Queue", "Zones")) {
                rule.onNodeWithContentDescription(label).assertIsDisplayed().assertTouchWidthIsEqualTo(48.dp)
            }
        }
    }

    private fun layoutOf(text: String): TextLayoutResult {
        val layouts = mutableListOf<TextLayoutResult>()
        rule.onNodeWithText(text, useUnmergedTree = true).performSemanticsAction(
            SemanticsActions.GetTextLayoutResult
        ) {
            it(layouts)
        }
        return layouts.single()
    }

    private companion object {
        const val DEVICE_NOTICE = "The audio device stopped playing — playing on once one is there"
    }
}
