package org.resonate.android.ui.player

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.Locale
import org.resonate.android.Bidi
import org.resonate.android.Pace
import org.resonate.android.Pacing
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.speedSteps
import org.resonate.android.words

internal fun speedReading(words: Words, speed: Double, locale: Locale): String =
    Bidi.leftToRight(words.string(R.string.speed_reading, Pacing.figure(speed, locale)))

@Composable
internal fun speedReading(speed: Double): String =
    speedReading(words(), speed, LocalConfiguration.current.locales[0])

data class SpeedState(val pace: Pace, val steps: List<Double>)

interface SpeedPresses {
    fun chooseSpeed(rate: Double)

    fun pitchFollowsSpeed(follows: Boolean)
}

private class ModelSpeedPresses(private val model: PlayerViewModel) : SpeedPresses {
    override fun chooseSpeed(rate: Double) = model.speed(rate)

    override fun pitchFollowsSpeed(follows: Boolean) = model.pitchFollowsSpeed(follows)
}

@Composable
internal fun SpeedSheet(model: PlayerViewModel, onDismiss: () -> Unit) {
    val playing by model.playing.collectAsStateWithLifecycle()
    val pace = playing?.pace ?: Pace.NORMAL
    val steps = remember { speedSteps() }
    val presses = remember(model) { ModelSpeedPresses(model) }
    ModalBottomSheet(onDismissRequest = onDismiss, modifier = Modifier.testTag("speed-sheet")) {
        SpeedContent(SpeedState(pace, steps), presses)
    }
}

@Composable
fun SpeedContent(
    state: SpeedState,
    presses: SpeedPresses,
    modifier: Modifier = Modifier,
) {
    val unfilled = ListItemDefaults.colors(containerColor = Color.Transparent)
    Column(modifier.navigationBarsPadding().padding(bottom = 16.dp)) {
        Text(
            stringResource(R.string.speed_title),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 24.dp),
        )
        state.pace.held?.let { hold ->
            Text(
                stringResource(Pacing.heldBy(hold)),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 4.dp),
            )
        }
        Spacer(Modifier.height(8.dp))
        Column(Modifier.selectableGroup()) {
            state.steps.forEach { step ->
                val chosen = step == state.pace.chosen
                ListItem(
                    headlineContent = { Text(speedReading(step)) },
                    trailingContent =
                        if (chosen) {
                            { Icon(Icons.Rounded.Check, contentDescription = null) }
                        } else null,
                    colors = unfilled,
                    modifier =
                        Modifier.selectable(
                            selected = chosen,
                            role = Role.RadioButton,
                            onClick = { presses.chooseSpeed(step) },
                        ),
                )
            }
        }
        HorizontalDivider(Modifier.padding(vertical = 8.dp))
        ListItem(
            headlineContent = { Text(stringResource(R.string.speed_pitch_follows)) },
            supportingContent = { Text(stringResource(R.string.speed_pitch_follows_detail)) },
            trailingContent = { Switch(checked = state.pace.pitchFollows, onCheckedChange = null) },
            colors = unfilled,
            modifier =
                Modifier.toggleable(
                    value = state.pace.pitchFollows,
                    role = Role.Switch,
                    onValueChange = presses::pitchFollowsSpeed,
                ),
        )
    }
}
