package org.resonate.android.ui.tools

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.HelpOutline
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Hearing
import androidx.compose.material.icons.rounded.QueryStats
import androidx.compose.material.icons.rounded.Verified
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import org.resonate.android.Bidi
import org.resonate.android.R
import org.resonate.android.nativecore.AnalysisReport
import org.resonate.android.nativecore.RecognitionCandidate
import org.resonate.android.nativecore.Track
import org.resonate.android.ui.Resonate
import org.resonate.android.ui.byline
import org.resonate.android.ui.components.Artwork
import org.resonate.android.ui.components.Page
import org.resonate.android.ui.components.SectionHeader
import org.resonate.android.ui.components.Sizes
import org.resonate.android.ui.components.SuppliedText
import org.resonate.android.ui.resonateViewModel
import org.resonate.android.ui.shownTitle
import org.resonate.android.words

class AnalysisViewModel(resonate: Resonate, private val id: ULong) : ViewModel() {
    private val features = resonate.features

    val report: StateFlow<AnalysisReport?> =
        features.analysis
            .map { it?.takeIf { found -> found.trackId == id } }
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    val busy: StateFlow<Boolean> =
        combine(features.analysisBusy, features.analysisTrack) { busy, track -> busy && track == id }
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), false)
    val progress: StateFlow<Float?> = features.analysisProgress
    val online: StateFlow<Boolean> = features.online
    val key: StateFlow<String> = features.recognitionKey
    val listening: StateFlow<Boolean> = features.recognitionBusy

    val candidates: StateFlow<List<RecognitionCandidate>> =
        combine(features.recognition, features.recognitionTrack) { found, track ->
                if (track == id) found else emptyList()
            }
            .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), emptyList())

    fun analyse() = features.analyse(id)

    fun cancel() = features.cancelAnalysis()

    fun recognise() = features.recognise(id)

    fun saveKey(value: String) = features.saveRecognitionKey(value.trim())
}

data class AnalysisState(
    val song: Track?,
    val report: AnalysisReport?,
    val busy: Boolean,
    val progress: State<Float?>,
    val key: String,
    val listening: Boolean,
    val candidates: List<RecognitionCandidate>,
    val online: Boolean,
)

interface AnalysisPresses {
    fun analyseSong()
    fun cancelSongAnalysis()
    fun recogniseSong()
    fun saveRecognitionKey(value: String)
}

private class ModelAnalysisPresses(private val model: AnalysisViewModel) : AnalysisPresses {
    override fun analyseSong() = model.analyse()

    override fun cancelSongAnalysis() = model.cancel()

    override fun recogniseSong() = model.recognise()

    override fun saveRecognitionKey(value: String) = model.saveKey(value)
}

@Composable
fun AnalysisScreen(track: ULong) {
    val song = rememberSong(track)
    val model = resonateViewModel(key = "analysis-$track") { AnalysisViewModel(it, track) }
    val report by model.report.collectAsStateWithLifecycle()
    val busy by model.busy.collectAsStateWithLifecycle()
    val progress = model.progress.collectAsStateWithLifecycle()
    val key by model.key.collectAsStateWithLifecycle()
    val listening by model.listening.collectAsStateWithLifecycle()
    val candidates by model.candidates.collectAsStateWithLifecycle()
    val online by model.online.collectAsStateWithLifecycle()
    AnalysisPage(
        AnalysisState(song, report, busy, progress, key, listening, candidates, online),
        ModelAnalysisPresses(model),
    )
}

@Composable
fun AnalysisPage(state: AnalysisState, presses: AnalysisPresses) {
    val song = state.song
    Page(stringResource(R.string.analysis_title)) { padding ->
        if (song == null) {
            MissingSong(padding)
            return@Page
        }
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopCenter) {
            LazyColumn(
                contentPadding = padding,
                modifier = Modifier.widthIn(max = 840.dp).fillMaxWidth().testTag("analysis-list"),
            ) {
                item(key = "song") { SongLine(song) }
                item(key = "run") { AnalyseControl(state, presses) }
                state.report?.let { found -> reportItems(found) }
                item(key = "recognise") { Recognition(state, presses) }
            }
        }
    }
}

