package dev.tn3w.smolshelf

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.media.MediaMetadataRetriever
import android.os.ParcelFileDescriptor
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.fromHtml
import androidx.core.graphics.createBitmap
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.RandomAccessFile
import java.net.URLDecoder
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction
import java.util.Base64
import java.util.zip.ZipFile

val TEXT_FORMATS = setOf("epub", "mobi", "azw", "azw3", "fb2", "txt", "md", "html", "htm")
val PAGE_FORMATS = setOf("pdf", "cbz")
val AUDIO_FORMATS = setOf("mp3", "m4b", "m4a", "aac", "ogg", "opus", "flac", "wav")
val FORMATS = TEXT_FORMATS + PAGE_FORMATS + AUDIO_FORMATS

private val ALL = setOf(RegexOption.IGNORE_CASE, RegexOption.DOT_MATCHES_ALL)
private val HIDDEN = Regex("<(head|style|script)\\b.*?</\\1>", ALL)
private val LINK = Regex("</?a\\b[^>]*>", RegexOption.IGNORE_CASE)
private val IMAGE = Regex(
    "<(?:img|image)\\b[^>]*?\\b(?:src|href)\\s*=\\s*[\"']([^\"']+)[\"'][^>]*>",
    RegexOption.IGNORE_CASE,
)
private val ATTRIBUTE = Regex("([\\w:.-]+)\\s*=\\s*([\"'])(.*?)\\2", ALL)
private val TAG = Regex("<[^>]*>")
private val COMIC_PAGES = setOf("jpg", "jpeg", "png", "webp", "gif")

sealed interface Block {
    data class Text(val text: AnnotatedString, val heading: Boolean = false) : Block

    data class Image(val key: String) : Block
}

class Chapter(val title: String, val block: Int)

fun interface Pages : AutoCloseable {
    fun render(key: String, width: Int): Bitmap?

    override fun close() = Unit
}

class Document(
    val blocks: List<Block>,
    val chapters: List<Chapter> = headings(blocks),
    private val pages: Pages = Pages { _, _ -> null },
) : AutoCloseable {
    val speakable = blocks.map { (it as? Block.Text)?.text?.text.orEmpty() }

    val isText = speakable.any { it.isNotBlank() }

    fun chapterAt(block: Int) = chapters.lastOrNull { it.block <= block }

    fun image(key: String, width: Int) = pages.render(key, width)

    override fun close() = pages.close()
}

class Details(
    val title: String,
    val author: String = "",
    val language: String = "",
    val cover: ByteArray? = null,
)

fun openDocument(file: File): Document = when (file.extension) {
    "epub" -> readEpub(file)
    "mobi", "azw", "azw3" -> Mobi(file).use { Document(htmlBlocks(it.html())) }
    "fb2" -> Document(htmlBlocks(fictionBookHtml(decodeXml(file.readBytes()))))
    "md" -> Document(htmlBlocks(markdownHtml(decodeText(file.readBytes()))))
    "html", "htm" -> Document(htmlBlocks(decodeText(file.readBytes())))
    "pdf" -> readPdf(file)
    "cbz" -> readComic(file)
    else -> Document(plainBlocks(decodeText(file.readBytes())))
}

fun readDetails(file: File, fallback: String): Details = runCatching {
    when (file.extension) {
        "epub" -> ZipFile(file).use { zip -> epubPackage(zip).details(zip) }

        "mobi", "azw", "azw3" -> Mobi(file).use { it.details() }

        "fb2" -> fictionBookDetails(decodeXml(file.readBytes()))

        "pdf" -> PdfPages(file).use {
            Details(fallback, cover = it.render("0", 480)?.jpeg())
        }

        "cbz" -> readComic(file).use { comic ->
            val first = comic.blocks.firstOrNull() as? Block.Image
            Details(fallback, cover = first?.let { comic.image(it.key, 480) }?.jpeg())
        }

        in AUDIO_FORMATS -> audioDetails(file, fallback)

        else -> null
    }
}.getOrNull() ?: Details(fallback)

internal fun headings(blocks: List<Block>) = blocks.mapIndexedNotNull { index, block ->
    (block as? Block.Text)?.takeIf { it.heading }?.let { Chapter(it.text.text, index) }
}

