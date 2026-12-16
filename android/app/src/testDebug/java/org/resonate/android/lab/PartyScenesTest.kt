package org.resonate.android.lab

import android.app.Application
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performSemanticsAction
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
class PartyScenesTest(private val scene: String, private val shade: Shade) {
    @get:Rule val compose = createComposeRule()

    @Test
    fun theSceneDrawsAsItsReference() {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), scene)

        compose.setContent { Staged(staged, shade.dark) { PartyOnStage(staged) } }

        compose.onRoot().captureRoboImage(shotName("party", scene, shade))

        if (staged.party != null) {
            compose.onNodeWithTag("party-list").performSemanticsAction(SemanticsActions.ScrollBy) {
                it(0f, TO_THE_END_PX)
            }
            compose.onRoot().captureRoboImage(shotName("party-end", scene, shade))
        }
    }

    companion object {
        private const val TO_THE_END_PX = 100_000f

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0} {1}")
        fun shots() = shotsOf(PARTY_SCENES)
    }
}
