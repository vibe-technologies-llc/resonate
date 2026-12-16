package org.resonate.android.ui.player

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.Bookmark
import androidx.compose.material.icons.rounded.BookmarkAdd
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemColors
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.resonate.android.Looping
import org.resonate.android.R
import org.resonate.android.nativecore.Bookmark
import org.resonate.android.nativecore.LoopNudge
import org.resonate.android.nativecore.LoopSide
import org.resonate.android.nativecore.LoopedPassage
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.served
import org.resonate.android.ui.LocalResonate
import org.resonate.android.words

data class MarksState(
    val hasTrack: Boolean,
    val mayBookmark: Boolean,
    val looped: LoopedPassage?,
    val bookmarks: List<Bookmark>,
)

interface MarksPresses {
    fun loopFromHere()

    fun loopToHere()

    fun nudgeLoop(side: LoopSide, nudge: LoopNudge)

    fun clearLoop()

    fun bookmarkHere()

    fun jumpToBookmark(bookmark: Bookmark)

    fun renameBookmark(bookmark: Bookmark, name: String?)

    fun forgetBookmark(bookmark: Bookmark)
}

private class ModelMarksPresses(
    private val model: PlayerViewModel,
    private val marked: (suspend (MobilePlayer) -> Unit) -> Unit,
) : MarksPresses {
    override fun loopFromHere() = model.loopFromHere()

    override fun loopToHere() = model.loopToHere()

    override fun nudgeLoop(side: LoopSide, nudge: LoopNudge) = model.nudgeLoop(side, nudge)

    override fun clearLoop() = model.clearLoop()

    override fun bookmarkHere() = marked { native -> withContext(Dispatchers.IO) { native.bookmarkHere() } }

    override fun jumpToBookmark(bookmark: Bookmark) = model.jumpTo(bookmark)

    override fun renameBookmark(bookmark: Bookmark, name: String?) =
        marked { native -> withContext(Dispatchers.IO) { native.renameBookmark(bookmark.id, name) } }

    override fun forgetBookmark(bookmark: Bookmark) =
        marked { native -> withContext(Dispatchers.IO) { native.forgetBookmark(bookmark.id) } }
}

@Composable
internal fun MarksSheet(model: PlayerViewModel, onDismiss: () -> Unit) {
    val resonate = LocalResonate.current
    val scope = rememberCoroutineScope()
    val playing by model.playing.collectAsStateWithLifecycle()
    val track = playing?.track
    val song = track?.takeUnless { it.served }?.id
    var read by remember { mutableIntStateOf(0) }
    var bookmarks by remember(song) { mutableStateOf(emptyList<Bookmark>()) }
    val marked: (suspend (MobilePlayer) -> Unit) -> Unit =
        remember(resonate, scope) {
            { change ->
                resonate.attempt(scope) { native ->
                    change(native)
                    read++
                }
            }
        }
    val presses = remember(model, marked) { ModelMarksPresses(model, marked) }
    LaunchedEffect(song, read) {
        bookmarks =
            song?.let { id ->
                resonate
                    .read { native -> withContext(Dispatchers.IO) { native.bookmarksOf(id) } }
                    .getOrElse { emptyList() }
            } ?: emptyList()
    }
    ModalBottomSheet(onDismissRequest = onDismiss, modifier = Modifier.testTag("marks-sheet")) {
        MarksContent(
            MarksState(
                hasTrack = track != null,
                mayBookmark = song != null,
                looped = playing?.looped,
                bookmarks = bookmarks,
            ),
            presses,
        )
    }
}

@Composable
fun MarksContent(
    state: MarksState,
    presses: MarksPresses,
    modifier: Modifier = Modifier,
) {
    val words = words()
    var naming by remember { mutableStateOf<Bookmark?>(null) }
    val unfilled = ListItemDefaults.colors(containerColor = Color.Transparent)
    Column(
        modifier.navigationBarsPadding().verticalScroll(rememberScrollState()).padding(bottom = 16.dp)
    ) {
        Text(
            stringResource(R.string.marks_title),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 24.dp),
        )
        Spacer(Modifier.height(12.dp))
        LoopControls(presses, state.looped, enabled = state.hasTrack)
        HorizontalDivider(Modifier.padding(vertical = 8.dp))
        Text(
            stringResource(R.string.bookmarks_title),
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 4.dp),
        )
        ListItem(
            headlineContent = { Text(stringResource(R.string.bookmark_this_moment)) },
            supportingContent =
                if (state.hasTrack && !state.mayBookmark) {
                    { Text(stringResource(R.string.bookmarks_unkept)) }
                } else null,
            leadingContent = { Icon(Icons.Rounded.BookmarkAdd, contentDescription = null) },
            colors = unfilled,
            modifier =
                Modifier.testTag("bookmark-now").clickable(
                    enabled = state.mayBookmark,
                    role = Role.Button,
                    onClick = presses::bookmarkHere,
                ),
        )
        if (state.mayBookmark && state.bookmarks.isEmpty()) {
            Text(
                stringResource(R.string.bookmarks_none),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
            )
        }
        state.bookmarks.forEach { bookmark ->
            BookmarkRow(
                label = Looping.named(bookmark, words),
                colors = unfilled,
                onJump = { presses.jumpToBookmark(bookmark) },
                onName = { naming = bookmark },
                onForget = { presses.forgetBookmark(bookmark) },
            )
        }
    }
    naming?.let { bookmark ->
        NameBookmarkDialog(
            bookmark,
            save = { name -> presses.renameBookmark(bookmark, name) },
            dismiss = { naming = null },
        )
    }
}

