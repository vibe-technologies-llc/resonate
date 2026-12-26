package org.resonate.android.ui.components

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

@Composable
fun SheetTitle(
    title: String,
    modifier: Modifier = Modifier,
    detail: String? = null,
    supplied: Boolean = false,
    trailing: (@Composable RowScope.() -> Unit)? = null,
) {
    val named = Modifier.semantics { heading() }
    val style = MaterialTheme.typography.titleLarge
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = Sizes.gutter, end = if (trailing == null) Sizes.gutter else TRAILING_END)
            .padding(bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            if (supplied)
                SuppliedText(title, named, style = style, maxLines = TITLE_LINES, overflow = TextOverflow.Ellipsis)
            else Text(title, named, style = style, maxLines = TITLE_LINES, overflow = TextOverflow.Ellipsis)
            if (detail != null) QuietLine(detail, Modifier.padding(top = 2.dp))
        }
        trailing?.invoke(this)
    }
}

@Composable
fun SheetSection(title: String, modifier: Modifier = Modifier, trailing: (@Composable RowScope.() -> Unit)? = null) {
    Row(
        modifier
            .fillMaxWidth()
            .padding(start = Sizes.gutter, end = if (trailing == null) Sizes.gutter else TRAILING_END)
            .padding(top = 16.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            title,
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.weight(1f).semantics { heading() },
        )
        trailing?.invoke(this)
    }
}

private val TRAILING_END = 4.dp

private const val TITLE_LINES = 2
