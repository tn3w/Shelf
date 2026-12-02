package dev.tn3w.shelf.ui

import dev.tn3w.shelf.data.Book
import dev.tn3w.shelf.data.HomeRow
import dev.tn3w.shelf.data.RowKind
import org.junit.Assert.assertEquals
import org.junit.Test

class PersonalRowsTest {
    private fun row(kind: RowKind) = HomeRow(kind, listOf(Book(1, "Book")))

    @Test
    fun popularRowIsDroppedOnceThereArePersonalRows() {
        val rows = listOf(row(RowKind.Popular), row(RowKind.Because), row(RowKind.Series))

        val kinds = personalRows(rows).map { it.kind }

        assertEquals(listOf(RowKind.Because, RowKind.Series), kinds)
    }

    @Test
    fun popularRowStaysWithoutPersonalRows() {
        val kinds = personalRows(listOf(row(RowKind.Popular))).map { it.kind }

        assertEquals(listOf(RowKind.Popular), kinds)
    }
}
