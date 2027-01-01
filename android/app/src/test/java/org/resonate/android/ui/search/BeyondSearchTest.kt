package org.resonate.android.ui.search

import java.io.IOException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.resonate.android.nativeUnanswered
import org.resonate.android.nativecore.ExploreSong
import org.resonate.android.nativecore.MobilePlayerInterface
import org.resonate.android.nativecore.SearchAnswers
import org.resonate.android.nativecore.SearchBegun
import org.resonate.android.nativecore.SearchFound
import org.resonate.android.nativecore.SearchFrom
import org.resonate.android.nativecore.SearchPlace
import org.resonate.android.nativecore.SearchSong
import org.resonate.android.nativecore.SearchStanding
import org.resonate.android.nativecore.ServedAlbum
import org.resonate.android.nativecore.ServedArtist
import org.resonate.android.nativecore.ServedSong

private const val WALK = 9uL

class BeyondSearchTest {
    private val apple = SearchFrom("apple-music", "Apple Music")
    private val musicbrainz = SearchFrom("musicbrainz", "MusicBrainz")

    private fun found(
        asking: SearchFrom? = null,
        standing: SearchStanding = SearchStanding.WHOLE,
        unreached: List<SearchFrom> = emptyList(),
        albums: List<ServedAlbum> = emptyList(),
        artists: List<ServedArtist> = emptyList(),
    ) =
        SearchFound(
            answeredBy = apple,
            standing = standing,
            songs = emptyList(),
            albums = emptyList(),
            artists = emptyList(),
            offeredSongs = emptyList(),
            offeredAlbums = albums,
            offeredArtists = artists,
            unreached = unreached,
            refusal = null,
            asking = asking,
        )

    private class FakeWalk(private val begun: SearchBegun?, vararg steps: SearchFound?) :
        MobilePlayerInterface by nativeUnanswered() {
        private val left = ArrayDeque(steps.toList())
        val ended = mutableListOf<ULong>()
        var refusing: Exception? = null

        override fun beginSearchBeyond(text: String): SearchBegun? = begun

        override fun stepSearchBeyond(walk: ULong): SearchFound? {
            refusing?.let { throw it }
            return left.removeFirst()
        }

        override fun endSearchBeyond(walk: ULong) {
            ended += walk
        }
    }

    private fun walked(native: MobilePlayerInterface) = runBlocking { walkBeyond("salt", native).toList() }

    @Test
    fun aWalkSaysWhoIsAskedThenEachWholeAnswerUntilNobodyIsLeft() {
        val first = found(asking = musicbrainz, unreached = listOf(apple))
        val last = found(unreached = listOf(apple))
        val native = FakeWalk(SearchBegun(WALK, apple), first, last)

        assertEquals(listOf(Beyond.Asking(apple), Beyond.Found(first), Beyond.Found(last)), walked(native))
        assertEquals(listOf(WALK), native.ended)
    }

    @Test
    fun nobodyIsSaidWhereNoServiceIsAsked() {
        val native = FakeWalk(null)

        assertEquals(listOf(Beyond.Nobody), walked(native))
        assertTrue(native.ended.isEmpty())
    }

    @Test
    fun aWalkTakenOverElsewhereKeepsWhatItHeardAndAwaitsNobody() {
        val first = found(asking = musicbrainz)

        assertEquals(
            Beyond.Found(first.copy(asking = null)),
            walked(FakeWalk(SearchBegun(WALK, apple), first, null)).last(),
        )
        assertEquals(Beyond.Failed(null), walked(FakeWalk(SearchBegun(WALK, apple), null)).last())
    }

    @Test
    fun aWalkIsEndedThoughItFailsOrIsLeft() {
        val failing = FakeWalk(SearchBegun(WALK, apple)).also { it.refusing = IOException() }
        val left = FakeWalk(SearchBegun(WALK, apple), found(asking = musicbrainz), found())

        val failure = runCatching { walked(failing) }.exceptionOrNull()
        runBlocking { walkBeyond("salt", left).first() }

        assertTrue(failure is IOException)
        assertEquals(listOf(WALK), failing.ended)
        assertEquals(listOf(WALK), left.ended)
    }

