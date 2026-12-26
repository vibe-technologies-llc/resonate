package org.resonate.android.ui.equaliser

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.resonate.android.R
import org.resonate.android.nativecore.ListeningTest
import org.resonate.android.nativecore.MobilePlayer
import org.resonate.android.nativecore.TestArm
import org.resonate.android.nativecore.TestHear
import org.resonate.android.nativecore.TestStanding
import org.resonate.android.nativecore.TestedSetting
import org.resonate.android.nativecore.listeningTestLengths
import org.resonate.android.nativecore.settingTestByDefault
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.rememberLargeText
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.settings.ButtonRow
import org.resonate.android.ui.settings.Choice
import org.resonate.android.ui.settings.Note
import org.resonate.android.ui.settings.SettingsList
import org.resonate.android.ui.settings.phaseChoices
import org.resonate.android.ui.settings.qualityChoices
import org.resonate.android.ui.settings.restorationChoices
import org.resonate.android.words

class ListeningTestViewModel(private val resonate: Resonate) : ViewModel() {
    private val library = resonate.library
    private val testing = MutableStateFlow(ListeningTestView.unread)

    val listening: StateFlow<ListeningTestView> = testing.asStateFlow()

    init {
        viewModelScope.launch {
            val lengths = withContext(Dispatchers.Default) { listeningTestLengths() }
            testing.update { it.copy(lengths = lengths) }
        }
    }

    fun chooseTesting(tested: Testing) {
        val view = testing.value
        if (view.run != null || view.beginning) return
        val kind = tested.kind
        val kept = library.preferences.value
        val against = if (kind == null || kept == null) null else settingTestByDefault(kind, kept)
        testing.update { it.testing(tested, against) }
    }

    fun against(setting: TestedSetting) {
        testing.update { it.against(setting) }
    }

    fun beginTest(trials: UInt) {
        val view = testing.value
        if (view.run != null || view.beginning) return
        val tested = view.testing
        val curve = library.preferences.value?.equaliser
        val setting = view.against
        val start: (MobilePlayer) -> ListeningTest =
            when {
                tested == Testing.Equaliser && curve != null -> { native ->
                        native.beginListeningTest(curve, trials)
                    }
                tested != Testing.Equaliser && setting != null -> { native ->
                        native.beginSettingTest(setting, trials)
                    }
                else -> return
            }
        testing.update { it.beginning() }
        resonate.attempt(viewModelScope) { native ->
            try {
                val test = withContext(Dispatchers.Default) { start(native) }
                testing.update { it.begun(test, tested) }
            } finally {
                testing.update { if (it.run == null) it.failedToBegin() else it }
            }
        }
    }

    fun hear(hear: TestHear) {
        val test = testing.value.run?.test ?: return
        resonate.attempt(viewModelScope) { native ->
            withContext(Dispatchers.Default) { native.hearInListeningTest(test, hear) }
            testing.update { it.stood(test.standing()) }
        }
    }

    fun say(arm: TestArm) {
        val test = testing.value.run?.test ?: return
        resonate.attempt(viewModelScope) { _ ->
            test.answer(arm)
            testing.update { it.stood(test.standing()) }
        }
    }

    fun endTest() {
        val run = testing.value.run ?: return
        testing.update { it.ended() }
        library.request { native -> native.endListeningTest() }
        run.test.close()
    }

    override fun onCleared() {
        endTest()
    }
}

data class RunningTest(val standing: TestStanding, val testing: Testing)

data class ListeningPageState(
    val lengths: List<UInt>,
    val run: RunningTest?,
    val beginning: Boolean,
    val testing: Testing,
    val against: TestedSetting?,
)

fun ListeningTestView.paged() =
    ListeningPageState(
        lengths = lengths,
        run = run?.let { RunningTest(it.standing, it.testing) },
        beginning = beginning,
        testing = testing,
        against = against,
    )

interface ListeningPresses {
    fun chooseTested(tested: Testing)

    fun chooseAgainst(setting: TestedSetting)

    fun beginListening(trials: UInt)

