package org.resonate.android.lab

import android.app.Application
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performScrollToKey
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
class HomeScenesTest(private val scene: String, private val shade: Shade) {
    @get:Rule val compose = createComposeRule()

    @Test
    fun theSceneDrawsAsItsReference() {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), scene)

        compose.setContent { Staged(staged, shade.dark) { HomeOnStage(staged) } }

        compose.onRoot().captureRoboImage(shotName("home", scene, shade))

        if (staged.library.isEmpty()) return

        compose.onNodeWithTag("home").performScrollToKey("artists-title")
        compose.onRoot().captureRoboImage(shotName("home-artists", scene, shade))

        compose.onNodeWithTag("home").performScrollToKey("listening-title")
        compose.onRoot().captureRoboImage(shotName("home-listening", scene, shade))
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0} {1}")
        fun shots() = shotsOf(listOf("empty", "hebrew-rtl", "long-titles", "huge-library"))
    }
}
