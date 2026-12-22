package org.resonate.android.ui.components

import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.TrendingUp
import androidx.compose.material.icons.outlined.BookmarkBorder
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.HighQuality
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import org.resonate.android.R
import org.resonate.android.ui.Mix
import org.resonate.android.ui.navigation.Screen

private class PlaceNamed(@StringRes val title: Int, val icon: ImageVector, val screen: Screen)

private val browsePlaces =
    listOf(
        PlaceNamed(R.string.browse_favourites, Icons.Rounded.Favorite, Screen.Favourites),
        PlaceNamed(
            Mix.RECENTLY_ADDED.title,
            Icons.Rounded.Schedule,
            Screen.Mix(Mix.RECENTLY_ADDED),
        ),
        PlaceNamed(
            Mix.MOST_PLAYED.title,
            Icons.AutoMirrored.Rounded.TrendingUp,
            Screen.Mix(Mix.MOST_PLAYED),
        ),
        PlaceNamed(Mix.NEVER_HEARD.title, Icons.Rounded.Explore, Screen.Mix(Mix.NEVER_HEARD)),
        PlaceNamed(
            Mix.HIGH_RESOLUTION.title,
            Icons.Rounded.HighQuality,
            Screen.Mix(Mix.HIGH_RESOLUTION),
        ),
        PlaceNamed(R.string.settings_wanted_title, Icons.Outlined.BookmarkBorder, Screen.Wanted),
    )

private val COLUMN_NARROWEST = 156.dp
private val WIDEST = 640.dp
private val PLACE_HEIGHT = 48.dp

private const val COLUMNS_AT_MOST = 3

@Composable
fun BrowsePlaces(open: (Screen) -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        SectionHeader(stringResource(R.string.search_browse))
        BoxWithConstraints(Modifier.padding(horizontal = Sizes.gutter).widthIn(max = WIDEST).fillMaxWidth()) {
            val columns =
                if (rememberLargeText()) 1 else (maxWidth / COLUMN_NARROWEST).toInt().coerceIn(1, COLUMNS_AT_MOST)
            Column {
                browsePlaces.chunked(columns).forEach { places ->
                    Row(Modifier.fillMaxWidth()) {
                        places.forEach { place ->
                            BrowsePlace(place, Modifier.weight(1f)) { open(place.screen) }
                        }
                        repeat(columns - places.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
    }
}

@Composable
private fun BrowsePlace(tile: PlaceNamed, modifier: Modifier, onClick: () -> Unit) {
    Row(
        modifier
            .clip(MaterialTheme.shapes.small)
            .clickable(role = Role.Button, onClick = onClick)
            .testTag("browse-tile")
            .heightIn(min = PLACE_HEIGHT)
            .padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            tile.icon,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier.size(22.dp),
        )
        Text(stringResource(tile.title), style = MaterialTheme.typography.bodyLarge)
    }
}
