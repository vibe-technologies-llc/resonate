package org.resonate.android.ui.together

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.automirrored.rounded.Send
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.isActive
import org.resonate.android.R
import org.resonate.android.Together
import org.resonate.android.TogetherWords
import org.resonate.android.nativecore.ListeningParty
import org.resonate.android.nativecore.PartyReactionKind
import org.resonate.android.nativecore.PartySaying
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.EmptyState
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.settings.ButtonRow
import org.resonate.android.ui.settings.Footnote
import org.resonate.android.ui.settings.Note
import org.resonate.android.ui.settings.NoticeCard
import org.resonate.android.ui.settings.SettingRow
import org.resonate.android.ui.settings.SettingsList
import org.resonate.android.words

const val PARTY_READ_EVERY_MS = 500L
const val CHAT_LINES_SHOWN = 40
private const val END_KEY = "end"

class PartyViewModel(private val resonate: Resonate) : ViewModel() {
    val together = resonate.features.together
    val party = together.party

    suspend fun follow() {
        resonate.read { together.readParty() }
        party
            .map { it != null }
            .distinctUntilChanged()
            .collectLatest { active ->
                if (!active) return@collectLatest
                while (currentCoroutineContext().isActive) {
                    delay(PARTY_READ_EVERY_MS)
                    resonate.read { together.readParty() }
                }
            }
    }
}

interface PartyPresses {
    fun beginListeningParty()

    fun pasteAPartyLink()

    fun sayAtTheParty(words: String)

    fun reactAtTheParty(reaction: PartyReactionKind)

    fun makePartyHost(person: ByteArray)

    fun removeFromParty(person: ByteArray)

    fun passOverPartyRequest(request: ByteArray)

    fun playPartyRequestNext(request: ByteArray)

    fun leaveTheParty()
}

private class ModelPartyPresses(
    private val together: Together,
    private val paste: () -> Unit,
) : PartyPresses {
    override fun beginListeningParty() = together.beginParty()

    override fun pasteAPartyLink() = paste()

    override fun sayAtTheParty(words: String) = together.say(words)

    override fun reactAtTheParty(reaction: PartyReactionKind) = together.react(reaction)

    override fun makePartyHost(person: ByteArray) = together.handOver(person)

    override fun removeFromParty(person: ByteArray) = together.turnOut(person)

    override fun passOverPartyRequest(request: ByteArray) = together.passOver(request)

    override fun playPartyRequestNext(request: ByteArray) = together.playNext(request)

    override fun leaveTheParty() = together.leaveParty()
}

@Composable
fun PartyScreen() {
    val model = resonateViewModel { PartyViewModel(it) }
    val party by model.party.collectAsStateWithLifecycle()
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { model.follow() }
    }
    val paste by rememberUpdatedState(rememberPasteALink())
    val presses = remember(model) { ModelPartyPresses(model.together) { paste() } }
    val shareTitle = stringResource(R.string.party_link_title)
    val linkSays = stringResource(R.string.party_link_says)
    PartyPage(party, presses) { link ->
        InvitationLink(linkSays, link, shareTitle, "party", qrAtFirst = true)
    }
}

@Composable
fun PartyPage(
    party: ListeningParty?,
    presses: PartyPresses,
    invitation: @Composable (String) -> Unit,
) {
    Page(stringResource(R.string.party_title)) { padding ->
        if (party == null) {
            Column(
                Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                NoParty(presses)
            }
        } else {
            SettingsList(padding, Modifier.testTag("party-list")) {
                item(key = "party") { AtTheParty(party, presses, invitation) }
            }
        }
    }
}

