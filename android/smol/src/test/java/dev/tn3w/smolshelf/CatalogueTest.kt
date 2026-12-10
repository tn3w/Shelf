package dev.tn3w.smolshelf

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CatalogueTest {
    @Test
    fun decodesSearchResultsIntoLibraryBooks() {
        val body = """
            {"query":"q","page":1,"more":false,"results":[{"id":7,"language":"de",
            "title":"Ein Buch","authors":[{"id":1,"name":"A"},{"id":2,"name":"B"}],
            "year":1999,"covers":{"160":"https://x/160.avif","320":"https://x/320.avif"},
            "url":"https://x"}]}
        """

        val book = works(body).single().toBook()

        assertEquals("w7", book.id)
        assertEquals("A, B", book.author)
        assertEquals("https://x/320.avif", book.cover)
        assertEquals(7L, book.work)
        assertEquals("de", book.language)
    }

    @Test
    fun decodesWorkWithoutOptionalFields() {
        val body = """{"id":3,"description":{"language":"en","text":"Story"}}"""

        val work = work(org.json.JSONObject(body))

        assertEquals(null, work.year)
        assertEquals(null, work.cover)
        assertEquals("Story", work.description)
    }

    @Test
    fun keepsLibraryBooksThroughSaving() {
        val full = Book(
            id = "a",
            title = "T",
            author = "A",
            cover = "/c",
            file = "a.epub",
            work = 9,
            language = "en",
            position = 4,
            total = 10,
            opened = 5,
            added = 6,
        )
        val bare = Book(id = "b", title = "Bare", added = 1)

        assertEquals(listOf(full, bare), decodeBooks(encodeBooks(listOf(full, bare))))
    }

    @Test
    fun comparesTitlesIgnoringCaseAndPunctuation() {
        assertTrue(sameTitle("The Hobbit: There and Back", "the hobbit there and back"))
        assertFalse(sameTitle("The Hobbit", "The Silmarillion"))
    }
}
