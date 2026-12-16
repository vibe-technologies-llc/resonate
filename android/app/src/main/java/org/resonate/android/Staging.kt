package org.resonate.android

import android.content.Context
import android.content.Intent
import androidx.compose.runtime.Composable
import org.resonate.android.nativecore.LabScene
import org.resonate.android.nativecore.MobilePlayer

data class StagedPlayer(val player: MobilePlayer, val scene: LabScene)

sealed interface StageRequest {
    data object Ordinary : StageRequest

    data class Asked(val name: String?) : StageRequest
}

interface Staging {
    fun asked(intent: Intent): StageRequest = StageRequest.Ordinary

    fun open(context: Context, request: StageRequest): StagedPlayer? = null

    @Composable
    fun Present(scene: LabScene?, content: @Composable () -> Unit) {
        content()
    }
}
