package org.resonate.android.ui.components

import androidx.compose.foundation.lazy.LazyListState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.resonate.android.RowMove

class ReorderTest {
    private val rows = listOf<Any>("a", "b", "c", "d")

    @Test
    fun aListThatDidNotMoveNamesTheRowWhereItWasDropped() {
        val down = namedMove("a", rows, listOf("b", "c", "a", "d"), rows)
        val up = namedMove("d", rows, listOf("d", "a", "b", "c"), rows)

        assertEquals(RowMove(0, 2), down)
        assertEquals(RowMove(3, 0), up)
    }

    @Test
    fun aRowDroppedWhereItWasMovesNothing() {
        assertNull(namedMove("b", rows, rows, rows))
        assertNull(namedMove("c", rows, listOf("b", "c", "d"), listOf("b", "c", "d")))
    }

    @Test
    fun aRowGoneFromTheFrontStillNamesTheDraggedRowByItself() {
        val move = namedMove("d", rows, listOf("b", "d", "c"), listOf("b", "c", "d"))

        assertEquals(RowMove(2, 1), move)
    }

    @Test
    fun aDraggedRowThatLeftTheListMovesNothing() {
        val move = namedMove("a", rows, listOf("b", "a", "c", "d"), listOf("b", "c", "d"))

        assertNull(move)
    }

    @Test
    fun aNeighbourThatLeftIsPassedOverForTheOneBeforeItOrElseTheOneAfter() {
        val before = namedMove("d", rows, listOf("a", "b", "d", "c"), listOf("a", "c", "d"))
        val after = namedMove("d", rows, listOf("a", "d", "b", "c"), listOf("b", "c", "d"))

        assertEquals(RowMove(2, 1), before)
        assertEquals(RowMove(2, 0), after)
    }

    @Test
    fun rowsAppendedMeanwhileLeaveTheDropWhereItWas() {
        val move = namedMove("a", rows, listOf("b", "a", "c", "d"), rows + "e")

        assertEquals(RowMove(0, 1), move)
    }

    @Test
    fun rowsSharingAKeyAreToldApartByTheirOrder() {
        val twice = listOf<Any>("a", "x", "x", "b")

        val move = namedMove("b", twice, listOf("a", "x", "b", "x"), twice)

        assertEquals(RowMove(3, 2), move)
    }

    @Test
    fun aDragKeptGoingWhileTheSongEndsMovesTheRowDraggedFromThePresentAnchor() {
        val moves = mutableListOf<Pair<Int, Int>>()
        var anchor = 1
        val reorder =
            Reorder<String>(LazyListState(), { it }, { 0 }, { anchor }) { from, to -> moves.add(from to to) }
        reorder.follow(listOf("a", "b", "c", "d"))
        reorder.start("d")
        reorder.shown.add(2, reorder.shown.removeAt(3))

        anchor = 2
        reorder.follow(listOf("b", "c", "d"))
        assertEquals(listOf("b", "d", "c"), reorder.shown.toList())
        reorder.end()

        assertEquals(listOf(4 to 3), moves)
    }

    @Test
    fun aDraggedRowThatBeginsPlayingEndsTheDragAndMovesNothing() {
        val moves = mutableListOf<Pair<Int, Int>>()
        val reorder =
            Reorder<String>(LazyListState(), { it }, { 0 }, { 0 }) { from, to -> moves.add(from to to) }
        reorder.follow(listOf("a", "b", "c"))
        reorder.start("a")
        reorder.shown.add(1, reorder.shown.removeAt(0))

        reorder.follow(listOf("b", "c"))
        reorder.end()

        assertNull(reorder.dragged)
        assertEquals(listOf("b", "c"), reorder.shown.toList())
        assertEquals(emptyList<Pair<Int, Int>>(), moves)
    }
}
