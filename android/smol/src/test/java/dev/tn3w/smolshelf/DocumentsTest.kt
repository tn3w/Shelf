package dev.tn3w.smolshelf

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class DocumentsTest {
    @Test
    fun decompressesPalmDocLiteralsCopiesAndSpaces() {
        val input = byteArrayOf(
            'a'.code.toByte(),
            'b'.code.toByte(),
            0x80.toByte(),
            0x10,
            0xE3.toByte(),
            2,
            '!'.code.toByte(),
            '?'.code.toByte(),
        )

        assertArrayEquals("ababa c!?".toByteArray(), decompressPalmDoc(input))
    }

    @Test
    fun resolvesRelativeAndEncodedPaths() {
        val image = resolvePath("OEBPS/text/one.xhtml", "../images/a%20b.jpg")

        assertEquals("OEBPS/images/a b.jpg", image)
        assertEquals("OEBPS/two.xhtml", resolvePath("OEBPS/content.opf", "two.xhtml#x"))
        assertEquals("one.xhtml", resolvePath("content.opf", "./one.xhtml"))
    }

    @Test
    fun readsTagAttributesInAnyOrderAndNamespace() {
        val opf = """
            <manifest>
              <opf:item href="a.xhtml" id="one" media-type="application/xhtml+xml"/>
              <item id='two' href='b.xhtml'/>
            </manifest>
            <spine><itemref idref="one"/></spine>
        """

        val items = tags(opf, "item")

        assertEquals(listOf("one", "two"), items.map { it["id"] })
        assertEquals("b.xhtml", items[1]["href"])
        assertEquals(listOf("one"), tags(opf, "itemref").map { it["idref"] })
    }

    @Test
    fun readsNcxAndNavTablesOfContents() {
        val ncx = """
            <navPoint id="a"><navLabel><text>One</text></navLabel>
              <content src="text/1.xhtml"/>
              <navPoint id="b"><navLabel><text>Two</text></navLabel>
                <content src="text/2.xhtml#x"/>
              </navPoint>
            </navPoint>
        """
        val nav = """
            <nav epub:type="toc"><ol><li><a href="1.xhtml"><b>First</b></a></li></ol>
            </nav>
            <nav epub:type="landmarks"><a href="cover.xhtml">Cover</a></nav>
        """

        assertEquals(
            listOf("One" to "OEBPS/text/1.xhtml", "Two" to "OEBPS/text/2.xhtml"),
            tableOfContents(ncx, "OEBPS/toc.ncx"),
        )
        assertEquals(
            listOf("First" to "text/1.xhtml"),
            tableOfContents(nav, "text/nav.xhtml"),
        )
    }

    @Test
    fun splitsPlainTextIntoParagraphs() {
        val wrapped = plainBlocks("First line\nstill first\r\n\r\nSecond")
        val lines = plainBlocks("One\nTwo\n")

        assertEquals(listOf("First line still first", "Second"), wrapped.texts())
        assertEquals(listOf("One", "Two"), lines.texts())
    }

    @Test
    fun convertsMarkdownToHtml() {
        val html = markdownHtml("# Title\n\nSome **bold** and *soft* <text>")

        assertEquals(
            "<h1>Title</h1><p>Some <b>bold</b> and <i>soft</i> &lt;text&gt;</p>",
            html,
        )
    }

    @Test
    fun convertsFictionBookMarkup() {
        val xml = "<FictionBook><body><section><title><p>Chapter</p></title>" +
            "<p><emphasis>Hi</emphasis></p><empty-line/></section></body>" +
            "<binary id=\"c\">AAAA</binary></FictionBook>"

        assertEquals(
            "<section><h2> Chapter </h2><p><i>Hi</i></p><br></section>",
            fictionBookHtml(xml),
        )
    }

    @Test
    fun ordersComicPagesNaturallyAndSkipsOthers() {
        val names =
            listOf("p10.jpg", "p2.png", "ComicInfo.xml", "__MACOSX/p1.jpg", "p1.JPG")

        assertEquals(listOf("p1.JPG", "p2.png", "p10.jpg"), comicPages(names))
    }

    @Test
    fun decodesXmlInDeclaredCharset() {
        val text = "<?xml version=\"1.0\" encoding=\"windows-1251\"?><p>Привет</p>"

        assertEquals(text, decodeXml(text.toByteArray(charset("windows-1251"))))
    }

    @Test
    fun fallsBackToWindows1252ForInvalidUtf8() {
        assertEquals("café", decodeText(byteArrayOf(0x63, 0x61, 0x66, 0xE9.toByte())))
    }

    private fun List<Block>.texts() = map { (it as Block.Text).text.text }
}
