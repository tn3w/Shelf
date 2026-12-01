package dev.tn3w.shelf.ui

import dev.tn3w.shelf.data.Saved
import dev.tn3w.shelf.data.Shelf
import dev.tn3w.shelf.data.recapOf
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate
import java.time.ZoneOffset

private const val YEAR = 2030
private val day = LocalDate.of(YEAR, 3, 1)

class RecapGateTest {
    @Test
    fun startedBookWithoutPagesIsNoRecap() {
        val started = Saved(1, Shelf.Reading, 0, "Title", "Author", started = millis())
        val recap = recapOf(YEAR, listOf(started), emptyMap(), zone = ZoneOffset.UTC)
        assertFalse(recap.isEmpty)
        assertFalse(recap.worthShowing())
    }

    @Test
    fun fewPagesAreNoRecap() {
        val recap = recapOf(YEAR, emptyList(), mapOf(day.toString() to 12))
        assertFalse(recap.worthShowing())
    }

    @Test
    fun finishedBookOrManyPagesMakeARecap() {
        val finished = Saved(1, Shelf.Read, millis(), "Title", "Author")
        val byBook = recapOf(YEAR, listOf(finished), emptyMap(), zone = ZoneOffset.UTC)
        assertTrue(byBook.worthShowing())
        val pages = mapOf(day.toString() to 400)
        assertTrue(recapOf(YEAR, emptyList(), pages).worthShowing())
    }

    private fun millis() = day.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
}