internal fun htmlBlocks(
    html: String,
    image: (String) -> String? = {
        null
    },
): List<Block> {
    val clean = LINK.replace(HIDDEN.replace(html, ""), "")
    val blocks = mutableListOf<Block>()
    var start = 0
    for (match in IMAGE.findAll(clean)) {
        blocks += textBlocks(clean.substring(start, match.range.first))
        image(match.groupValues[1])?.let { blocks += Block.Image(it) }
        start = match.range.last + 1
    }
    return blocks + textBlocks(clean.substring(start))
}

private fun textBlocks(html: String): List<Block> {
    if (html.isBlank()) return emptyList()
    val text = AnnotatedString.fromHtml(html)
    return Regex("[^\n]+").findAll(text).mapNotNull { line ->
        val first = line.range.first + line.value.indexOfFirst { !it.isWhitespace() }
        val last = line.range.first + line.value.indexOfLast { !it.isWhitespace() }
        if (first < line.range.first) return@mapNotNull null
        val paragraph = text.subSequence(first, last + 1)
        val heading = paragraph.spanStyles.any {
            it.item.fontSize.isEm && it.item.fontSize.value > 1f &&
                it.end - it.start == paragraph.length
        }
        Block.Text(paragraph, heading)
    }.toList()
}

internal fun plainBlocks(text: String): List<Block> {
    val normalized = text.replace("\r\n", "\n")
    val separator = if ("\n\n" in normalized) Regex("\n\\s*\n") else Regex("\n")
    return normalized.split(separator)
        .map { it.replace(Regex("\\s+"), " ").trim() }
        .filter { it.isNotEmpty() }
        .map { Block.Text(AnnotatedString(it)) }
}

internal fun markdownHtml(markdown: String) = markdown.replace("\r\n", "\n")
    .split(Regex("\n\\s*\n"))
    .joinToString("") { paragraph ->
        val escaped = paragraph.trim()
            .replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
            .replace(Regex("\\*\\*(.+?)\\*\\*"), "<b>$1</b>")
            .replace(Regex("(?<![\\w*])[*_](.+?)[*_](?![\\w*])"), "<i>$1</i>")
        val level = escaped.takeWhile { it == '#' }.length
        if (level in 1..6) {
            "<h$level>${escaped.drop(level).trim()}</h$level>"
        } else {
            "<p>$escaped</p>"
        }
    }

internal fun tags(xml: String, name: String) =
    Regex("<(?:\\w+:)?$name\\b[^>]*>").findAll(xml).map { tag ->
        ATTRIBUTE.findAll(tag.value).associate { it.groupValues[1] to it.groupValues[3] }
    }.toList()

private fun element(xml: String, name: String) =
    Regex("<(?:\\w+:)?$name\\b[^>]*>(.*?)</(?:\\w+:)?$name>", ALL).find(xml)
        ?.groupValues?.get(1)?.let(::plain)?.ifBlank { null }

private fun plain(html: String) = AnnotatedString.fromHtml(html).text.trim()

internal fun resolvePath(base: String, href: String): String {
    val path = URLDecoder.decode(href.substringBefore('#').replace("+", "%2B"), "UTF-8")
    val parts = mutableListOf<String>()
    for (part in "${base.substringBeforeLast('/', "")}/$path".split('/')) {
        when (part) {
            "", "." -> Unit
            ".." -> parts.removeLastOrNull()
            else -> parts += part
        }
    }
    return parts.joinToString("/")
}

internal fun decodeText(bytes: ByteArray): String = try {
    Charsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .decode(ByteBuffer.wrap(bytes))
        .toString()
        .removePrefix("\uFEFF")
} catch (_: CharacterCodingException) {
    String(bytes, Charset.forName("windows-1252"))
}

internal fun decodeXml(bytes: ByteArray): String {
    val head = String(bytes, 0, minOf(200, bytes.size))
    val declared = Regex("encoding=[\"']([\\w-]+)").find(head)
    val charset = declared?.let {
        runCatching { Charset.forName(it.groupValues[1]) }.getOrNull()
    }
    return if (charset == null) decodeText(bytes) else String(bytes, charset)
}

