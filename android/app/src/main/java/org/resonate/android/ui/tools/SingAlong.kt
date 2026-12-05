package org.resonate.android.ui.tools

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import org.resonate.android.R
import org.resonate.android.nativecore.SingAlongRefusal
import org.resonate.android.nativecore.Snapshot
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.library.snapshotPart

private const val QUIET_REASON_ALPHA = 0.6f

data class SingingAlong(val chosen: Boolean, val refused: SingAlongRefusal?)

fun Snapshot.singingAlong() = SingingAlong(chosen = singAlong, refused = singAlongRefused)

@StringRes
fun SingAlongRefusal.words(): Int =
    when (this) {
        SingAlongRefusal.MONO_SOURCE -> R.string.sing_along_mono
        SingAlongRefusal.SURROUND_SOURCE -> R.string.sing_along_surround
        SingAlongRefusal.OUTPUT_NOT_STEREO -> R.string.sing_along_not_stereo
        SingAlongRefusal.REACHES_THE_DEVICE_UNTOUCHED -> R.string.sing_along_untouched
    }

@Composable
fun SingAlongSwitch(modifier: Modifier = Modifier) {
    val resonate = LocalResonate.current
    val singing by resonate.snapshotPart { it?.singingAlong() }
    val now = singing ?: return
    Column(modifier.fillMaxWidth().padding(horizontal = 24.dp).testTag("sing-along")) {
        Row(
            Modifier.fillMaxWidth()
                .heightIn(min = 48.dp)
                .toggleable(
                    value = now.chosen,
                    role = Role.Switch,
                    onValueChange = { on -> resonate.library.request { it.setSingAlong(on) } },
                )
                .testTag("sing-along-switch"),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(stringResource(R.string.sing_along), style = MaterialTheme.typography.labelLarge)
            Switch(checked = now.chosen, onCheckedChange = null)
        }
        now.refused?.let { refused ->
            Text(
                stringResource(refused.words()),
                style = MaterialTheme.typography.bodySmall,
                color = LocalContentColor.current.copy(alpha = QUIET_REASON_ALPHA),
                modifier = Modifier.padding(bottom = 8.dp).testTag("sing-along-refused"),
            )
        }
    }
}
