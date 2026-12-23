package org.resonate.android

import android.app.Application
import android.content.Context
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = Application::class)
class AppearanceStoreTest {
    private val storage =
        RuntimeEnvironment.getApplication().getSharedPreferences("appearance", Context.MODE_PRIVATE)

    private fun reopened() = AppearanceStore(storage).appearance.value.accent

    @Test
    fun nothing_chosen_wears_mauve() {
        assertEquals(Accent.MAUVE, reopened())
    }

    @Test
    fun the_wallpaper_once_chosen_is_kept_apart_from_nothing_chosen() {
        AppearanceStore(storage).chooseAccent(null)

        assertNull(reopened())
    }

    @Test
    fun an_accent_chosen_is_kept_and_one_no_longer_known_falls_to_mauve() {
        AppearanceStore(storage).chooseAccent(Accent.TEAL)
        assertEquals(Accent.TEAL, reopened())

        storage.edit().putString("accent", "CHARTREUSE").apply()
        assertEquals(Accent.MAUVE, reopened())
    }
}