    fun hearArm(hear: TestHear)

    fun sayArm(arm: TestArm)

    fun endListening()
}

private class ModelListeningPresses(private val model: ListeningTestViewModel) : ListeningPresses {
    override fun chooseTested(tested: Testing) = model.chooseTesting(tested)

    override fun chooseAgainst(setting: TestedSetting) = model.against(setting)

    override fun beginListening(trials: UInt) = model.beginTest(trials)

    override fun hearArm(hear: TestHear) = model.hear(hear)

    override fun sayArm(arm: TestArm) = model.say(arm)

    override fun endListening() = model.endTest()
}

@Composable
fun ListeningTestScreen() {
    val model = resonateViewModel { ListeningTestViewModel(it) }
    val view by model.listening.collectAsStateWithLifecycle()
    val presses = remember(model) { ModelListeningPresses(model) }
    ListeningTestPage(view.paged(), presses)
}

@Composable
fun ListeningTestPage(state: ListeningPageState, presses: ListeningPresses) {
    val run = state.run
    val words = words()
    Page(stringResource(R.string.equaliser_listening_test)) { padding ->
        SettingsList(padding) {
            if (run == null) {
                item(key = "choose") {
                    SectionHeader(stringResource(R.string.equaliser_test_what))
                    TestingChoices(state, presses)
                    Note(howWords(words, state.testing))
                }
                val against = state.against?.takeIf { state.testing != Testing.Equaliser }
                if (against != null) {
                    item(key = "against") { Against(against, presses) }
                }
                item(key = "begin") {
                    SectionHeader(stringResource(R.string.equaliser_test_trials))
                    ButtonRow(start = true) {
                        if (state.lengths.isEmpty()) {
                            Spacer(Modifier.height(ButtonDefaults.MinHeight))
                        }
                        state.lengths.forEach { trials ->
                            FilledTonalButton(
                                onClick = { presses.beginListening(trials) },
                                enabled = !state.beginning,
                                contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
                                modifier = Modifier.testTag("listening-begin-$trials"),
                            ) {
                                Icon(
                                    Icons.Rounded.PlayArrow,
                                    null,
                                    Modifier.size(ButtonDefaults.IconSize),
                                )
                                Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                                Text(
                                    if (state.beginning) beginningWords(words, state.testing)
                                    else
                                        pluralStringResource(
                                            R.plurals.equaliser_test_begin,
                                            trials.toInt(),
                                            trials.toInt(),
                                        )
                                )
                            }
                        }
                    }
                }
            } else {
                item(key = "run") { Running(run, presses) }
            }
        }
    }
}