@Composable
private fun NoParty(presses: PartyPresses) {
    EmptyState(
        Icons.Rounded.Groups,
        stringResource(R.string.party_listen_together),
        Modifier.testTag("party-empty"),
        detail = stringResource(R.string.party_no_party_yet),
        action = stringResource(R.string.party_begin),
        onAction = presses::beginListeningParty,
        second = {
            TextButton(onClick = presses::pasteAPartyLink, modifier = Modifier.testTag("party-paste")) {
                Text(stringResource(R.string.party_paste_a_link))
            }
        },
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Chat(party: ListeningParty, presses: PartyPresses) {
    val words = words()
    var typed by rememberSaveable { mutableStateOf("") }
    val send = {
        if (typed.isNotBlank()) {
            presses.sayAtTheParty(typed)
            typed = ""
        }
    }
    SectionHeader(stringResource(R.string.party_chat))
    if (party.chat.isEmpty()) Note(stringResource(R.string.party_nothing_said_yet))
    party.chat.takeLast(CHAT_LINES_SHOWN).forEach { line ->
        val heard = TogetherWords.lineHeard(words, line)
        SettingRow(
            title = TogetherWords.saidBy(words, line),
            icon = Icons.Rounded.ChatBubbleOutline,
            supporting =
                when (val saying = line.saying) {
                    is PartySaying.Words -> saying.text
                    is PartySaying.Reaction -> TogetherWords.reactionDrawn(saying.reaction)
                },
            modifier = Modifier.semantics(mergeDescendants = true) { contentDescription = heard }.testTag("party-line"),
        )
    }
    FlowRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
        PartyReactionKind.entries.forEach { reaction ->
            val named = stringResource(R.string.party_react_with, TogetherWords.reactionNamed(words, reaction))
            TextButton(
                onClick = { presses.reactAtTheParty(reaction) },
                modifier = Modifier.semantics { contentDescription = named }.testTag("party-react"),
            ) {
                Text(TogetherWords.reactionDrawn(reaction), style = MaterialTheme.typography.titleLarge)
            }
        }
    }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OutlinedTextField(
            value = typed,
            onValueChange = { typed = it },
            placeholder = { Text(stringResource(R.string.party_say_something)) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
            keyboardActions = KeyboardActions(onSend = { send() }),
            modifier = Modifier.weight(1f).testTag("party-chat-field"),
        )
        IconButton(onClick = send, enabled = typed.isNotBlank(), modifier = Modifier.testTag("party-chat-send")) {
            Icon(Icons.AutoMirrored.Rounded.Send, stringResource(R.string.party_send))
        }
    }
}

@Composable
private fun AtTheParty(
    party: ListeningParty,
    presses: PartyPresses,
    invitation: @Composable (String) -> Unit,
) {
    val press = rememberSecondPress()
    val over = TogetherWords.isOver(party.connection)
    val words = words()
    Column {
        TogetherWords.connection(words, party.connection)?.let { said ->
            NoticeCard(
                if (over) Icons.Rounded.ErrorOutline else Icons.Rounded.Sync,
                said,
                Modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag("party-connection"),
                error = over,
            )
        }
        if (over) {
            ButtonRow {
                Button(onClick = presses::leaveTheParty, modifier = Modifier.testTag("party-close")) {
                    Text(stringResource(R.string.party_close))
                }
            }
            return@Column
        }
        party.song?.let { song ->
            SectionHeader(stringResource(R.string.party_playing_now))
            SettingRow(
                title = song.title,
                icon = Icons.Rounded.MusicNote,
                supporting = song.artist.ifBlank { null },
                modifier = Modifier.testTag("party-song"),
            )
        }
        if (party.hosting) {
            SectionHeader(stringResource(R.string.party_invite_people))
            invitation(party.link)
        } else {
            Note(
                TogetherWords.following(words, party.following, party.streamedBy),
                Modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag("party-following"),
            )
        }
        if (party.people.isNotEmpty()) SectionHeader(stringResource(R.string.party_here))
        party.people.forEach { person ->
            SettingRow(
                title = TogetherWords.person(words, person),
                icon = Icons.Rounded.Person,
                supporting = if (person.isHost) stringResource(R.string.party_host) else null,
                trailing =
                    if (party.hosting && !person.isMe) {
                        {
                            val handing = "hand-over-" + person.id.joinToString("") { "%02x".format(it) }
                            Row {
                                TextButton(
                                    onClick = { press.press(handing) { presses.makePartyHost(person.id) } },
                                    modifier = Modifier.testTag("party-hand-over"),
                                ) {
                                    Text(press.label(handing, stringResource(R.string.party_make_host)))
                                }
                                TextButton(
                                    onClick = { presses.removeFromParty(person.id) },
                                    modifier = Modifier.testTag("party-remove"),
                                ) {
                                    Text(stringResource(R.string.party_remove))
                                }
                            }
                        }
                    } else null,
                modifier = Modifier.testTag("party-person"),
            )
        }
        party.handing?.let { handing ->
            Note(
                TogetherWords.handing(words, handing),
                Modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag("party-handing"),
            )
        }
        if (party.hosting && party.requests.isNotEmpty()) {
            SectionHeader(stringResource(R.string.party_asked_for))
            party.requests.forEach { request ->
                SettingRow(
                    title = request.title,
                    icon = Icons.Rounded.MusicNote,
                    supporting = request.artist.ifBlank { null },
                    modifier = Modifier.testTag("party-request"),
                )
                ButtonRow {
                    TextButton(onClick = { presses.passOverPartyRequest(request.id) }) {
                        Text(stringResource(R.string.party_pass))
                    }
                    OutlinedButton(onClick = { presses.playPartyRequestNext(request.id) }) {
                        Text(stringResource(R.string.party_play_next))
                    }
                }
            }
        }
        Chat(party, presses)
        if (!party.hosting) Note(stringResource(R.string.party_asks_the_host))
        ButtonRow {
            OutlinedButton(
                onClick = {
                    if (party.hosting) press.press(END_KEY) { presses.leaveTheParty() }
                    else presses.leaveTheParty()
                },
                colors =
                    ButtonDefaults.outlinedButtonColors(
                        contentColor = MaterialTheme.colorScheme.error
                    ),
                modifier = Modifier.testTag("party-leave"),
            ) {
                Icon(Icons.AutoMirrored.Rounded.Logout, null, Modifier.padding(end = 8.dp))
                Text(
                    if (party.hosting)
                        press.label(END_KEY, stringResource(R.string.party_notification_end))
                    else stringResource(R.string.party_notification_leave)
                )
            }
        }
        party.roundTripMs?.let { Footnote(TogetherWords.roundTrip(words, it)) }
        party.apart?.let { Footnote(TogetherWords.apart(words, it)) }
    }
}
