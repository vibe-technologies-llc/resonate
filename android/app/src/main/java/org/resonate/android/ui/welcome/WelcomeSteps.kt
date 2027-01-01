package org.resonate.android.ui.welcome

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.AccountCircle
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.Contrast
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Dataset
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.FolderOff
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.MusicOff
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import kotlin.math.PI
import kotlin.math.sin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.resonate.android.Appearance
import org.resonate.android.MusicDocuments
import org.resonate.android.R
import org.resonate.android.ThemeMode
import org.resonate.android.Words
import org.resonate.android.ui.components.Calm
import org.resonate.android.ui.components.MARK_BAR_COUNT
import org.resonate.android.ui.components.ResonateMark
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.settings.RadioRow
import org.resonate.android.ui.settings.SettingRow
import org.resonate.android.ui.settings.Swatches
import org.resonate.android.ui.settings.SwitchRow
import org.resonate.android.ui.settings.folderAccess
import org.resonate.android.ui.settings.icon
import org.resonate.android.ui.settings.iconOf
import org.resonate.android.ui.theme.schemeOf
import org.resonate.android.ui.theme.wallpaperSeed
import org.resonate.android.words

val Calm.still: Boolean
    get() = reduced || spoken

@Composable
fun StepPage(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
        content = content,
    )
}

@Composable
fun StepHeading(title: String, detail: String, active: Boolean, calm: Calm) {
    Arriving(active, 0, calm, Modifier.padding(horizontal = INSET)) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                title,
                style = MaterialTheme.typography.headlineMedium,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                detail,
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
fun SoundingMark(size: Dp, active: Boolean, calm: Calm, modifier: Modifier = Modifier) {
    val color = MaterialTheme.colorScheme.primary
    if (calm.still || !active) {
        ResonateMark(size, color, modifier)
        return
    }
    val transition = rememberInfiniteTransition()
    val phase by
        transition.animateFloat(
            0f,
            1f,
            infiniteRepeatable(tween(MARK_SWAYS_MS, easing = LinearEasing)),
        )
    ResonateMark(
        size,
        color,
        modifier,
        lift = { bar ->
            MARK_LIFT_LEAST + (1f - MARK_LIFT_LEAST) * wave(phase + bar * MARK_BAR_LAG)
        },
    )
}

fun wave(at: Float): Float = ((sin(at * 2 * PI) + 1) / 2).toFloat()

@Composable
fun HelloStep(active: Boolean, calm: Calm) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        Column(
            Modifier.fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .heightIn(min = maxHeight)
                .padding(horizontal = 32.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Arriving(active, 0, calm) {
                Halo(active, calm) { SoundingMark(HELLO_MARK, active, calm) }
            }
            Spacer(Modifier.height(32.dp))
            Arriving(active, 1, calm) {
                Text(
                    stringResource(R.string.welcome_hello_title),
                    style = MaterialTheme.typography.displaySmall,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.semantics { heading() },
                )
            }
            Spacer(Modifier.height(12.dp))
            Arriving(active, 2, calm) {
                Text(
                    stringResource(R.string.welcome_hello_promise),
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.widthIn(max = 420.dp),
                )
            }
            Spacer(Modifier.height(32.dp))
            Column(
                Modifier.widthIn(max = 420.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Promise(Icons.Rounded.GraphicEq, R.string.welcome_hello_fidelity, active, 3, calm)
                Promise(Icons.Rounded.Folder, R.string.welcome_hello_library, active, 4, calm)
                Promise(Icons.Rounded.Devices, R.string.welcome_hello_services, active, 5, calm)
            }
        }
    }
}

@Composable
private fun Promise(icon: ImageVector, text: Int, active: Boolean, order: Int, calm: Calm) {
    Arriving(active, order, calm) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(24.dp))
            Spacer(Modifier.width(16.dp))
            Text(stringResource(text), style = MaterialTheme.typography.bodyMedium)
        }
    }
}

