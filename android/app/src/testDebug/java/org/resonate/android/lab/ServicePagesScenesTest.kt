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

private const val LANDSCAPE = "w760dp-h360dp-normal-long-notround-land-hdpi-keyshidden-nonav"
private const val LARGE_TEXT = 2f
private const val LATIN = "playing-with-lyrics"
private const val HEBREW = "hebrew-rtl"

@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = PHONE, application = Application::class)
class ServicePagesScenesTest(private val page: ServicePage, private val scene: String) {
    @get:Rule val compose = createComposeRule()

    private fun shoot(variant: String, shade: Shade) {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), scene)

        compose.setContent { Staged(staged, shade.dark) { page.draw(staged) } }
        page.from?.let { compose.onNodeWithTag("library-results").performScrollToKey(it) }

        compose.onRoot().captureRoboImage(shotName(page.shot + variant, scene, shade))
    }

    @Test
    fun theSceneDrawsAsItsReference() = shoot("", if (scene == LATIN) Shade.LIGHT else Shade.DARK)

    @Test
    fun theSceneDrawsInLargeTextAsItsReference() {
        RuntimeEnvironment.setFontScale(LARGE_TEXT)

        shoot("-large", Shade.LIGHT)
    }

    @Test
    fun theSceneDrawsInLandscapeAsItsReference() {
        RuntimeEnvironment.setQualifiers(LANDSCAPE)

        shoot("-landscape", Shade.DARK)
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0} {1}")
        fun pages(): List<Array<Any>> =
            ServicePage.entries.flatMap { page -> listOf(LATIN, HEBREW).map { arrayOf(page, it) } }
    }
}