@Composable
private fun LoopControls(presses: MarksPresses, looped: LoopedPassage?, enabled: Boolean) {
    val words = words()
    Column(Modifier.padding(horizontal = 24.dp)) {
        Text(stringResource(R.string.loop_title), style = MaterialTheme.typography.titleMedium)
        Text(
            looped?.let { Looping.reading(it, words) } ?: stringResource(R.string.loop_none),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(vertical = 4.dp),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilledTonalButton(
                onClick = presses::loopFromHere,
                enabled = enabled,
                modifier = Modifier.weight(1f).testTag("loop-from-here"),
            ) {
                Text(stringResource(R.string.loop_from_here))
            }
            FilledTonalButton(
                onClick = presses::loopToHere,
                enabled = enabled,
                modifier = Modifier.weight(1f).testTag("loop-to-here"),
            ) {
                Text(stringResource(R.string.loop_to_here))
            }
        }
        if (looped != null) {
            Nudges(
                stringResource(R.string.loop_start),
                stringResource(R.string.loop_start_earlier),
                stringResource(R.string.loop_start_later),
            ) { nudge ->
                presses.nudgeLoop(LoopSide.START, nudge)
            }
            if (looped.endMs != null) {
                Nudges(
                    stringResource(R.string.loop_end),
                    stringResource(R.string.loop_end_earlier),
                    stringResource(R.string.loop_end_later),
                ) { nudge ->
                    presses.nudgeLoop(LoopSide.END, nudge)
                }
            }
            TextButton(onClick = presses::clearLoop, modifier = Modifier.testTag("loop-clear")) {
                Text(stringResource(R.string.loop_clear))
            }
        }
    }
}

@Composable
private fun Nudges(label: String, earlier: String, later: String, nudge: (LoopNudge) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(label, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
        IconButton(onClick = { nudge(LoopNudge.EARLIER) }) {
            Icon(Icons.AutoMirrored.Rounded.KeyboardArrowLeft, contentDescription = earlier)
        }
        Spacer(Modifier.width(4.dp))
        IconButton(onClick = { nudge(LoopNudge.LATER) }) {
            Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, contentDescription = later)
        }
    }
}

@Composable
private fun BookmarkRow(
    label: String,
    colors: ListItemColors,
    onJump: () -> Unit,
    onName: () -> Unit,
    onForget: () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    ListItem(
        headlineContent = { Text(label) },
        leadingContent = { Icon(Icons.Rounded.Bookmark, contentDescription = null) },
        trailingContent = {
            Box {
                IconButton(onClick = { menu = true }) {
                    Icon(Icons.Rounded.MoreVert, contentDescription = stringResource(R.string.bookmark_more))
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.bookmark_name)) },
                        onClick = {
                            menu = false
                            onName()
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.bookmark_forget)) },
                        onClick = {
                            menu = false
                            onForget()
                        },
                    )
                }
            }
        },
        colors = colors,
        modifier =
            Modifier.fillMaxWidth()
                .clickable(role = Role.Button, onClickLabel = stringResource(R.string.bookmark_jump)) {
                    onJump()
                },
    )
}

@Composable
private fun NameBookmarkDialog(bookmark: Bookmark, save: (String?) -> Unit, dismiss: () -> Unit) {
    var name by rememberSaveable(bookmark.id.toLong()) { mutableStateOf(Looping.nameField(bookmark)) }
    val focus = remember { FocusRequester() }
    val saved = {
        save(Looping.nameKept(name))
        dismiss()
    }
    LaunchedEffect(Unit) { focus.requestFocus() }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(stringResource(R.string.bookmark_name_title)) },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it.take(BOOKMARK_NAME_AT_MOST) },
                label = { Text(stringResource(R.string.bookmark_name)) },
                supportingText = { Text(stringResource(R.string.bookmark_name_blank)) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { saved() }),
                modifier = Modifier.focusRequester(focus).testTag("bookmark-name"),
            )
        },
        confirmButton = { TextButton(onClick = saved) { Text(stringResource(R.string.bookmark_name_save)) } },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.bookmark_name_cancel)) } },
    )
}

private const val BOOKMARK_NAME_AT_MOST = 80
