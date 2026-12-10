package dev.tn3w.smolshelf

import android.app.Application
import android.content.Context
import android.content.SharedPreferences
import android.graphics.Bitmap
import android.net.http.HttpResponseCache
import android.os.Build
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale.Companion.Crop
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.net.URL
import kotlin.math.absoluteValue

const val MIN_TEXT_SIZE = 14f
const val MAX_TEXT_SIZE = 30f
private val RATES = listOf(0.8f, 1f, 1.25f, 1.5f, 1.75f, 2f)
private val COVER_COLORS =
    listOf(0xFF8C4A3B, 0xFF3B5E8C, 0xFF4F7A4A, 0xFF7A5C2E, 0xFF5E3B7A, 0xFF2E6B6B)

class SmolApp : Application() {
    override fun onCreate() {
        super.onCreate()
        HttpResponseCache.install(File(cacheDir, "http"), 50L * 1024 * 1024)
        Settings.load(this)
        Library.load(this)
        Player.init(this)
    }
}

object Settings {
    private lateinit var preferences: SharedPreferences
    var textSize by mutableFloatStateOf(19f)
        private set
    var rate by mutableFloatStateOf(1f)
        private set

    fun load(context: Context) {
        preferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
        textSize = preferences.getFloat("textSize", textSize)
        rate = preferences.getFloat("rate", rate)
    }

    fun changeTextSize(size: Float) {
        textSize = size.coerceIn(MIN_TEXT_SIZE, MAX_TEXT_SIZE)
        preferences.edit { putFloat("textSize", textSize) }
    }

    fun nextRate() {
        rate = RATES[(RATES.indexOf(rate) + 1) % RATES.size]
        preferences.edit { putFloat("rate", rate) }
    }
}

object Images {
    private val cache = LruCache<String, Bitmap>(80)

    suspend fun load(source: String, width: Int): Bitmap? {
        cache[source]?.let { return it }
        val remote = source.startsWith("http")
        if (remote && Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return null
        val bitmap = withContext(Dispatchers.IO) {
            runCatching { decodeImage(bytes(source, remote), width) }.getOrNull()
        }
        return bitmap?.also { cache.put(source, it) }
    }

    private fun bytes(source: String, remote: Boolean) =
        if (remote) URL(source).readBytes() else File(source).readBytes()
}

@Composable
fun Cover(title: String, source: String?, modifier: Modifier = Modifier) {
    val bitmap by produceState<Bitmap?>(null, source) {
        value = source?.let { Images.load(it, 320) }
    }
    val color = Color(COVER_COLORS[title.hashCode().absoluteValue % COVER_COLORS.size])
    Box(
        modifier.aspectRatio(2f / 3).clip(RoundedCornerShape(6.dp)).background(color),
        contentAlignment = Alignment.Center,
    ) {
        val image = bitmap
        if (image == null) {
            Text(
                title,
                Modifier.padding(10.dp),
                color = Color.White,
                fontFamily = FontFamily.Serif,
                textAlign = TextAlign.Center,
                maxLines = 5,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleSmall,
            )
            return@Box
        }
        Image(image.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = Crop)
    }
}

@Composable
fun SmolTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    val dynamic = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
    val colors = when {
        dynamic && dark -> dynamicDarkColorScheme(context)

        dynamic -> dynamicLightColorScheme(context)

        dark -> darkColorScheme(primary = Color(0xFFFF8A65))

        else -> lightColorScheme(
            primary = Color(0xFFC2451F),
            background = Color(0xFFF6EFE6),
            surface = Color(0xFFF6EFE6),
        )
    }
    MaterialTheme(colors, content = content)
}
