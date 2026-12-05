package org.resonate.android.ui.library

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.resonate.android.R
import org.resonate.android.nativecore.SavedSearch
import org.resonate.android.nativecore.SearchOrder

class SavedSearchDraftTest {
    @Test
    fun aBlankCapAsksEveryRowAndADigitCapAsksThatMany() {
        assertEquals(Cap(null), capped(""))
        assertEquals(Cap(null), capped("   "))
        assertEquals(Cap(25u), capped(" 25 "))
    }

    @Test
    fun aCapThatIsNotAWholeNumberAboveZeroIsRefused() {
        assertNull(capped("0"))
        assertNull(capped("-3"))
        assertNull(capped("2.5"))
        assertNull(capped("many"))
        assertNull(capped("99999999999"))
    }

    @Test
    fun aDraftReadsBackAsTheSearchItWasMadeFrom() {
        val search = SavedSearch(text = "genre:jazz", order = SearchOrder.PLAYS, descending = true, rows = 40u)

        val draft = SavedSearchDraft.of("Jazz", search)

        assertEquals("Jazz", draft.name)
        assertEquals("40", draft.cap)
        assertEquals(search, draft.search())
    }

    @Test
    fun aDraftTrimsItsTextAndRefusesACapThatIsNotOne() {
        val draft =
            SavedSearchDraft(
                name = "Jazz",
                text = "  genre:jazz ",
                order = SearchOrder.TITLE,
                descending = false,
                cap = "",
            )

        assertEquals(SavedSearch("genre:jazz", SearchOrder.TITLE, false, null), draft.search())
        assertNull(draft.copy(cap = "0").search())
    }

    @Test
    fun everyOrderIsOfferedUnderALabelOfItsOwnTheOrderInTuneAmongThem() {
        val labels = SearchOrder.entries.map { it.label }

        assertEquals(SearchOrder.entries.size, labels.toSet().size)
        assertEquals(R.string.library_search_order_in_tune, SearchOrder.IN_TUNE.label)
    }

    @Test
    fun aDraftInTuneReadsBackAsTheSearchItWasMadeFrom() {
        val search = SavedSearch(text = "key:~8A bpm:~124", order = SearchOrder.IN_TUNE, descending = false, rows = null)

        assertEquals(search, SavedSearchDraft.of("In tune", search).search())
    }

    @Test
    fun anOrderThisVersionDoesNotOfferReadsBackWithTheCodeItCameWith() {
        val search = SavedSearch("genre:jazz", SearchOrder.RELEVANCE, false, null, 200u)

        val draft = SavedSearchDraft.of("Later", search)

        assertEquals(200u.toUByte(), draft.keptOrder)
        assertEquals(search, draft.copy(text = " genre:jazz ").search())
        assertNull(draft.copy(keptOrder = null).search()?.keptOrder)
    }
}
