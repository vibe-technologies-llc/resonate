package org.resonate.android.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

object CoverTiles {
    val gap = 10.dp

    @Composable
    fun edge(): Dp = COVER * LocalDensity.current.fontScale.coerceAtMost(COVER_GROWS_TO)

    private val COVER = 56.dp
    private const val COVER_GROWS_TO = 1.3f
}

@Composable
fun CoverTile(
    title: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    supplied: Boolean = false,
    spoken: String? = null,
    art: @Composable (Dp) -> Unit,
) {
    val edge = CoverTiles.edge()
    Row(
        modifier
            .heightIn(min = edge)
            .clip(MaterialTheme.shapes.medium)
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .clickable(role = Role.Button, onClick = onClick)
            .then(if (spoken == null) Modifier else Modifier.semantics { contentDescription = spoken }),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(edge).clearAndSetSemantics {}) { art(edge) }
        Spacer(Modifier.width(CoverTiles.gap))
        val lines = maxOf(TITLE_LINES, rememberTitleMaxLines())
        val padded = Modifier.weight(1f).padding(end = CoverTiles.gap, top = 6.dp, bottom = 6.dp)
        val shown = if (spoken == null) padded else padded.clearAndSetSemantics {}
        if (supplied) {
            SuppliedText(
                title,
                style = MaterialTheme.typography.titleSmall,
                maxLines = lines,
                overflow = TextOverflow.Ellipsis,
                modifier = shown,
            )
        } else {
            Text(
                title,
                style = MaterialTheme.typography.titleSmall,
                maxLines = lines,
                overflow = TextOverflow.Ellipsis,
                modifier = shown,
            )
        }
    }
}

@Composable
fun SymbolArt(icon: ImageVector, edge: Dp, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Box(modifier.size(edge).background(scheme.surfaceContainerHighest), contentAlignment = Alignment.Center) {
        Icon(icon, contentDescription = null, tint = scheme.primary, modifier = Modifier.size(edge * SYMBOL_SHARE))
    }
}

private const val TITLE_LINES = 2
private const val SYMBOL_SHARE = 0.4f
