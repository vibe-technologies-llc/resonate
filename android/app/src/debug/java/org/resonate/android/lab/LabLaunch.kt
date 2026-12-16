package org.resonate.android.lab

import java.io.File
import org.resonate.android.StageRequest
import org.resonate.android.nativecore.LabScene as NativeLabScene

sealed interface LabLaunch {
    val scene: NativeLabScene?
        get() = null

    data object Ordinary : LabLaunch

    data class Staged(override val scene: NativeLabScene) : LabLaunch

    data object Unnamed : LabLaunch

    data class NoScenesBuilt(val asked: String) : LabLaunch

    data class Unknown(val asked: String, val offered: List<String>) : LabLaunch

    companion object {
        const val EXTRA = "lab"
        const val FOLDER_NAME = "lab"

        fun parse(request: StageRequest, scenes: () -> List<NativeLabScene>): LabLaunch {
            if (request !is StageRequest.Asked) return Ordinary
            val asked = request.name?.trim().orEmpty()
            if (asked.isEmpty()) return Unnamed
            val built = scenes()
            if (built.isEmpty()) return NoScenesBuilt(asked)
            val found = built.firstOrNull { it.name == asked }
            return if (found != null) Staged(found) else Unknown(asked, built.map { it.name })
        }

        fun freshFolder(scene: NativeLabScene, under: File): File {
            val lab = File(under, FOLDER_NAME)
            if (lab.exists() && !lab.deleteRecursively()) {
                error("Could not clear $lab")
            }
            return File(lab, scene.name)
        }
    }
}
