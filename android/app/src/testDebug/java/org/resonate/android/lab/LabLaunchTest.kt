package org.resonate.android.lab

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test
import org.resonate.android.StageRequest
import org.resonate.android.nativecore.LabScene as NativeLabScene

class LabLaunchTest {
    private val hebrew = NativeLabScene(name = "hebrew-rtl", language = "he", online = true)
    private val offline = NativeLabScene(name = "offline", language = "en", online = false)
    private val built = listOf(hebrew, offline)

    @Test
    fun anOrdinaryLaunchNeverListsTheScenes() {
        var listed = false

        val launch =
            LabLaunch.parse(StageRequest.Ordinary) {
                listed = true
                built
            }

        assertEquals(LabLaunch.Ordinary, launch)
        assertNull(launch.scene)
        assertFalse(listed)
    }

    @Test
    fun aNamedSceneIsStaged() {
        val launch = LabLaunch.parse(StageRequest.Asked("offline")) { built }

        assertEquals(LabLaunch.Staged(offline), launch)
        assertEquals(offline, launch.scene)
    }

    @Test
    fun surroundingWhitespaceIsTrimmedFromTheSceneName() {
        val launch = LabLaunch.parse(StageRequest.Asked("  hebrew-rtl  ")) { built }

        assertEquals(LabLaunch.Staged(hebrew), launch)
    }

    @Test
    fun aBlankOrMissingNameStagesNothingWithoutListingScenes() {
        var listed = false
        val scenes = {
            listed = true
            built
        }

        assertEquals(LabLaunch.Unnamed, LabLaunch.parse(StageRequest.Asked(null), scenes))
        assertEquals(LabLaunch.Unnamed, LabLaunch.parse(StageRequest.Asked(""), scenes))
        assertEquals(LabLaunch.Unnamed, LabLaunch.parse(StageRequest.Asked("   "), scenes))
        assertFalse(listed)
    }

    @Test
    fun anUnknownSceneStagesNothingAndNamesTheScenesThereAre() {
        val launch = LabLaunch.parse(StageRequest.Asked("hebrew")) { built }

        assertEquals(
            LabLaunch.Unknown(asked = "hebrew", offered = listOf("hebrew-rtl", "offline")),
            launch,
        )
        assertNull(launch.scene)
    }

    @Test
    fun aLibraryBuiltWithoutTheScenesStagesNothing() {
        val launch = LabLaunch.parse(StageRequest.Asked("offline")) { emptyList() }

        assertEquals(LabLaunch.NoScenesBuilt(asked = "offline"), launch)
        assertNull(launch.scene)
    }

    @Test
    fun aFreshFolderLeavesNothingAnEarlierSceneWrote() {
        val temporary = Files.createTempDirectory("resonate-lab-").toFile()
        try {
            val earlier = File(temporary, "lab/offline")
            earlier.mkdirs()
            File(earlier, "queue.json").writeText("kept")

            val fresh = LabLaunch.freshFolder(hebrew, temporary)

            assertEquals(File(temporary, "lab/hebrew-rtl"), fresh)
            assertFalse(earlier.exists())
            assertFalse(fresh.exists())
        } finally {
            temporary.deleteRecursively()
        }
    }
}
