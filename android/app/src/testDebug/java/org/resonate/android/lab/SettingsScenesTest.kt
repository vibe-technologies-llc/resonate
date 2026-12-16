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
class SettingsScenesTest(private val scene: String, private val shade: Shade) {
    @get:Rule val compose = createComposeRule()

    @Test
    fun theSceneDrawsAsItsReference() {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), scene)

        compose.setContent { Staged(staged, shade.dark) { SettingsOnStage(staged) } }

        compose.onRoot().captureRoboImage(shotName("settings", scene, shade))

        compose.onNodeWithTag("settings-list").performScrollToKey("VERSION")
        compose.onRoot().captureRoboImage(shotName("settings-end", scene, shade))
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0} {1}")
        fun shots() = shotsOf(SETTINGS_SCENES)
    }
}
