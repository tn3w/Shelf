package dev.tn3w.smolshelf

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

data class Book(
    val id: String = UUID.randomUUID().toString(),
    val title: String,
    val author: String = "",
    val cover: String? = null,
    val file: String? = null,
    val work: Long? = null,
    val language: String = "",
    val position: Int = 0,
    val total: Int = 0,
    val opened: Long = 0,
    val added: Long = System.currentTimeMillis(),
) {
    val isAudio get() = file?.substringAfterLast('.') in AUDIO_FORMATS

    val progress get() = if (total > 0) position.toFloat() / total else 0f

    fun toJson(): JSONObject = JSONObject()
        .put("id", id)
        .put("title", title)
        .put("author", author)
        .put("cover", cover)
        .put("file", file)
        .put("work", work)
        .put("language", language)
        .put("position", position)
        .put("total", total)
        .put("opened", opened)
        .put("added", added)
}

internal fun book(json: JSONObject) = Book(
    id = json.getString("id"),
    title = json.optString("title"),
    author = json.optString("author"),
    cover = json.optString("cover").ifEmpty { null },
    file = json.optString("file").ifEmpty { null },
    work = json.optLong("work").takeIf { json.has("work") },
    language = json.optString("language"),
    position = json.optInt("position"),
    total = json.optInt("total"),
    opened = json.optLong("opened"),
    added = json.optLong("added"),
)

internal fun encodeBooks(books: List<Book>) =
    JSONArray(books.map(Book::toJson)).toString()

internal fun decodeBooks(text: String) = JSONArray(text).objects().map(::book)

class UnsupportedFormat : Exception()

object Library {
    private lateinit var root: File
    private val index get() = File(root, "library.json")
    val books = MutableStateFlow<List<Book>>(emptyList())
    val importing = MutableStateFlow(false)

    fun load(context: Context) {
        root = context.filesDir
        books.value = runCatching {
            decodeBooks(index.readText())
        }.getOrDefault(emptyList())
    }

    fun book(id: String?) = books.value.find { it.id == id }

    fun file(book: Book) = File(root, "books/${book.file}")

    fun save(book: Book) = change { list ->
        if (list.none { it.id == book.id }) return@change listOf(book) + list
        list.map { if (it.id == book.id) book else it }
    }

    fun update(id: String, transform: (Book) -> Book) = change { list ->
        list.map { if (it.id == id) transform(it) else it }
    }

    fun remove(book: Book) {
        change { list -> list.filterNot { it.id == book.id } }
        book.file?.let { File(root, "books/$it").delete() }
        File(root, "covers/${book.id}").delete()
    }

    suspend fun import(context: Context, uri: Uri, into: Book? = null): Book =
        withContext(Dispatchers.IO) {
            importing.value = true
            try {
                store(context, uri, into)
            } finally {
                importing.value = false
            }
        }

    private suspend fun store(context: Context, uri: Uri, into: Book?): Book {
        val name = displayName(context, uri)
        val format = name.substringAfterLast('.', "").lowercase().ifEmpty {
            val type = context.contentResolver.getType(uri)
            MimeTypeMap.getSingleton().getExtensionFromMimeType(type).orEmpty()
        }
        if (format !in FORMATS) throw UnsupportedFormat()
        val id = into?.id ?: UUID.randomUUID().toString()
        val target = File(root, "books/$id.$format").apply { parentFile?.mkdirs() }
        context.contentResolver.openInputStream(uri)!!.use { input ->
            target.outputStream().use { input.copyTo(it) }
        }
        into?.file?.takeIf { it != target.name }?.let { File(root, "books/$it").delete() }
        val details = readDetails(target, name.substringBeforeLast('.'))
        val cover = details.cover?.let { bytes ->
            File(root, "covers/$id").apply {
                parentFile?.mkdirs()
            }.apply { writeBytes(bytes) }.path
        }
        val book =
            into ?: lookup(Book(id = id, title = details.title, author = details.author))
        return book.copy(
            file = target.name,
            cover = cover ?: book.cover,
            language = details.language.ifEmpty { book.language },
            position = 0,
            total = 0,
        ).also(::save)
    }

    private suspend fun lookup(book: Book): Book {
        val query = "${book.title} ${book.author}"
        val works = runCatching { Catalogue.search(query) }.getOrDefault(emptyList())
        val match = works.find { sameTitle(it.title, book.title) } ?: return book
        return book.copy(
            cover = match.cover,
            work = match.id,
            author = book.author.ifEmpty { match.author },
        )
    }

    private fun displayName(context: Context, uri: Uri): String {
        val cursor = context.contentResolver.query(uri, null, null, null, null)
        val name = cursor?.use {
            val column = it.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (column >= 0 && it.moveToFirst()) it.getString(column) else null
        }
        return name ?: uri.lastPathSegment?.substringAfterLast('/') ?: "Book"
    }

    private fun change(transform: (List<Book>) -> List<Book>) = synchronized(this) {
        books.update(transform)
        val temporary = File(root, "library.json.tmp")
        temporary.writeText(encodeBooks(books.value))
        temporary.renameTo(index)
    }
}