@Composable
private fun Running(run: RunningTest, presses: ListeningPresses) {
    val standing = run.standing
    val words = words()
    SectionHeader(stringResource(run.testing.label))
    Column(
        Modifier.padding(horizontal = Sizes.gutter, vertical = 4.dp)
            .semantics { liveRegion = LiveRegionMode.Polite }
            .testTag("listening-standing")
    ) {
        Text(standingWords(words, standing), style = MaterialTheme.typography.titleMedium)
        Text(
            heardWords(words, standing),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (standing.verdicts.isNotEmpty()) {
            Text(
                verdictsInALine(standing),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        lastWords(words, standing)?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (standing.finished) {
            Text(conclusionWords(words, standing), style = MaterialTheme.typography.bodyLarge)
        }
    }
    if (!standing.finished) {
        val arms = listOf("A" to TestHear.A, "B" to TestHear.B, "X" to TestHear.X)
        if (rememberLargeText()) {
            ButtonRow(start = true) { arms.forEach { (label, hear) -> HearButton(label, hear, presses) } }
        } else {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                arms.forEach { (label, hear) -> HearButton(label, hear, presses, Modifier.weight(1f)) }
            }
        }
        ButtonRow(start = true) {
            SayButton(stringResource(R.string.equaliser_test_x_is_a), TestArm.A, presses)
            SayButton(stringResource(R.string.equaliser_test_x_is_b), TestArm.B, presses)
        }
    }
    ButtonRow(start = true) {
        OutlinedButton(
            onClick = presses::endListening,
            contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
            modifier = Modifier.testTag("listening-end"),
        ) {
            Icon(Icons.Rounded.Stop, null, Modifier.size(ButtonDefaults.IconSize))
            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
            Text(
                stringResource(
                    if (standing.finished) R.string.equaliser_test_done
                    else R.string.equaliser_test_end
                )
            )
        }
    }
    Note(howWords(words, run.testing))
}

@Composable
private fun TestingChoices(state: ListeningPageState, presses: ListeningPresses) {
    FlowRow(
        Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Testing.entries.forEach { testing ->
            FilterChip(
                selected = state.testing == testing,
                onClick = { presses.chooseTested(testing) },
                enabled = !state.beginning,
                label = { Text(stringResource(testing.label)) },
                modifier = Modifier.testTag("listening-testing-${testing.name}"),
            )
        }
    }
}

@Composable
private fun Against(setting: TestedSetting, presses: ListeningPresses) {
    val words = words()
    val bIs = stringResource(R.string.equaliser_test_b_is)
    SectionHeader(stringResource(R.string.equaliser_test_against))
    Note(playedAsWords(words, setting), Modifier.testTag("listening-a"))
    when (setting) {
        is TestedSetting.Restoration ->
            AgainstRow(
                bIs,
                restorationChoices.filter { it.value != setting.a },
                setting.b,
                "restoration",
            ) {
                presses.chooseAgainst(setting.copy(b = it))
            }
        is TestedSetting.Resampling -> {
            AgainstRow(
                stringResource(R.string.equaliser_test_b_quality),
                qualityChoices,
                setting.bQuality,
                "quality",
            ) {
                presses.chooseAgainst(setting.copy(bQuality = it))
            }
            AgainstRow(
                stringResource(R.string.equaliser_test_b_phase),
                phaseChoices,
                setting.bPhase,
                "phase",
            ) {
                presses.chooseAgainst(setting.copy(bPhase = it))
            }
        }
        is TestedSetting.Dither ->
            AgainstRow(
                bIs,
                ditherChoices(words).filter { it.value != setting.a },
                setting.b,
                "dither",
            ) {
                presses.chooseAgainst(setting.copy(b = it))
            }
    }
}

@Composable
private fun <T> AgainstRow(
    caption: String,
    choices: List<Choice<T>>,
    selected: T,
    tag: String,
    onChoose: (T) -> Unit,
) {
    Text(
        caption,
        style = MaterialTheme.typography.labelLarge,
        modifier =
            Modifier.padding(horizontal = Sizes.gutter, vertical = 4.dp).semantics { heading() },
    )
    FlowRow(
        Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        choices.forEach { choice ->
            FilterChip(
                selected = selected == choice.value,
                onClick = { onChoose(choice.value) },
                label = { Text(choice.label) },
                modifier = Modifier.testTag("listening-against-$tag-${choice.label}"),
            )
        }
    }
}

@Composable
private fun HearButton(
    label: String,
    hear: TestHear,
    presses: ListeningPresses,
    modifier: Modifier = Modifier,
) {
    FilledTonalButton(
        onClick = { presses.hearArm(hear) },
        contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
        modifier = modifier.testTag("listening-hear-$label"),
    ) {
        Icon(Icons.Rounded.PlayArrow, null, Modifier.size(ButtonDefaults.IconSize))
        Spacer(Modifier.width(ButtonDefaults.IconSpacing))
        Text(stringResource(R.string.equaliser_test_hear, label), maxLines = 1)
    }
}

@Composable
private fun SayButton(label: String, arm: TestArm, presses: ListeningPresses) {
    OutlinedButton(
        onClick = { presses.sayArm(arm) },
        contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
        modifier = Modifier.testTag("listening-say-${arm.name}"),
    ) {
        Icon(Icons.Rounded.Check, null, Modifier.size(ButtonDefaults.IconSize))
        Spacer(Modifier.width(ButtonDefaults.IconSpacing))
        Text(label)
    }
}
