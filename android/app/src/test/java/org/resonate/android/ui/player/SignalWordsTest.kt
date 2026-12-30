package org.resonate.android.ui.player

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Usb
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.resonate.android.Bidi
import org.resonate.android.English
import org.resonate.android.nativecore.OutputPath
import org.resonate.android.nativecore.Polarity
import org.resonate.android.nativecore.RouteKind
import org.resonate.android.nativecore.SignalBalance
import org.resonate.android.nativecore.SignalFormat
import org.resonate.android.nativecore.SignalMode
import org.resonate.android.nativecore.SignalPath
import org.resonate.android.nativecore.SignalRoute
import org.resonate.android.nativecore.SignalSource
import org.resonate.android.nativecore.SignalStage

class SignalWordsTest {
    private val flac = SignalSource("FLAC", true, 44_100u, 16u, 2u)

    private fun route(
        kind: RouteKind?,
        name: String?,
        format: SignalFormat = SignalFormat(44_100u, 16u, false, 2u),
        path: OutputPath? = null,
    ) = SignalRoute(kind, name, format, path)

    private fun path(
        mode: SignalMode,
        stages: List<SignalStage> = emptyList(),
        route: SignalRoute = route(RouteKind.USB, "FiiO K5"),
        source: SignalSource = flac,
        foldedThrough: UInt? = null,
        balance: SignalBalance? = null,
    ) = SignalPath(source, stages, foldedThrough, balance, mode, route)

    @Test
    fun theCompactLineSaysTheSourceAndWhatReachesTheOutput() {
        val untouched = path(SignalMode.BIT_PERFECT)
        val mixed = path(SignalMode.MIXED, route = route(RouteKind.BLUETOOTH, "Buds", path = OutputPath.MIXED))

        assertEquals("FLAC · ${Bidi.leftToRight("44.1 kHz")} · 16 bit · Bit-perfect", SignalWords.compact(English, untouched))
        assertEquals("FLAC · ${Bidi.leftToRight("44.1 kHz")} · 16 bit · Mixed", SignalWords.compact(English, mixed))
        assertEquals(
            "Signal path: FLAC · ${Bidi.leftToRight("44.1 kHz")} · 16 bit · Bit-perfect · FiiO K5",
            SignalWords.described(English, untouched),
        )
    }

    @Test
    fun aStageThatChangesTheFormatSaysWhatItChangedFromAndTo() {
        val surround = SignalSource("FLAC", true, 96_000u, 24u, 6u)
        val resampled =
            path(
                SignalMode.CONVERTED,
                listOf(SignalStage.REMIX, SignalStage.RESAMPLE, SignalStage.EQUALISER, SignalStage.DITHER),
                route(null, null, SignalFormat(48_000u, 16u, false, 2u)),
                surround,
            )

        val details = resampled.stages.map { SignalWords.stageDetail(English, it, resampled) }

        assertEquals(
            listOf("6 channels to stereo", "${Bidi.leftToRight("96 kHz")} to ${Bidi.leftToRight("48 kHz")}", null, "To 16-bit"),
            details,
        )
        assertEquals("Equaliser", SignalWords.stage(English, SignalStage.EQUALISER))
    }

    @Test
    fun aRemixThroughAFoldSaysTheLayoutItFoldedThroughBetweenTheTwo() {
        val throughMono = path(SignalMode.CONVERTED, listOf(SignalStage.REMIX), foldedThrough = 1u)
        val surround = SignalSource("FLAC", true, 48_000u, 24u, 6u)
        val throughThePair =
            path(
                SignalMode.CONVERTED,
                listOf(SignalStage.REMIX),
                route(null, null, SignalFormat(44_100u, 16u, false, 6u)),
                surround,
                foldedThrough = 2u,
            )

        assertEquals(
            "stereo to mono to stereo",
            SignalWords.stageDetail(English, SignalStage.REMIX, throughMono),
        )
        assertEquals(
            "6 channels to stereo to 6 channels",
            SignalWords.stageDetail(English, SignalStage.REMIX, throughThePair),
        )
    }

    @Test
    fun aBalanceStageNamesEachActiveAdjustment() {
        val shifted =
            path(
                SignalMode.CONVERTED,
                listOf(SignalStage.BALANCE),
                balance = SignalBalance((-30).toByte(), false, Polarity.NORMAL),
            )
        val combined =
            path(
                SignalMode.CONVERTED,
                listOf(SignalStage.BALANCE),
                balance = SignalBalance(20.toByte(), true, Polarity.INVERT_BOTH),
            )

        assertEquals("Balance", SignalWords.stage(English, SignalStage.BALANCE))
        assertEquals("Balance 30% L", SignalWords.stageDetail(English, SignalStage.BALANCE, shifted))
        assertEquals(
            "Balance 20% R · Channels swapped · Both polarities inverted",
            SignalWords.stageDetail(English, SignalStage.BALANCE, combined),
        )
    }

    @Test
    fun aRouteIsCalledByItsNameAndByItsKindWhereNoNameWasGiven() {
        val unnamed = route(null, null)
        val renderer = route(RouteKind.RENDERER, "Living room")
        val speaker = route(RouteKind.BUILT_IN, "")

        assertEquals("This phone", SignalWords.route(English, unnamed))
        assertEquals("Living room", SignalWords.route(English, renderer))
        assertEquals("Network renderer", SignalWords.kind(English, renderer))
        assertEquals("Built-in speaker", SignalWords.route(English, speaker))
        assertEquals(Icons.Rounded.Usb, SignalWords.icon(route(RouteKind.USB, "DAC")))
        assertEquals(Icons.Rounded.GraphicEq, SignalWords.icon(unnamed))
    }

    @Test
    fun theOutputSaysItsKindAndItsPathOnlyWhereTheyAddToWhatIsAlreadySaid() {
        val speaker = route(RouteKind.BUILT_IN, "Built-in speaker", path = OutputPath.MIXED)
        val dac = route(RouteKind.USB, "FiiO K5", path = OutputPath.BIT_PERFECT)

        assertNull(SignalWords.kindAbove(English, speaker))
        assertNull(SignalWords.way(English, speaker))
        assertEquals("USB audio", SignalWords.kindAbove(English, dac))
        assertEquals("Bit-perfect: the USB mixer hands it on untouched", SignalWords.way(English, dac))
    }

    @Test
    fun aFloatStreamIsSaidAsFloatAndALossySourceCarriesNoDepth() {
        val float = SignalFormat(48_000u, 24u, true, 2u)
        val lossy = SignalSource("MP3", false, 44_100u, null, 1u)

        assertEquals("${Bidi.leftToRight("48 kHz")} · 32-bit float · stereo", SignalWords.format(English, float))
        assertEquals("${Bidi.leftToRight("44.1 kHz")} · mono", SignalWords.source(English, lossy))
        assertNull(SignalWords.stageDetail(English, SignalStage.VOLUME, path(SignalMode.CONVERTED)))
    }
}
