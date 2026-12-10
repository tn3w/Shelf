package dev.tn3w.smolshelf

import android.util.Log
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.Locale

private const val API = "https://shlf.bid/api/v1"
private const val USER_AGENT = "Smolshelf (https://github.com/tn3w/Shelf)"
private const val TIMEOUT = 15_000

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

data class Tag(val slug: String, val label: String)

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

internal fun tags(body: String) = JSONObject(body).optJSONArray("tags").objects()
    .filter { it.optString("category") in setOf("genre", "topic", "audience") }
    .map { Tag(it.getString("slug"), it.optString("label")) }

fun JSONArray?.objects(): List<JSONObject> {
    if (this == null) return emptyList()
    return List(length(), ::getJSONObject)
}

object Catalogue {
    suspend fun search(query: String) =
        works(get("search?q=${URLEncoder.encode(query, "UTF-8")}&limit=40"))

    suspend fun popular(tag: String? = null) = works(
        localized { language ->
            "catalogue/$language?limit=40&cover=true" + tag?.let { "&tag=$it" }.orEmpty()
        },
    )

    suspend fun tags() = tags(localized { "tags?language=$it" }).take(30)

    suspend fun recommend(works: List<Long>) =
        works(get("recommend?ids=${works.take(10).joinToString(",")}&limit=30"))

    suspend fun similar(work: Long) = works(get("similar/$work?limit=20"))

    suspend fun work(id: Long, language: String): Work {
        val code = language.substringBefore('-').lowercase()
        val body = runCatching { get("works/$id?language=$code") }
        return work(JSONObject(body.getOrElse { get("works/$id") }))
    }

    private suspend fun localized(path: (String) -> String): String {
        val language = Locale.getDefault().language
        return runCatching { get(path(language)) }.getOrElse { get(path("en")) }
    }

    private suspend fun get(path: String): String = withContext(Dispatchers.IO) {
        val connection = URL("$API/$path").openConnection() as HttpURLConnection
        connection.connectTimeout = TIMEOUT
        connection.readTimeout = TIMEOUT
        connection.setRequestProperty("Accept", "application/json")
        connection.setRequestProperty("User-Agent", USER_AGENT)
        try {
            val status = connection.responseCode
            check(status == HttpURLConnection.HTTP_OK) { "HTTP $status for $path" }
            connection.inputStream.bufferedReader().readText()
        } catch (error: Exception) {
            Log.w("Catalogue", "request failed: $path", error)
            throw error
        } finally {
            connection.disconnect()
        }
    }
}

internal fun sameTitle(first: String, second: String) =
    first.filter(Char::isLetterOrDigit).lowercase() ==
        second.filter(Char::isLetterOrDigit).lowercase()