@Composable
private fun SongLine(track: Track) {
    ListItem(
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        leadingContent = { Artwork(track, Sizes.rowArt, shape = MaterialTheme.shapes.medium) },
        supportingContent = { SuppliedText(track.byline, maxLines = 2, overflow = TextOverflow.Ellipsis) },
    ) { SuppliedText(track.shownTitle, maxLines = 2, overflow = TextOverflow.Ellipsis) }
}

@Composable
private fun AnalyseControl(state: AnalysisState, presses: AnalysisPresses) {
    val done = state.report != null
    Column(Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 8.dp)) {
        if (state.busy) {
            val progress = state.progress.value
            Card(
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
                shape = MaterialTheme.shapes.extraLarge,
            ) {
                Column(Modifier.padding(20.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                stringResource(R.string.analysis_reading),
                                style = MaterialTheme.typography.titleMedium,
                            )
                            Text(
                                progress?.let {
                                    stringResource(
                                        R.string.analysis_decoded,
                                        (it * 100).roundToInt(),
                                    )
                                } ?: stringResource(R.string.analysis_starting),

                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        TextButton(onClick = presses::cancelSongAnalysis, modifier = Modifier.testTag("cancel-analysis")) {
                            Icon(Icons.Rounded.Close, null, Modifier.size(ButtonDefaults.IconSize))
                            Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                            Text(stringResource(R.string.analysis_cancel))
                        }
                    }
                    Spacer(Modifier.height(16.dp))
                    val fraction = progress
                    if (fraction == null) LinearWavyProgressIndicator(Modifier.fillMaxWidth())
                    else LinearWavyProgressIndicator(progress = { fraction.coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                }
            }
        } else {
            Button(
                onClick = presses::analyseSong,
                contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
                modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag("analyse"),
            ) {
                Icon(Icons.Rounded.QueryStats, null, Modifier.size(ButtonDefaults.IconSize))
                Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                Text(
                    stringResource(
                        if (done) R.string.analysis_again else R.string.analysis_original_audio
                    )
                )
            }
            if (!done) {
                Text(
                    stringResource(R.string.analysis_explained),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 8.dp, start = 4.dp, end = 4.dp),
                )
            }
        }
    }
}

private fun LazyListScope.reportItems(report: AnalysisReport) {
    item(key = "verdict") { VerdictCard(verdictOf(words(), report.verdict)) }
    item(key = "waveform") {
        SectionHeader(stringResource(R.string.analysis_waveform))
        Plot { WaveformPlot(report.waveform) }
    }
    item(key = "spectrum") {
        SectionHeader(stringResource(R.string.analysis_spectrum))
        Plot { SpectrumPlot(report.spectrum, report.spectrumStepHz) }
    }
    item(key = "metrics") {
        SectionHeader(stringResource(R.string.analysis_levels))
        MetricGrid(metricsOf(words(), report))
    }
    if (report.feel.isHeard) {
        item(key = "feel") {
            SectionHeader(stringResource(R.string.feel_heading))
            MetricGrid(feelMetrics(words(), report.feel))
        }
    }
    if (report.findings.isNotEmpty()) {
        item(key = "findings") { SectionHeader(stringResource(R.string.analysis_findings)) }
        itemsIndexed(report.findings, key = { index, _ -> "finding-$index" }) { _, finding ->
            ListItem(
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                leadingContent = { Icon(Icons.Outlined.Info, null) },
            ) { Text(finding, style = MaterialTheme.typography.bodyLarge) }
        }
    }
}

