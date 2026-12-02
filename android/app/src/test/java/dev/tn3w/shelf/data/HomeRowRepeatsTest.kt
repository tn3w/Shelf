package dev.tn3w.shelf.data

import org.junit.Assert.assertEquals
import org.junit.Test

class HomeRowRepeatsTest {
    private fun book(work: Int) = Book(work, "Book $work")

    @Test
    fun bookInEarlierRowIsSkippedLater() {
        val rows = listOf(
            listOf(book(1), book(2)),
            listOf(book(2), book(3)),
            listOf(book(1)),
        )

        val unique = withoutRepeats(rows).map { row -> row.map { it.work } }

        assertEquals(listOf(listOf(1, 2), listOf(3), emptyList()), unique)
    }
}
