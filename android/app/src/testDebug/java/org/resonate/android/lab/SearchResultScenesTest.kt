package org.resonate.android.lab

import android.app.Application
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performScrollToKey
import com.github.takahirom.roborazzi.captureRoboImage
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.resonate.android.ui.search.LibraryScope
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], qualifiers = PHONE, application = Application::class)
class SearchResultScenesTest(private val scene: String, private val shade: Shade) {
    @get:Rule val compose = createComposeRule()

    @Test
    fun songsDrawAsTheirReference() = captureScope(LibraryScope.SONGS)

    @Test
    fun albumsDrawAsTheirReference() = captureScope(LibraryScope.ALBUMS)

    @Test
    fun artistsDrawAsTheirReference() = captureScope(LibraryScope.ARTISTS)

    @Test
    fun onlineResultsDrawAsTheirReference() {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), scene)
        compose.setContent { Staged(staged, shade.dark) { OnlineSearchOnStage(staged) } }

        compose.onNodeWithTag("library-results").performScrollToKey("online-header")
        val songs = compose.onAllNodesWithTag("online-song")
        songs[0].assertIsDisplayed()
        songs[1].assertIsDisplayed()
        compose.onNodeWithTag("online-album").assertIsDisplayed()
        compose.onNodeWithTag("online-artist").assertIsDisplayed()
        compose.onRoot().captureRoboImage(shotName("search-online", scene, shade))
    }

    private fun captureScope(scope: LibraryScope) {
        val staged = LabScene.read(RuntimeEnvironment.getApplication(), scene)
        val name = scope.name.lowercase()
        compose.setContent { Staged(staged, shade.dark) { SearchOnStage(staged, scope) } }

        compose.onNodeWithTag("search-scopes").performScrollToKey(scope.name)
        compose.onNodeWithTag("scope-$name").assertIsSelected().assertIsDisplayed()
        compose.onRoot().captureRoboImage(shotName("search-scope-$name", scene, shade))
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0} {1}")
        fun shots() = shotsOf(SEARCH_RESULT_SCENES)
    }
}