@Composable
private fun VerdictCard(verdict: Verdict) {
    val scheme = MaterialTheme.colorScheme
    val (container, content, icon) =
        when (verdict.tone) {
            Tone.GOOD -> Triple(scheme.primaryContainer, scheme.onPrimaryContainer, Icons.Rounded.Verified)
            Tone.WARNING -> Triple(scheme.tertiaryContainer, scheme.onTertiaryContainer, Icons.Rounded.WarningAmber)
            Tone.BAD -> Triple(scheme.errorContainer, scheme.onErrorContainer, Icons.Rounded.ErrorOutline)
            Tone.NEUTRAL -> Triple(scheme.surfaceContainerHighest, scheme.onSurface, Icons.AutoMirrored.Rounded.HelpOutline)
        }
    Surface(
        color = container,
        contentColor = content,
        shape = MaterialTheme.shapes.extraLarge,
        modifier = Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 8.dp).testTag("verdict"),
    ) {
        Row(Modifier.padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(icon, null, Modifier.size(40.dp))
            Spacer(Modifier.width(16.dp))
            Column {
                Text(verdict.title, style = MaterialTheme.typography.titleLarge)
                Text(verdict.detail, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

@Composable
private fun Plot(content: @Composable () -> Unit) {
    Card(
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
        shape = MaterialTheme.shapes.extraLarge,
        modifier = Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter, vertical = 4.dp),
    ) {
        Box(Modifier.padding(16.dp)) { content() }
    }
}

@Composable
private fun WaveformPlot(values: List<Float>) {
    val primary = MaterialTheme.colorScheme.primary
    val tertiary = MaterialTheme.colorScheme.tertiary
    val heights = remember(values) { waveformHeights(values) }
    val described = stringResource(R.string.analysis_waveform_described)
    Box(
        Modifier.fillMaxWidth()
            .height(120.dp)
            .semantics { contentDescription = described }
            .drawWithCache {
                val brush = Brush.verticalGradient(listOf(tertiary, primary, tertiary))
                onDrawBehind {
                    if (heights.isEmpty()) return@onDrawBehind
                    val step = size.width / heights.size
                    val middle = size.height / 2
                    val bar = (step * 0.7f).coerceAtLeast(1f)
                    val corner = CornerRadius(bar / 2)
                    heights.forEachIndexed { index, value ->
                        val reach = (value.coerceIn(0f, 1f) * middle).coerceAtLeast(1f)
                        drawRoundRect(
                            brush,
                            topLeft = Offset(index * step + (step - bar) / 2, middle - reach),
                            size = Size(bar, reach * 2),
                            cornerRadius = corner,
                        )
                    }
                }
            }
    )
}

@Composable
private fun SpectrumPlot(levels: List<Float>, stepHz: Float) {
    val scheme = MaterialTheme.colorScheme
    val measurer = rememberTextMeasurer()
    val labels = MaterialTheme.typography.labelSmall.copy(color = scheme.onSurfaceVariant)
    val heights = remember(levels) { spectrumHeights(levels) }
    val marks = remember(levels, stepHz) { spectrumMarks(levels.size, stepHz) }
    val described = stringResource(R.string.analysis_spectrum_described)
    Box(
        Modifier.fillMaxWidth()
            .height(160.dp)
            .semantics { contentDescription = described }
            .drawWithCache {
                val texts = marks.map { (share, label) -> share to measurer.measure(label, labels) }
                val strip = (texts.maxOfOrNull { it.second.size.height } ?: 0) + 4.dp.toPx()
                val floor = size.height - strip
                val trace = Path()
                val fill = Path()
                if (heights.size >= 2) {
                    heights.forEachIndexed { index, height ->
                        val x = index.toFloat() / (heights.size - 1) * size.width
                        val y = floor - height * floor
                        if (index == 0) trace.moveTo(x, y) else trace.lineTo(x, y)
                    }
                    fill.addPath(trace)
                    fill.lineTo(size.width, floor)
                    fill.lineTo(0f, floor)
                    fill.close()
                }
                val wash =
                    Brush.verticalGradient(
                        listOf(scheme.primary.copy(alpha = 0.45f), scheme.primary.copy(alpha = 0.04f)),
                        endY = floor,
                    )
                val stroke = Stroke(1.5.dp.toPx())
                val rule = 1.dp.toPx() / 2
                onDrawBehind {
                    if (heights.size < 2) return@onDrawBehind
                    texts.forEach { (share, text) ->
                        val x = share * size.width
                        drawLine(scheme.outlineVariant, Offset(x, 0f), Offset(x, floor), rule)
                        drawText(text, topLeft = Offset(x - text.size.width / 2f, size.height - text.size.height))
                    }
                    drawPath(fill, wash)
                    drawPath(trace, scheme.primary, style = stroke)
                }
            }
    )
}

@Composable
private fun MetricGrid(metrics: List<Metric>) {
    BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = Sizes.gutter)) {
        val scale = LocalDensity.current.fontScale
        val columns =
            when {
                maxWidth >= 600.dp * scale -> 3
                maxWidth >= 300.dp * scale -> 2
                else -> 1
            }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            metrics.chunked(columns).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { metric -> MetricTile(metric, Modifier.weight(1f)) }
                    repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun MetricTile(metric: Metric, modifier: Modifier) {
    Surface(
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        shape = MaterialTheme.shapes.large,
        modifier = modifier,
    ) {
        Column(Modifier.padding(16.dp)) {
            Text(metric.label, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Spacer(Modifier.height(4.dp))
            Text(metric.value, style = MaterialTheme.typography.titleLarge.copy(fontFeatureSettings = "tnum"))
            Text(metric.detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun Recognition(state: AnalysisState, presses: AnalysisPresses) {
    val key = state.key
    val listening = state.listening
    val candidates = state.candidates
    val online = state.online
    var typed by rememberSaveable(key) { mutableStateOf(key) }
    val focus = LocalFocusManager.current
    Column {
        SectionHeader(stringResource(R.string.analysis_recognise_heading))
        Column(Modifier.padding(horizontal = Sizes.gutter)) {
            OutlinedTextField(
                value = typed,
                onValueChange = { typed = it },
                label = { Text(stringResource(R.string.analysis_key)) },
                supportingText = {
                    Text(
                        stringResource(
                            if (key.isBlank()) R.string.analysis_key_absent
                            else R.string.analysis_key_present
                        )
                    )
                },
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                keyboardActions =
                    KeyboardActions(onDone = {
                        focus.clearFocus()
                        presses.saveRecognitionKey(typed)
                    }),
                trailingIcon = {
                    if (typed.trim() != key)
                        TextButton(onClick = { presses.saveRecognitionKey(typed) }) {
                            Text(stringResource(R.string.analysis_key_save))
                        }
                },
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            FilledTonalButton(
                onClick = presses::recogniseSong,
                enabled = online && !listening,
                contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
                modifier = Modifier.testTag("recognise"),
            ) {
                if (listening) LoadingIndicator(Modifier.size(ButtonDefaults.IconSize))
                else Icon(Icons.Rounded.Hearing, null, Modifier.size(ButtonDefaults.IconSize))
                Spacer(Modifier.width(ButtonDefaults.IconSpacing))
                Text(
                    stringResource(
                        if (listening) R.string.analysis_listening else R.string.analysis_recognise
                    )
                )
            }
            if (!online) {
                Text(
                    stringResource(R.string.analysis_offline),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }
        }
        if (candidates.isNotEmpty()) {
            Spacer(Modifier.height(8.dp))
            candidates.forEach { candidate -> CandidateRow(candidate) }
            Text(
                stringResource(R.string.analysis_candidates_note),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = Sizes.gutter, vertical = 8.dp),
            )
        }
    }
}

@Composable
private fun CandidateRow(candidate: RecognitionCandidate) {
    val song = candidate.song
    ListItem(
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        leadingContent = { ScoreBadge(candidate.score) },
        supportingContent = {
            SuppliedText(
                listOf(song.artist, song.album).filter { it.isNotBlank() }.let(Bidi::joined),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        },
    ) {
        SuppliedText(
            song.title.ifBlank { stringResource(R.string.analysis_untitled) },
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun ScoreBadge(score: UInt) {
    val described = scoreOf(words(), score)
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        shape = MaterialTheme.shapes.medium,
        modifier =
            Modifier.heightIn(min = Sizes.rowArt).widthIn(min = Sizes.rowArt).semantics {
                contentDescription = described
            },
    ) {
        Box(Modifier.padding(8.dp), contentAlignment = Alignment.Center) {
            Text(
                stringResource(R.string.analysis_score_badge, score.coerceAtMost(100u).toInt()),

                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
    }
}
