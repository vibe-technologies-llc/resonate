package org.resonate.android.ui.settings

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import org.resonate.android.R
import org.resonate.android.Words
import org.resonate.android.nativecore.MusicbrainzCopy
import org.resonate.android.nativecore.MusicbrainzCopyStanding
import org.resonate.android.ui.gigabytesReading

const val MUSICBRAINZ_COPY_READ_EVERY_MS = 1_000L
private const val MUSICBRAINZ_COPY_TAKES_GIGABYTES = "10"

private const val DUMP_DATE_DIGITS = 8

data class MusicbrainzCopyFact(val label: String, val value: String)

data class MusicbrainzCopyProgress(val fraction: Float, val percent: Int, val line: String)

fun musicbrainzCopyHeadline(words: Words, state: MusicbrainzCopyState): String =
    when (state) {
        MusicbrainzCopyState.OFF -> words.string(R.string.sync_musicbrainz_copy_off)
        MusicbrainzCopyState.LOOKING -> words.string(R.string.sync_musicbrainz_copy_looking)
        MusicbrainzCopyState.NO_DEVICE -> words.string(R.string.sync_musicbrainz_copy_none_held)
        MusicbrainzCopyState.WAITING -> words.string(R.string.sync_musicbrainz_copy_waiting)
        MusicbrainzCopyState.RECEIVING -> words.string(R.string.musicbrainz_copy_receiving_now)
        MusicbrainzCopyState.HELD -> words.string(R.string.musicbrainz_copy_held_here)
        MusicbrainzCopyState.NO_ROOM -> musicbrainzCopyNoRoom(words)
    }

fun musicbrainzCopyProgress(words: Words, copy: MusicbrainzCopy?): MusicbrainzCopyProgress? {
    if (copy == null || copy.of == 0uL) return null
    val fraction = (minOf(copy.received, copy.of).toDouble() / copy.of.toDouble()).toFloat()
    val percent = (fraction * 100).toInt()
    return MusicbrainzCopyProgress(
        fraction,
        percent,
        words.string(
            R.string.musicbrainz_copy_progress,
            gigabytes(copy.received),
            gigabytesReading(words, gigabytes(copy.of)),
            percent,
        ),
    )
}

fun musicbrainzCopyDumpDate(dump: String, locale: Locale): String? {
    val date =
        runCatching { LocalDate.parse(dump.take(DUMP_DATE_DIGITS), DateTimeFormatter.BASIC_ISO_DATE) }
            .getOrNull() ?: return null
    return DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale).format(date)
}

fun musicbrainzCopyFacts(
    words: Words,
    copy: MusicbrainzCopy?,
    locale: Locale,
    zone: ZoneId,
): List<MusicbrainzCopyFact> {
    val dump = copy?.dump ?: return emptyList()
    val packet = copy.amendedTo
    val appliedAt = copy.amendedAt
    return listOfNotNull(
        MusicbrainzCopyFact(
            words.string(R.string.musicbrainz_copy_export),
            musicbrainzCopyDumpDate(dump, locale) ?: dump,
        ),
        MusicbrainzCopyFact(
            words.string(R.string.musicbrainz_copy_size),
            gigabytesReading(words, gigabytes(copy.bytes)),
        ),
        packet?.let {
            MusicbrainzCopyFact(
                words.string(R.string.musicbrainz_copy_changes),
                if (appliedAt == null) words.string(R.string.musicbrainz_copy_changes_packet, it.toString())
                else
                    words.string(
                        R.string.musicbrainz_copy_changes_applied,
                        it.toString(),
                        appliedWhen(appliedAt, locale, zone),
                    ),
            )
        },
    )
}

private fun appliedWhen(seconds: ULong, locale: Locale, zone: ZoneId): String =
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT)
        .withLocale(locale)
        .withZone(zone)
        .format(Instant.ofEpochSecond(seconds.toLong()))

fun musicbrainzCopyEffect(words: Words, meteredAllowed: Boolean): String =
    words.string(
        if (meteredAllowed) R.string.musicbrainz_copy_effect_mobile
        else R.string.musicbrainz_copy_effect_wifi,
        gigabytesReading(words, MUSICBRAINZ_COPY_TAKES_GIGABYTES),
    )

fun musicbrainzCopyRemovable(copy: MusicbrainzCopy?): Boolean =
    copy != null && (copy.dump != null || copy.standing == MusicbrainzCopyStanding.RECEIVING)

fun musicbrainzCopyReceiving(copy: MusicbrainzCopy?): Boolean =
    copy?.standing == MusicbrainzCopyStanding.RECEIVING
