package dev.tn3w.shelf.ui

import dev.tn3w.shelf.data.Author
import dev.tn3w.shelf.data.SYNTHETIC
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PageWebsiteTest {
    @Test
    fun linksCatalogueAuthorAndSeries() {
        assertEquals("https://shlf.bid/a/42", authorWebsite(Author(42, "Ada")))
        assertEquals("https://shlf.bid/series/7", seriesWebsite(7))
    }

    @Test
    fun skipsSyntheticAuthor() {
        assertNull(authorWebsite(Author(SYNTHETIC + 1, "Local")))
    }
}
