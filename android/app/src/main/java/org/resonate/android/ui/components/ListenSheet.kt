package org.resonate.android.ui.components

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.Hearing
import androidx.compose.material.icons.rounded.MicOff
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import org.resonate.android.Bidi
import org.resonate.android.ListenFollowing
import org.resonate.android.ListenPlan
import org.resonate.android.ListenStage
import org.resonate.android.R
import org.resonate.android.nativecore.HeardSong
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.navigation.LocalNavigator
import org.resonate.android.ui.navigation.Screen

@Composable
fun ListenSheet(dismiss: () -> Unit) {
    val resonate = LocalResonate.current
    val listening = resonate.features.listening
    val stage by listening.stage.collectAsStateWithLifecycle()
    val heard by listening.heard.collectAsStateWithLifecycle()
    val keeps by listening.keepsListening.collectAsStateWithLifecycle()
    val following by listening.following.collectAsStateWithLifecycle()
    LaunchedEffect(Unit) { resonate.listen() }
    LifecycleStartEffect(listening) { onStopOrDispose { listening.stop() } }
    ModalBottomSheet(onDismissRequest = dismiss) {
        Column(
            Modifier.verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .padding(horizontal = 24.dp)
                .testTag("listen-sheet"),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(
                Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Stage(stage, dismiss)
            }
            if (stage is ListenStage.Found || stage == ListenStage.Unknown) {
                Spacer(Modifier.height(8.dp))
                Row(
                    Modifier.fillMaxWidth()
                        .toggleable(
                            value = keeps,
                            role = Role.Switch,
                            onValueChange = resonate::keepListening,
                        )
                        .testTag("keep-listening"),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            stringResource(R.string.listen_keep),
                            style = MaterialTheme.typography.titleMedium,
                        )
                        Text(
                            stringResource(
                                when (following) {
                                    ListenFollowing.OFF -> R.string.listen_keep_off
                                    ListenFollowing.WAITING -> R.string.listen_keep_waiting
                                    ListenFollowing.LISTENING -> R.string.listen_keep_listening
                                }
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(checked = keeps, onCheckedChange = null)
                }
            }
            if (heard.size > 1 || (heard.isNotEmpty() && stage !is ListenStage.Found)) {
                HorizontalDivider(Modifier.padding(vertical = 12.dp))
                Text(
                    stringResource(R.string.listen_heard_earlier),
                    style = MaterialTheme.typography.titleSmall,
                    modifier = Modifier.fillMaxWidth(),
                )
                heard.filter { (stage as? ListenStage.Found)?.song?.key != it.key }.forEach { song ->
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        supportingContent = { SuppliedText(song.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    ) {
                        SuppliedText(song.title, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
private fun Stage(stage: ListenStage, dismiss: () -> Unit) {
    val resonate = LocalResonate.current
    when (stage) {
        ListenStage.Idle ->
            Message(Icons.Rounded.Hearing, stringResource(R.string.listen_ready), null) {
                Button(onClick = resonate::listen) { Text(stringResource(R.string.listen_start)) }
            }
        is ListenStage.Recording ->
            Working(
                stringResource(R.string.listen_listening),
                if (stage.nth > 1) {
                    stringResource(R.string.listen_try, stage.nth, ListenPlan.TRIES_ON_A_MISS)
                } else stringResource(R.string.listen_hold_near),
            )
        ListenStage.Asking ->
            Working(
                stringResource(R.string.listen_asking),
                stringResource(R.string.listen_asking_detail),
            )
        is ListenStage.Found -> Found(stage.song, dismiss)
        ListenStage.Unknown ->
            Message(
                Icons.Rounded.MusicNote,
                stringResource(R.string.listen_unknown),
                stringResource(R.string.listen_unknown_detail),
            ) {
                Button(onClick = resonate::listen) { Text(stringResource(R.string.listen_again)) }
            }
        ListenStage.Silent ->
            Message(
                Icons.Rounded.MicOff,
                stringResource(R.string.listen_silent),
                stringResource(R.string.listen_silent_detail),
            ) {
                Button(onClick = resonate::listen) { Text(stringResource(R.string.listen_again)) }
            }
        is ListenStage.Unreached ->
            Message(
                Icons.Rounded.CloudOff,
                stringResource(R.string.listen_unreached, stage.service),
                stringResource(R.string.listen_unreached_detail),
            ) {
                Button(onClick = resonate::listen) { Text(stringResource(R.string.listen_again)) }
            }
        ListenStage.Offline ->
            Message(
                Icons.Rounded.CloudOff,
                stringResource(R.string.listen_offline),
                stringResource(R.string.listen_offline_detail),
            ) {
                Button(onClick = { resonate.features.setOnline(true); resonate.listen() }) {
                    Text(stringResource(R.string.listen_turn_on))
                }
            }
        ListenStage.Denied ->
            Message(
                Icons.Rounded.MicOff,
                stringResource(R.string.listen_denied),
                stringResource(R.string.listen_denied_detail),
            ) {
                Button(onClick = resonate.host::openAppSettings) {
                    Text(stringResource(R.string.listen_open_settings))
                }
            }
        is ListenStage.Failed ->
            Message(Icons.Rounded.MicOff, stringResource(R.string.listen_failed), stage.text) {
                Button(onClick = resonate::listen) {
                    Text(stringResource(R.string.listen_try_again))
                }
            }
    }
}

@Composable
private fun Working(title: String, detail: String) {
    Spacer(Modifier.height(24.dp))
    CircularProgressIndicator(Modifier.testTag("listening"))
    Spacer(Modifier.height(16.dp))
    Text(title, style = MaterialTheme.typography.titleLarge)
    Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    Spacer(Modifier.height(24.dp))
}

@Composable
private fun Message(icon: ImageVector, title: String, detail: String?, action: @Composable () -> Unit) {
    Spacer(Modifier.height(24.dp))
    Icon(icon, contentDescription = null, Modifier.size(40.dp), tint = MaterialTheme.colorScheme.primary)
    Spacer(Modifier.height(12.dp))
    Text(title, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
    if (detail != null) {
        Text(
            detail,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
    }
    Spacer(Modifier.height(16.dp))
    action()
    Spacer(Modifier.height(8.dp))
}

@Composable
private fun Found(song: HeardSong, dismiss: () -> Unit) {
    val resonate = LocalResonate.current
    val navigator = LocalNavigator.current
    val picture = rememberPicture(song.picture, with(LocalDensity.current) { FOUND_COVER.roundToPx() })
    val cover = remember(picture) { picture?.asImageBitmap() }
    Spacer(Modifier.height(16.dp))
    if (cover != null) {
        Image(
            cover,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.size(FOUND_COVER).clip(RoundedCornerShape(16.dp)),
        )
    } else {
        Icon(Icons.Rounded.MusicNote, null, Modifier.size(64.dp), tint = MaterialTheme.colorScheme.primary)
    }
    Spacer(Modifier.height(12.dp))
    SuppliedText(
        song.title,
        style = MaterialTheme.typography.titleLarge,
        textAlign = TextAlign.Center,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.testTag("heard-title"),
    )
    SuppliedText(song.artist, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
    val detail = listOfNotNull(song.album.takeIf { it.isNotBlank() }, song.year?.toString()).let(Bidi::joined)
    if (detail.isNotEmpty()) {
        SuppliedText(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    Text(
        stringResource(R.string.listen_named_by, song.by),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Spacer(Modifier.height(16.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(
            onClick = {
                resonate.features.searchAsked.value = "${song.title} ${song.artist}".trim()
                navigator.selectAtRoot(Screen.Search)
                dismiss()
            },
            modifier = Modifier.testTag("find-heard"),
        ) {
            Text(stringResource(R.string.listen_find))
        }
        if (song.link.startsWith("http")) {
            OutlinedButton(onClick = { resonate.host.open(android.net.Uri.parse(song.link)) }) {
                Text(stringResource(R.string.listen_open))
            }
        }
        OutlinedButton(onClick = resonate::listen) {
            Text(stringResource(R.string.listen_short_again))
        }
    }
}

private val FOUND_COVER = 160.dp
