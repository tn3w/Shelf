package dev.tn3w.smolshelf

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.IntentCompat
import androidx.lifecycle.ViewModel
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

class Navigation : ViewModel() {
    var reading by mutableStateOf<String?>(null)
    var searching by mutableStateOf(false)
}

class MainActivity : ComponentActivity() {
    private val navigation: Navigation by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) receive(intent)
        setContent {
            SmolTheme {
                Surface(color = MaterialTheme.colorScheme.background) {
                    val reading = navigation.reading
                    when {
                        reading != null -> ReaderScreen(
                            reading,
                            onBack = { navigation.reading = null },
                        )

                        navigation.searching -> SearchScreen(
                            onBack = { navigation.searching = false },
                            onOpen = { navigation.reading = it.id },
                        )

                        else -> LibraryScreen(
                            onSearch = { navigation.searching = true },
                            onOpen = { navigation.reading = it.id },
                        )
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receive(intent)
    }

    private fun receive(intent: Intent) {
        intent.getStringExtra("book")?.let { navigation.reading = it }
        val stream = Intent.EXTRA_STREAM
        val shared = IntentCompat.getParcelableExtra(intent, stream, Uri::class.java)
        val uri = intent.data ?: shared ?: return
        lifecycleScope.launch {
            importOrReport(this@MainActivity, uri)?.let { navigation.reading = it.id }
        }
    }
}

suspend fun importOrReport(context: Context, uri: Uri, into: Book? = null): Book? {
    val message = try {
        return Library.import(context, uri, into)
    } catch (error: CancellationException) {
        throw error
    } catch (_: UnsupportedFormat) {
        R.string.unsupported
    } catch (_: Exception) {
        R.string.import_failed
    }
    Toast.makeText(context, message, Toast.LENGTH_LONG).show()
    return null
}