private class EpubPackage(
    val path: String,
    val opf: String,
    val items: Map<String, Map<String, String>>,
) {
    val spine = tags(opf, "itemref").mapNotNull { href(items[it["idref"]]) }

    private val coverItem =
        items.values.find { "cover-image" in it["properties"].orEmpty() }
            ?: tags(opf, "meta").find {
                it["name"] == "cover"
            }?.let { items[it["content"]] }

    val cover = href(coverItem)

    val toc = items.values.find { it["media-type"] == "application/x-dtbncx+xml" }
        ?: items.values.find { "nav" in it["properties"].orEmpty().split(' ') }

    fun href(item: Map<String, String>?) = item?.get("href")?.let {
        resolvePath(path, it)
    }

    fun details(zip: ZipFile) = Details(
        title = element(opf, "title").orEmpty(),
        author = element(opf, "creator").orEmpty(),
        language = element(opf, "language").orEmpty(),
        cover = cover?.let { zip.bytes(it) },
    )
}

private fun ZipFile.bytes(path: String) =
    getEntry(path)?.let { entry -> getInputStream(entry).use { it.readBytes() } }

private fun ZipFile.text(path: String) = bytes(path)?.let(::decodeText)

private fun epubPackage(zip: ZipFile): EpubPackage {
    val container = zip.text("META-INF/container.xml") ?: error("no container")
    val path = tags(container, "rootfile").firstNotNullOf { it["full-path"] }
    val opf = zip.text(path) ?: error("no package")
    val items = tags(opf, "item").filter {
        it["id"] != null
    }.associateBy { it.getValue("id") }
    return EpubPackage(path, opf, items)
}

private fun readEpub(file: File): Document {
    val zip = ZipFile(file)
    val epub = runCatching { epubPackage(zip) }.onFailure { zip.close() }.getOrThrow()
    val blocks = mutableListOf<Block>()
    val starts = mutableMapOf<String, Int>()
    for (path in epub.spine) {
        starts[path] = blocks.size
        val html = zip.text(path) ?: continue
        blocks += htmlBlocks(html) { source ->
            resolvePath(path, source).takeIf { zip.getEntry(it) != null }
        }
    }
    val tocPath = epub.href(epub.toc)
    val chapters = tocPath?.let {
        zip.text(it)
    }.orEmpty().let { tableOfContents(it, tocPath.orEmpty()) }
        .mapNotNull { (title, path) -> starts[path]?.let { Chapter(title, it) } }
        .distinctBy { it.block }
    return Document(blocks, chapters.ifEmpty { headings(blocks) }, ZipPages(zip))
}

internal fun tableOfContents(toc: String, path: String): List<Pair<String, String>> {
    val navPoints =
        Regex("<navPoint\\b.*?<text>(.*?)</text>.*?<content[^>]*src=[\"']([^\"']+)", ALL)
    val points = navPoints.findAll(toc).map {
        it.groupValues[1] to it.groupValues[2]
    }.toList()
    val nav = toc.substringAfter("epub:type=\"toc\"", "").substringBefore("</nav>")
    val links = Regex("<a\\b[^>]*href=[\"']([^\"']+)[^>]*>(.*?)</a>", ALL).findAll(nav)
        .map { it.groupValues[2] to it.groupValues[1] }
    return points.ifEmpty { links.toList() }
        .map { (title, href) -> title.replace(TAG, "").trim() to resolvePath(path, href) }
        .filter { it.first.isNotEmpty() }
}

private class ZipPages(private val zip: ZipFile) : Pages {
    override fun render(key: String, width: Int) =
        zip.bytes(key)?.let { decodeImage(it, width) }

    override fun close() = zip.close()
}

private class PdfPages(file: File) : Pages {
    private val renderer =
        PdfRenderer(ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY))

    val count = renderer.pageCount

    override fun render(key: String, width: Int): Bitmap = synchronized(renderer) {
        renderer.openPage(key.toInt()).use { page ->
            val height = width * page.height / page.width
            val bitmap = createBitmap(width, height)
            bitmap.eraseColor(Color.WHITE)
            page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
            bitmap
        }
    }

    override fun close() = synchronized(renderer) { renderer.close() }
}

private fun readPdf(file: File): Document {
    val pages = PdfPages(file)
    return Document(List(pages.count) { Block.Image("$it") }, emptyList(), pages)
}

internal fun comicPages(names: List<String>) = names
    .filter { it.substringAfterLast('.').lowercase() in COMIC_PAGES && "__MACOSX" !in it }
    .sortedBy { name ->
        name.lowercase().replace(Regex("\\d+")) { it.value.padStart(10, '0') }
    }

