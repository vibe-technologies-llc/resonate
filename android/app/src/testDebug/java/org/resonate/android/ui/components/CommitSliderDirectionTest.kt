package org.resonate.android.ui.components

import android.app.Application
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], application = Application::class)
class CommitSliderDirectionTest {
    @get:Rule val compose = createComposeRule()

    private val filled = Color.Red
    private val unfilled = Color.Blue

    @Test
    fun aThinTrackFillsFromTheLeftWhereTheLayoutRunsLeftToRight() {
        assertEquals(filled to unfilled, coloursAtBothEndsOfAQuarterSet(LayoutDirection.Ltr))
    }

    @Test
    fun aThinTrackFillsFromTheThumbsEndWhereTheLayoutRunsRightToLeft() {
        assertEquals(unfilled to filled, coloursAtBothEndsOfAQuarterSet(LayoutDirection.Rtl))
    }

    private fun coloursAtBothEndsOfAQuarterSet(direction: LayoutDirection): Pair<Color, Color> {
        compose.setContent {
            CompositionLocalProvider(LocalLayoutDirection provides direction) {
                MaterialTheme(lightColorScheme(primary = filled, outline = unfilled)) {
                    CommitSlider(
                        value = 0.25f,
                        onCommit = {},
                        trackHeight = 4.dp,
                        modifier = Modifier.width(300.dp).testTag("slider"),
                    )
                }
            }
        }

        val pixels = compose.onNodeWithTag("slider").captureToImage().toPixelMap()
        val middle = pixels.height / 2

        return pixels[pixels.width / 10, middle] to pixels[pixels.width * 9 / 10, middle]
    }
}