    @Test
    fun aSearchGoesBeyondOnlyOnlineAndForWordsLongEnoughThatAreNoLink() {
        assertTrue(asksBeyond(online = true, text = "salt meadow"))
        assertFalse(asksBeyond(online = false, text = "salt meadow"))
        assertFalse(asksBeyond(online = true, text = "s"))
        assertFalse(asksBeyond(online = true, text = "https://music.example/album/1"))
    }

    @Test
    fun onlyTheServicesRankedAndReadyAnswer() {
        val places =
            listOf(
                SearchPlace("musicbrainz", "MusicBrainz", 2u, SearchAnswers.READY),
                SearchPlace("tidal", "TIDAL", 1u, SearchAnswers.WITHOUT_AN_ACCOUNT),
                SearchPlace("apple-music", "Apple Music", 0u, SearchAnswers.READY),
                SearchPlace("subsonic", "Subsonic", null, SearchAnswers.READY),
            )

        assertEquals(listOf("apple-music", "musicbrainz"), whoAnswers(places))
    }

    private val walks = mutableListOf<String>()

    private fun searching(walk: (String) -> Flow<Beyond>) =
        BeyondSearch(CoroutineScope(Dispatchers.Unconfined)) { text ->
            walks += text
            walk(text)
        }

    @Test
    fun aWholeAnswerIsKeptAndOneInPartIsAskedAgain() {
        val whole = Beyond.Found(found())
        val inPart = Beyond.Found(found(unreached = listOf(musicbrainz)))
        val search = searching { flowOf(if (it == "salt") whole else inPart) }

        listOf("salt", "meadow", "salt", "meadow").forEach(search::ask)

        assertEquals(listOf("salt", "meadow", "meadow"), walks)
        assertEquals(BeyondAsked("meadow", inPart), search.asked.value)

        search.ask("salt", forced = true)
        assertEquals("salt", walks.last())
    }

    @Test
    fun anAnswerToWordsSinceChangedIsPassedOver() {
        val answers = mapOf("sal" to MutableSharedFlow<Beyond>(), "salt" to MutableSharedFlow())
        val search = searching(answers::getValue)
        val late = Beyond.Found(found())

        search.ask("sal")
        search.ask("salt")
        runBlocking { answers.getValue("sal").emit(late) }
        assertEquals(BeyondAsked("salt", Beyond.Asking(null)), search.asked.value)

        search.leave()
        runBlocking { answers.getValue("salt").emit(late) }
        assertNull(search.asked.value)
    }

    @Test
    fun whatWasKeptIsForgottenWithWhoAnswersIt() {
        val search = searching { flowOf(Beyond.Found(found())) }

        search.ask("salt")
        search.forget()
        search.ask("salt")

        assertEquals(listOf("salt", "salt"), walks)
    }

    @Test
    fun anOfferedSongLeadsToTheAlbumAndArtistOfferedBesideIt() {
        val salt = ServedAlbum("apple-music:album/1", "Salt Meadow", "Kestrel", null, null, null)
        val other = salt.copy(uri = "apple-music:album/2", artist = "Dunlin")
        val kestrel = ServedArtist("apple-music:artist/1", "Kestrel", null, null)
        val answer = found(albums = listOf(other, salt), artists = listOf(kestrel))

        assertEquals(salt, answer.albumOf(offer(artist = "kestrel", album = "salt meadow")))
        assertEquals(kestrel, answer.artistOf(offer(artist = "kestrel", album = null)))
        assertNull(answer.albumOf(offer(artist = "Plover", album = "Salt Meadow")))
        assertNull(answer.artistOf(offer(artist = "Plover", album = null)))
    }

    private fun offer(artist: String, album: String?) =
        ExploreSong(
            ServedSong("apple-music:track/1", "Sing", artist, album, null, null, null, null, null),
            "Apple Music",
            downloads = true,
            download = SearchSong("", "Sing", artist, album.orEmpty(), null, emptyList()),
        )
}
