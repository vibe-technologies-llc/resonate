package org.resonate.android.lab

import android.app.Application
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = PHONE, application = Application::class)
class LyricsScenesTest(private val scene: String, private val shade: Shade) {
    @get:Rule val compose = createComposeRule()

    @Test
    fun theSceneDrawsAsItsReference() {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), scene)

        compose.setContent { Staged(staged, shade.dark) { NowPlayingOnStage(staged, showLyrics = true) } }

        compose.onNode(
            hasAnyAncestor(hasTestTag("lyric-lines")) and
                SemanticsMatcher.keyIsDefined(SemanticsProperties.StateDescription)
        ).assertIsDisplayed()
        compose.onRoot().captureRoboImage(shotName("lyrics", scene, shade))
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0} {1}")
        fun shots() = shotsOf(LyricsSceneNames().values.toList())
    }
}
