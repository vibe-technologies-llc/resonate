package org.resonate.android

import java.io.IOException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class OnlineCoversTest {
    private val asked = mutableListOf<String>()

    @Test
    fun aCoverFetchedOnceIsKeptAndShownWithoutAskingAgain() = runBlocking {
        val covers = OnlineCovers(this, { true }) { release, group -> byteArrayOf(1).also { asked.add("$release$group") } }

        covers.cover("r", "")
        val again = covers.cover("r", "")

        assertArrayEquals(byteArrayOf(1), again)
        assertEquals(listOf("r"), asked)
    }

    @Test
    fun aReleaseWithNoCoverIsNotAskedAboutAgain() = runBlocking {
        val covers = OnlineCovers(this, { true }) { release, _ -> null.also { asked.add(release) } }

        assertNull(covers.cover("r", ""))
        assertNull(covers.cover("r", ""))
        assertEquals(listOf("r"), asked)
    }

    @Test
    fun aRequestThatFailedIsAskedAgain() = runBlocking {
        val covers = OnlineCovers(this, { true }) { release, _ ->
            asked.add(release)
            if (asked.size == 1) throw IOException() else byteArrayOf(2)
        }

        assertNull(covers.cover("r", ""))
        assertArrayEquals(byteArrayOf(2), covers.cover("r", ""))
    }

    @Test
    fun nothingIsAskedWithOnlineOffOrForAResultThatNamesNoRelease() = runBlocking {
        var online = true
        val covers = OnlineCovers(this, { online }) { release, _ -> byteArrayOf(1).also { asked.add(release) } }

        assertNull(covers.cover("", ""))
        covers.cover("kept", "")
        online = false

        assertNull(covers.cover("other", ""))
        assertArrayEquals(byteArrayOf(1), covers.cover("kept", ""))
        assertEquals(listOf("kept"), asked)
    }

    @Test
    fun rowsAskingAtOnceShareOneRequest() = runBlocking {
        val answer = CompletableDeferred<ByteArray>()
        val covers = OnlineCovers(this, { true }) { release, _ ->
            asked.add(release)
            answer.await()
        }

        val first = async { covers.cover("r", "") }
        val second = async { covers.cover("r", "") }
        yield()
        answer.complete(byteArrayOf(3))

        assertArrayEquals(byteArrayOf(3), first.await())
        assertArrayEquals(byteArrayOf(3), second.await())
        assertEquals(listOf("r"), asked)
    }

    @Test
    fun theOldestPictureGoesWhenThoseKeptPassTheirBound() = runBlocking {
        val covers = OnlineCovers(this, { true }, bytesAtMost = 2) { release, _ -> byteArrayOf(1).also { asked.add(release) } }

        listOf("a", "b", "c", "a").forEach { covers.cover(it, "") }

        assertEquals(listOf("a", "b", "c", "a"), asked)
    }
}
