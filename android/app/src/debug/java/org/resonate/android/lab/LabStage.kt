package org.resonate.android.lab

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.os.LocaleList
import android.util.Log
import android.view.View
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.unit.LayoutDirection
import java.util.Locale
import org.resonate.android.StageRequest
import org.resonate.android.StagedPlayer
import org.resonate.android.Staging
import org.resonate.android.nativecore.LabScene as NativeLabScene
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.labScenes

private const val TAG = "ResonateLab"

object LabStage : Staging {
    override fun asked(intent: Intent): StageRequest =
        if (intent.hasExtra(LabLaunch.EXTRA)) {
            StageRequest.Asked(intent.getStringExtra(LabLaunch.EXTRA))
        } else {
            StageRequest.Ordinary
        }

    override fun open(context: Context, request: StageRequest): StagedPlayer? =
        when (val launch = LabLaunch.parse(request, ::labScenes)) {
            LabLaunch.Ordinary -> null
            LabLaunch.Unnamed -> {
                Log.e(TAG, "lab extra names no scene, so the library opens as it is")
                null
            }
            is LabLaunch.NoScenesBuilt -> {
                Log.e(
                    TAG,
                    "lab extra ${launch.asked} asks for a scene, but the native library was built without the lab's; build it with build-native.py --lab",
                )
                null
            }
            is LabLaunch.Unknown -> {
                Log.e(
                    TAG,
                    "lab extra ${launch.asked} names no scene; the scenes are ${launch.offered.joinToString(", ")}",
                )
                null
            }
            is LabLaunch.Staged -> {
                try {
                    val folder = LabLaunch.freshFolder(launch.scene, context.cacheDir)
                    val player = MobilePlayer.staged(launch.scene.name, folder.absolutePath)
                    Log.i(TAG, "staged the lab scene ${launch.scene.name} in ${folder.absolutePath}")
                    StagedPlayer(player, launch.scene)
                } catch (failure: Exception) {
                    Log.e(
                        TAG,
                        "the lab scene ${launch.scene.name} could not be staged, so the library opens as it is",
                        failure,
                    )
                    null
                }
            }
        }

    @Composable
    override fun Present(scene: NativeLabScene?, content: @Composable () -> Unit) {
        if (scene == null) {
            content()
            return
        }
        val context = LocalContext.current
        val configuration = LocalConfiguration.current
        val spoken =
            remember(context, configuration, scene.language) {
                context.speaking(configuration, scene.language)
            }
        val direction =
            if (spoken.resources.configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL) {
                LayoutDirection.Rtl
            } else {
                LayoutDirection.Ltr
            }
        CompositionLocalProvider(
            LocalContext provides spoken,
            LocalConfiguration provides spoken.resources.configuration,
            LocalResources provides spoken.resources,
            LocalLayoutDirection provides direction,
        ) {
            content()
        }
    }

    private fun Context.speaking(base: Configuration, language: String): Context {
        val locale = Locale.forLanguageTag(language)
        val configuration =
            Configuration(base).apply {
                setLocales(LocaleList(locale))
                setLayoutDirection(locale)
            }
        return createConfigurationContext(configuration)
    }
}
