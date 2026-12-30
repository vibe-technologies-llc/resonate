package org.resonate.android

import org.resonate.android.nativecore.Track

data class RemovedRow(val position: Int, val trackId: ULong)

data class QueueRun(val at: Int, val trackIds: List<ULong>)

class QueueRemoval(val zone: UInt?, val rows: List<RemovedRow>, val kept: Set<ULong>)

object QueueUndo {
    fun removal(zone: UInt?, queue: List<Track>, removed: Collection<ULong>): QueueRemoval? {
        val asked = removed.toHashSet()
        val taken = queue.withIndex().filter { it.value.queueId in asked }

        if (taken.isEmpty() || taken.any { it.value.id == 0uL }) return null

        return QueueRemoval(
            zone,
            taken.map { RemovedRow(it.index, it.value.id) },
            queue.mapNotNullTo(HashSet()) { row -> row.queueId?.takeIf { it !in asked } },
        )
    }

    fun stands(removal: QueueRemoval, zone: UInt?, queue: List<Track>): Boolean {
        if (zone != removal.zone) return false
        if (removal.kept.isEmpty()) return queue.isEmpty()
        return queue.mapNotNullTo(HashSet()) { it.queueId }.containsAll(removal.kept)
    }

    fun runs(removal: QueueRemoval): List<QueueRun> {
        val runs = mutableListOf<MutableList<RemovedRow>>()

        removal.rows.sortedBy { it.position }.forEach { row ->
            val run = runs.lastOrNull()
            if (run != null && run.last().position + 1 == row.position) run.add(row)
            else runs.add(mutableListOf(row))
        }

        return runs.map { run -> QueueRun(run.first().position, run.map { it.trackId }) }
    }
}
