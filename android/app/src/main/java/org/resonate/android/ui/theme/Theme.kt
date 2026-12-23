package org.resonate.android.ui.theme

import android.app.UiModeManager
import android.content.Context
import android.graphics.Bitmap
import android.util.LruCache
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.LocalActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.materialkolor.DynamicMaterialExpressiveTheme
import com.materialkolor.PaletteStyle
import com.materialkolor.dynamicColorScheme
import com.materialkolor.ktx.themeColorOrNull
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import org.resonate.android.Appearance
import org.resonate.android.ThemeMode

val ResonateViolet = Color(0xFF8772E7)

enum class Neutrals {
    PLAIN_GREY,
    OF_THE_SEED,
}

val LocalDarkTheme = staticCompositionLocalOf { false }

val LocalPitchBlack = staticCompositionLocalOf { false }

val LocalContrastLevel = staticCompositionLocalOf { STANDARD_CONTRAST }

val LocalSchemeWork = staticCompositionLocalOf<CoroutineContext> { Dispatchers.Default }

const val STANDARD_CONTRAST = 0.0
const val HIGH_CONTRAST = 1.0

fun systemContrastLevel(context: Context): Double {
    val modes = context.getSystemService(UiModeManager::class.java) ?: return STANDARD_CONTRAST
    return modes.contrast.toDouble().coerceIn(STANDARD_CONTRAST, HIGH_CONTRAST)
}

@Composable
fun ResonateTheme(appearance: Appearance, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val dark =
        when (appearance.mode) {
            ThemeMode.SYSTEM -> isSystemInDarkTheme()
            ThemeMode.LIGHT -> false
            ThemeMode.DARK -> true
        }
    val accent = appearance.accent
    val pitchBlack = dark && appearance.pitchBlack
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var system by remember(context) { mutableDoubleStateOf(systemContrastLevel(context)) }
    DisposableEffect(context, lifecycle) {
        val resumed = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) system = systemContrastLevel(context)
        }
        lifecycle.addObserver(resumed)
        onDispose { lifecycle.removeObserver(resumed) }
    }
    val contrast = if (appearance.highContrast) HIGH_CONTRAST else system
    val scheme =
        remember(accent, dark, pitchBlack, contrast, context) {
            val seed = accent?.let { Color(0xFF000000.toInt() or it.hex) } ?: wallpaperSeed(context)
            schemeOf(seed, dark, pitchBlack, contrast)
        }
    SystemBarsFollow(dark)
    CompositionLocalProvider(
        LocalDarkTheme provides dark,
        LocalPitchBlack provides pitchBlack,
        LocalContrastLevel provides contrast,
    ) {
        MaterialExpressiveTheme(
            colorScheme = scheme,
            motionScheme = MotionScheme.expressive(),
            typography = ResonateTypography,
            shapes = ResonateShapes,
            content = content,
        )
    }
}

fun wallpaperSeed(context: Context): Color =
    Color(context.getColor(android.R.color.system_accent1_500))

fun schemeOf(
    seed: Color,
    dark: Boolean,
    pitchBlack: Boolean = false,
    contrastLevel: Double = STANDARD_CONTRAST,
    neutrals: Neutrals = Neutrals.PLAIN_GREY,
): ColorScheme {
    val drawn =
        dynamicColorScheme(
            seedColor = seed,
            isDark = dark,
            isAmoled = pitchBlack,
            style = PaletteStyle.TonalSpot,
            contrastLevel = contrastLevel,
        )

    return when (neutrals) {
        Neutrals.PLAIN_GREY -> drawn.onPlainGrey()
        Neutrals.OF_THE_SEED -> drawn
    }
}

private fun Color.asBrightInGrey(): Color {
    val lit = luminance()
    return Color(lit, lit, lit, alpha, ColorSpaces.LinearSrgb).convert(ColorSpaces.Srgb)
}

private fun ColorScheme.onPlainGrey(): ColorScheme =
    copy(
        background = background.asBrightInGrey(),
        onBackground = onBackground.asBrightInGrey(),
        surface = surface.asBrightInGrey(),
        onSurface = onSurface.asBrightInGrey(),
        surfaceVariant = surfaceVariant.asBrightInGrey(),
        onSurfaceVariant = onSurfaceVariant.asBrightInGrey(),
        inverseSurface = inverseSurface.asBrightInGrey(),
        inverseOnSurface = inverseOnSurface.asBrightInGrey(),
        outline = outline.asBrightInGrey(),
        outlineVariant = outlineVariant.asBrightInGrey(),
        surfaceBright = surfaceBright.asBrightInGrey(),
        surfaceDim = surfaceDim.asBrightInGrey(),
        surfaceContainer = surfaceContainer.asBrightInGrey(),
        surfaceContainerHigh = surfaceContainerHigh.asBrightInGrey(),
        surfaceContainerHighest = surfaceContainerHighest.asBrightInGrey(),
        surfaceContainerLow = surfaceContainerLow.asBrightInGrey(),
        surfaceContainerLowest = surfaceContainerLowest.asBrightInGrey(),
    )

