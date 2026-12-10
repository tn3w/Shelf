@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)

package dev.tn3w.smolshelf

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt

class Load<T>(val result: Result<T>?, val retry: () -> Unit)

@Composable
fun <T> load(vararg keys: Any?, block: suspend () -> T): Load<T> {
    var attempt by remember { mutableIntStateOf(0) }
    val result by produceState<Result<T>?>(null, *keys, attempt) {
        value = null
        value = runCatching { block() }
    }
    return Load(result) { attempt++ }
}

@Composable
fun Section(title: String, modifier: Modifier = Modifier) {
    Text(
        title,
        modifier.padding(16.dp, 20.dp, 16.dp, 8.dp),
        style = MaterialTheme.typography.titleMedium,
        fontFamily = FontFamily.Serif,
    )
}

@Composable
fun Failure(onRetry: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            stringResource(R.string.offline),
            Modifier.weight(1f),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        TextButton(onRetry) { Text(stringResource(R.string.retry)) }
    }
}

@Composable
fun WorkShelf(works: Load<List<Work>>, onSelect: (Work) -> Unit) {
    val result = works.result
    when {
        result == null -> Box(Modifier.fillMaxWidth().height(232.dp), Alignment.Center) {
            CircularProgressIndicator()
        }

        result.isFailure -> Failure(works.retry)

        else -> LazyRow(
            contentPadding = PaddingValues(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(result.getOrThrow(), { it.id }) { work ->
                Tile(work.title, work.author, work.cover, Modifier.width(112.dp)) {
                    onSelect(work)
                }
            }
        }
    }
}

@Composable
fun Tile(
    title: String,
    author: String,
    cover: String?,
    modifier: Modifier = Modifier,
    progress: Float = 0f,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    Column(
        modifier.combinedClickable(onClick = onClick, onLongClick = onLongClick),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Cover(title, cover, Modifier.fillMaxWidth())
        if (progress > 0f) {
            LinearProgressIndicator(
                progress = { progress },
                modifier = Modifier.fillMaxWidth().padding(top = 2.dp),
                drawStopIndicator = {},
            )
        }
        Text(
            title,
            style = MaterialTheme.typography.titleSmall,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            author,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun ContinueCard(book: Book, onOpen: () -> Unit) {
    Card(
        onOpen,
        Modifier.padding(horizontal = 16.dp),
        colors = CardDefaults.cardColors(MaterialTheme.colorScheme.surfaceContainer),
    ) {
        Row(
            Modifier.padding(16.dp),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Cover(book.title, book.cover, Modifier.width(64.dp))
            Column(
                Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    stringResource(R.string.continue_reading),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                )
                Text(
                    book.title,
                    style = MaterialTheme.typography.titleMedium,
                    fontFamily = FontFamily.Serif,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Progress(book.progress)
            }
            FilledIconButton(onOpen) {
                val audio = book.isAudio
                val label = if (audio) R.string.listen else R.string.read
                val icon = if (audio) Icons.Filled.Headphones else Icons.Filled.PlayArrow
                Icon(icon, stringResource(label))
            }
        }
    }
}

@Composable
private fun Progress(progress: Float) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LinearProgressIndicator(
            progress = { progress },
            modifier = Modifier.weight(1f),
            drawStopIndicator = {},
        )
        Text(
            "${(progress * 100).roundToInt()}%",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
fun BookSheet(book: Book, onDismiss: () -> Unit, onOpen: (Book) -> Unit) {
    var shown by remember { mutableStateOf(book) }
    val books by Library.books.collectAsState()
    val saved = books.find {
        it.id == shown.id ||
            (it.work != null && it.work == shown.work)
    }
    val current = saved ?: shown
    val import = rememberImporter(onOpen)
    var expanded by remember(current.id) { mutableStateOf(false) }
    val work by produceState<Work?>(null, current.work) {
        value = null
        val id = current.work ?: return@produceState
        value = runCatching { Catalogue.work(id, current.language) }.getOrNull()
    }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(
            Modifier
                .verticalScroll(rememberScrollState())
                .navigationBarsPadding()
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Column(
                Modifier.padding(horizontal = 24.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                    Cover(current.title, current.cover, Modifier.width(96.dp))
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(
                            current.title,
                            style = MaterialTheme.typography.headlineSmall,
                            fontFamily = FontFamily.Serif,
                        )
                        Text(
                            byline(current.author, work?.year),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                work?.description?.ifEmpty { null }?.let {
                    Text(
                        it,
                        Modifier.clickable { expanded = !expanded },
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = if (expanded) Int.MAX_VALUE else 6,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                BookActions(current, saved, onOpen, { import(current) }, onDismiss)
            }
            current.work?.let { id ->
                val title = stringResource(R.string.similar_books)
                Section(title, Modifier.padding(start = 8.dp))
                WorkShelf(load(id) { Catalogue.similar(id) }) { shown = it.toBook() }
            }
        }
    }
}

@Composable
private fun BookActions(
    book: Book,
    saved: Book?,
    onOpen: (Book) -> Unit,
    onImport: () -> Unit,
    onDismiss: () -> Unit,
) {
    val wide = Modifier.fillMaxWidth()
    when {
        saved?.file != null -> Button({ onOpen(saved) }, wide) {
            Text(stringResource(if (saved.isAudio) R.string.listen else R.string.read))
        }

        saved == null -> Button({ Library.save(book) }, wide) {
            Text(stringResource(R.string.add_to_library))
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(onImport, Modifier.weight(1f)) {
            val replace = saved?.file != null
            val label = if (replace) R.string.replace_file else R.string.import_file
            Text(stringResource(label))
        }
        if (saved == null) return@Row
        OutlinedButton(
            {
                if (Player.state.value.book == saved.id) Player.stop()
                Library.remove(saved)
                onDismiss()
            },
            Modifier.weight(1f),
            colors = ButtonDefaults.outlinedButtonColors(
                contentColor = MaterialTheme.colorScheme.error,
            ),
        ) { Text(stringResource(R.string.remove)) }
    }
}

fun byline(author: String, year: Int?) =
    listOfNotNull(author.ifEmpty { null }, year?.toString()).joinToString(" · ")
