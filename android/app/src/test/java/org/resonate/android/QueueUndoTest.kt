package org.resonate.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativecore.Track

class QueueUndoTest {
    private fun row(queueId: ULong, id: ULong = queueId) =
        Track(
            id = id,
            uri = "content://test/$id",
            name = "$id.flac",
            title = "Song $id",
            artist = "Artist",
            album = "Album",
            durationMs = 60_000uL,
            rate = 44_100u,
            codec = "FLAC",
            favourite = false,
            albumArtist = "",
            genre = "",
            date = "",
            trackNumber = null,
            discNumber = null,
            bits = 16u,
            channels = 2u,
            recording = null,
            release = null,
            artistMbid = null,
            artRevision = 0uL,
            queueId = queueId,
        )

    private val queue = listOf(row(1uL), row(2uL), row(3uL), row(4uL), row(5uL))

    private fun without(queue: List<Track>, vararg removed: ULong) = queue.filterNot { it.queueId in removed }

    private fun putBack(removal: QueueRemoval, left: List<Track>): List<ULong> {
        val rows = left.map { it.id }.toMutableList()
        QueueUndo.runs(removal).forEach { rows.addAll(it.at.coerceAtMost(rows.size), it.trackIds) }
        return rows
    }

    @Test
    fun oneRowRemovedGoesBackWhereItWas() {
        val removal = QueueUndo.removal(1u, queue, listOf(3uL))!!

        assertEquals(listOf(QueueRun(2, listOf(3uL))), QueueUndo.runs(removal))
    }

    @Test
    fun severalRemovedComeBackWholeAndInPlace() {
        val removal = QueueUndo.removal(1u, queue, listOf(5uL, 1uL, 2uL))!!

        assertEquals(listOf(QueueRun(0, listOf(1uL, 2uL)), QueueRun(4, listOf(5uL))), QueueUndo.runs(removal))
        assertEquals(listOf(1uL, 2uL, 3uL, 4uL, 5uL), putBack(removal, without(queue, 1uL, 2uL, 5uL)))
    }

    @Test
    fun aRowNoLongerHeldByTheCatalogIsNotOfferedBack() {
        val served = listOf(row(1uL), row(2uL, id = 0uL))

        assertNull(QueueUndo.removal(1u, served, listOf(1uL, 2uL)))
        assertNull(QueueUndo.removal(1u, served, listOf(9uL)))
    }

    @Test
    fun theUndoStandsOverRowsAddedOrMovedSince() {
        val removal = QueueUndo.removal(1u, queue, listOf(3uL))!!
        val since = without(queue, 3uL).reversed() + row(9uL)

        assertTrue(QueueUndo.stands(removal, 1u, since))
    }

    @Test
    fun theUndoLapsesWhenTheQueueWasReplacedOrAnotherZoneIsShown() {
        val removal = QueueUndo.removal(1u, queue, listOf(3uL))!!

        assertFalse(QueueUndo.stands(removal, 1u, listOf(row(7uL), row(8uL))))
        assertFalse(QueueUndo.stands(removal, 1u, listOf(row(1uL))))
        assertFalse(QueueUndo.stands(removal, 2u, without(queue, 3uL)))
    }

    @Test
    fun aWholeQueueRemovedComesBackOnlyToAnEmptyOne() {
        val removal = QueueUndo.removal(1u, queue, queue.map { it.queueId!! })!!

        assertTrue(QueueUndo.stands(removal, 1u, emptyList()))
        assertFalse(QueueUndo.stands(removal, 1u, listOf(row(7uL))))
    }
}
