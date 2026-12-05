package org.resonate.android.ui.home

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.resonate.android.NewReleases
import org.resonate.android.NewReleasesLook
import org.resonate.android.R
import org.resonate.android.nativecore.NewReleaseFound
import org.resonate.android.ui.LocalResonate
import org.resonate.android.ui.components.Picture
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.rememberPicture
import org.resonate.android.ui.library.CoverCard
import org.resonate.android.ui.library.NOT_HELD_COVER_ALPHA
import org.resonate.android.ui.library.Shelf
import org.resonate.android.ui.library.Shelves
import org.resonate.android.ui.navigation.Navigator
import org.resonate.android.ui.navigation.Screen

fun LazyListScope.newReleases(releases: List<NewReleaseFound>, look: NewReleasesLook, navigator: Navigator) {
    if (releases.isEmpty()) return
    item("new-releases-title") { SectionHeader(stringResource(R.string.new_releases_title)) }
    item("new-releases") {
        Shelf(releases, key = { it.group }, Modifier.testTag("home-new-releases")) { release ->
            NewReleaseCard(
                release,
                onOpen = { navigator.open(Screen.Artist(release.artist)) },
                onWant = { look.want(release) },
                onDismiss = { look.dismiss(release) },
            )
        }
    }
}

@Composable
private fun NewReleaseCard(
    release: NewReleaseFound,
    onOpen: () -> Unit,
    onWant: () -> Unit,
    onDismiss: () -> Unit,
) {
    val resonate = LocalResonate.current
    val edge = with(LocalDensity.current) { Shelves.albumWidth.roundToPx() }
    val sleeve =
        rememberPicture(release.group.takeIf { release.covered }?.let { "release-$it" }, edge) {
            resonate
                .read { native -> withContext(Dispatchers.IO) { native.unheldReleaseCover(release.group) } }
                .getOrNull()
        }
    CoverCard(
        title = release.title.ifBlank { stringResource(R.string.library_untitled) },
        detail = NewReleases.line(release),
        onClick = onOpen,
        modifier = Modifier.width(Shelves.albumWidth).testTag("new-release"),
        detailLines = NewReleases.detailLinesAt(LocalDensity.current.fontScale),
    ) {
        Box {
            Picture(
                sleeve,
                Modifier.fillMaxWidth().aspectRatio(1f).alpha(NOT_HELD_COVER_ALPHA),
                shape = MaterialTheme.shapes.large,
            )
            FilledTonalIconButton(
                onClick = onDismiss,
                modifier = Modifier.align(Alignment.TopEnd).padding(6.dp).size(MARK).testTag("dismiss-new-release"),
            ) {
                Icon(
                    Icons.Rounded.Close,
                    contentDescription = stringResource(R.string.new_releases_dismiss, release.title),
                    modifier = Modifier.size(MARK_ICON),
                )
            }
            FilledTonalIconButton(
                onClick = onWant,
                modifier = Modifier.align(Alignment.BottomEnd).padding(6.dp).size(WANT).testTag("want-new-release"),
            ) {
                Icon(Icons.Rounded.Download, contentDescription = stringResource(R.string.new_releases_want, release.title))
            }
        }
    }
}

private val MARK = 32.dp
private val MARK_ICON = 18.dp
private val WANT = 44.dp
