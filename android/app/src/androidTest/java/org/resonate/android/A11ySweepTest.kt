package org.resonate.android

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.accessibility.disableAccessibilityChecks
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.tryPerformAccessibilityChecks
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.math.abs
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class A11ySweepTest {
    @get:Rule val rule = createAndroidComposeRule<MainActivity>()

    private val automation = InstrumentationRegistry.getInstrumentation().uiAutomation

    @Before
    fun checking() {
        rule.enableAccessibilityChecks()
    }

    @After
    fun restoringTheFontScale() {
        shell("settings put system font_scale 1.0")
    }

    @Test
    fun theRootScreensPassTheAccessibilityChecks() {
        ROOT_TABS.forEach { tab ->
            rule.onNodeWithTag(tab).performClick()
            rule.waitForIdle()
        }
    }

    @Test
    fun settingsAndAppearancePassTheAccessibilityChecks() {
        rule.onNodeWithContentDescription("Settings").performClick()
        rule.waitForIdle()
        rule.onNodeWithTag("settings-list").performScrollToNode(hasTestTag("setting-appearance"))
        passesTheChecks("settings-list")
        pressedWhereverItLies("setting-appearance")
        passesTheChecks("appearance-list")
        rule.onNodeWithTag("high-contrast").assertExists()
        rule.onNodeWithTag("pitch-black").assertExists()
    }

    private fun pressedIn(list: String, tag: String) {
        rule.onNodeWithTag(list).performScrollToNode(hasTestTag(tag))
        pressedWhereverItLies(tag)
    }

    private fun pressedWhereverItLies(tag: String) {
        rule.onNodeWithTag(tag).performSemanticsAction(SemanticsActions.OnClick)
        rule.waitForIdle()
    }

    private fun openSetting(tag: String) {
        rule.disableAccessibilityChecks()
        rule.onNodeWithContentDescription("Settings").performClick()
        rule.waitForIdle()
        pressedIn("settings-list", tag)
    }

    private fun openTheAppleMusicSignIn() {
        openSetting("setting-providers")
        pressedIn("providers-list", "ranked-apple-music")
    }

    private fun passesTheChecks(list: String) {
        rule.enableAccessibilityChecks()
        rule.onNodeWithTag(list).tryPerformAccessibilityChecks()
    }

    private fun nothingIsClippedOn(screen: String) {
        val clipped = clippedTexts()
        assertTrue("$screen clips text without an ellipsis: $clipped", clipped.isEmpty())
    }

    @Test
    fun whoASearchAsksPassesTheAccessibilityChecks() {
        openSetting("setting-searching")
        rule.onNodeWithTag("searched-musicbrainz").assertExists()
        rule.onNodeWithTag("search-no-more-musicbrainz").assertExists()
        passesTheChecks("searching-list")
    }

    @Test
    fun theAppleMusicSignInPassesTheAccessibilityChecks() {
        openTheAppleMusicSignIn()
        rule.onNodeWithTag("apple-music-apple-id").assertExists()
        rule.onNodeWithTag("apple-music-password").assertExists()
        passesTheChecks("apple-music-list")
    }

    @Test
    fun theLargestTextDoesNotClipWhoASearchAsks() {
        settingTheFontScale(LARGEST_FONT_SCALE)
        openSetting("setting-searching")
        nothingIsClippedOn("searching")
    }

    @Test
    fun theLargestTextDoesNotClipTheAppleMusicSignIn() {
        settingTheFontScale(LARGEST_FONT_SCALE)
        openTheAppleMusicSignIn()
        nothingIsClippedOn("apple-music")
    }

    @Test
    fun theLargestTextDoesNotClipAnyRootScreen() {
        settingTheFontScale(LARGEST_FONT_SCALE)
        ROOT_TABS.forEach { tab ->
            rule.onNodeWithTag(tab).performClick()
            rule.waitForIdle()
            nothingIsClippedOn(tab)
        }
    }

    @Test
    fun everyButtonOnARootScreenIsNamed() {
        ROOT_TABS.forEach { tab ->
            rule.onNodeWithTag(tab).performClick()
            rule.waitForIdle()
            val unnamed =
                rule
                    .onRoot()
                    .fetchSemanticsNode()
                    .allNodes()
                    .filter { it.config.contains(SemanticsActions.OnClick) }
                    .filterNot { it.config.contains(SemanticsProperties.HideFromAccessibility) }
                    .filter { it.isUnnamed() }
            assertTrue("$tab has unnamed controls: ${unnamed.map { it.id }}", unnamed.isEmpty())
        }
    }

    private fun clippedTexts(): List<String> =
        rule
            .onRoot()
            .fetchSemanticsNode()
            .allNodes()
            .filter { it.config.contains(SemanticsActions.GetTextLayoutResult) }
            .filter { node ->
                val results = mutableListOf<TextLayoutResult>()
                node.config
                    .getOrNull(SemanticsActions.GetTextLayoutResult)
                    ?.action
                    ?.invoke(results)
                results.any { it.isClipped() }
            }
            .map { node ->
                node.config.getOrNull(SemanticsProperties.Text).orEmpty().joinToString(" ") { it.text }
            }

    private fun SemanticsNode.isUnnamed(): Boolean {
        val described = config.getOrNull(SemanticsProperties.ContentDescription)
        val texted = config.getOrNull(SemanticsProperties.Text)
        return described.isNullOrEmpty() && texted.isNullOrEmpty() && children.none { !it.isUnnamed() }
    }

    private fun SemanticsNode.allNodes(): List<SemanticsNode> =
        listOf(this) + children.flatMap { it.allNodes() }

    private fun settingTheFontScale(scale: Float) {
        shell("settings put system font_scale $scale")
        rule.waitUntil(timeoutMillis = FONT_SCALE_APPLIED_WITHIN_MS) {
            abs(rule.activity.resources.configuration.fontScale - scale) < FONT_SCALE_TOLERANCE
        }
        rule.waitForIdle()
    }

    private fun shell(command: String) {
        automation.executeShellCommand(command).close()
    }

    private companion object {
        val ROOT_TABS = listOf("tab-home", "tab-library", "tab-search")
        const val LARGEST_FONT_SCALE = 2.0f
        const val FONT_SCALE_TOLERANCE = 0.01f
        const val FONT_SCALE_APPLIED_WITHIN_MS = 10_000L
    }
}
