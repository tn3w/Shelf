package dev.tn3w.smolshelf

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.Locale

private const val API = "https://shlf.bid/api/v1"

data class Work(
    val id: Long,
    val language: String = "",
    val title: String = "",
    val author: String = "",
    val year: Int? = null,
    val cover: String? = null,
    val description: String = "",
) {
    fun toBook() = Book(
        id = "w$id",
        title = title,
        author = author,
        cover = cover,
        work = id,
        language = language,
    )
}

internal fun work(json: JSONObject) = Work(
    id = json.getLong("id"),
    language = json.optString("language"),
    title = json.optString("title"),
    author = json.optJSONArray("authors").objects().joinToString { it.optString("name") },
    year = json.optInt("year").takeIf { it != 0 },
    cover = json.optJSONObject("covers")?.optString("320")?.ifEmpty { null },
    description = json.optJSONObject("description")?.optString("text").orEmpty(),
)

internal fun works(body: String) =
    JSONObject(body).optJSONArray("results").objects().map(::work)

fun JSONArray?.objects(): List<JSONObject> {
    if (this == null) return emptyList()
    return List(length(), ::getJSONObject)
}

object Catalogue {
    suspend fun search(query: String) =
        works(get("search?q=${URLEncoder.encode(query, "UTF-8")}&limit=40"))

    suspend fun popular(): List<Work> {
        val language = Locale.getDefault().language
        val body = runCatching { get("catalogue/$language?limit=40") }
        return works(body.getOrElse { get("catalogue/en?limit=40") })
    }

    suspend fun work(id: Long, language: String): Work {
        val code = language.substringBefore('-').lowercase()
        val body = runCatching { get("works/$id?language=$code") }
        return work(JSONObject(body.getOrElse { get("works/$id") }))
    }

    private suspend fun get(path: String): String = withContext(Dispatchers.IO) {
        val connection = URL("$API/$path").openConnection() as HttpURLConnection
        connection.setRequestProperty("Accept", "application/json")
        try {
            check(connection.responseCode == HttpURLConnection.HTTP_OK) {
                connection.responseCode
            }
            connection.inputStream.bufferedReader().readText()
        } finally {
            connection.disconnect()
        }
    }
}

internal fun sameTitle(first: String, second: String) =
    first.filter(Char::isLetterOrDigit).lowercase() ==
        second.filter(Char::isLetterOrDigit).lowercase()