@Composable
private fun SystemBarsFollow(dark: Boolean) {
    val activity = LocalActivity.current as? ComponentActivity ?: return
    DisposableEffect(activity, dark) {
        val bars =
            SystemBarStyle.auto(
                lightScrim = android.graphics.Color.TRANSPARENT,
                darkScrim = android.graphics.Color.TRANSPARENT,
                detectDarkMode = { dark },
            )
        activity.enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
        onDispose {}
    }
}

@Composable
fun ArtworkTheme(seed: Color?, content: @Composable () -> Unit) {
    DynamicMaterialExpressiveTheme(
        seedColor = seed ?: MaterialTheme.colorScheme.primary,
        motionScheme = MotionScheme.expressive(),
        isDark = LocalDarkTheme.current,
        isAmoled = LocalPitchBlack.current,
        style = PaletteStyle.TonalSpot,
        contrastLevel = LocalContrastLevel.current,
        typography = ResonateTypography,
            shapes = ResonateShapes,
        animate = true,
        content = content,
    )
}

@Composable
fun ArtworkTheme(scheme: ColorScheme, content: @Composable () -> Unit) {
    MaterialExpressiveTheme(
        colorScheme = scheme,
        motionScheme = MotionScheme.expressive(),
        typography = ResonateTypography,
            shapes = ResonateShapes,
        content = content,
    )
}

object PageGround {
    private const val COVER_SHARE_IN_THE_DARK = 0.38f
    private const val COVER_SHARE_IN_THE_LIGHT = 0.6f

    fun of(scheme: ColorScheme, dark: Boolean, pitchBlack: Boolean): Color =
        if (pitchBlack) Color.Black
        else
            lerp(
                scheme.surface,
                scheme.primaryContainer,
                if (dark) COVER_SHARE_IN_THE_DARK else COVER_SHARE_IN_THE_LIGHT,
            )

    fun worn(scheme: ColorScheme, dark: Boolean, pitchBlack: Boolean): ColorScheme {
        val ground = of(scheme, dark, pitchBlack)
        return scheme.copy(surface = ground, background = ground)
    }
}

@Composable
fun SleeveTheme(seed: Color?, content: @Composable () -> Unit) {
    val drawn = rememberSchemeOf(seed)
    val scheme =
        if (seed == null) MaterialTheme.colorScheme
        else PageGround.worn(drawn, LocalDarkTheme.current, LocalPitchBlack.current)
    val ground by animateColorAsState(scheme.surface, tween(GROUND_ARRIVES_MS), label = "ground")
    MaterialExpressiveTheme(
        colorScheme = scheme.copy(surface = ground, background = ground),
        motionScheme = MotionScheme.expressive(),
        typography = ResonateTypography,
        shapes = ResonateShapes,
        content = content,
    )
}

private const val GROUND_ARRIVES_MS = 280

const val SEED_OUTLASTS_ITS_COVER_MS = 600L

private const val SCHEMES_KEPT = 16

private class Seed(val color: Color?)

private val seeds = java.util.Collections.synchronizedMap(java.util.WeakHashMap<Bitmap, Seed>())

fun trimThemeMemory() {
    seeds.clear()
    schemes.evictAll()
}

private suspend fun seedFor(bitmap: Bitmap, work: CoroutineContext): Color? =
    (seeds[bitmap]
            ?: withContext(work) {
                Seed(seedOf(bitmap.asImageBitmap())).also { seeds[bitmap] = it }
            })
        .color

@Composable
fun rememberSeedOf(bitmap: Bitmap?): Color? {
    val work = LocalSchemeWork.current
    val known = remember(bitmap) { bitmap?.let { seeds[it] } }
    val seed by
        produceState(known?.color, bitmap) {
            if (bitmap == null) {
                delay(SEED_OUTLASTS_ITS_COVER_MS)
                value = null
            } else {
                value = seedFor(bitmap, work)
            }
        }
    return if (known != null) known.color else seed
}

private fun seedOf(image: ImageBitmap): Color? = image.themeColorOrNull(filter = true)

private data class SchemeAsked(
    val seed: Color,
    val dark: Boolean,
    val pitchBlack: Boolean,
    val contrast: Double,
) {
    fun made(): ColorScheme =
        schemes[this]
            ?: schemeOf(seed, dark, pitchBlack, contrast, Neutrals.OF_THE_SEED).also {
                schemes.put(this, it)
            }
}

private val schemes = LruCache<SchemeAsked, ColorScheme>(SCHEMES_KEPT)

@Composable
fun rememberSchemeOf(seed: Color?): ColorScheme {
    val asked =
        SchemeAsked(
            seed ?: MaterialTheme.colorScheme.primary,
            LocalDarkTheme.current,
            LocalPitchBlack.current,
            LocalContrastLevel.current,
        )
    val work = LocalSchemeWork.current
    val known = remember(asked) { schemes[asked] }
    val first = remember { asked.made() }
    val scheme by
        produceState(first, asked) {
            if (known != null) {
                value = known
                return@produceState
            }
            value = withContext(work) { asked.made() }
        }
    return known ?: scheme
}