private fun readComic(file: File): Document {
    val zip = ZipFile(file)
    val pages = comicPages(zip.entries().toList().map { it.name })
    return Document(pages.map(Block::Image), emptyList(), ZipPages(zip))
}

fun decodeImage(bytes: ByteArray, width: Int): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    var sample = 1
    while (bounds.outWidth / (sample * 2) >= width) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
}

private fun Bitmap.jpeg() = ByteArrayOutputStream().also {
    compress(Bitmap.CompressFormat.JPEG, 85, it)
}.toByteArray()

internal fun fictionBookHtml(xml: String): String {
    val body = xml.substringAfter("<body").substringAfter('>')
        .substringBeforeLast("</body>")
    return body
        .replace(Regex("<title>(.*?)</title>", ALL)) {
            "<h2>${it.groupValues[1].replace(TAG, " ")}</h2>"
        }
        .replace(Regex("<(/?)subtitle>")) { "<${it.groupValues[1]}h3>" }
        .replace(Regex("<(/?)emphasis>")) { "<${it.groupValues[1]}i>" }
        .replace(Regex("<(/?)strong>")) { "<${it.groupValues[1]}b>" }
        .replace(Regex("<(/?)v>")) { "<${it.groupValues[1]}p>" }
        .replace(Regex("<empty-line\\s*/>"), "<br>")
}

private fun fictionBookDetails(xml: String): Details {
    val info = xml.substringAfter("<title-info>").substringBefore("</title-info>")
    val author = info.substringAfter("<author>").substringBefore("</author>")
    val name = listOf("first-name", "middle-name", "last-name").mapNotNull {
        element(author, it)
    }
    val coverId = tags(info.substringAfter("<coverpage>", ""), "image").firstOrNull()
        ?.entries?.find { it.key.endsWith("href") }?.value?.removePrefix("#")
    val cover = coverId?.let {
        Regex("<binary[^>]*id=\"${Regex.escape(it)}\"[^>]*>(.*?)</binary>", ALL).find(xml)
    }
        ?.let { Base64.getMimeDecoder().decode(it.groupValues[1]) }
    return Details(
        title = element(info, "book-title").orEmpty(),
        author = name.joinToString(" "),
        language = element(info, "lang").orEmpty(),
        cover = cover,
    )
}

private fun audioDetails(file: File, fallback: String): Details {
    val retriever = MediaMetadataRetriever()
    return try {
        retriever.setDataSource(file.path)
        fun field(key: Int) = retriever.extractMetadata(key)?.trim()?.ifEmpty { null }
        Details(
            title = field(MediaMetadataRetriever.METADATA_KEY_ALBUM)
                ?: field(MediaMetadataRetriever.METADATA_KEY_TITLE)
                ?: fallback,
            author = field(MediaMetadataRetriever.METADATA_KEY_ARTIST).orEmpty(),
            cover = retriever.embeddedPicture,
        )
    } finally {
        retriever.release()
    }
}

private class Mobi(file: File) : AutoCloseable {
    private val access = RandomAccessFile(file, "r")
    private val offsets: IntArray
    private val name: String

    init {
        val header = ByteArray(78).also(access::readFully)
        name = String(header, 0, 32, Charsets.ISO_8859_1).substringBefore('\u0000')
        val count = ByteBuffer.wrap(header).getShort(76).toInt() and 0xFFFF
        val table = ByteBuffer.wrap(ByteArray(count * 8).also(access::readFully))
        offsets =
            IntArray(count + 1) {
                if (it <
                    count
                ) {
                    table.getInt(it * 8)
                } else {
                    access.length().toInt()
                }
            }
    }

    private val first = MobiHeader(record(0))

    fun record(index: Int): ByteArray {
        access.seek(offsets[index].toLong())
        return ByteArray(offsets[index + 1] - offsets[index]).also(access::readFully)
    }

    fun details() = Details(
        title = first.exth(503) ?: first.fullName.ifBlank { name },
        author = first.exth(100).orEmpty(),
        language = first.exth(524).orEmpty(),
        cover = first.number(201)?.let {
            runCatching { record(first.firstImage + it) }.getOrNull()
        },
    )

