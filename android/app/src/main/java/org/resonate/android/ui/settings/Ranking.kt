package org.resonate.android.ui.settings

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.Dataset
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import org.resonate.android.ProviderAccountBook
import org.resonate.android.R
import org.resonate.android.nativecore.MusicProvider
import org.resonate.android.ui.components.DragHandle
import org.resonate.android.ui.components.Reorder
import org.resonate.android.ui.components.reorderActions
import org.resonate.android.ui.components.reorderable
import org.resonate.android.ui.navigation.Screen
import org.resonate.android.words

internal const val RESONATE_SCHEME = "resonate"
internal const val MUSICBRAINZ_SOURCE = "musicbrainz"

fun providerOf(scheme: String): MusicProvider? =
    when (scheme) {
        "subsonic" -> MusicProvider.SUBSONIC
        "jellyfin" -> MusicProvider.JELLYFIN
        "tidal" -> MusicProvider.TIDAL
        "apple-music" -> MusicProvider.APPLE_MUSIC
        "hifi-api" -> MusicProvider.HIFI_API
        "monochrome" -> MusicProvider.MONOCHROME
        else -> null
    }

fun schemeOf(provider: MusicProvider): String =
    when (provider) {
        MusicProvider.SUBSONIC -> "subsonic"
        MusicProvider.JELLYFIN -> "jellyfin"
        MusicProvider.TIDAL -> "tidal"
        MusicProvider.APPLE_MUSIC -> "apple-music"
        MusicProvider.HIFI_API -> "hifi-api"
        MusicProvider.MONOCHROME -> "monochrome"
    }

fun ProviderAccountBook?.signInOf(scheme: String): Screen? {
    val provider = providerOf(scheme) ?: return null
    val kept = this?.kept?.firstOrNull { it.account.provider == provider }
    return Screen.ProviderAccount(kept?.id ?: ProviderAccountBook.UNSAVED, provider.name)
}

internal fun iconOf(source: String): ImageVector =
    when (source) {
        RESONATE_SCHEME -> Icons.Rounded.GraphicEq
        MUSICBRAINZ_SOURCE -> Icons.Rounded.Dataset
        else -> providerOf(source)?.let(::iconFor) ?: Icons.Rounded.Cloud
    }

class RowRemoval(@StringRes val spoken: Int, val onRemove: () -> Unit)

@Composable
internal fun LazyItemScope.RankedRow(
    reorder: Reorder<*>,
    key: String,
    title: String,
    supporting: String,
    icon: ImageVector,
    place: Int,
    last: Int,
    onMove: (onto: Int) -> Unit,
    modifier: Modifier = Modifier,
    removal: RowRemoval? = null,
    trailing: @Composable () -> Unit = {},
    onClick: (() -> Unit)? = null,
) {
    SettingRow(
        title = title,
        icon = icon,
        supporting = supporting,
        onClick = onClick,
        trailing = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                trailing()
                DragHandle(reorder, key, title)
            }
        },
        modifier =
            modifier
                .then(reorderable(reorder, key))
                .reorderActions(
                    words(),
                    title,
                    removal = removal?.spoken,
                    onRemove = { removal?.onRemove?.invoke() },
                    onMoveUp = if (place > 0) ({ onMove(place - 1) }) else null,
                    onMoveDown = if (place < last) ({ onMove(place + 1) }) else null,
                ),
    )
}
