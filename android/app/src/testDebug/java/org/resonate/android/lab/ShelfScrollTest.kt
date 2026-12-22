package org.resonate.android.lab

import android.app.Application
import androidx.compose.runtime.Composable
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

private const val SMALL_PHONE = "w320dp-h640dp-normal-long-notround-any-mdpi-keyshidden-nonav"

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = SMALL_PHONE, application = Application::class)
class ShelfScrollTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun theSongsShelfFollowsADrag() = followsADrag("songs") { LibraryOnStage(it) }

    @Test
    fun theAlbumsShelfFollowsADrag() = followsADrag("albums") { AlbumsOnStage(it) }

    @Test
    fun theArtistsShelfFollowsADrag() = followsADrag("artists") { ArtistsOnStage(it) }

    @Test
    fun thePlaylistsShelfFollowsADrag() = followsADrag("playlists") { PlaylistsOnStage(it) }

    private fun followsADrag(shelf: String, shown: @Composable (LabScene) -> Unit) {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), "huge-library")
        compose.setContent { Staged(staged, dark = false) { shown(staged) } }

        val rows = compose.onNodeWithTag(shelf)
        rows.performTouchInput { swipeUp(startY = height * 0.8f, endY = height * 0.3f) }

        val moved = rows.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value()
        assertTrue("$shelf stood at $moved after a drag", moved > 0f)
    }
}