    fun html(): String {
        check(!first.encrypted) { "DRM protected" }
        val boundary = first.number(121)?.takeIf { it in 1 until offsets.size - 1 }
        val kf8 = boundary?.let { MobiHeader(record(it)) }?.takeIf { it.version >= 8 }
        val start = if (kf8 == null) 0 else boundary
        val header = kf8 ?: first
        check(header.compression in 1..2) { "unsupported compression" }
        val output = ByteArrayOutputStream()
        for (index in start + 1..start + header.textRecords) {
            val record = record(index)
            val text = record.copyOf(record.size - header.trailingSize(record))
            output.write(if (header.compression == 2) decompressPalmDoc(text) else text)
        }
        val html = String(output.toByteArray(), header.charset)
        return html.replace(Regex("</?(html|body)\\b[^>]*>"), "")
    }

    override fun close() = access.close()
}

private class MobiHeader(private val record: ByteArray) {
    private val buffer = ByteBuffer.wrap(record)
    private val isMobi =
        record.size >= 24 && String(record, 16, 4, Charsets.ISO_8859_1) == "MOBI"
    private val length = if (isMobi) buffer.getInt(20) else 0
    val compression = short(0)
    val textRecords = short(8)
    val encrypted = short(12) != 0
    private val utf8 = field(28) == 65001
    val charset: Charset = if (utf8) Charsets.UTF_8 else Charset.forName("windows-1252")
    val version = field(36)
    val firstImage = field(108)
    private val extraFlags = if (length >= 0xE4) short(242) else 0
    val fullName = runCatching { String(record, field(84), field(88), charset) }
        .getOrDefault("")
    private val hasExth = isMobi && field(128) and 0x40 != 0
    private val entries = if (hasExth) readExth(16 + length) else emptyMap()

    private fun short(offset: Int) = buffer.getShort(offset).toInt() and 0xFFFF

    private fun field(offset: Int): Int {
        val inside = isMobi && offset + 4 <= 16 + length
        return if (inside) buffer.getInt(offset) else -1
    }

    private fun readExth(start: Int): Map<Int, ByteArray> = runCatching {
        check(String(record, start, 4, Charsets.ISO_8859_1) == "EXTH")
        var offset = start + 12
        List(buffer.getInt(start + 8)) {
            val size = buffer.getInt(offset + 4)
            val entry =
                buffer.getInt(offset) to record.copyOfRange(offset + 8, offset + size)
            offset += size
            entry
        }.toMap()
    }.getOrDefault(emptyMap())

    fun exth(type: Int) = entries[type]?.let { String(it, charset) }

    fun number(type: Int) =
        entries[type]?.takeIf { it.size >= 4 }?.let { ByteBuffer.wrap(it).getInt(0) }

    fun trailingSize(record: ByteArray): Int {
        var size = 0
        var flags = extraFlags ushr 1
        while (flags != 0) {
            if (flags and 1 != 0) size += trailingEntrySize(record, record.size - size)
            flags = flags ushr 1
        }
        val multibyte = extraFlags and 1 != 0
        if (multibyte) size += (record[record.size - size - 1].toInt() and 3) + 1
        return size
    }

    private fun trailingEntrySize(record: ByteArray, end: Int) =
        record.copyOfRange(maxOf(0, end - 4), end).fold(0) { size, byte ->
            val value = byte.toInt() and 0xFF
            (if (value and 0x80 != 0) 0 else size) shl 7 or (value and 0x7F)
        }
}

internal fun decompressPalmDoc(input: ByteArray): ByteArray {
    val output = ByteArray(input.size * 8)
    var size = 0
    var index = 0
    while (index < input.size) {
        val byte = input[index++].toInt() and 0xFF
        when (byte) {
            in 1..8 -> repeat(byte) { output[size++] = input[index++] }

            in 0x80..0xBF -> {
                val pair = (byte shl 8 or (input[index++].toInt() and 0xFF)) and 0x3FFF
                repeat((pair and 7) + 3) {
                    output[size] = output[size - (pair shr 3)]
                    size++
                }
            }

            in 0xC0..0xFF -> {
                output[size++] = ' '.code.toByte()
                output[size++] = (byte xor 0x80).toByte()
            }

            else -> output[size++] = byte.toByte()
        }
    }
    return output.copyOf(size)
}