@Composable
private fun Halo(active: Boolean, calm: Calm, content: @Composable () -> Unit) {
    val glow = MaterialTheme.colorScheme.primaryContainer
    val breath =
        if (calm.still || !active) HALO_REST
        else {
            val transition = rememberInfiniteTransition()
            val breathing by
                transition.animateFloat(
                    HALO_LEAST,
                    1f,
                    infiniteRepeatable(tween(HALO_BREATHES_MS), RepeatMode.Reverse),
                )
            breathing
        }
    Box(
        Modifier.size(HELLO_HALO).drawBehind {
            drawCircle(
                Brush.radialGradient(
                    0f to glow,
                    1f to glow.copy(alpha = 0f),
                    center = center,
                    radius = size.minDimension / 2 * breath,
                )
            )
        },
        contentAlignment = Alignment.Center,
    ) {
        content()
    }
}

@Composable
fun LookStep(appearance: Appearance, presses: WelcomePresses, active: Boolean, calm: Calm) {
    StepPage {
        StepHeading(
            stringResource(R.string.welcome_look_title),
            stringResource(R.string.welcome_look_detail),
            active,
            calm,
        )
        Arriving(active, 1, calm, Modifier.padding(horizontal = INSET)) {
            Row(
                Modifier.fillMaxWidth().selectableGroup(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ThemeMode.entries.forEach { mode ->
                    ThemePreview(
                        mode,
                        appearance,
                        chosen = appearance.mode == mode,
                        onChoose = { presses.chooseWelcomeMode(mode) },
                        modifier =
                            Modifier.weight(1f).testTag("welcome-theme-${mode.name.lowercase()}"),
                    )
                }
            }
        }
        Arriving(active, 2, calm) {
            Column {
                SectionHeader(stringResource(R.string.settings_inner_accent_colour))
                Swatches(appearance, presses::chooseWelcomeAccent)
                SwitchRow(
                    title = stringResource(R.string.settings_inner_pitch_black),
                    checked = appearance.pitchBlack,
                    onCheckedChange = presses::chooseWelcomePitchBlack,
                    icon = Icons.Rounded.Contrast,
                    supporting = stringResource(R.string.appearance_pitch_black_detail),
                    modifier = Modifier.testTag("welcome-pitch-black"),
                )
            }
        }
    }
}

@Composable
private fun ThemePreview(
    mode: ThemeMode,
    appearance: Appearance,
    chosen: Boolean,
    onChoose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val seed =
        remember(appearance.accent, context) {
            appearance.accent?.let { Color(0xFF000000.toInt() or it.hex) } ?: wallpaperSeed(context)
        }
    val light = remember(seed) { schemeOf(seed, dark = false) }
    val dark = remember(seed, appearance.pitchBlack) { schemeOf(seed, true, appearance.pitchBlack) }
    val systemDark = isSystemInDarkTheme()
    val scale by
        animateFloatAsState(
            if (chosen) 1f else PREVIEW_RESTING,
            spring(Spring.DampingRatioMediumBouncy),
        )
    val label = stringResource(mode.label)
    val described = stringResource(R.string.welcome_look_preview, label)
    val ring =
        if (chosen) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant
    Column(
        modifier
            .clip(RoundedCornerShape(PREVIEW_CORNER + 8.dp))
            .selectable(selected = chosen, onClick = onChoose, role = Role.RadioButton)
            .semantics(mergeDescendants = true) { contentDescription = described }
            .padding(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            Modifier.fillMaxWidth()
                .aspectRatio(PREVIEW_ASPECT)
                .scale(scale)
                .border(
                    BorderStroke(if (chosen) 3.dp else 1.dp, ring),
                    RoundedCornerShape(PREVIEW_CORNER),
                )
                .padding(if (chosen) 5.dp else 3.dp)
                .clip(RoundedCornerShape(PREVIEW_CORNER - 4.dp))
                .drawBehind {
                    when (mode) {
                        ThemeMode.LIGHT -> drawMock(light)
                        ThemeMode.DARK -> drawMock(dark)
                        ThemeMode.SYSTEM -> {
                            val first = if (systemDark) dark else light
                            val second = if (systemDark) light else dark
                            clipRect(right = size.width / 2) { drawMock(first) }
                            clipRect(left = size.width / 2) { drawMock(second) }
                        }
                    }
                }
        ) {
            if (chosen) {
                Icon(
                    Icons.Rounded.CheckCircle,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.align(Alignment.TopEnd).padding(6.dp).size(20.dp),
                )
            }
        }
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Icon(mode.icon, contentDescription = null, modifier = Modifier.size(18.dp))
            Text(
                label,
                style = MaterialTheme.typography.labelLarge,
                textAlign = TextAlign.Center,
                color =
                    if (chosen) MaterialTheme.colorScheme.onSurface
                    else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

private fun DrawScope.drawMock(scheme: ColorScheme) {
    val w = size.width
    val h = size.height
    val corner = CornerRadius(w * 0.06f)
    drawRect(scheme.surface)
    drawRoundRect(
        scheme.onSurface.copy(alpha = 0.85f),
        Offset(w * 0.12f, h * 0.08f),
        Size(w * 0.46f, h * 0.04f),
        CornerRadius(h * 0.02f),
    )
    drawRoundRect(
        scheme.onSurfaceVariant.copy(alpha = 0.5f),
        Offset(w * 0.12f, h * 0.15f),
        Size(w * 0.3f, h * 0.025f),
        CornerRadius(h * 0.0125f),
    )
    val gap = w * 0.06f
    val tile = (w * 0.76f - gap) / 2
    val tiles =
        listOf(
            scheme.primaryContainer,
            scheme.secondaryContainer,
            scheme.tertiaryContainer,
            scheme.surfaceContainerHighest,
        )
    tiles.forEachIndexed { index, color ->
        val column = index % 2
        val row = index / 2
        drawRoundRect(
            color,
            Offset(w * 0.12f + column * (tile + gap), h * 0.23f + row * (tile + gap)),
            Size(tile, tile),
            corner,
        )
    }
    val capsuleTop = h * 0.76f
    val capsule = Size(w * 0.88f, h * 0.1f)
    drawRoundRect(
        scheme.surfaceContainerHighest,
        Offset(w * 0.06f, capsuleTop),
        capsule,
        CornerRadius(capsule.height / 3),
    )
    val art = capsule.height * 0.66f
    drawRoundRect(
        scheme.primary,
        Offset(w * 0.06f + capsule.height * 0.17f, capsuleTop + capsule.height * 0.17f),
        Size(art, art),
        CornerRadius(art / 4),
    )
    drawRoundRect(
        scheme.onSurface.copy(alpha = 0.7f),
        Offset(
            w * 0.06f + capsule.height * 0.17f + art * 1.3f,
            capsuleTop + capsule.height * 0.38f,
        ),
        Size(w * 0.36f, capsule.height * 0.18f),
        CornerRadius(capsule.height * 0.09f),
    )
    drawLine(
        scheme.primary,
        Offset(w * 0.1f, capsuleTop + capsule.height * 0.93f),
        Offset(w * 0.55f, capsuleTop + capsule.height * 0.93f),
        strokeWidth = h * 0.008f,
    )
    listOf(0.3f, 0.5f, 0.7f).forEachIndexed { index, x ->
        drawCircle(
            if (index == 0) scheme.primary else scheme.onSurfaceVariant.copy(alpha = 0.5f),
            radius = w * 0.035f,
            center = Offset(w * x, h * 0.93f),
        )
    }
}

internal fun audioAllowed(context: Context): Boolean =
    context.checkSelfPermission(Manifest.permission.READ_MEDIA_AUDIO) ==
        PackageManager.PERMISSION_GRANTED

@Composable
fun LibraryStep(state: WelcomeState, presses: WelcomePresses, active: Boolean, calm: Calm) {
    val folders = state.folders
    val downloads = state.downloads
    var allowed by remember { mutableStateOf(presses.canReadWelcomeAudio()) }
    var asked by rememberSaveable { mutableStateOf(false) }
    var sentToSettings by rememberSaveable { mutableStateOf(false) }
    LifecycleResumeEffect(Unit) {
        allowed = presses.canReadWelcomeAudio()
        if (sentToSettings && allowed) {
            sentToSettings = false
            presses.useWelcomeDownloads()
        }
        presses.refreshWelcomeFolders()
        onPauseOrDispose {}
    }
    val denied = asked && !allowed && !downloads
    StepPage {
        StepHeading(
            stringResource(R.string.library_welcome_title),
            stringResource(R.string.welcome_library_detail),
            active,
            calm,
        )
        Arriving(active, 1, calm, Modifier.padding(horizontal = INSET)) {
            TourCard(
                icon = Icons.Rounded.CreateNewFolder,
                title = stringResource(R.string.welcome_library_folder),
                detail = stringResource(R.string.welcome_library_folder_detail),
                onClick = presses::chooseWelcomeFolder,
                modifier = Modifier.testTag("welcome-add-folder"),
            )
        }
        Arriving(active, 2, calm, Modifier.padding(horizontal = INSET)) {
            TourCard(
                icon = Icons.Rounded.Download,
                title = stringResource(R.string.library_use_downloads),
                detail = stringResource(R.string.welcome_library_downloads_detail),
                state =
                    if (downloads) stringResource(R.string.welcome_library_downloads_on) else null,
                done = downloads,
                onClick = {
                    asked = true
                    presses.useWelcomeDownloads()
                },
                modifier = Modifier.testTag("welcome-use-downloads"),
            )
        }
        AnimatedVisibility(
            denied,
            modifier = Modifier.padding(horizontal = INSET),
            enter = expandVertically() + fadeIn(),
            exit = shrinkVertically() + fadeOut(),
        ) {
            Denied(
                onSettings = {
                    sentToSettings = true
                    presses.openWelcomeAppSettings()
                },
                onRetry = presses::useWelcomeDownloads,
            )
        }
        Arriving(active, 3, calm) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Box(Modifier.padding(horizontal = INSET)) {
                    Reading(state.scanning, state.read, state.songs, folders.isEmpty())
                }
                if (folders.isNotEmpty()) {
                    SectionHeader(stringResource(R.string.welcome_library_chosen))
                    folders.forEach { folder ->
                        val isDownloads = folder.uri == MusicDocuments.downloads
                        val access = folderAccess(isDownloads, folder.readable, folder.writable)
                        SettingRow(
                            title = folder.name,
                            icon =
                                when {
                                    isDownloads -> Icons.Rounded.Download
                                    !folder.readable -> Icons.Rounded.FolderOff
                                    else -> Icons.Rounded.Folder
                                },
                            supporting = stringResource(access.text),
                            onClick = if (isDownloads) presses::useWelcomeDownloads else null,
                            modifier = Modifier.testTag("welcome-folder"),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun Denied(onSettings: () -> Unit, onRetry: () -> Unit) {
    Card(
        shape = MaterialTheme.shapes.large,
        colors =
            CardDefaults.cardColors(
                containerColor = MaterialTheme.colorScheme.errorContainer,
                contentColor = MaterialTheme.colorScheme.onErrorContainer,
            ),
        modifier = Modifier.fillMaxWidth().testTag("welcome-music-denied"),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.MusicOff, contentDescription = null)
                Spacer(Modifier.width(12.dp))
                Text(
                    stringResource(R.string.welcome_library_denied_title),
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
            Text(
                stringResource(R.string.welcome_library_denied_detail),
                style = MaterialTheme.typography.bodyMedium,
            )
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(
                    onClick = onRetry,
                    colors =
                        ButtonDefaults.textButtonColors(
                            contentColor = MaterialTheme.colorScheme.onErrorContainer
                        ),
                ) {
                    Text(stringResource(R.string.library_try_again))
                }
                FilledTonalButton(
                    onClick = onSettings,
                    modifier = Modifier.testTag("welcome-app-settings"),
                ) {
                    Text(stringResource(R.string.welcome_library_open_settings))
                }
            }
        }
    }
}

@Composable
private fun Reading(scanning: Boolean, read: Int, songs: Int, nothing: Boolean) {
    val shown =
        when {
            scanning -> Readout.READING
            songs > 0 -> Readout.HELD
            nothing -> Readout.NOTHING
            else -> Readout.QUIET
        }
    AnimatedContent(
        shown,
        transitionSpec = {
            fadeIn(tween(TOUR_MOVES_MS)) togetherWith fadeOut(tween(TOUR_MOVES_MS))
        },
        label = "reading",
    ) { readout ->
        when (readout) {
            Readout.READING -> {
                val label = stringResource(R.string.welcome_library_reading)
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 8.dp).semantics(
                        mergeDescendants = true
                    ) {
                        contentDescription = label
                    },
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(
                            Icons.Rounded.LibraryMusic,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                        )
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.clearAndSetSemantics {}) {
                            Text(label, style = MaterialTheme.typography.titleSmall)
                            Text(
                                pluralStringResource(R.plurals.welcome_library_found, read, read),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    LinearWavyProgressIndicator(Modifier.fillMaxWidth().clearAndSetSemantics {})
                }
            }
            Readout.HELD ->
                Row(
                    Modifier.fillMaxWidth()
                        .padding(vertical = 8.dp)
                        .semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }
                        .testTag("welcome-songs-held"),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        Icons.Rounded.CheckCircle,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                    )
                    Spacer(Modifier.width(12.dp))
                    Text(
                        pluralStringResource(R.plurals.welcome_library_held, songs, songs),
                        style = MaterialTheme.typography.titleSmall,
                    )
                }
            Readout.NOTHING ->
                Text(
                    stringResource(R.string.welcome_library_later),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 8.dp),
                )
            Readout.QUIET -> Spacer(Modifier.fillMaxWidth())
        }
    }
}

private enum class Readout {
    READING,
    HELD,
    NOTHING,
    QUIET,
}

@Composable
fun TourCard(
    icon: ImageVector,
    title: String,
    detail: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    state: String? = null,
    done: Boolean = false,
    clickLabel: String? = null,
) {
    val scheme = MaterialTheme.colorScheme
    Surface(
        color = Color.Transparent,
        contentColor = scheme.onSurface,
        modifier =
            modifier
                .fillMaxWidth()
                .clip(MaterialTheme.shapes.large)
                .clickable(onClickLabel = clickLabel, role = Role.Button, onClick = onClick),
    ) {
        Row(
            Modifier.padding(vertical = 12.dp).heightIn(min = 56.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(24.dp))
            Spacer(Modifier.width(16.dp))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                Text(
                    detail,
                    style = MaterialTheme.typography.bodySmall,
                    color = scheme.onSurfaceVariant,
                )
                if (state != null) {
                    AnimatedContent(
                        state to done,
                        transitionSpec = {
                            fadeIn(tween(TOUR_MOVES_MS)) togetherWith fadeOut(tween(TOUR_MOVES_MS))
                        },
                        label = "state",
                    ) { (said, held) ->
                        Row(
                            Modifier.padding(top = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            if (held) {
                                Icon(
                                    Icons.Rounded.CheckCircle,
                                    contentDescription = null,
                                    tint = scheme.primary,
                                    modifier = Modifier.size(16.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                            }
                            Text(
                                said,
                                style = MaterialTheme.typography.labelLarge,
                                color = if (held) scheme.primary else scheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
            Spacer(Modifier.width(8.dp))
            Icon(
                Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                contentDescription = null,
                tint = scheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
fun AccountsStep(state: WelcomeState, presses: WelcomePresses, active: Boolean, calm: Calm) {
    val words = words()
    val held = state.accounts
    StepPage {
        StepHeading(
            stringResource(R.string.welcome_accounts_title),
            stringResource(R.string.welcome_accounts_detail),
            active,
            calm,
        )
        OfflineOffer(state.online, presses)
        AccountPage.entries.forEachIndexed { index, page ->
            val title = stringResource(page.title)
            Arriving(active, index + 1, calm, Modifier.padding(horizontal = INSET)) {
                TourCard(
                    icon = page.icon,
                    title = title,
                    detail = stringResource(page.detail),
                    state = page.state(words, held),
                    done = page.done(held),
                    onClick = { presses.openWelcomeAccount(page) },
                    clickLabel = stringResource(R.string.welcome_accounts_open, title),
                    modifier = Modifier.testTag("welcome-account-${page.name.lowercase()}"),
                )
            }
        }
    }
}

@Composable
private fun OfflineOffer(online: Boolean, presses: WelcomePresses) {
    AnimatedVisibility(
        !online,
        enter = expandVertically() + fadeIn(),
        exit = shrinkVertically() + fadeOut(),
    ) {
        SwitchRow(
            title = stringResource(R.string.settings_online_title),
            checked = online,
            onCheckedChange = presses::setWelcomeOnline,
            icon = Icons.Rounded.Public,
            supporting = stringResource(R.string.welcome_accounts_offline),
            modifier = Modifier.testTag("welcome-online"),
        )
    }
}

@Composable
fun ServiceStep(state: WelcomeState, presses: WelcomePresses, active: Boolean, calm: Calm) {
    val main = state.mains.firstOrNull { it.leads }
    StepPage {
        StepHeading(
            stringResource(R.string.welcome_service_title),
            stringResource(R.string.welcome_service_detail),
            active,
            calm,
        )
        OfflineOffer(state.online, presses)
        Arriving(active, 1, calm) {
            Column(Modifier.selectableGroup()) {
                state.mains.forEach { service ->
                    RadioRow(
                        service.title,
                        selected = service.leads,
                        onClick = { presses.leadWelcomeSearchWith(service.scheme) },
                        icon = iconOf(service.scheme),
                        modifier = Modifier.testTag("welcome-main-${service.scheme}"),
                    )
                }
                RadioRow(
                    stringResource(R.string.welcome_service_none),
                    selected = main == null,
                    onClick = { presses.leadWelcomeSearchWith(null) },
                    icon = Icons.Rounded.Dataset,
                    modifier = Modifier.testTag("welcome-main-none"),
                )
            }
        }
        Arriving(active, 2, calm, Modifier.padding(horizontal = INSET)) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    TourWords.mainService(words(), state.mains),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier =
                        Modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag("welcome-main-means"),
                )
                if (main != null && !main.linked) {
                    FilledTonalButton(
                        onClick = { presses.openWelcomeService(main.scheme) },
                        modifier = Modifier.testTag("welcome-main-sign-in"),
                    ) {
                        Text(stringResource(R.string.welcome_service_set_up, main.title))
                    }
                }
            }
        }
    }
}

enum class AccountPage(val title: Int, val detail: Int, val icon: ImageVector) {
    APPLE_MUSIC(
        R.string.provider_apple_music,
        R.string.welcome_accounts_apple_music_detail,
        Icons.AutoMirrored.Rounded.QueueMusic,
    ),
    SERVICES(
        R.string.welcome_accounts_services,
        R.string.welcome_accounts_services_detail,
        Icons.Rounded.Cloud,
    ),
    SCROBBLING(
        R.string.settings_scrobbling_title,
        R.string.welcome_accounts_scrobbling_detail,
        Icons.Rounded.History,
    ),
    SPOTIFY(
        R.string.settings_spotify_title,
        R.string.welcome_accounts_spotify_detail,
        Icons.Rounded.Link,
    ),
    DEVICES(
        R.string.welcome_accounts_devices,
        R.string.welcome_accounts_devices_detail,
        Icons.Rounded.Devices,
    );

    fun state(words: Words, held: AccountsHeld): String =
        when (this) {
            APPLE_MUSIC -> TourWords.appleMusic(words, held)
            SERVICES -> TourWords.services(words, held)
            SCROBBLING -> TourWords.scrobbling(words, held)
            SPOTIFY -> TourWords.spotify(words, held)
            DEVICES -> TourWords.devices(words, held)
        }

    fun done(held: AccountsHeld): Boolean =
        when (this) {
            APPLE_MUSIC -> held.appleMusic
            SERVICES -> held.services > 0
            SCROBBLING -> held.lastfm || held.listenbrainz
            SPOTIFY -> held.spotify
            DEVICES -> held.paired
        }
}

@Composable
fun DoneStep(state: WelcomeState, active: Boolean, calm: Calm) {
    val words = words()
    val library = LibraryHeld(state.folders.size, state.scanning, state.read, state.songs)
    StepPage {
        Arriving(active, 0, calm, Modifier.fillMaxWidth()) {
            Box(Modifier.fillMaxWidth().padding(top = 16.dp), contentAlignment = Alignment.Center) {
                SettlingMark(active, calm)
            }
        }
        StepHeading(
            stringResource(R.string.welcome_done_title),
            stringResource(R.string.welcome_done_detail),
            active,
            calm,
        )
        Arriving(active, 1, calm, Modifier.padding(horizontal = INSET)) {
            Column(Modifier.fillMaxWidth()) {
                SettingRow(
                    title = stringResource(R.string.welcome_done_look),
                    icon = Icons.Rounded.Palette,
                    supporting = TourWords.look(words, state.appearance),
                    modifier = Modifier.testTag("welcome-done-look"),
                )
                SettingRow(
                    title = stringResource(R.string.welcome_done_library),
                    icon = Icons.Rounded.LibraryMusic,
                    supporting = TourWords.library(words, library),
                    modifier = Modifier.testTag("welcome-done-library"),
                )
                SettingRow(
                    title = stringResource(R.string.welcome_done_accounts),
                    icon = Icons.Rounded.AccountCircle,
                    supporting = TourWords.accounts(words, state.accounts),
                    modifier = Modifier.testTag("welcome-done-accounts"),
                )
            }
        }
        Arriving(active, 2, calm, Modifier.padding(horizontal = INSET)) {
            Text(
                stringResource(R.string.welcome_done_again),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun SettlingMark(active: Boolean, calm: Calm) {
    val bars = remember {
        List(MARK_BAR_COUNT) { Animatable(if (calm.reduced) 1f else MARK_LIFT_LEAST) }
    }
    LaunchedEffect(active, calm.reduced) {
        if (calm.reduced) {
            bars.forEach { it.snapTo(1f) }
            return@LaunchedEffect
        }
        if (!active) return@LaunchedEffect
        bars.forEach { it.snapTo(MARK_LIFT_LEAST) }
        bars.forEachIndexed { index, bar ->
            launch {
                delay(index * SETTLE_STAGGER_MS)
                bar.animateTo(1f, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessLow))
            }
        }
    }
    Surface(
        shape = CircleShape,
        color = MaterialTheme.colorScheme.primaryContainer,
        modifier = Modifier.size(DONE_MARK + DONE_MARK_ROOM),
    ) {
        Box(contentAlignment = Alignment.Center) {
            ResonateMark(
                DONE_MARK,
                MaterialTheme.colorScheme.onPrimaryContainer,
                lift = { bars[it].value },
            )
        }
    }
}

private val HELLO_MARK = 112.dp
private val HELLO_HALO = 220.dp
private val DONE_MARK = 72.dp
private val PREVIEW_CORNER = 20.dp
private val INSET = 16.dp
private val DONE_MARK_ROOM = 40.dp
private const val PREVIEW_ASPECT = 0.58f
private const val PREVIEW_RESTING = 0.94f
private const val MARK_SWAYS_MS = 2200
private const val MARK_LIFT_LEAST = 0.35f
private const val MARK_BAR_LAG = 0.17f
private const val HALO_REST = 0.85f
private const val HALO_LEAST = 0.7f
private const val HALO_BREATHES_MS = 2600
private const val SETTLE_STAGGER_MS = 70L
